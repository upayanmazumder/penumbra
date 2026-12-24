//! Range checks for the config.

use std::fmt::Display;
use std::ops::RangeInclusive;

use super::{Config, ConfigError, OutputMode, clock};

/// Returns true when `name` matches `^[a-z0-9][a-z0-9_-]{0,63}$`.
pub fn is_valid_effect_name(name: &str) -> bool {
    let bytes = name.as_bytes();
    let Some((first, rest)) = bytes.split_first() else {
        return false;
    };
    bytes.len() <= 64
        && matches!(first, b'a'..=b'z' | b'0'..=b'9')
        && rest
            .iter()
            .all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'_' | b'-'))
}

fn invalid(key: &str, reason: String) -> ConfigError {
    ConfigError::Invalid {
        key: key.to_owned(),
        reason,
    }
}

fn check_range<T>(key: &str, value: T, range: RangeInclusive<T>) -> Result<(), ConfigError>
where
    T: PartialOrd + Display,
{
    if range.contains(&value) {
        Ok(())
    } else {
        Err(invalid(
            key,
            format!("{value} is outside {}..={}", range.start(), range.end()),
        ))
    }
}

impl Config {
    /// Checks every value against the ranges in `docs/spec/config.md`.
    pub fn validate(&self) -> Result<(), ConfigError> {
        if !is_valid_effect_name(&self.effect) {
            return Err(invalid(
                "effect",
                format!(
                    "{:?} does not match ^[a-z0-9][a-z0-9_-]{{0,63}}$",
                    self.effect
                ),
            ));
        }

        let glow = &self.glow;
        check_range("glow.thickness", glow.thickness, 1..=64)?;
        check_range("glow.spread", glow.spread, 0..=256)?;
        check_range("glow.brightness", glow.brightness, 0.0..=2.0)?;
        check_range("glow.corner_radius", glow.corner_radius, 0..=64)?;
        check_range("glow.beat_decay_ms", glow.beat_decay_ms, 50..=2000)?;
        check_range("glow.gradient_speed", glow.gradient_speed, 0.0..=1.0)?;

        check_range("audio.sensitivity", self.audio.sensitivity, 0.1..=4.0)?;
        check_range("audio.synthetic_bpm", self.audio.synthetic_bpm, 30..=300)?;

        if self.outputs.mode == OutputMode::List && self.outputs.list.is_empty() {
            return Err(invalid(
                "outputs.list",
                "must not be empty when outputs.mode is \"list\"".to_owned(),
            ));
        }

        let behavior = &self.behavior;
        check_range(
            "behavior.idle_timeout_ms",
            behavior.idle_timeout_ms,
            0..=60_000,
        )?;
        check_range("behavior.fade_ms", behavior.fade_ms, 0..=5000)?;

        check_range(
            "notifications.duration_ms",
            self.notifications.duration_ms,
            50..=5000,
        )?;

        clock::check_format(&self.lock.clock_format)
            .map_err(|reason| invalid("lock.clock_format", reason))?;

        let plugins = &self.plugins;
        check_range(
            "plugins.hook_timeout_ms",
            plugins.hook_timeout_ms,
            100..=60_000,
        )?;
        check_range("plugins.call_budget_ms", plugins.call_budget_ms, 1..=1000)?;

        Ok(())
    }
}
