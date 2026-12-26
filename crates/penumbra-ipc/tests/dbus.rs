//! Serves a mock `PenumbraService` on the session bus and calls it through the proxy.
//!
//! Run these tests under `dbus-run-session`. They skip with a printed reason when no
//! session bus exists.

// The helpers below fail the test the same way the test bodies do. Clippy allows these only
// inside `#[test]` functions, so the file allows them for its helpers.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::future::Future;
use std::sync::Mutex;
use std::time::Duration;

use futures_util::StreamExt;
use penumbra_core::{Config, Palette, PlaybackStatus, PlayerId, Rgb, Track};
use penumbra_ipc::{
    BUS_NAME, EffectInfo, EffectSource, OBJECT_PATH, OutputInfo, Penumbra1Proxy, PenumbraError,
    PenumbraInterface, PenumbraService, PluginInfo, PluginKind, PluginState, Property, TrackInfo,
    emit_beat, emit_palette_changed, emit_playback_changed, emit_track_changed,
    notify_property_changed, serve,
};
use zbus::Connection;
use zbus::object_server::SignalEmitter;

const TIMEOUT: Duration = Duration::from_secs(5);

fn has_session_bus() -> bool {
    let found = std::env::var_os("DBUS_SESSION_BUS_ADDRESS").is_some();
    if !found {
        eprintln!("skipped: no session bus. Run the tests under dbus-run-session.");
    }
    found
}

async fn within<F: Future>(future: F) -> F::Output {
    tokio::time::timeout(TIMEOUT, future)
        .await
        .expect("the bus did not answer in time")
}

fn sample_track() -> TrackInfo {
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

fn red() -> Rgb {
    Rgb::new(255, 0, 0)
}

fn blue() -> Rgb {
    Rgb::new(0, 0, 255)
}

struct State {
    calls: Vec<String>,
    config: Config,
    palette: Palette,
    has_player: bool,
    config_broken: bool,
}

struct Mock {
    state: Mutex<State>,
}

impl Mock {
    fn new() -> Self {
        Self {
            state: Mutex::new(State {
                calls: Vec::new(),
                config: Config::default(),
                palette: Palette::new(red(), blue()),
                has_player: true,
                config_broken: false,
            }),
        }
    }

    fn with<T>(&self, f: impl FnOnce(&mut State) -> T) -> T {
        f(&mut self.state.lock().unwrap())
    }

    fn record(&self, call: impl Into<String>) {
        self.with(|s| s.calls.push(call.into()));
    }

    fn calls(&self) -> Vec<String> {
        self.with(|s| s.calls.clone())
    }

    fn player_call(&self, call: &str) -> Result<(), PenumbraError> {
        if !self.with(|s| s.has_player) {
            return Err(PenumbraError::no_player("no player is active"));
        }
        self.record(call);
        Ok(())
    }
}

fn parse_toml_value(text: &str) -> Result<toml::Value, PenumbraError> {
    let mut table: toml::Table =
        toml::from_str(&format!("v = {text}")).map_err(PenumbraError::invalid_argument)?;
    table
        .remove("v")
        .ok_or_else(|| PenumbraError::invalid_argument("missing value"))
}

impl PenumbraService for Mock {
    async fn reload(&self) -> Result<(), PenumbraError> {
        if self.with(|s| s.config_broken) {
            return Err(PenumbraError::config("line 1: expected a table"));
        }
        self.record("reload");
        Ok(())
    }

    async fn set_palette(&self, palette: Palette) -> Result<(), PenumbraError> {
        self.with(|s| s.palette = palette);
        self.record(format!(
            "set_palette {} {}",
            palette.primary, palette.secondary
        ));
        Ok(())
    }

    async fn clear_palette(&self) -> Result<(), PenumbraError> {
        self.record("clear_palette");
        Ok(())
    }

    async fn set_setting(&self, key: String, toml_value: String) -> Result<(), PenumbraError> {
        let value = parse_toml_value(&toml_value)?;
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
                source: EffectSource::File("/home/u/.config/penumbra/effects/mine.wgsl".into()),
            },
        ])
    }

    async fn list_outputs(&self) -> Result<Vec<OutputInfo>, PenumbraError> {
        Ok(vec![
            OutputInfo {
                connector: "DP-1".into(),
                lit: true,
            },
            OutputInfo {
                connector: "HDMI-A-1".into(),
                lit: false,
            },
        ])
    }

    async fn list_plugins(&self) -> Result<Vec<PluginInfo>, PenumbraError> {
        Ok(vec![
            PluginInfo {
                name: "notify".into(),
                kind: PluginKind::Hook,
                state: PluginState::Ok,
            },
            PluginInfo {
                name: "spin".into(),
                kind: PluginKind::Wasm,
                state: PluginState::Disabled("wasm is off".into()),
            },
        ])
    }

    async fn play_pause(&self) -> Result<(), PenumbraError> {
        self.player_call("play_pause")
    }

    async fn next(&self) -> Result<(), PenumbraError> {
        self.player_call("next")
    }

    async fn previous(&self) -> Result<(), PenumbraError> {
        self.player_call("previous")
    }

    async fn seek(&self, offset_us: i64) -> Result<(), PenumbraError> {
        self.player_call(&format!("seek {offset_us}"))
    }

    async fn flash(&self, color: Option<Rgb>, duration: Duration) -> Result<(), PenumbraError> {
        let color = color.map_or_else(|| "palette".to_owned(), |c| c.to_string());
        self.record(format!("flash {color} {}", duration.as_millis()));
        Ok(())
    }

    async fn show_cover(&self) -> Result<(), PenumbraError> {
        self.record("show_cover");
        Ok(())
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
        "0.1.0".into()
    }
}

fn assert_invalid_argument(err: PenumbraError) {
    assert!(
        matches!(err, PenumbraError::InvalidArgument(_)),
        "expected InvalidArgument, got {err:?}"
    );
}

#[tokio::test]
async fn proxy_calls_every_method_and_property() {
    if !has_session_bus() {
        return;
    }
    let server = within(Connection::session()).await.unwrap();
    let iface = within(serve(&server, Mock::new())).await.unwrap();
    let client = within(Connection::session()).await.unwrap();
    let proxy = within(Penumbra1Proxy::new(&client)).await.unwrap();
    let mock = iface.get().await.service().clone();

    within(proxy.reload()).await.unwrap();
    within(proxy.set_palette("#ff0000", "#0000ff"))
        .await
        .unwrap();
    within(proxy.clear_palette()).await.unwrap();
    within(proxy.play_pause()).await.unwrap();
    within(proxy.next()).await.unwrap();
    within(proxy.previous()).await.unwrap();
    within(proxy.seek(-5_000_000)).await.unwrap();
    within(proxy.flash("", 300)).await.unwrap();
    within(proxy.flash("#fff", 150)).await.unwrap();
    within(proxy.show_cover()).await.unwrap();
    assert_eq!(
        mock.calls(),
        [
            "reload",
            "set_palette #ff0000 #0000ff",
            "clear_palette",
            "play_pause",
            "next",
            "previous",
            "seek -5000000",
            "flash palette 300",
            "flash #ffffff 150",
            "show_cover",
        ]
    );

    within(proxy.set_setting("glow.thickness", "12"))
        .await
        .unwrap();
    let config = within(proxy.get_config()).await.unwrap();
    let config = Config::from_toml_str(&config).unwrap();
    assert_eq!(config.glow.thickness, 12);

    let effects = within(proxy.list_effects()).await.unwrap();
    assert_eq!(
        effects,
        [
            ("glow".to_owned(), "builtin".to_owned()),
            (
                "mine".to_owned(),
                "/home/u/.config/penumbra/effects/mine.wgsl".to_owned()
            ),
        ]
    );
    let effects: Vec<EffectInfo> = effects.into_iter().map(EffectInfo::from).collect();
    assert_eq!(effects, mock.list_effects().await.unwrap());

    let outputs = within(proxy.list_outputs()).await.unwrap();
    assert_eq!(
        outputs,
        [("DP-1".to_owned(), true), ("HDMI-A-1".to_owned(), false)]
    );

    let plugins = within(proxy.list_plugins()).await.unwrap();
    assert_eq!(
        plugins,
        [
            ("notify".to_owned(), "hook".to_owned(), "ok".to_owned()),
            (
                "spin".to_owned(),
                "wasm".to_owned(),
                "disabled: wasm is off".to_owned()
            ),
        ]
    );
    let plugins: Vec<_> = plugins
        .into_iter()
        .map(|p| PluginInfo::from_wire(p).unwrap())
        .collect();
    assert_eq!(plugins, mock.list_plugins().await.unwrap());

    assert!(within(proxy.enabled()).await.unwrap());
    within(proxy.set_enabled(false)).await.unwrap();
    assert!(!mock.enabled().await);
    assert_eq!(within(proxy.effect()).await.unwrap(), "glow");
    within(proxy.set_effect("mine")).await.unwrap();
    assert_eq!(mock.effect().await, "mine");
    assert_eq!(within(proxy.status()).await.unwrap(), "Playing");
    let track = within(proxy.track()).await.unwrap();
    assert_eq!(TrackInfo::from_dict(&track).unwrap(), Some(sample_track()));
    assert_eq!(
        within(proxy.palette()).await.unwrap(),
        ("#ff0000".to_owned(), "#0000ff".to_owned())
    );
    assert_eq!(within(proxy.palette_source()).await.unwrap(), "album");
    assert!(!within(proxy.suppressed()).await.unwrap());
    assert_eq!(within(proxy.config_error()).await.unwrap(), "");
    assert_eq!(within(proxy.version()).await.unwrap(), "0.1.0");
}

#[tokio::test]
async fn errors_map_to_the_spec_names() {
    if !has_session_bus() {
        return;
    }
    let (server, proxy) = private_pair().await;
    let iface = server
        .object_server()
        .interface::<_, PenumbraInterface<Mock>>(OBJECT_PATH)
        .await
        .unwrap();
    let mock = iface.get().await.service().clone();

    let err = within(proxy.set_setting("glow.thickness", "80"))
        .await
        .unwrap_err();
    assert_invalid_argument(err);
    assert_eq!(
        mock.with(|s| s.config.glow.thickness),
        penumbra_core::Config::default().glow.thickness
    );

    assert_invalid_argument(
        within(proxy.set_setting("glow.nope", "1"))
            .await
            .unwrap_err(),
    );
    assert_invalid_argument(within(proxy.set_palette("red", "#000")).await.unwrap_err());
    assert_invalid_argument(within(proxy.flash("#12", 100)).await.unwrap_err());

    let err = within(proxy.set_effect("missing")).await.unwrap_err();
    let Some(name) = error_name(&err) else {
        panic!("expected a method error, got {err:?}");
    };
    assert_eq!(name, "dev.upayan.Penumbra1.Error.InvalidArgument");
    assert_invalid_argument(PenumbraError::from(err));

    mock.with(|s| s.has_player = false);
    let err = within(proxy.next()).await.unwrap_err();
    assert!(matches!(err, PenumbraError::NoPlayer(_)), "{err:?}");
    assert!(within(proxy.track()).await.unwrap().is_empty());

    mock.with(|s| s.config_broken = true);
    let err = within(proxy.reload()).await.unwrap_err();
    assert!(matches!(err, PenumbraError::Config(_)), "{err:?}");
}

fn error_name(err: &zbus::Error) -> Option<String> {
    match err {
        zbus::Error::MethodError(name, _, _) => Some(name.to_string()),
        _ => None,
    }
}

/// Serves a mock under the unique name of a new connection, so tests run in parallel.
async fn private_pair() -> (Connection, Penumbra1Proxy<'static>) {
    let server = within(Connection::session()).await.unwrap();
    within(
        server
            .object_server()
            .at(OBJECT_PATH, PenumbraInterface::new(Mock::new())),
    )
    .await
    .unwrap();
    let unique = server.unique_name().unwrap().to_owned();
    let client = within(Connection::session()).await.unwrap();
    let proxy = within(Penumbra1Proxy::builder(&client).destination(unique).build())
        .await
        .unwrap();
    (server, proxy)
}

#[tokio::test]
async fn signals_reach_the_proxy() {
    if !has_session_bus() {
        return;
    }
    let (server, proxy) = private_pair().await;
    let emitter = SignalEmitter::new(&server, OBJECT_PATH).unwrap();

    let mut tracks = within(proxy.receive_track_changed_signal()).await.unwrap();
    let mut playback = within(proxy.receive_playback_changed()).await.unwrap();
    let mut palettes = within(proxy.receive_palette_changed_signal())
        .await
        .unwrap();
    let mut beats = within(proxy.receive_beat()).await.unwrap();

    within(emit_track_changed(&emitter, Some(&sample_track())))
        .await
        .unwrap();
    within(emit_track_changed(&emitter, None)).await.unwrap();
    within(emit_playback_changed(&emitter, PlaybackStatus::Paused))
        .await
        .unwrap();
    within(emit_palette_changed(&emitter, Palette::new(blue(), red())))
        .await
        .unwrap();
    within(emit_beat(&emitter, 0.75)).await.unwrap();

    let signal = within(tracks.next()).await.unwrap();
    let dict = signal.args().unwrap().track;
    assert_eq!(TrackInfo::from_dict(&dict).unwrap(), Some(sample_track()));
    let signal = within(tracks.next()).await.unwrap();
    assert!(signal.args().unwrap().track.is_empty());

    let signal = within(playback.next()).await.unwrap();
    assert_eq!(signal.args().unwrap().status, "Paused");

    let signal = within(palettes.next()).await.unwrap();
    let args = signal.args().unwrap();
    assert_eq!(
        (args.primary.as_str(), args.secondary.as_str()),
        ("#0000ff", "#ff0000")
    );

    let signal = within(beats.next()).await.unwrap();
    assert!((signal.args().unwrap().strength - 0.75).abs() < f64::EPSILON);
}

#[tokio::test]
async fn daemon_changes_emit_properties_changed() {
    if !has_session_bus() {
        return;
    }
    let (server, proxy) = private_pair().await;
    let iface = server
        .object_server()
        .interface::<_, PenumbraInterface<Mock>>(OBJECT_PATH)
        .await
        .unwrap();
    let mock = iface.get().await.service().clone();

    let mut changes = within(proxy.receive_palette_changed()).await;
    let first = within(changes.next()).await.unwrap();
    assert_eq!(
        within(first.get()).await.unwrap(),
        ("#ff0000".to_owned(), "#0000ff".to_owned())
    );

    mock.with(|s| s.palette = Palette::new(blue(), blue()));
    within(notify_property_changed(&iface, Property::Palette))
        .await
        .unwrap();
    let next = within(changes.next()).await.unwrap();
    assert_eq!(
        within(next.get()).await.unwrap(),
        ("#0000ff".to_owned(), "#0000ff".to_owned())
    );
}

#[tokio::test]
async fn introspection_matches_the_spec() {
    if !has_session_bus() {
        return;
    }
    let (server, _proxy) = private_pair().await;
    let client = within(Connection::session()).await.unwrap();
    let introspectable = within(
        zbus::fdo::IntrospectableProxy::builder(&client)
            .destination(server.unique_name().unwrap().to_owned())
            .path(OBJECT_PATH)
            .build(),
    )
    .await
    .unwrap();
    let xml = within(introspectable.introspect()).await.unwrap();
    assert!(
        xml.contains(r#"<interface name="dev.upayan.Penumbra1">"#),
        "{xml}"
    );

    let properties = [
        ("Enabled", "b", "readwrite"),
        ("Effect", "s", "readwrite"),
        ("Status", "s", "read"),
        ("Track", "a{sv}", "read"),
        ("Palette", "(ss)", "read"),
        ("PaletteSource", "s", "read"),
        ("Suppressed", "b", "read"),
        ("ConfigError", "s", "read"),
        ("Version", "s", "read"),
    ];
    for (name, ty, access) in properties {
        let tag = format!(r#"<property name="{name}" type="{ty}" access="{access}""#);
        assert!(xml.contains(&tag), "missing {tag} in {xml}");
    }

    let methods = [
        "Reload",
        "SetPalette",
        "ClearPalette",
        "SetSetting",
        "GetConfig",
        "ListEffects",
        "ListOutputs",
        "ListPlugins",
        "PlayPause",
        "Next",
        "Previous",
        "Seek",
        "Flash",
        "ShowCover",
    ];
    for name in methods {
        let tag = format!(r#"<method name="{name}">"#);
        let bare = format!(r#"<method name="{name}"/>"#);
        assert!(
            xml.contains(&tag) || xml.contains(&bare),
            "missing {name} in {xml}"
        );
    }
    for (name, ty) in [
        ("ListEffects", "a(ss)"),
        ("ListOutputs", "a(sb)"),
        ("ListPlugins", "a(sss)"),
        ("Seek", "x"),
        ("Flash", "u"),
    ] {
        let start = xml.find(&format!(r#"<method name="{name}""#)).unwrap();
        let end = start + xml[start..].find("</method>").unwrap();
        assert!(
            xml[start..end].contains(&format!(r#"type="{ty}""#)),
            "{name} lacks {ty}"
        );
    }

    for (name, ty) in [
        ("TrackChanged", "a{sv}"),
        ("PlaybackChanged", "s"),
        ("PaletteChanged", "s"),
        ("Beat", "d"),
    ] {
        let start = xml.find(&format!(r#"<signal name="{name}">"#)).unwrap();
        let end = start + xml[start..].find("</signal>").unwrap();
        assert!(
            xml[start..end].contains(&format!(r#"type="{ty}""#)),
            "{name} lacks {ty}"
        );
    }
    assert_eq!(BUS_NAME, "dev.upayan.Penumbra");
}
