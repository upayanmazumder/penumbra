//! MPRIS client, player rules and album art cache.
//!
//! [`spawn`] tracks the MPRIS players on a D-Bus connection. It picks one active player and
//! reports its track and playback status as [`MediaEvent`]s. [`MediaHandle`] sends commands to
//! that player. [`ArtCache`] turns an `mpris:artUrl` into a local file.
//!
//! The player rules follow the `[players]` section of `docs/spec/config.md`.

mod art;
mod error;
mod metadata;
mod rules;
mod select;
mod tracker;

pub use art::ArtCache;
pub use error::{ArtError, MediaError};
pub use rules::PlayerRules;
pub use tracker::{MediaEvent, MediaHandle, spawn};

/// The prefix of every MPRIS bus name.
pub const MPRIS_PREFIX: &str = "org.mpris.MediaPlayer2.";
