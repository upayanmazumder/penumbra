//! The `set` and `get` commands.

use crate::error::Failure;

/// Checks that `text` is one TOML value. The daemon checks the key and the range.
pub(crate) fn check_value(text: &str) -> Result<(), Failure> {
    let parsed: Result<toml::Table, _> = toml::from_str(&format!("v = {text}"));
    match parsed {
        Ok(table) if table.len() == 1 => Ok(()),
        _ => Err(Failure::invalid(format!(
            "{text:?} is not a TOML value. Quote strings, for example '\"gradient\"'"
        ))),
    }
}

/// Returns the value at a dotted key of the TOML config. Tables print as TOML tables.
pub(crate) fn lookup(config: &str, key: &str) -> Result<String, Failure> {
    let root: toml::Table = toml::from_str(config)
        .map_err(|err| Failure::invalid(format!("the daemon sent invalid TOML: {err}")))?;
    let unknown = || Failure::invalid(format!("unknown config key {key:?}"));
    let mut segments = key.split('.');
    let first = segments
        .next()
        .filter(|s| !s.is_empty())
        .ok_or_else(unknown)?;
    let mut value = root.get(first).ok_or_else(unknown)?;
    for segment in segments {
        value = value
            .as_table()
            .and_then(|table| table.get(segment))
            .ok_or_else(unknown)?;
    }
    match value {
        toml::Value::Table(table) => toml::to_string(table)
            .map(|text| text.trim_end().to_owned())
            .map_err(Failure::invalid),
        other => Ok(other.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use penumbra_core::Config;
    use rstest::rstest;

    #[rstest]
    #[case("12")]
    #[case("-1.5")]
    #[case("true")]
    #[case("\"gradient\"")]
    #[case("[\"#ff0000\", \"#00ff00\"]")]
    fn accepts_values(#[case] text: &str) {
        assert!(check_value(text).is_ok(), "{text}");
    }

    #[rstest]
    #[case("gradient")]
    #[case("")]
    #[case("1\nw = 2")]
    #[case("[1,")]
    fn rejects_values(#[case] text: &str) {
        assert!(check_value(text).is_err(), "{text:?}");
    }

    #[rstest]
    #[case("glow.thickness", "4")]
    #[case("glow.mode", "\"gradient\"")]
    #[case("enabled", "true")]
    #[case("colors.custom", "[\"#ff4fd8\", \"#5b8cff\"]")]
    fn looks_up_values(#[case] key: &str, #[case] expected: &str) {
        let config = Config::default().to_toml_string();
        assert_eq!(lookup(&config, key).unwrap(), expected);
    }

    #[test]
    fn table_prints_as_toml() {
        let config = Config::default().to_toml_string();
        let text = lookup(&config, "glow").unwrap();
        assert!(text.contains("thickness = 4"), "{text}");
    }

    #[rstest]
    #[case("glow.nope")]
    #[case("nope")]
    #[case("glow.thickness.x")]
    #[case("")]
    fn unknown_keys_fail(#[case] key: &str) {
        let config = Config::default().to_toml_string();
        assert!(lookup(&config, key).is_err(), "{key:?}");
    }
}
