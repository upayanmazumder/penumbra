//! A mock daemon for the command line tests.

// The helpers below fail the test the same way the test bodies do. Clippy allows these only
// inside `#[test]` functions, so the file allows them for its helpers.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::future::Future;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use penumbra_core::{Config, Palette, PlaybackStatus, PlayerId, Rgb, Track};
use penumbra_ipc::{
    BUS_NAME, EffectInfo, EffectSource, OutputInfo, PenumbraError, PenumbraInterface,
    PenumbraService, PluginInfo, TrackInfo, serve,
};
use tokio::sync::Notify;
use zbus::Connection;
use zbus::object_server::InterfaceRef;

const TIMEOUT: Duration = Duration::from_secs(20);

pub fn has_session_bus() -> bool {
    let found = std::env::var_os("DBUS_SESSION_BUS_ADDRESS").is_some();
    if !found {
        eprintln!("skipped: no session bus. Run the tests under dbus-run-session.");
    }
    found
}

pub async fn within<F: Future>(future: F) -> F::Output {
    tokio::time::timeout(TIMEOUT, future)
        .await
        .expect("the command did not finish in time")
}

pub fn sample_track() -> TrackInfo {
    TrackInfo {
        track: Track {
            title: "Song".into(),
            artists: vec!["A".into(), "B".into()],
            album: "Album".into(),
            art_url: Some("file:///tmp/a.png".into()),
            length: Some(Duration::from_secs(200)),
            player: PlayerId("org.mpris.MediaPlayer2.fake".into()),
        },
        art_path: Some("/tmp/art/a.png".into()),
    }
}

pub struct State {
    pub calls: Vec<String>,
    pub config: Config,
    pub palette: Palette,
    pub has_player: bool,
}

pub struct Mock {
    state: Mutex<State>,
    pub version_read: Arc<Notify>,
}

impl Mock {
    fn new() -> Self {
        Self {
            state: Mutex::new(State {
                calls: Vec::new(),
                config: Config::default(),
                palette: Palette::new(Rgb::new(255, 0, 0), Rgb::new(0, 0, 255)),
                has_player: true,
            }),
            version_read: Arc::new(Notify::new()),
        }
    }

    pub fn with<T>(&self, f: impl FnOnce(&mut State) -> T) -> T {
        f(&mut self.state.lock().unwrap())
    }

    fn record(&self, call: impl Into<String>) -> Result<(), PenumbraError> {
        self.with(|s| s.calls.push(call.into()));
        Ok(())
    }

    fn player_call(&self, call: String) -> Result<(), PenumbraError> {
        if !self.with(|s| s.has_player) {
            return Err(PenumbraError::no_player("no player is active"));
        }
        self.record(call)
    }
}

impl PenumbraService for Mock {
    async fn reload(&self) -> Result<(), PenumbraError> {
        self.record("reload")
    }

    async fn set_palette(&self, palette: Palette) -> Result<(), PenumbraError> {
        self.with(|s| s.palette = palette);
        self.record(format!("palette {} {}", palette.primary, palette.secondary))
    }

    async fn clear_palette(&self) -> Result<(), PenumbraError> {
        self.record("clear_palette")
    }

    async fn set_setting(&self, key: String, toml_value: String) -> Result<(), PenumbraError> {
        let table: toml::Table = toml::from_str(&format!("v = {toml_value}"))
            .map_err(PenumbraError::invalid_argument)?;
        let value = table.get("v").cloned().unwrap();
        self.with(|s| s.config.set(&key, value))
            .map_err(PenumbraError::invalid_argument)
    }

    async fn get_config(&self) -> Result<String, PenumbraError> {
        Ok(self.with(|s| s.config.to_toml_string()))
    }

    async fn list_effects(&self) -> Result<Vec<EffectInfo>, PenumbraError> {
        Ok(vec![
            EffectInfo {
                name: "glow".into(),
                source: EffectSource::Builtin,
            },
            EffectInfo {
                name: "mine".into(),
                source: EffectSource::File("/fx/mine.wgsl".into()),
            },
        ])
    }

    async fn list_outputs(&self) -> Result<Vec<OutputInfo>, PenumbraError> {
        Ok(Vec::new())
    }

    async fn list_plugins(&self) -> Result<Vec<PluginInfo>, PenumbraError> {
        Ok(Vec::new())
    }

    async fn play_pause(&self) -> Result<(), PenumbraError> {
        self.player_call("play_pause".into())
    }

    async fn next(&self) -> Result<(), PenumbraError> {
        self.player_call("next".into())
    }

    async fn previous(&self) -> Result<(), PenumbraError> {
        self.player_call("previous".into())
    }

    async fn seek(&self, offset_us: i64) -> Result<(), PenumbraError> {
        self.player_call(format!("seek {offset_us}"))
    }

    async fn flash(&self, color: Option<Rgb>, duration: Duration) -> Result<(), PenumbraError> {
        let color = color.map_or_else(|| "palette".to_owned(), |c| c.to_string());
        self.record(format!("flash {color} {}", duration.as_millis()))
    }

    async fn show_cover(&self) -> Result<(), PenumbraError> {
        self.record("show_cover")
    }

    async fn enabled(&self) -> bool {
        self.with(|s| s.config.enabled)
    }

    async fn set_enabled(&self, enabled: bool) -> Result<(), PenumbraError> {
        self.with(|s| s.config.enabled = enabled);
        Ok(())
    }

    async fn effect(&self) -> String {
        self.with(|s| s.config.effect.clone())
    }

    async fn set_effect(&self, effect: String) -> Result<(), PenumbraError> {
        if !["glow", "mine"].contains(&effect.as_str()) {
            return Err(PenumbraError::invalid_argument(format!(
                "unknown effect {effect:?}"
            )));
        }
        self.with(|s| s.config.effect = effect);
        Ok(())
    }

    async fn status(&self) -> PlaybackStatus {
        PlaybackStatus::Playing
    }

    async fn track(&self) -> Option<TrackInfo> {
        self.with(|s| s.has_player).then(sample_track)
    }

    async fn palette(&self) -> Palette {
        self.with(|s| s.palette)
    }

    async fn palette_source(&self) -> String {
        "album".into()
    }

    async fn suppressed(&self) -> bool {
        false
    }

    async fn config_error(&self) -> String {
        String::new()
    }

    async fn version(&self) -> String {
        self.version_read.notify_one();
        "0.1.0".into()
    }
}

/// A mock daemon that owns the daemon bus name until [`Daemon::stop`].
pub struct Daemon {
    connection: Connection,
    pub iface: InterfaceRef<PenumbraInterface<Mock>>,
}

impl Daemon {
    pub async fn start() -> Self {
        let connection = within(Connection::session()).await.unwrap();
        let iface = within(serve(&connection, Mock::new())).await.unwrap();
        Self { connection, iface }
    }

    pub async fn mock(&self) -> Arc<Mock> {
        self.iface.get().await.service().clone()
    }

    pub async fn stop(self) {
        within(self.connection.release_name(BUS_NAME))
            .await
            .unwrap();
    }
}
