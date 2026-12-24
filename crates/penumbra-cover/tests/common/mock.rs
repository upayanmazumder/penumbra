//! A mock `dev.upayan.Penumbra1` service for the viewer tests.
//!
//! The unit tests of `bus.rs` include this file too.

use std::sync::Mutex;
use std::time::Duration;

use penumbra_core::{Config, Palette, PlaybackStatus, Rgb};
use penumbra_ipc::{
    EffectInfo, OutputInfo, PenumbraError, PenumbraInterface, PenumbraService, PluginInfo,
    TrackInfo, serve,
};
use zbus::Connection;
use zbus::object_server::InterfaceRef;

/// The state that a test sets and reads back.
#[derive(Debug, Default)]
pub struct MockState {
    pub calls: Vec<String>,
    pub config: Config,
    pub palette: Option<Palette>,
    pub track: Option<TrackInfo>,
}

/// A daemon that records the calls that it gets.
#[derive(Debug, Default)]
pub struct Mock {
    pub state: Mutex<MockState>,
}

impl Mock {
    pub fn with<T>(&self, f: impl FnOnce(&mut MockState) -> T) -> T {
        match self.state.lock() {
            Ok(mut state) => f(&mut state),
            Err(poisoned) => f(&mut poisoned.into_inner()),
        }
    }

    // Only the unit tests of bus.rs read the calls.
    #[allow(dead_code)]
    pub fn calls(&self) -> Vec<String> {
        self.with(|s| s.calls.clone())
    }

    fn record(&self, call: String) -> Result<(), PenumbraError> {
        self.with(|s| s.calls.push(call));
        Ok(())
    }
}

/// Returns `true` when a session bus exists. Prints why a test skips otherwise.
pub fn has_session_bus() -> bool {
    let found = std::env::var_os("DBUS_SESSION_BUS_ADDRESS").is_some();
    if !found {
        println!("skipped: no session bus. Run the tests under dbus-run-session.");
    }
    found
}

/// Serves `mock` as the daemon on a new session bus connection.
pub async fn serve_mock(
    mock: Mock,
) -> zbus::Result<(Connection, InterfaceRef<PenumbraInterface<Mock>>)> {
    let connection = Connection::session().await?;
    let iface = serve(&connection, mock).await?;
    Ok((connection, iface))
}

impl PenumbraService for Mock {
    async fn reload(&self) -> Result<(), PenumbraError> {
        self.record("reload".into())
    }

    async fn set_palette(&self, palette: Palette) -> Result<(), PenumbraError> {
        self.with(|s| s.palette = Some(palette));
        Ok(())
    }

    async fn clear_palette(&self) -> Result<(), PenumbraError> {
        Ok(())
    }

    async fn set_setting(&self, key: String, toml_value: String) -> Result<(), PenumbraError> {
        self.record(format!("set_setting {key} {toml_value}"))
    }

    async fn get_config(&self) -> Result<String, PenumbraError> {
        Ok(self.with(|s| s.config.to_toml_string()))
    }

    async fn list_effects(&self) -> Result<Vec<EffectInfo>, PenumbraError> {
        Ok(Vec::new())
    }

    async fn list_outputs(&self) -> Result<Vec<OutputInfo>, PenumbraError> {
        Ok(Vec::new())
    }

    async fn list_plugins(&self) -> Result<Vec<PluginInfo>, PenumbraError> {
        Ok(Vec::new())
    }

    async fn play_pause(&self) -> Result<(), PenumbraError> {
        self.record("play_pause".into())
    }

    async fn next(&self) -> Result<(), PenumbraError> {
        self.record("next".into())
    }

    async fn previous(&self) -> Result<(), PenumbraError> {
        self.record("previous".into())
    }

    async fn seek(&self, offset_us: i64) -> Result<(), PenumbraError> {
        self.record(format!("seek {offset_us}"))
    }

    async fn flash(&self, _color: Option<Rgb>, _duration: Duration) -> Result<(), PenumbraError> {
        Ok(())
    }

    async fn show_cover(&self) -> Result<(), PenumbraError> {
        Ok(())
    }

    async fn enabled(&self) -> bool {
        true
    }

    async fn set_enabled(&self, _enabled: bool) -> Result<(), PenumbraError> {
        Ok(())
    }

    async fn effect(&self) -> String {
        "glow".into()
    }

    async fn set_effect(&self, _effect: String) -> Result<(), PenumbraError> {
        Ok(())
    }

    async fn status(&self) -> PlaybackStatus {
        if self.with(|s| s.track.is_some()) {
            PlaybackStatus::Playing
        } else {
            PlaybackStatus::Stopped
        }
    }

    async fn track(&self) -> Option<TrackInfo> {
        self.with(|s| s.track.clone())
    }

    async fn palette(&self) -> Palette {
        self.with(|s| s.palette)
            .unwrap_or(Palette::new(Rgb::new(255, 64, 0), Rgb::new(0, 64, 255)))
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
        "0.1.0".into()
    }
}
