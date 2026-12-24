//! Exit codes and the mapping from D-Bus errors.

use std::fmt::Display;
use std::process::ExitCode;

use penumbra_ipc::PenumbraError;
use zbus::DBusError;

/// The message for exit code 2.
pub(crate) const NOT_RUNNING: &str =
    "penumbrad is not running. Start it with: systemctl --user start penumbra";

/// The exit code of a failed command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Exit {
    /// 1: the input is not valid.
    Invalid,
    /// 2: the daemon is not running.
    NotRunning,
    /// 3: a D-Bus call failed.
    Bus,
}

impl Exit {
    pub(crate) const fn code(self) -> u8 {
        match self {
            Self::Invalid => 1,
            Self::NotRunning => 2,
            Self::Bus => 3,
        }
    }
}

/// A failed command. `message` prints to stderr as it is.
#[derive(Debug)]
pub(crate) struct Failure {
    pub(crate) exit: Exit,
    pub(crate) message: String,
}

impl Failure {
    /// Makes a failure that prints `penumbra: <message>`.
    pub(crate) fn new(exit: Exit, message: impl Display) -> Self {
        Self {
            exit,
            message: format!("penumbra: {message}"),
        }
    }

    /// Makes an exit 1 failure.
    pub(crate) fn invalid(message: impl Display) -> Self {
        Self::new(Exit::Invalid, message)
    }

    /// Makes a failure that prints `message` without a prefix.
    pub(crate) fn raw(exit: Exit, message: impl Into<String>) -> Self {
        Self {
            exit,
            message: message.into(),
        }
    }

    pub(crate) fn not_running() -> Self {
        Self::raw(Exit::NotRunning, NOT_RUNNING)
    }

    /// Prints the message and returns the exit code.
    pub(crate) fn report(&self) -> ExitCode {
        eprintln!("{}", self.message);
        ExitCode::from(self.exit.code())
    }
}

impl From<anyhow::Error> for Failure {
    fn from(err: anyhow::Error) -> Self {
        Self::new(Exit::Bus, format!("{err:#}"))
    }
}

impl From<PenumbraError> for Failure {
    fn from(err: PenumbraError) -> Self {
        match err {
            PenumbraError::InvalidArgument(message) | PenumbraError::Config(message) => {
                Self::invalid(message)
            }
            PenumbraError::NoPlayer(message) => Self::new(Exit::Bus, message),
            PenumbraError::ZBus(err) => Self::from(err),
        }
    }
}

impl From<zbus::Error> for Failure {
    fn from(err: zbus::Error) -> Self {
        match error_name(&err).as_deref() {
            Some(SERVICE_UNKNOWN | NAME_HAS_NO_OWNER) => Self::not_running(),
            Some(INVALID_ARGUMENT) => match PenumbraError::from(err) {
                PenumbraError::InvalidArgument(message) => Self::invalid(message),
                other => Self::new(Exit::Invalid, other),
            },
            _ => Self::new(Exit::Bus, err),
        }
    }
}

const SERVICE_UNKNOWN: &str = "org.freedesktop.DBus.Error.ServiceUnknown";
const NAME_HAS_NO_OWNER: &str = "org.freedesktop.DBus.Error.NameHasNoOwner";
const INVALID_ARGUMENT: &str = "dev.upayan.Penumbra1.Error.InvalidArgument";

/// Returns the D-Bus error name of a failed call.
fn error_name(err: &zbus::Error) -> Option<String> {
    match err {
        zbus::Error::MethodError(name, _, _) => Some(name.to_string()),
        zbus::Error::FDO(err) => Some(err.name().to_string()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rstest::rstest;
    use zbus::fdo;

    #[rstest]
    #[case(PenumbraError::invalid_argument("bad"), Exit::Invalid)]
    #[case(PenumbraError::config("broken"), Exit::Invalid)]
    #[case(PenumbraError::no_player("none"), Exit::Bus)]
    #[case(
        PenumbraError::ZBus(zbus::Error::FDO(Box::new(fdo::Error::ServiceUnknown("x".into())))),
        Exit::NotRunning
    )]
    #[case(
        PenumbraError::ZBus(zbus::Error::FDO(Box::new(fdo::Error::NameHasNoOwner("x".into())))),
        Exit::NotRunning
    )]
    #[case(
        PenumbraError::ZBus(zbus::Error::FDO(Box::new(fdo::Error::AccessDenied("x".into())))),
        Exit::Bus
    )]
    fn exit_codes(#[case] err: PenumbraError, #[case] exit: Exit) {
        assert_eq!(Failure::from(err).exit, exit);
    }

    #[test]
    fn not_running_message() {
        let failure = Failure::not_running();
        assert_eq!(failure.exit.code(), 2);
        assert_eq!(failure.message, NOT_RUNNING);
    }
}
