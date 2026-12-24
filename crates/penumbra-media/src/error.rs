//! Errors of the media crate.

/// An error from tracking players or sending them commands.
#[derive(Debug, thiserror::Error)]
pub enum MediaError {
    /// No player exists that the rules allow.
    #[error("no media player is available")]
    NoPlayer,
    /// A `prefer` or `ignore` glob does not parse.
    #[error("invalid player glob {glob:?}: {source}")]
    Glob {
        glob: String,
        #[source]
        source: globset::Error,
    },
    /// A D-Bus call failed.
    #[error("D-Bus error: {0}")]
    DBus(#[from] zbus::Error),
    /// A player did not answer in time.
    #[error("the player did not answer in time")]
    Timeout,
    /// The media task has stopped.
    #[error("the media task has stopped")]
    Closed,
}

impl From<zbus::fdo::Error> for MediaError {
    fn from(error: zbus::fdo::Error) -> Self {
        Self::DBus(error.into())
    }
}

/// An error from resolving album art.
#[derive(Debug, thiserror::Error)]
pub enum ArtError {
    /// The URL scheme is not `file`, `http` or `https`.
    #[error("unsupported art URL scheme {0:?}")]
    Unsupported(String),
    /// The URL has no scheme or names a remote file host.
    #[error("invalid art URL {0:?}")]
    InvalidUrl(String),
    /// The download failed.
    #[error("art download failed: {0}")]
    Http(#[source] Box<ureq::Error>),
    /// The download is larger than the cap.
    #[error("the art is larger than {0} bytes")]
    TooLarge(u64),
    /// A file operation failed.
    #[error("art file error: {0}")]
    Io(#[from] std::io::Error),
    /// The download task stopped.
    #[error("the art task stopped: {0}")]
    Task(#[from] tokio::task::JoinError),
}
