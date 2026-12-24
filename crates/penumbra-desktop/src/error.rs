//! The error type of the watchers.

/// An error that a watcher returns when it starts.
#[derive(Debug, thiserror::Error)]
pub enum DesktopError {
    /// The desktop lacks what the watcher needs. The daemon logs one info line and goes on.
    #[error("unsupported desktop: {0}")]
    Unsupported(String),
    /// The Wayland connection or protocol failed.
    #[error("Wayland: {0}")]
    Wayland(String),
    /// The X11 connection or protocol failed.
    #[error("X11: {0}")]
    X11(String),
    /// A D-Bus call failed.
    #[error("D-Bus: {0}")]
    DBus(#[from] zbus::Error),
    /// The watcher thread did not start.
    #[error("watcher thread: {0}")]
    Thread(#[from] std::io::Error),
}

impl DesktopError {
    /// Returns true for [`DesktopError::Unsupported`].
    pub fn is_unsupported(&self) -> bool {
        matches!(self, Self::Unsupported(_))
    }
}

#[cfg(test)]
mod tests {
    use super::DesktopError;

    #[test]
    fn unsupported_is_detected() {
        let error = DesktopError::Unsupported("no foreign toplevel protocol".into());
        assert!(error.is_unsupported());
        assert_eq!(
            error.to_string(),
            "unsupported desktop: no foreign toplevel protocol"
        );
        assert!(!DesktopError::X11("closed".into()).is_unsupported());
    }
}
