//! The items of the list methods.

use std::fmt;
use std::path::PathBuf;

/// Where an effect comes from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EffectSource {
    /// The effect ships with penumbra.
    Builtin,
    /// The effect is a WGSL file.
    File(PathBuf),
}

/// One item of `ListEffects`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EffectInfo {
    pub name: String,
    pub source: EffectSource,
}

impl EffectInfo {
    pub(crate) fn into_wire(self) -> (String, String) {
        let source = match self.source {
            EffectSource::Builtin => "builtin".to_owned(),
            EffectSource::File(path) => path.to_string_lossy().into_owned(),
        };
        (self.name, source)
    }
}

impl From<(String, String)> for EffectInfo {
    fn from((name, source): (String, String)) -> Self {
        let source = if source == "builtin" {
            EffectSource::Builtin
        } else {
            EffectSource::File(PathBuf::from(source))
        };
        Self { name, source }
    }
}

/// One item of `ListOutputs`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutputInfo {
    /// The connector name, for example `DP-1`.
    pub connector: String,
    /// The output shows a glow.
    pub lit: bool,
}

impl From<(String, bool)> for OutputInfo {
    fn from((connector, lit): (String, bool)) -> Self {
        Self { connector, lit }
    }
}

/// The kind of a plugin.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PluginKind {
    Hook,
    Lua,
    Wasm,
}

impl PluginKind {
    /// Returns the name in the spec.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Hook => "hook",
            Self::Lua => "lua",
            Self::Wasm => "wasm",
        }
    }

    fn parse(text: &str) -> Option<Self> {
        match text {
            "hook" => Some(Self::Hook),
            "lua" => Some(Self::Lua),
            "wasm" => Some(Self::Wasm),
            _ => None,
        }
    }
}

/// The state of a plugin.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PluginState {
    /// The plugin runs.
    Ok,
    /// The plugin is off for a reason.
    Disabled(String),
    /// The plugin failed with a message.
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

impl PluginState {
    fn parse(text: &str) -> Option<Self> {
        if text == "ok" {
            return Some(Self::Ok);
        }
        if let Some(reason) = text.strip_prefix("disabled: ") {
            return Some(Self::Disabled(reason.to_owned()));
        }
        text.strip_prefix("error: ")
            .map(|message| Self::Error(message.to_owned()))
    }
}

/// One item of `ListPlugins`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginInfo {
    pub name: String,
    pub kind: PluginKind,
    pub state: PluginState,
}

impl PluginInfo {
    pub(crate) fn into_wire(self) -> (String, String, String) {
        (
            self.name,
            self.kind.as_str().to_owned(),
            self.state.to_string(),
        )
    }

    /// Parses an item that `ListPlugins` returned. Returns `None` for an unknown kind or state.
    pub fn from_wire((name, kind, state): (String, String, String)) -> Option<Self> {
        Some(Self {
            name,
            kind: PluginKind::parse(&kind)?,
            state: PluginState::parse(&state)?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rstest::rstest;

    #[rstest]
    #[case(EffectSource::Builtin, "builtin")]
    #[case(EffectSource::File("/a/b.wgsl".into()), "/a/b.wgsl")]
    fn effect_round_trip(#[case] source: EffectSource, #[case] text: &str) {
        let info = EffectInfo {
            name: "glow".into(),
            source,
        };
        let wire = info.clone().into_wire();
        assert_eq!(wire.1, text);
        assert_eq!(EffectInfo::from(wire), info);
    }

    #[rstest]
    #[case(PluginKind::Hook, PluginState::Ok, "hook", "ok")]
    #[case(PluginKind::Lua, PluginState::Disabled("off".into()), "lua", "disabled: off")]
    #[case(PluginKind::Wasm, PluginState::Error("boom".into()), "wasm", "error: boom")]
    fn plugin_round_trip(
        #[case] kind: PluginKind,
        #[case] state: PluginState,
        #[case] kind_text: &str,
        #[case] state_text: &str,
    ) {
        let info = PluginInfo {
            name: "p".into(),
            kind,
            state,
        };
        let wire = info.clone().into_wire();
        assert_eq!(wire.1, kind_text);
        assert_eq!(wire.2, state_text);
        assert_eq!(PluginInfo::from_wire(wire), Some(info));
    }

    #[test]
    fn plugin_rejects_unknown_kind() {
        let wire = ("p".to_owned(), "python".to_owned(), "ok".to_owned());
        assert_eq!(PluginInfo::from_wire(wire), None);
    }
}
