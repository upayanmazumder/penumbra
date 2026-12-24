use super::*;
use rstest::rstest;

#[test]
fn default_is_valid() {
    assert_eq!(Config::default().validate(), Ok(()));
}

#[test]
fn empty_text_is_default() {
    assert_eq!(Config::from_toml_str(""), Ok(Config::default()));
}

#[test]
fn spec_defaults_parse_to_default() {
    let text = r##"
enabled = true
effect = "glow"
tray = true
keep_awake_while_playing = true

[glow]
mode = "gradient"
motion = "beat"
thickness = 6
spread = 48
brightness = 1.0
corner_radius = 12
beat_decay_ms = 180
gradient_speed = 0.05

[colors]
source = "album"
custom = ["#ff4fd8", "#5b8cff"]
fallback = ["#7c5cff", "#ff5c8a"]

[audio]
source = "auto"
sensitivity = 1.0
synthetic_bpm = 120

[outputs]
mode = "all"
list = []

[players]
prefer = []
ignore = []

[behavior]
hide_on_fullscreen = true
hide_on_gamemode = true
idle_timeout_ms = 2000
fade_ms = 600

[notifications]
flash = false
color = "palette"
duration_ms = 450
ignore_apps = []

[cover]
style = "original"

[lock]
style = "original"
clock_format = "%H:%M"
show_controls = true

[plugins]
hooks = true
lua = true
wasm = true
hook_timeout_ms = 10000
call_budget_ms = 50
"##;
    assert_eq!(Config::from_toml_str(text), Ok(Config::default()));
}

#[test]
fn toml_round_trip() {
    let mut config = Config::default();
    config.notifications.color = FlashColor::Custom(Rgb::new(0x12, 0xab, 0xef));
    config.outputs = OutputsConfig {
        mode: OutputMode::List,
        list: vec!["eDP-1".into()],
    };
    config.lock.style = CoverStyle::Ascii;
    let text = config.to_toml_string();
    assert!(text.contains("color = \"#12abef\""), "{text}");
    assert!(text.contains("style = \"ascii\""), "{text}");
    assert_eq!(Config::from_toml_str(&text), Ok(config));
}

#[test]
fn unknown_key_is_parse_error_with_location() {
    let err = Config::from_toml_str("[glow]\nthicknes = 3\n").unwrap_err();
    let ConfigError::Parse(text) = err else {
        panic!("expected Parse, got {err:?}");
    };
    assert!(text.contains("line 2"), "{text}");
    assert!(text.contains("column"), "{text}");
    assert!(text.contains("thicknes"), "{text}");
}

#[test]
fn dotted_unknown_key_is_parse_error() {
    assert!(matches!(
        Config::from_toml_str("glow.thicknes = 3"),
        Err(ConfigError::Parse(_))
    ));
}

#[test]
fn bad_syntax_is_parse_error() {
    assert!(matches!(
        Config::from_toml_str("enabled = "),
        Err(ConfigError::Parse(_))
    ));
}

#[rstest]
#[case("glow.thickness = 0", "glow.thickness")]
#[case("glow.thickness = 65", "glow.thickness")]
#[case("glow.spread = 257", "glow.spread")]
#[case("glow.brightness = 2.5", "glow.brightness")]
#[case("glow.brightness = nan", "glow.brightness")]
#[case("glow.corner_radius = 65", "glow.corner_radius")]
#[case("glow.beat_decay_ms = 49", "glow.beat_decay_ms")]
#[case("glow.gradient_speed = 1.5", "glow.gradient_speed")]
#[case("audio.sensitivity = 0.05", "audio.sensitivity")]
#[case("audio.synthetic_bpm = 301", "audio.synthetic_bpm")]
#[case("behavior.idle_timeout_ms = 60001", "behavior.idle_timeout_ms")]
#[case("behavior.fade_ms = 5001", "behavior.fade_ms")]
#[case("notifications.duration_ms = 49", "notifications.duration_ms")]
#[case("plugins.hook_timeout_ms = 99", "plugins.hook_timeout_ms")]
#[case("plugins.call_budget_ms = 0", "plugins.call_budget_ms")]
#[case("effect = \"Glow\"", "effect")]
#[case("effect = \"\"", "effect")]
#[case("effect = \"-glow\"", "effect")]
#[case("lock.clock_format = \"%H:%Q\"", "lock.clock_format")]
#[case("outputs.mode = \"list\"", "outputs.list")]
fn out_of_range_is_invalid(#[case] text: &str, #[case] key: &str) {
    match Config::from_toml_str(text) {
        Err(ConfigError::Invalid { key: got, .. }) => assert_eq!(got, key),
        other => panic!("expected Invalid for {key}, got {other:?}"),
    }
}

#[rstest]
#[case("glow.thickness = 1")]
#[case("glow.thickness = 64")]
#[case("glow.spread = 0")]
#[case("glow.brightness = 2")]
#[case("audio.sensitivity = 4.0")]
#[case("effect = \"my_effect-2\"")]
#[case("outputs = { mode = \"list\", list = [\"eDP-1\"] }")]
#[case("notifications.color = \"#ABCDEF\"")]
fn boundary_values_are_valid(#[case] text: &str) {
    assert!(Config::from_toml_str(text).is_ok(), "{text}");
}

#[rstest]
#[case("glow.mode = \"Solid\"")]
#[case("audio.source = \"alsa\"")]
#[case("notifications.color = \"red\"")]
#[case("cover.style = \"blur\"")]
fn bad_enum_is_parse_error(#[case] text: &str) {
    assert!(matches!(
        Config::from_toml_str(text),
        Err(ConfigError::Parse(_))
    ));
}

#[test]
fn set_out_of_range_leaves_config_unchanged() {
    let mut config = Config::default();
    let err = config.set("glow.thickness", toml::Value::Integer(80));
    assert!(
        matches!(&err, Err(ConfigError::Invalid { key, .. }) if key == "glow.thickness"),
        "{err:?}"
    );
    assert_eq!(config, Config::default());
}

#[rstest]
#[case("nope")]
#[case("")]
#[case("glow.")]
#[case("glow.thicknes")]
#[case("glow.thickness.x")]
#[case("enabled.x")]
fn set_unknown_key(#[case] key: &str) {
    let mut config = Config::default();
    assert_eq!(
        config.set(key, toml::Value::Integer(1)),
        Err(ConfigError::UnknownKey(key.to_owned()))
    );
    assert_eq!(config, Config::default());
}

#[test]
fn set_wrong_type_is_invalid() {
    let mut config = Config::default();
    let err = config.set("glow.thickness", toml::Value::String("wide".into()));
    assert!(matches!(err, Err(ConfigError::Invalid { .. })), "{err:?}");
    assert_eq!(config, Config::default());
}

#[test]
fn set_applies_valid_values() {
    let mut config = Config::default();
    config
        .set("glow.thickness", toml::Value::Integer(10))
        .unwrap();
    config
        .set("effect", toml::Value::String("spectrum".into()))
        .unwrap();
    config
        .set("notifications.color", toml::Value::String("#00ff00".into()))
        .unwrap();
    config
        .set(
            "colors.custom",
            toml::Value::Array(vec!["#010203".into(), "#040506".into()]),
        )
        .unwrap();
    assert_eq!(config.glow.thickness, 10);
    assert_eq!(config.effect, "spectrum");
    assert_eq!(
        config.notifications.color,
        FlashColor::Custom(Rgb::new(0, 0xff, 0))
    );
    assert_eq!(
        config.colors.custom,
        Palette::new(Rgb::new(1, 2, 3), Rgb::new(4, 5, 6))
    );
}

#[test]
fn set_list_mode_needs_a_list() {
    let mut config = Config::default();
    let err = config.set("outputs.mode", toml::Value::String("list".into()));
    assert!(
        matches!(&err, Err(ConfigError::Invalid { key, .. }) if key == "outputs.list"),
        "{err:?}"
    );
    assert_eq!(config, Config::default());
    config
        .set("outputs.list", toml::Value::Array(vec!["eDP-1".into()]))
        .unwrap();
    config
        .set("outputs.mode", toml::Value::String("list".into()))
        .unwrap();
    assert_eq!(config.outputs.mode, OutputMode::List);
}
