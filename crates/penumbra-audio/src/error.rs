use thiserror::Error;

/// Errors from audio capture and sink volume.
#[derive(Debug, Error)]
pub enum AudioError {
    /// The PipeWire backend failed.
    #[error("PipeWire capture failed: {0}")]
    PipeWire(String),
    /// The PulseAudio backend failed.
    #[error("PulseAudio capture failed: {0}")]
    Pulse(String),
    /// The backend was not compiled in.
    #[error("the {0} backend is not compiled in")]
    Disabled(&'static str),
    /// No backend started in `Auto` mode.
    #[error("no audio backend started. PipeWire: {pipewire}. PulseAudio: {pulse}")]
    NoBackend { pipewire: String, pulse: String },
    /// The capture thread did not start.
    #[error("the capture thread failed: {0}")]
    Thread(String),
    /// Reading or setting the sink volume failed.
    #[error("sink volume failed: {0}")]
    Volume(String),
}
