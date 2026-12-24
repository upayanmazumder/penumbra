//! Errors from loading and calling plugins.

/// An error from one plugin load or call.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub(crate) enum PluginError {
    #[error("call budget exceeded")]
    Budget,
    #[error("out of fuel")]
    Fuel,
    #[error("memory limit exceeded")]
    Memory,
    #[error("{0}")]
    Io(String),
    #[error("{0}")]
    Runtime(String),
    #[error("invalid return value: {0}")]
    BadReturn(String),
}
