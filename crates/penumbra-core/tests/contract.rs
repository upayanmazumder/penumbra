//! The acceptance checks of the shared contract, through the public API.

use penumbra_core::{Config, ConfigError, EffectUniforms, Event, Palette, Rgb};

#[test]
fn short_hex_expands() {
    assert_eq!("#ABC".parse::<Rgb>().unwrap().to_string(), "#aabbcc");
}

#[test]
fn invalid_colors_fail() {
    for input in ["", "#12345", "red"] {
        assert!(input.parse::<Rgb>().is_err(), "{input:?}");
    }
}

#[test]
fn config_defaults() {
    assert!(Config::default().validate().is_ok());
    assert_eq!(Config::from_toml_str("").unwrap(), Config::default());
}

#[test]
fn config_errors() {
    assert!(matches!(
        Config::from_toml_str("glow.thicknes = 3"),
        Err(ConfigError::Parse(_))
    ));
    assert!(matches!(
        Config::from_toml_str("outputs.mode = \"list\""),
        Err(ConfigError::Invalid { .. })
    ));

    let mut config = Config::default();
    assert!(matches!(
        config.set("glow.thickness", toml::Value::Integer(80)),
        Err(ConfigError::Invalid { .. })
    ));
    assert_eq!(config, Config::default());
    assert_eq!(
        config.set("nope", toml::Value::Integer(1)),
        Err(ConfigError::UnknownKey("nope".into()))
    );
}

#[test]
fn palette_event_json() {
    let palette = Palette::new("#112233".parse().unwrap(), "#445566".parse().unwrap());
    assert_eq!(
        serde_json::to_string(&Event::PaletteChanged(palette)).unwrap(),
        r##"{"event":"palette-changed","data":["#112233","#445566"]}"##
    );
}

#[test]
fn uniform_size() {
    assert_eq!(size_of::<EffectUniforms>(), 240);
}
