//! Hook scripts and sandboxed Lua and WASM plugins.
//!
//! The behavior follows `docs/spec/plugins.md` and `docs/spec/hooks.md`.
//! Lua and WASM calls block for at most `plugins.call_budget_ms`. Run them off the async
//! worker threads, for example with `spawn_blocking`.
#![cfg_attr(
    not(any(feature = "lua", feature = "wasm")),
    allow(dead_code, reason = "the host API serves only Lua and WASM plugins")
)]

mod discover;
mod error;
mod hooks;
mod host;
#[cfg(feature = "lua")]
mod lua;
mod status;
#[cfg(feature = "wasm")]
mod wasm;
#[cfg(feature = "wasm")]
mod watchdog;

use std::path::PathBuf;
use std::time::Duration;

use penumbra_core::config::PluginsConfig;
use penumbra_core::{Command, Event, Palette, PlaybackStatus, Track, paths};
use tokio::runtime::Handle;
use tokio::sync::mpsc;

use crate::error::PluginError;
use crate::hooks::HookRunner;
use crate::host::{COMMAND_CAPACITY, Host};
use crate::status::Health;

pub use status::{PluginKind, PluginState, PluginStatus};

/// The daemon state that hooks read.
#[derive(Debug, Clone, PartialEq)]
pub struct StateSnapshot {
    pub track: Option<Track>,
    pub status: PlaybackStatus,
    /// The cached album art file.
    pub art_path: Option<PathBuf>,
    pub palette: Palette,
    pub enabled: bool,
}

/// The directories to load from. Later directories override earlier ones by file name.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PluginDirs {
    /// Directories with `*.lua` and `*.wasm` files.
    pub plugins: Vec<PathBuf>,
    /// Directories with one subdirectory per event.
    pub hooks: Vec<PathBuf>,
}

impl PluginDirs {
    /// The system directories, lowest priority first, then the user directories.
    pub fn from_env() -> Self {
        let data = paths::data_dirs();
        let system = |leaf: &'static str| data.iter().rev().map(move |dir| dir.join(leaf));
        Self {
            plugins: system("plugins").chain(paths::plugins_dir().ok()).collect(),
            hooks: system("hooks").chain(paths::hooks_dir().ok()).collect(),
        }
    }
}

enum Runtime {
    #[cfg(feature = "lua")]
    Lua(lua::LuaPlugin),
    #[cfg(feature = "wasm")]
    Wasm(Box<wasm::WasmPlugin>),
}

struct Loaded {
    name: String,
    kind: PluginKind,
    health: Health,
    runtime: Runtime,
}

impl Loaded {
    fn on_event(&mut self, event: &Event) -> Result<(), PluginError> {
        match &mut self.runtime {
            #[cfg(feature = "lua")]
            Runtime::Lua(plugin) => plugin.on_event(event),
            #[cfg(feature = "wasm")]
            Runtime::Wasm(plugin) => plugin.on_event(event),
            #[cfg(not(any(feature = "lua", feature = "wasm")))]
            _ => {
                let _ = event;
                Ok(())
            }
        }
    }

    fn on_palette(&mut self, palette: Palette) -> Result<Option<Palette>, PluginError> {
        match &mut self.runtime {
            #[cfg(feature = "lua")]
            Runtime::Lua(plugin) => plugin.on_palette(palette),
            #[cfg(feature = "wasm")]
            Runtime::Wasm(plugin) => plugin.on_palette(palette),
            #[cfg(not(any(feature = "lua", feature = "wasm")))]
            _ => {
                let _ = palette;
                Ok(None)
            }
        }
    }

    fn record(&mut self, result: Result<(), PluginError>) {
        let result = result.map_err(|err| err.to_string());
        if let Err(reason) = &result {
            tracing::warn!(plugin = %self.name, "call failed: {reason}");
        }
        if self.health.record(result) {
            tracing::warn!(plugin = %self.name, "disabled: {}", self.health.state());
        }
    }

    fn status(&self) -> PluginStatus {
        PluginStatus {
            name: self.name.clone(),
            kind: self.kind,
            state: self.health.state(),
        }
    }
}

/// The loaded hooks and plugins.
pub struct PluginSet {
    hooks: HookRunner,
    hook_statuses: Vec<PluginStatus>,
    plugins: Vec<Loaded>,
    failed: Vec<PluginStatus>,
    sender: mpsc::Sender<Command>,
    commands: Option<mpsc::Receiver<Command>>,
}

impl PluginSet {
    /// Loads hooks, Lua files and then WASM files, in file name order.
    ///
    /// Hooks need a tokio runtime. Without one they report an error.
    pub fn load(dirs: &PluginDirs, config: &PluginsConfig) -> (PluginSet, Vec<PluginStatus>) {
        let (sender, commands) = mpsc::channel(COMMAND_CAPACITY);
        let mut set = PluginSet {
            hooks: HookRunner::default(),
            hook_statuses: Vec::new(),
            plugins: Vec::new(),
            failed: Vec::new(),
            sender,
            commands: Some(commands),
        };
        if config.hooks {
            set.load_hooks(&dirs.hooks, config);
        }
        let budget = Duration::from_millis(u64::from(config.call_budget_ms));
        if config.lua {
            set.load_files(&dirs.plugins, PluginKind::Lua, budget);
        }
        if config.wasm {
            set.load_files(&dirs.plugins, PluginKind::Wasm, budget);
        }
        let statuses = set.statuses();
        (set, statuses)
    }

    fn load_hooks(&mut self, dirs: &[PathBuf], config: &PluginsConfig) {
        let timeout = Duration::from_millis(u64::from(config.hook_timeout_ms));
        match Handle::try_current() {
            Ok(handle) => {
                (self.hooks, self.hook_statuses) = HookRunner::load(dirs, timeout, &handle, None);
            }
            Err(err) => self.failed.push(PluginStatus {
                name: "hooks".into(),
                kind: PluginKind::Hook,
                state: PluginState::Error(err.to_string()),
            }),
        }
    }

    fn load_files(&mut self, dirs: &[PathBuf], kind: PluginKind, budget: Duration) {
        let ext = kind.as_str();
        let files = discover::collect(dirs, |path| discover::has_extension(path, ext));
        let mut loader = Loader::new(kind);
        for (name, path) in files {
            let host = Host::new(&name, self.sender.clone());
            match loader.load(&path, host, budget) {
                Ok(runtime) => self.plugins.push(Loaded {
                    name,
                    kind,
                    health: Health::default(),
                    runtime,
                }),
                Err(err) => {
                    tracing::warn!(plugin = %name, "could not load: {err}");
                    self.failed.push(PluginStatus {
                        name,
                        kind,
                        state: PluginState::Error(err.to_string()),
                    });
                }
            }
        }
    }

    /// Returns the current status of every hook and plugin.
    pub fn statuses(&self) -> Vec<PluginStatus> {
        let plugins = self.plugins.iter().map(Loaded::status);
        self.hook_statuses
            .iter()
            .cloned()
            .chain(plugins)
            .chain(self.failed.iter().cloned())
            .collect()
    }

    /// Queues hooks for the event and calls the plugin handlers.
    pub fn dispatch(&mut self, event: &Event, snapshot: &StateSnapshot) {
        if event.has_hooks() {
            self.hooks.dispatch(event, snapshot);
        }
        for plugin in self.plugins.iter_mut().filter(|p| p.health.is_enabled()) {
            let result = plugin.on_event(event);
            plugin.record(result);
        }
    }

    /// Runs the palette through each plugin in load order, Lua before WASM.
    ///
    /// A plugin that fails passes the palette on unchanged.
    pub fn transform_palette(&mut self, palette: Palette) -> Palette {
        let mut current = palette;
        for plugin in self.plugins.iter_mut().filter(|p| p.health.is_enabled()) {
            match plugin.on_palette(current) {
                Ok(next) => {
                    current = next.unwrap_or(current);
                    plugin.record(Ok(()));
                }
                Err(err) => plugin.record(Err(err)),
            }
        }
        current
    }

    /// Returns the receiver of plugin commands. Later calls return `None`.
    pub fn commands(&mut self) -> Option<mpsc::Receiver<Command>> {
        self.commands.take()
    }
}

/// Loads one kind of plugin file.
struct Loader {
    kind: PluginKind,
    #[cfg(feature = "wasm")]
    wasm: Option<wasm::WasmRuntime>,
}

impl Loader {
    fn new(kind: PluginKind) -> Self {
        Self {
            kind,
            #[cfg(feature = "wasm")]
            wasm: None,
        }
    }

    fn load(
        &mut self,
        path: &std::path::Path,
        host: Host,
        budget: Duration,
    ) -> Result<Runtime, PluginError> {
        match self.kind {
            #[cfg(feature = "lua")]
            PluginKind::Lua => lua::LuaPlugin::load(path, host, budget).map(Runtime::Lua),
            #[cfg(feature = "wasm")]
            PluginKind::Wasm => {
                if self.wasm.is_none() {
                    self.wasm = Some(wasm::WasmRuntime::new()?);
                }
                let runtime = self
                    .wasm
                    .as_ref()
                    .ok_or(PluginError::Runtime("no engine".into()))?;
                runtime
                    .load(path, host, budget)
                    .map(|plugin| Runtime::Wasm(Box::new(plugin)))
            }
            _ => {
                let _ = (path, host, budget);
                Err(PluginError::Runtime(format!(
                    "built without {} support",
                    self.kind
                )))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_send<T: Send>() {}

    #[test]
    fn plugin_set_is_send() {
        assert_send::<PluginSet>();
    }

    #[test]
    fn hooks_without_a_runtime_report_an_error() {
        let config = PluginsConfig::default();
        let (_, statuses) = PluginSet::load(&PluginDirs::default(), &config);
        assert_eq!(statuses.len(), 1);
        assert_eq!(statuses[0].kind, PluginKind::Hook);
        assert!(matches!(statuses[0].state, PluginState::Error(_)));
    }

    #[tokio::test]
    async fn empty_dirs_load_nothing() {
        let (mut set, statuses) =
            PluginSet::load(&PluginDirs::default(), &PluginsConfig::default());
        assert!(statuses.is_empty());
        let palette = Palette::new(Default::default(), Default::default());
        assert_eq!(set.transform_palette(palette), palette);
        assert!(set.commands().is_some());
    }
}
