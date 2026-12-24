//! The D-Bus errors of the interface.

use std::fmt::Display;

/// An error that a method or property of `dev.upayan.Penumbra1` returns.
///
/// Each variant except [`PenumbraError::ZBus`] maps to one error name in the spec.
#[derive(Debug, zbus::DBusError)]
#[zbus(prefix = "dev.upayan.Penumbra1.Error")]
pub enum PenumbraError {
    /// A transport or protocol error from zbus.
    #[zbus(error)]
    ZBus(zbus::Error),
    /// `dev.upayan.Penumbra1.Error.InvalidArgument`: an argument is not valid.
    InvalidArgument(String),
    /// `dev.upayan.Penumbra1.Error.NoPlayer`: no media player is active.
    NoPlayer(String),
    /// `dev.upayan.Penumbra1.Error.Config`: the config file is not valid.
    Config(String),
}

impl PenumbraError {
    /// Makes an `InvalidArgument` error from any message.
    pub fn invalid_argument(message: impl Display) -> Self {
        Self::InvalidArgument(message.to_string())
    }

    /// Makes a `NoPlayer` error from any message.
    pub fn no_player(message: impl Display) -> Self {
        Self::NoPlayer(message.to_string())
    }

    /// Makes a `Config` error from any message.
    pub fn config(message: impl Display) -> Self {
        Self::Config(message.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rstest::rstest;
    use zbus::DBusError;

    #[rstest]
    #[case(
        PenumbraError::invalid_argument("x"),
        "dev.upayan.Penumbra1.Error.InvalidArgument"
    )]
    #[case(PenumbraError::no_player("x"), "dev.upayan.Penumbra1.Error.NoPlayer")]
    #[case(PenumbraError::config("x"), "dev.upayan.Penumbra1.Error.Config")]
    fn error_names(#[case] error: PenumbraError, #[case] name: &str) {
        assert_eq!(error.name().as_str(), name);
        assert_eq!(error.description(), Some("x"));
    }
}
