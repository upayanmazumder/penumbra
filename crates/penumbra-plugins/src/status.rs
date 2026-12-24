//! Plugin status and failure tracking.

use std::fmt;

/// Consecutive failures that disable a plugin until reload.
pub(crate) const MAX_FAILURES: u32 = 3;

/// The kind of a plugin.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PluginKind {
    Hook,
    Lua,
    Wasm,
}

impl PluginKind {
    /// Returns `hook`, `lua` or `wasm`.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Hook => "hook",
            Self::Lua => "lua",
            Self::Wasm => "wasm",
        }
    }
}

impl fmt::Display for PluginKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// The state of a plugin.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum PluginState {
    /// The plugin runs.
    Ok,
    /// The plugin failed too often and stays off until reload.
    Disabled(String),
    /// The plugin did not load.
    Error(String),
}

impl fmt::Display for PluginState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Ok => f.write_str("ok"),
            Self::Disabled(reason) => write!(f, "disabled: {reason}"),
            Self::Error(message) => write!(f, "error: {message}"),
        }
    }
}

/// One entry of the plugin list.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct PluginStatus {
    /// The file name. Hooks use `<event>/<file>`.
    pub name: String,
    pub kind: PluginKind,
    pub state: PluginState,
}

/// Counts consecutive failures of one plugin.
#[derive(Debug, Default)]
pub(crate) struct Health {
    failures: u32,
    disabled: Option<String>,
}

impl Health {
    pub(crate) fn is_enabled(&self) -> bool {
        self.disabled.is_none()
    }

    pub(crate) fn state(&self) -> PluginState {
        match &self.disabled {
            Some(reason) => PluginState::Disabled(reason.clone()),
            None => PluginState::Ok,
        }
    }

    /// Records one call. Returns true when this failure disabled the plugin.
    pub(crate) fn record(&mut self, result: Result<(), String>) -> bool {
        match result {
            Ok(()) => {
                self.failures = 0;
                false
            }
            Err(reason) => {
                self.failures += 1;
                if self.failures >= MAX_FAILURES && self.disabled.is_none() {
                    self.disabled = Some(reason);
                    true
                } else {
                    false
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rstest::rstest;

    #[rstest]
    #[case(PluginState::Ok, "ok")]
    #[case(PluginState::Disabled("out of fuel".into()), "disabled: out of fuel")]
    #[case(PluginState::Error("bad file".into()), "error: bad file")]
    fn state_strings(#[case] state: PluginState, #[case] text: &str) {
        assert_eq!(state.to_string(), text);
    }

    #[test]
    fn three_failures_in_a_row_disable() {
        let mut health = Health::default();
        assert!(!health.record(Err("a".into())));
        assert!(!health.record(Err("b".into())));
        assert!(health.is_enabled());
        assert!(health.record(Err("c".into())));
        assert!(!health.is_enabled());
        assert_eq!(health.state(), PluginState::Disabled("c".into()));
    }

    #[test]
    fn success_resets_the_count() {
        let mut health = Health::default();
        health.record(Err("a".into()));
        health.record(Err("b".into()));
        health.record(Ok(()));
        health.record(Err("c".into()));
        health.record(Err("d".into()));
        assert!(health.is_enabled());
    }
}
