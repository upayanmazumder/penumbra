//! The mapping from settings widgets to config keys.
//!
//! Each widget sends one [`Change`]. A change names one key of `docs/spec/config.md` and
//! carries the TOML value for `SetSetting`.

use penumbra_core::Palette;
use penumbra_core::config::{ColorSource, CoverStyle, FlashColor, GlowMode, Motion, OutputMode};
use serde::Serialize;

/// One settings change. Each variant maps to exactly one config key.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Change {
    Effect(String),
    GlowMode(GlowMode),
    Motion(Motion),
    Thickness(u32),
    Spread(u32),
    Brightness(f64),
    CornerRadius(u32),
    BeatDecay(u32),
    ColorSource(ColorSource),
    CustomColors(Palette),
    FallbackColors(Palette),
    OutputMode(OutputMode),
    Outputs(Vec<String>),
    PreferPlayers(Vec<String>),
    IgnorePlayers(Vec<String>),
    HideOnFullscreen(bool),
    HideOnGamemode(bool),
    KeepAwake(bool),
    FadeMs(u32),
    NotificationFlash(bool),
    NotificationColor(FlashColor),
    IgnoreApps(Vec<String>),
    CoverStyle(CoverStyle),
    LockStyle(CoverStyle),
    ClockFormat(String),
    ShowControls(bool),
    Hooks(bool),
    Lua(bool),
    Wasm(bool),
}

impl Change {
    /// Returns the dotted config key.
    pub(crate) const fn key(&self) -> &'static str {
        match self {
            Self::Effect(_) => "effect",
            Self::GlowMode(_) => "glow.mode",
            Self::Motion(_) => "glow.motion",
            Self::Thickness(_) => "glow.thickness",
            Self::Spread(_) => "glow.spread",
            Self::Brightness(_) => "glow.brightness",
            Self::CornerRadius(_) => "glow.corner_radius",
            Self::BeatDecay(_) => "glow.beat_decay_ms",
            Self::ColorSource(_) => "colors.source",
            Self::CustomColors(_) => "colors.custom",
            Self::FallbackColors(_) => "colors.fallback",
            Self::OutputMode(_) => "outputs.mode",
            Self::Outputs(_) => "outputs.list",
            Self::PreferPlayers(_) => "players.prefer",
            Self::IgnorePlayers(_) => "players.ignore",
            Self::HideOnFullscreen(_) => "behavior.hide_on_fullscreen",
            Self::HideOnGamemode(_) => "behavior.hide_on_gamemode",
            Self::KeepAwake(_) => "keep_awake_while_playing",
            Self::FadeMs(_) => "behavior.fade_ms",
            Self::NotificationFlash(_) => "notifications.flash",
            Self::NotificationColor(_) => "notifications.color",
            Self::IgnoreApps(_) => "notifications.ignore_apps",
            Self::CoverStyle(_) => "cover.style",
            Self::LockStyle(_) => "lock.style",
            Self::ClockFormat(_) => "lock.clock_format",
            Self::ShowControls(_) => "lock.show_controls",
            Self::Hooks(_) => "plugins.hooks",
            Self::Lua(_) => "plugins.lua",
            Self::Wasm(_) => "plugins.wasm",
        }
    }

    /// Returns the new value as a TOML value.
    pub(crate) fn value(&self) -> toml::Value {
        match self {
            Self::Effect(text) | Self::ClockFormat(text) => toml::Value::String(text.clone()),
            Self::GlowMode(mode) => to_value(mode),
            Self::Motion(motion) => to_value(motion),
            Self::Thickness(n)
            | Self::Spread(n)
            | Self::CornerRadius(n)
            | Self::BeatDecay(n)
            | Self::FadeMs(n) => toml::Value::Integer(i64::from(*n)),
            Self::Brightness(x) => toml::Value::Float(*x),
            Self::ColorSource(source) => to_value(source),
            Self::CustomColors(palette) | Self::FallbackColors(palette) => to_value(palette),
            Self::OutputMode(mode) => to_value(mode),
            Self::Outputs(list)
            | Self::PreferPlayers(list)
            | Self::IgnorePlayers(list)
            | Self::IgnoreApps(list) => to_value(list),
            Self::HideOnFullscreen(on)
            | Self::HideOnGamemode(on)
            | Self::KeepAwake(on)
            | Self::NotificationFlash(on)
            | Self::ShowControls(on)
            | Self::Hooks(on)
            | Self::Lua(on)
            | Self::Wasm(on) => toml::Value::Boolean(*on),
            Self::NotificationColor(color) => to_value(color),
            Self::CoverStyle(style) | Self::LockStyle(style) => to_value(style),
        }
    }

    /// Returns the value as the TOML text that `SetSetting` takes.
    pub(crate) fn toml_text(&self) -> String {
        self.value().to_string()
    }
}

fn to_value<T: Serialize>(value: &T) -> toml::Value {
    toml::Value::try_from(value).unwrap_or(toml::Value::String(String::new()))
}

/// The choices of a dropdown with their labels, in display order.
pub(crate) struct Choices<T: 'static> {
    pub(crate) values: &'static [T],
    pub(crate) labels: &'static [&'static str],
}

impl<T: PartialEq + Copy> Choices<T> {
    /// Returns the position of a value, or 0.
    pub(crate) fn position(&self, value: T) -> u32 {
        self.values
            .iter()
            .position(|&v| v == value)
            .and_then(|i| u32::try_from(i).ok())
            .unwrap_or(0)
    }

    /// Returns the value at a position.
    pub(crate) fn get(&self, position: u32) -> Option<T> {
        usize::try_from(position)
            .ok()
            .and_then(|i| self.values.get(i))
            .copied()
    }
}

pub(crate) const GLOW_MODES: Choices<GlowMode> = Choices {
    values: &[GlowMode::Solid, GlowMode::Gradient],
    labels: &["Solid", "Gradient"],
};

pub(crate) const MOTIONS: Choices<Motion> = Choices {
    values: &[Motion::Beat, Motion::Static, Motion::Breathe],
    labels: &["Beat", "Static", "Breathe"],
};

pub(crate) const COLOR_SOURCES: Choices<ColorSource> = Choices {
    values: &[ColorSource::Album, ColorSource::Custom],
    labels: &["Album art", "Custom"],
};

pub(crate) const OUTPUT_MODES: Choices<OutputMode> = Choices {
    values: &[OutputMode::All, OutputMode::List],
    labels: &["All displays", "Chosen displays"],
};

pub(crate) const COVER_STYLES: Choices<CoverStyle> = Choices {
    values: &[
        CoverStyle::Original,
        CoverStyle::Dots,
        CoverStyle::Ascii,
        CoverStyle::Poster,
        CoverStyle::Mosaic,
    ],
    labels: &["Original", "Dots", "ASCII", "Poster", "Mosaic"],
};

#[cfg(test)]
mod tests;
