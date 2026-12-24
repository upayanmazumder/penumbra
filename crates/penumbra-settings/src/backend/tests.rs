use std::future::Future;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use penumbra_core::{Config, Palette, PlaybackStatus, Rgb};
use penumbra_ipc::{
    EffectInfo, EffectSource, OutputInfo, PenumbraError, PenumbraService, PluginInfo, PluginKind,
    PluginState, TrackInfo, serve,
};
use relm4::Receiver;

use super::*;

const TIMEOUT: Duration = Duration::from_secs(5);

#[test]
fn plugin_rows_keep_unknown_kinds() {
    let row = PluginRow::from(("p".into(), "python".into(), "ok".into()));
    assert_eq!(row.kind, "python");
    let row = PluginRow::from(("q".into(), "lua".into(), "disabled: off".into()));
    assert_eq!(row.state, "disabled: off");
}

#[test]
fn describe_strips_error_names() {
    let err = PenumbraError::invalid_argument("thickness is out of range");
    assert_eq!(describe(&err), "thickness is out of range");
}

/// A daemon that keeps a config and answers the calls that the app makes.
#[derive(Clone, Default)]
struct Mock {
    config: Arc<Mutex<Config>>,
}

impl Mock {
    fn config(&self) -> Config {
        self.config.lock().map(|c| c.clone()).unwrap_or_default()
    }
}

fn parse_value(text: &str) -> Result<toml::Value, PenumbraError> {
    let mut table: toml::Table =
        toml::from_str(&format!("v = {text}")).map_err(PenumbraError::invalid_argument)?;
    table
        .remove("v")
        .ok_or_else(|| PenumbraError::invalid_argument("missing value"))
}

impl PenumbraService for Mock {
    async fn reload(&self) -> Result<(), PenumbraError> {
        Ok(())
    }
    async fn set_palette(&self, _: Palette) -> Result<(), PenumbraError> {
        Ok(())
    }
    async fn clear_palette(&self) -> Result<(), PenumbraError> {
        Ok(())
    }
    async fn set_setting(&self, key: String, toml_value: String) -> Result<(), PenumbraError> {
        let value = parse_value(&toml_value)?;
        let mut config = self.config.lock().map_err(PenumbraError::config)?;
        config
            .set(&key, value)
            .map_err(PenumbraError::invalid_argument)
    }
    async fn get_config(&self) -> Result<String, PenumbraError> {
        Ok(self.config().to_toml_string())
    }
    async fn list_effects(&self) -> Result<Vec<EffectInfo>, PenumbraError> {
        Ok(vec![EffectInfo {
            name: "glow".into(),
            source: EffectSource::Builtin,
        }])
    }
    async fn list_outputs(&self) -> Result<Vec<OutputInfo>, PenumbraError> {
        Ok(vec![OutputInfo {
            connector: "eDP-1".into(),
            lit: true,
        }])
    }
    async fn list_plugins(&self) -> Result<Vec<PluginInfo>, PenumbraError> {
        Ok(vec![PluginInfo {
            name: "spin".into(),
            kind: PluginKind::Wasm,
            state: PluginState::Ok,
        }])
    }
    async fn play_pause(&self) -> Result<(), PenumbraError> {
        Ok(())
    }
    async fn next(&self) -> Result<(), PenumbraError> {
        Ok(())
    }
    async fn previous(&self) -> Result<(), PenumbraError> {
        Ok(())
    }
    async fn seek(&self, _: i64) -> Result<(), PenumbraError> {
        Ok(())
    }
    async fn flash(&self, _: Option<Rgb>, _: Duration) -> Result<(), PenumbraError> {
        Ok(())
    }
    async fn show_cover(&self) -> Result<(), PenumbraError> {
        Ok(())
    }
    async fn enabled(&self) -> bool {
        true
    }
    async fn set_enabled(&self, _: bool) -> Result<(), PenumbraError> {
        Ok(())
    }
    async fn effect(&self) -> String {
        "glow".into()
    }
    async fn set_effect(&self, _: String) -> Result<(), PenumbraError> {
        Ok(())
    }
    async fn status(&self) -> PlaybackStatus {
        PlaybackStatus::Stopped
    }
    async fn track(&self) -> Option<TrackInfo> {
        None
    }
    async fn palette(&self) -> Palette {
        Config::default().colors.fallback
    }
    async fn palette_source(&self) -> String {
        "fallback".into()
    }
    async fn suppressed(&self) -> bool {
        false
    }
    async fn config_error(&self) -> String {
        String::new()
    }
    async fn version(&self) -> String {
        "9.9.9".into()
    }
}

async fn within<F: Future>(future: F) -> F::Output {
    tokio::time::timeout(TIMEOUT, future)
        .await
        .expect("the bus did not answer in time")
}

async fn next_event(events: &Receiver<Event>) -> Event {
    within(events.recv()).await.expect("the task stopped")
}

async fn expect_online(events: &Receiver<Event>) -> Snapshot {
    match next_event(events).await {
        Event::Online(snapshot) => *snapshot,
        other => panic!("expected Online, got {other:?}"),
    }
}

/// Runs one scenario, because every step shares the daemon bus name.
#[tokio::test(flavor = "multi_thread")]
async fn worker_follows_the_daemon() {
    if std::env::var_os("DBUS_SESSION_BUS_ADDRESS").is_none() {
        eprintln!("skipped: no session bus. Run the tests under dbus-run-session.");
        return;
    }
    let (jobs, receiver) = mpsc::unbounded_channel();
    let (out, events) = relm4::channel();
    tokio::spawn(run(receiver, out));
    assert!(matches!(next_event(&events).await, Event::Offline));

    let mock = Mock::default();
    let daemon = within(zbus::Connection::session()).await.unwrap();
    within(serve(&daemon, mock.clone())).await.unwrap();
    let snapshot = expect_online(&events).await;
    assert_eq!(snapshot.effects, ["glow"]);
    assert_eq!(snapshot.outputs[0].connector, "eDP-1");
    assert_eq!(snapshot.plugins[0].kind, "wasm");
    assert_eq!(snapshot.version, "9.9.9");

    let set = |key, value: &str| Job::Set {
        key,
        value: value.to_owned(),
    };
    jobs.send(set("glow.thickness", "12")).unwrap();
    jobs.send(set("glow.thickness", "80")).unwrap();
    match next_event(&events).await {
        Event::Failed(text) => assert!(text.starts_with("Cannot set glow.thickness"), "{text}"),
        other => panic!("expected Failed, got {other:?}"),
    }
    let snapshot = expect_online(&events).await;
    assert_eq!(snapshot.config.glow.thickness, 12);
    assert_eq!(mock.config().glow.thickness, 12);

    drop(daemon);
    assert!(matches!(next_event(&events).await, Event::Offline));

    jobs.send(Job::Start).unwrap();
    match next_event(&events).await {
        Event::Failed(text) => assert!(text.starts_with("Cannot start penumbrad"), "{text}"),
        other => panic!("expected Failed, got {other:?}"),
    }
}
