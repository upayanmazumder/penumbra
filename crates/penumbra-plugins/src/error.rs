//! Errors from loading and calling plugins.

/// An error from one plugin load or call.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub(crate) enum PluginError {
    #[error("call budget exceeded")]
    Budget,
    #[cfg(feature = "wasm")]
    #[error("out of fuel")]
    Fuel,
    #[cfg(feature = "lua")]
    #[error("memory limit exceeded")]
    Memory,
    #[error("{0}")]
    Io(String),
    #[error("{0}")]
    Runtime(String),
    #[cfg(feature = "lua")]
    #[error("invalid return value: {0}")]
    BadReturn(String),
}
