//! The config schema. See `docs/spec/config.md`.

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::color::{Palette, Rgb};

mod clock;
mod validate;

pub use validate::is_valid_effect_name;

/// An error from reading or changing the config.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ConfigError {
    /// The TOML text did not parse. The text includes the line and column.
    #[error("{0}")]
    Parse(String),
    /// The dotted key does not name a config value.
    #[error("unknown config key {0:?}")]
    UnknownKey(String),
    /// A value is out of range or has the wrong type.
    #[error("invalid value for {key}: {reason}")]
    Invalid { key: String, reason: String },
}

/// The full config file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub enabled: bool,
    pub effect: String,
    pub tray: bool,
    pub keep_awake_while_playing: bool,
    pub glow: GlowConfig,
    pub colors: ColorsConfig,
    pub audio: AudioConfig,
    pub outputs: OutputsConfig,
    pub players: PlayersConfig,
    pub behavior: BehaviorConfig,
    pub notifications: NotificationsConfig,
    pub cover: CoverConfig,
    pub lock: LockConfig,
    pub plugins: PluginsConfig,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            enabled: true,
            effect: "glow".to_owned(),
            tray: true,
            keep_awake_while_playing: true,
            glow: GlowConfig::default(),
            colors: ColorsConfig::default(),
            audio: AudioConfig::default(),
            outputs: OutputsConfig::default(),
            players: PlayersConfig::default(),
            behavior: BehaviorConfig::default(),
            notifications: NotificationsConfig::default(),
            cover: CoverConfig::default(),
            lock: LockConfig::default(),
            plugins: PluginsConfig::default(),
        }
    }
}

/// How the glow fills its colors.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum GlowMode {
    Solid,
    #[default]
    Gradient,
}

/// How the glow moves.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Motion {
    #[default]
    Beat,
    Static,
    Breathe,
}

/// The `[glow]` section.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct GlowConfig {
    pub mode: GlowMode,
    pub motion: Motion,
    pub thickness: u32,
    pub spread: u32,
    pub brightness: f64,
    pub corner_radius: u32,
    pub beat_decay_ms: u32,
    pub gradient_speed: f64,
}

impl Default for GlowConfig {
    fn default() -> Self {
        Self {
            mode: GlowMode::Gradient,
            motion: Motion::Beat,
            thickness: 6,
            spread: 48,
            brightness: 1.0,
            corner_radius: 12,
            beat_decay_ms: 180,
            gradient_speed: 0.05,
        }
    }
}

/// Where the glow colors come from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ColorSource {
    #[default]
    Album,
    Custom,
}

/// The `[colors]` section.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ColorsConfig {
    pub source: ColorSource,
    pub custom: Palette,
    pub fallback: Palette,
}

impl Default for ColorsConfig {
    fn default() -> Self {
        Self {
            source: ColorSource::Album,
            custom: Palette::new(Rgb::new(0xff, 0x4f, 0xd8), Rgb::new(0x5b, 0x8c, 0xff)),
            fallback: Palette::new(Rgb::new(0x7c, 0x5c, 0xff), Rgb::new(0xff, 0x5c, 0x8a)),
        }
    }
}

/// The audio capture backend.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AudioSource {
    #[default]
    Auto,
    Pipewire,
    Pulse,
    Synthetic,
}

/// The `[audio]` section.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct AudioConfig {
    pub source: AudioSource,
    pub sensitivity: f64,
    pub synthetic_bpm: u32,
}

impl Default for AudioConfig {
    fn default() -> Self {
        Self {
            source: AudioSource::Auto,
            sensitivity: 1.0,
            synthetic_bpm: 120,
        }
    }
}

/// Which outputs get a glow.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum OutputMode {
    #[default]
    All,
    List,
}

/// The `[outputs]` section.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct OutputsConfig {
    pub mode: OutputMode,
    /// Connector names, for example `eDP-1`.
    pub list: Vec<String>,
}

/// The `[players]` section.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct PlayersConfig {
    /// Globs on the bus name suffix, in priority order.
    pub prefer: Vec<String>,
    /// Globs on the bus name suffix.
    pub ignore: Vec<String>,
}

/// The `[behavior]` section.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct BehaviorConfig {
    pub hide_on_fullscreen: bool,
    pub hide_on_gamemode: bool,
    pub idle_timeout_ms: u32,
    pub fade_ms: u32,
}

impl Default for BehaviorConfig {
    fn default() -> Self {
        Self {
            hide_on_fullscreen: true,
            hide_on_gamemode: true,
            idle_timeout_ms: 2000,
            fade_ms: 600,
        }
    }
}

/// The flash color. The TOML form is `"palette"` or `"#rrggbb"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum FlashColor {
    #[default]
    Palette,
    Custom(Rgb),
}

impl Serialize for FlashColor {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Palette => serializer.serialize_str("palette"),
            Self::Custom(color) => color.serialize(serializer),
        }
    }
}

impl<'de> Deserialize<'de> for FlashColor {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        if text == "palette" {
            return Ok(Self::Palette);
        }
        text.parse().map(Self::Custom).map_err(|_| {
            serde::de::Error::custom(format!("expected \"palette\" or #rrggbb, got {text:?}"))
        })
    }
}

/// The `[notifications]` section.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct NotificationsConfig {
    pub flash: bool,
    pub color: FlashColor,
    pub duration_ms: u32,
    pub ignore_apps: Vec<String>,
}

impl Default for NotificationsConfig {
    fn default() -> Self {
        Self {
            flash: false,
            color: FlashColor::Palette,
            duration_ms: 450,
            ignore_apps: Vec::new(),
        }
    }
}

/// A cover art style for the cover viewer and the lock screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CoverStyle {
    #[default]
    Original,
    Dots,
    Ascii,
    Poster,
    Mosaic,
}

/// The `[cover]` section.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct CoverConfig {
    pub style: CoverStyle,
}

/// The `[lock]` section.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct LockConfig {
    pub style: CoverStyle,
    /// A chrono strftime format.
    pub clock_format: String,
    pub show_controls: bool,
}

impl Default for LockConfig {
    fn default() -> Self {
        Self {
            style: CoverStyle::Original,
            clock_format: "%H:%M".to_owned(),
            show_controls: true,
        }
    }
}

/// The `[plugins]` section.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct PluginsConfig {
    pub hooks: bool,
    pub lua: bool,
    pub wasm: bool,
    pub hook_timeout_ms: u32,
    pub call_budget_ms: u32,
}

impl Default for PluginsConfig {
    fn default() -> Self {
        Self {
            hooks: true,
            lua: true,
            wasm: true,
            hook_timeout_ms: 10_000,
            call_budget_ms: 50,
        }
    }
}

impl Config {
    /// Parses TOML text and validates the result. Empty text gives the defaults.
    pub fn from_toml_str(s: &str) -> Result<Self, ConfigError> {
        let config: Self = toml::from_str(s).map_err(|err| ConfigError::Parse(err.to_string()))?;
        config.validate()?;
        Ok(config)
    }

    /// Serializes the config to TOML text.
    pub fn to_toml_string(&self) -> String {
        toml::to_string(self).unwrap_or_default()
    }

    /// Sets one value by its dotted key, for example `glow.thickness`.
    ///
    /// The config changes only when the new value deserializes and validates.
    pub fn set(&mut self, key: &str, value: toml::Value) -> Result<(), ConfigError> {
        let invalid = |reason: String| ConfigError::Invalid {
            key: key.to_owned(),
            reason,
        };
        let mut root = toml::Value::try_from(&*self).map_err(|err| invalid(err.to_string()))?;
        let slot =
            lookup_mut(&mut root, key).ok_or_else(|| ConfigError::UnknownKey(key.to_owned()))?;
        *slot = value;
        let next: Self = root
            .try_into()
            .map_err(|err: toml::de::Error| invalid(err.message().to_owned()))?;
        next.validate()?;
        *self = next;
        Ok(())
    }
}

fn lookup_mut<'a>(root: &'a mut toml::Value, key: &str) -> Option<&'a mut toml::Value> {
    if key.is_empty() {
        return None;
    }
    key.split('.').try_fold(root, |value, segment| {
        value.as_table_mut()?.get_mut(segment)
    })
}

#[cfg(test)]
mod tests;
