//! Audio capture and analysis for penumbra.
//!
//! [`Analyzer`] turns interleaved stereo samples into [`AudioFrame`]s with a
//! level, a beat envelope and 32 spectrum bands. [`start`] runs a capture
//! backend on its own thread and publishes each frame through an [`ArcSwap`].
//!
//! [`AudioFrame`]: penumbra_core::AudioFrame
//! [`ArcSwap`]: arc_swap::ArcSwap

pub mod analysis;
mod error;
pub mod source;
#[cfg(feature = "pulse")]
pub mod volume;

pub use analysis::Analyzer;
pub use error::AudioError;
pub use source::{AudioStream, SourceKind, start};
#[cfg(feature = "pulse")]
pub use volume::{get_default_sink_volume, set_default_sink_volume};
