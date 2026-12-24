//! Shared contract types for every penumbra crate.
//!
//! The types follow the specs in `docs/spec/`.

pub mod audio;
pub mod color;
pub mod command;
pub mod config;
pub mod event;
pub mod paths;
pub mod track;
pub mod uniforms;

pub use audio::{AudioFrame, SPECTRUM_BANDS};
pub use color::{ColorError, Palette, Rgb};
pub use command::{Command, PlayerCommand};
pub use config::{Config, ConfigError};
pub use event::Event;
pub use paths::PathError;
pub use track::{PlaybackStatus, PlayerId, Track};
pub use uniforms::EffectUniforms;
