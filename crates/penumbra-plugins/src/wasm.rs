//! WASM component plugins of world `plugin`.

use std::path::Path;
use std::time::{Duration, Instant};

use penumbra_core::{Event, Palette, PlaybackStatus, Rgb, Track};
use wasmtime::component::{Component, Linker, ResourceTable};
use wasmtime::{Engine, Store, StoreLimits, StoreLimitsBuilder, Trap};
use wasmtime_wasi::{WasiCtx, WasiCtxView, WasiView};

use crate::error::PluginError;
use crate::host::Host;
use crate::watchdog::Watchdog;

mod bindings {
    wasmtime::component::bindgen!({
        world: "plugin",
        path: "../../wit/plugin.wit",
    });
}

use bindings::penumbra::plugin::{host, types};

/// The fuel of one call.
pub(crate) const FUEL_PER_CALL: u64 = 50_000_000;
/// The linear memory limit of one plugin.
pub(crate) const MEMORY_LIMIT: usize = 16 * 1024 * 1024;

/// The store data of one plugin.
struct State {
    wasi: WasiCtx,
    table: ResourceTable,
    limits: StoreLimits,
    host: Host,
}

impl WasiView for State {
    fn ctx(&mut self) -> WasiCtxView<'_> {
        WasiCtxView {
            ctx: &mut self.wasi,
            table: &mut self.table,
        }
    }
}

impl types::Host for State {}

impl host::Host for State {
    fn log(&mut self, msg: String) {
        self.host.log(&msg);
    }

    fn set_palette(&mut self, p: types::Palette) {
        self.host.set_palette(from_wit(p));
    }

    fn clear_palette(&mut self) {
        self.host.clear_palette();
    }

    fn set_effect(&mut self, name: String) {
        if let Err(err) = self.host.set_effect(&name) {
            self.host.log(&err);
        }
    }

    fn set_enabled(&mut self, on: bool) {
        self.host.set_enabled(on);
    }

    fn set_setting(&mut self, key: String, toml_value: String) -> Result<(), String> {
        self.host.set_setting(&key, &toml_value)
    }
}

/// The engine and linker shared by the WASM plugins of one set.
pub(crate) struct WasmRuntime {
    engine: Engine,
    linker: Linker<State>,
    watchdog: Watchdog,
}

impl WasmRuntime {
    pub(crate) fn new() -> Result<Self, PluginError> {
        let mut config = wasmtime::Config::new();
        config.wasm_component_model(true);
        config.consume_fuel(true);
        config.epoch_interruption(true);
        let engine = Engine::new(&config).map_err(wasm_error)?;
        let mut linker = Linker::new(&engine);
        wasmtime_wasi::p2::add_to_linker_sync(&mut linker).map_err(wasm_error)?;
        bindings::Plugin::add_to_linker::<State, wasmtime::component::HasSelf<State>>(
            &mut linker,
            |state| state,
        )
        .map_err(wasm_error)?;
        let watchdog =
            Watchdog::spawn(engine.clone()).map_err(|err| PluginError::Io(err.to_string()))?;
        Ok(Self {
            engine,
            linker,
            watchdog,
        })
    }

    /// Compiles the component and creates its first instance.
    pub(crate) fn load(
        &self,
        path: &Path,
        host: Host,
        call_budget: Duration,
    ) -> Result<WasmPlugin, PluginError> {
        let component = Component::from_file(&self.engine, path).map_err(wasm_error)?;
        let pre = self
            .linker
            .instantiate_pre(&component)
            .map_err(wasm_error)?;
        let pre = bindings::PluginPre::new(pre).map_err(wasm_error)?;
        let mut plugin = WasmPlugin {
            pre,
            host,
            instance: None,
            call_budget,
            watchdog: self.watchdog.clone(),
        };
        plugin.ensure_instance()?;
        Ok(plugin)
    }
}

/// One loaded WASM plugin.
pub(crate) struct WasmPlugin {
    pre: bindings::PluginPre<State>,
    host: Host,
    /// The live instance. A trap drops it, and the next call creates a fresh one.
    instance: Option<(Store<State>, bindings::Plugin)>,
    call_budget: Duration,
    watchdog: Watchdog,
}

impl WasmPlugin {
    /// Calls `on-track`, `on-playback` or `on-beat`. Other events call nothing.
    pub(crate) fn on_event(&mut self, event: &Event) -> Result<(), PluginError> {
        match event {
            Event::TrackChanged(track) => {
                let track = track.as_ref().map(track_to_wit);
                self.guarded(|plugin, store| plugin.call_on_track(store, track.as_ref()))
            }
            Event::PlaybackChanged(status) => {
                let status = playback_to_wit(*status);
                self.guarded(|plugin, store| plugin.call_on_playback(store, status))
            }
            Event::Beat(strength) => {
                let strength = *strength;
                self.guarded(|plugin, store| plugin.call_on_beat(store, strength))
            }
            _ => Ok(()),
        }
    }

    /// Calls `on-palette`. `None` keeps the palette.
    pub(crate) fn on_palette(&mut self, palette: Palette) -> Result<Option<Palette>, PluginError> {
        let arg = to_wit(palette);
        let result = self.guarded(|plugin, store| plugin.call_on_palette(store, arg))?;
        Ok(result.map(from_wit))
    }

    fn ensure_instance(&mut self) -> Result<(), PluginError> {
        if self.instance.is_none() {
            let mut store = self.new_store()?;
            let plugin = self.run_limited(&mut store, |store| self.pre.instantiate(store))?;
            self.instance = Some((store, plugin));
        }
        Ok(())
    }

    fn new_store(&self) -> Result<Store<State>, PluginError> {
        let state = State {
            wasi: WasiCtx::builder()
                .allow_tcp(false)
                .allow_udp(false)
                .allow_ip_name_lookup(false)
                .build(),
            table: ResourceTable::new(),
            limits: StoreLimitsBuilder::new().memory_size(MEMORY_LIMIT).build(),
            host: self.host.clone(),
        };
        let mut store = Store::new(self.pre.engine(), state);
        store.limiter(|state| &mut state.limits);
        Ok(store)
    }

    /// Runs one call with fresh fuel and the time budget.
    fn run_limited<R>(
        &self,
        store: &mut Store<State>,
        call: impl FnOnce(&mut Store<State>) -> wasmtime::Result<R>,
    ) -> Result<R, PluginError> {
        store.set_fuel(FUEL_PER_CALL).map_err(wasm_error)?;
        store.set_epoch_deadline(1);
        self.watchdog.arm(Instant::now() + self.call_budget);
        let result = call(store);
        self.watchdog.disarm();
        result.map_err(classify)
    }

    /// Calls into the instance. A failed call drops the instance.
    fn guarded<R>(
        &mut self,
        call: impl FnOnce(&bindings::Plugin, &mut Store<State>) -> wasmtime::Result<R>,
    ) -> Result<R, PluginError> {
        self.ensure_instance()?;
        let mut instance = self.instance.take();
        let Some((store, plugin)) = instance.as_mut() else {
            return Err(PluginError::Runtime("no instance".into()));
        };
        let result = self.run_limited(store, |store| call(plugin, store));
        if result.is_ok() {
            self.instance = instance;
        }
        result
    }
}

fn classify(err: wasmtime::Error) -> PluginError {
    match err.downcast_ref::<Trap>() {
        Some(Trap::OutOfFuel) => PluginError::Fuel,
        Some(Trap::Interrupt) => PluginError::Budget,
        _ => PluginError::Runtime(format!("{err:#}")),
    }
}

fn wasm_error(err: wasmtime::Error) -> PluginError {
    PluginError::Runtime(format!("{err:#}"))
}

fn to_wit(palette: Palette) -> types::Palette {
    let rgb = |c: Rgb| types::Rgb {
        r: c.r,
        g: c.g,
        b: c.b,
    };
    types::Palette {
        primary: rgb(palette.primary),
        secondary: rgb(palette.secondary),
    }
}

fn from_wit(palette: types::Palette) -> Palette {
    let rgb = |c: types::Rgb| Rgb::new(c.r, c.g, c.b);
    Palette::new(rgb(palette.primary), rgb(palette.secondary))
}

fn playback_to_wit(status: PlaybackStatus) -> types::Playback {
    match status {
        PlaybackStatus::Playing => types::Playback::Playing,
        PlaybackStatus::Paused => types::Playback::Paused,
        PlaybackStatus::Stopped => types::Playback::Stopped,
    }
}

fn track_to_wit(track: &Track) -> types::Track {
    types::Track {
        title: track.title.clone(),
        artists: track.artists.clone(),
        album: track.album.clone(),
        art_url: track.art_url.clone(),
        length_us: track
            .length
            .map(|d| u64::try_from(d.as_micros()).unwrap_or(u64::MAX)),
        player: track.player.0.clone(),
    }
}
