//! Host functions shared by Lua and WASM plugins.

#[cfg(feature = "lua")]
use penumbra_core::Rgb;
use penumbra_core::config::is_valid_effect_name;
use penumbra_core::{Command, Config, ConfigError, Palette};
use tokio::sync::mpsc;

/// The capacity of the command channel. Commands beyond it are dropped.
pub(crate) const COMMAND_CAPACITY: usize = 256;

/// The host side of one plugin.
#[derive(Debug, Clone)]
pub(crate) struct Host {
    name: String,
    commands: mpsc::Sender<Command>,
}

impl Host {
    pub(crate) fn new(name: &str, commands: mpsc::Sender<Command>) -> Self {
        Self {
            name: name.to_owned(),
            commands,
        }
    }

    fn send(&self, command: Command) {
        if let Err(err) = self.commands.try_send(command) {
            tracing::warn!(plugin = %self.name, "dropped a plugin command: {err}");
        }
    }

    pub(crate) fn log(&self, msg: &str) {
        tracing::info!(plugin = %self.name, "{msg}");
    }

    pub(crate) fn set_palette(&self, palette: Palette) {
        self.send(Command::SetPalette(palette));
    }

    pub(crate) fn clear_palette(&self) {
        self.send(Command::ClearPalette);
    }

    pub(crate) fn set_effect(&self, name: &str) -> Result<(), String> {
        if !is_valid_effect_name(name) {
            return Err(format!("invalid effect name {name:?}"));
        }
        self.send(Command::SetEffect(name.to_owned()));
        Ok(())
    }

    pub(crate) fn set_enabled(&self, on: bool) {
        self.send(Command::SetEnabled(on));
    }

    /// Parses the value and sends `SetSetting`. The daemon validates the value.
    pub(crate) fn set_setting(&self, key: &str, toml_value: &str) -> Result<(), String> {
        let value = parse_toml_value(toml_value)?;
        if let Err(err @ ConfigError::UnknownKey(_)) = Config::default().set(key, value.clone()) {
            return Err(err.to_string());
        }
        self.send(Command::SetSetting {
            key: key.to_owned(),
            value,
        });
        Ok(())
    }
}

/// Parses `#rrggbb` text into a palette.
#[cfg(feature = "lua")]
pub(crate) fn parse_palette(a: &str, b: &str) -> Result<Palette, String> {
    let primary: Rgb = a.parse().map_err(|err| format!("{err}"))?;
    let secondary: Rgb = b.parse().map_err(|err| format!("{err}"))?;
    Ok(Palette::new(primary, secondary))
}

/// Parses one TOML value, for example `42`, `"text"` or `[1, 2]`.
pub(crate) fn parse_toml_value(text: &str) -> Result<toml::Value, String> {
    let mut table: toml::Table =
        toml::from_str(&format!("value = {text}")).map_err(|err| err.message().to_owned())?;
    match (table.remove("value"), table.is_empty()) {
        (Some(value), true) => Ok(value),
        _ => Err(format!("{text:?} is not one TOML value")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rstest::rstest;

    #[rstest]
    #[case("42", toml::Value::Integer(42))]
    #[case("\"aurora\"", toml::Value::String("aurora".into()))]
    #[case("true", toml::Value::Boolean(true))]
    #[case("0.5", toml::Value::Float(0.5))]
    fn parses_values(#[case] text: &str, #[case] expected: toml::Value) {
        assert_eq!(parse_toml_value(text), Ok(expected));
    }

    #[rstest]
    #[case("")]
    #[case("not toml")]
    #[case("1\nother = 2")]
    fn rejects_bad_values(#[case] text: &str) {
        assert!(parse_toml_value(text).is_err());
    }

    #[test]
    fn set_setting_rejects_unknown_keys() {
        let (tx, mut rx) = mpsc::channel(4);
        let host = Host::new("test", tx);
        assert!(host.set_setting("no.such.key", "1").is_err());
        assert!(rx.try_recv().is_err());
        assert_eq!(host.set_setting("plugins.call_budget_ms", "20"), Ok(()));
        assert_eq!(
            rx.try_recv().ok(),
            Some(Command::SetSetting {
                key: "plugins.call_budget_ms".into(),
                value: toml::Value::Integer(20),
            })
        );
    }

    #[test]
    fn set_effect_checks_the_name() {
        let (tx, mut rx) = mpsc::channel(4);
        let host = Host::new("test", tx);
        assert!(host.set_effect("../etc").is_err());
        assert!(rx.try_recv().is_err());
    }

    #[test]
    fn full_channel_drops_commands() {
        let (tx, mut rx) = mpsc::channel(1);
        let host = Host::new("test", tx);
        host.set_enabled(true);
        host.set_enabled(false);
        assert_eq!(rx.try_recv().ok(), Some(Command::SetEnabled(true)));
        assert!(rx.try_recv().is_err());
    }
}
