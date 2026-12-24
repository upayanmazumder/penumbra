use std::collections::HashSet;

use penumbra_core::config::{ColorSource, CoverStyle, FlashColor, GlowMode, Motion, OutputMode};
use penumbra_core::{Config, Palette, Rgb};
use rstest::rstest;

use super::*;

/// Parses TOML value text the way the daemon does for `SetSetting`.
fn parse_value(text: &str) -> toml::Value {
    let mut table: toml::Table = toml::from_str(&format!("value = {text}")).unwrap();
    table.remove("value").unwrap()
}

fn lookup(config: &Config, key: &str) -> toml::Value {
    let root = toml::Value::try_from(config).unwrap();
    key.split('.')
        .try_fold(root, |value, segment| value.get(segment).cloned())
        .unwrap()
}

fn palette() -> Palette {
    Palette::new(Rgb::new(1, 2, 3), Rgb::new(0xaa, 0xbb, 0xcc))
}

/// One sample per variant, so a new widget kind needs a new case here.
fn samples() -> Vec<Change> {
    vec![
        Change::Effect("spectrum".into()),
        Change::GlowMode(GlowMode::Solid),
        Change::Motion(Motion::Breathe),
        Change::Thickness(12),
        Change::Spread(100),
        Change::Brightness(1.5),
        Change::CornerRadius(0),
        Change::BeatDecay(400),
        Change::ColorSource(ColorSource::Custom),
        Change::CustomColors(palette()),
        Change::FallbackColors(palette()),
        Change::OutputMode(OutputMode::All),
        Change::Outputs(vec!["eDP-1".into(), "DP-2".into()]),
        Change::PreferPlayers(vec!["spotify".into()]),
        Change::IgnorePlayers(vec!["firefox*".into()]),
        Change::HideOnFullscreen(false),
        Change::HideOnGamemode(false),
        Change::KeepAwake(false),
        Change::FadeMs(1200),
        Change::NotificationFlash(true),
        Change::NotificationColor(FlashColor::Custom(Rgb::new(0, 0xff, 0))),
        Change::IgnoreApps(vec!["Slack \"beta\"".into()]),
        Change::CoverStyle(CoverStyle::Dots),
        Change::LockStyle(CoverStyle::Mosaic),
        Change::ClockFormat("%I:%M %p".into()),
        Change::ShowControls(false),
        Change::Hooks(false),
        Change::Lua(false),
        Change::Wasm(false),
    ]
}

/// Fails to compile when a variant has no arm, which reminds you to add a sample.
fn covered(change: &Change) -> bool {
    match change {
        Change::Effect(_)
        | Change::GlowMode(_)
        | Change::Motion(_)
        | Change::Thickness(_)
        | Change::Spread(_)
        | Change::Brightness(_)
        | Change::CornerRadius(_)
        | Change::BeatDecay(_)
        | Change::ColorSource(_)
        | Change::CustomColors(_)
        | Change::FallbackColors(_)
        | Change::OutputMode(_)
        | Change::Outputs(_)
        | Change::PreferPlayers(_)
        | Change::IgnorePlayers(_)
        | Change::HideOnFullscreen(_)
        | Change::HideOnGamemode(_)
        | Change::KeepAwake(_)
        | Change::FadeMs(_)
        | Change::NotificationFlash(_)
        | Change::NotificationColor(_)
        | Change::IgnoreApps(_)
        | Change::CoverStyle(_)
        | Change::LockStyle(_)
        | Change::ClockFormat(_)
        | Change::ShowControls(_)
        | Change::Hooks(_)
        | Change::Lua(_)
        | Change::Wasm(_) => true,
    }
}

#[test]
fn every_change_sets_a_valid_key() {
    for change in samples() {
        assert!(covered(&change));
        let mut config = Config::default();
        let value = parse_value(&change.toml_text());
        assert_eq!(value, change.value(), "{change:?} text does not round-trip");
        config
            .set(change.key(), value)
            .unwrap_or_else(|err| panic!("{change:?}: {err}"));
        assert_eq!(lookup(&config, change.key()), change.value(), "{change:?}");
    }
}

#[test]
fn each_widget_kind_has_its_own_key() {
    let all = samples();
    let keys: HashSet<&str> = all.iter().map(Change::key).collect();
    assert_eq!(keys.len(), all.len());
}

#[rstest]
#[case(Change::Thickness(0))]
#[case(Change::Thickness(65))]
#[case(Change::Brightness(2.5))]
#[case(Change::Effect("Bad Name".into()))]
#[case(Change::ClockFormat("%Q".into()))]
fn out_of_range_values_fail(#[case] change: Change) {
    let mut config = Config::default();
    assert!(config.set(change.key(), change.value()).is_err());
}

#[rstest]
#[case(Change::Thickness(6), "6")]
#[case(Change::Brightness(1.0), "1.0")]
#[case(Change::GlowMode(GlowMode::Gradient), "\"gradient\"")]
#[case(Change::NotificationColor(FlashColor::Palette), "\"palette\"")]
#[case(Change::CustomColors(palette()), "[\"#010203\", \"#aabbcc\"]")]
#[case(Change::Hooks(true), "true")]
fn toml_text(#[case] change: Change, #[case] text: &str) {
    assert_eq!(change.toml_text(), text);
}

#[test]
fn choices_round_trip() {
    for (i, &style) in COVER_STYLES.values.iter().enumerate() {
        let position = COVER_STYLES.position(style);
        assert_eq!(position as usize, i);
        assert_eq!(COVER_STYLES.get(position), Some(style));
    }
    assert_eq!(COVER_STYLES.values.len(), COVER_STYLES.labels.len());
    assert_eq!(MOTIONS.get(99), None);
}
