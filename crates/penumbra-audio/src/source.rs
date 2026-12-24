//! Capture backends and the stream handle.

use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, SyncSender};
use std::thread::JoinHandle;
use std::time::Duration;

use arc_swap::ArcSwap;
use penumbra_core::AudioFrame;

use crate::analysis::Analyzer;
use crate::error::AudioError;

#[cfg(feature = "pipewire")]
mod pipewire;
#[cfg(feature = "pulse")]
mod pulse;
mod synthetic;

pub use synthetic::SyntheticBeat;

const STARTUP_TIMEOUT: Duration = Duration::from_secs(5);
const STOP_TIMEOUT: Duration = Duration::from_millis(500);

/// The capture backend to start.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SourceKind {
    /// Try PipeWire, then PulseAudio.
    Auto,
    /// Capture the default sink through PipeWire.
    PipeWire,
    /// Record `@DEFAULT_MONITOR@` through PulseAudio.
    Pulse,
    /// Generate a beat at `bpm` with no sound card.
    Synthetic { bpm: u32 },
}

pub(crate) type Ready = SyncSender<Result<(), AudioError>>;

/// A running capture. Dropping it stops the capture thread.
pub struct AudioStream {
    backend: &'static str,
    stop: Option<Box<dyn FnOnce() + Send>>,
    done: Receiver<()>,
    thread: Option<JoinHandle<()>>,
}

impl AudioStream {
    /// The name of the backend that runs this stream.
    pub fn backend(&self) -> &'static str {
        self.backend
    }
}

impl Drop for AudioStream {
    fn drop(&mut self) {
        if let Some(stop) = self.stop.take() {
            stop();
        }
        // The thread drops its sender on exit. A stuck read leaves the thread detached.
        if let Err(RecvTimeoutError::Disconnected) = self.done.recv_timeout(STOP_TIMEOUT)
            && let Some(thread) = self.thread.take()
        {
            let _ = thread.join();
        }
    }
}

/// Spawns `body` on a named thread and waits until it reports that capture started.
pub(crate) fn spawn<F>(
    backend: &'static str,
    stop: Box<dyn FnOnce() + Send>,
    body: F,
) -> Result<AudioStream, AudioError>
where
    F: FnOnce(Ready) + Send + 'static,
{
    let (ready_tx, ready_rx) = mpsc::sync_channel(1);
    let (done_tx, done_rx) = mpsc::channel::<()>();
    let thread = std::thread::Builder::new()
        .name(format!("penumbra-audio-{backend}"))
        .spawn(move || {
            let _done = done_tx;
            body(ready_tx);
        })
        .map_err(|error| AudioError::Thread(error.to_string()))?;
    let stream = AudioStream {
        backend,
        stop: Some(stop),
        done: done_rx,
        thread: Some(thread),
    };
    match ready_rx.recv_timeout(STARTUP_TIMEOUT) {
        Ok(Ok(())) => Ok(stream),
        Ok(Err(error)) => Err(error),
        Err(RecvTimeoutError::Timeout) => Err(AudioError::Thread(format!(
            "the {backend} backend did not start within {} s",
            STARTUP_TIMEOUT.as_secs()
        ))),
        Err(RecvTimeoutError::Disconnected) => Err(AudioError::Thread(format!(
            "the {backend} thread exited during startup"
        ))),
    }
}

/// Starts capture with `kind` and publishes every frame into `out`.
pub fn start(
    kind: SourceKind,
    analyzer: Analyzer,
    out: Arc<ArcSwap<AudioFrame>>,
) -> Result<AudioStream, AudioError> {
    match kind {
        SourceKind::Synthetic { bpm } => synthetic::start(bpm, analyzer.beat_decay(), out),
        SourceKind::PipeWire => start_pipewire(analyzer, out),
        SourceKind::Pulse => start_pulse(analyzer, out),
        SourceKind::Auto => {
            start_pipewire(analyzer.clone(), Arc::clone(&out)).or_else(|pipewire| {
                start_pulse(analyzer, out).map_err(|pulse| AudioError::NoBackend {
                    pipewire: pipewire.to_string(),
                    pulse: pulse.to_string(),
                })
            })
        }
    }
}

#[cfg(feature = "pipewire")]
fn start_pipewire(
    analyzer: Analyzer,
    out: Arc<ArcSwap<AudioFrame>>,
) -> Result<AudioStream, AudioError> {
    pipewire::start(analyzer, out)
}

#[cfg(not(feature = "pipewire"))]
fn start_pipewire(_: Analyzer, _: Arc<ArcSwap<AudioFrame>>) -> Result<AudioStream, AudioError> {
    Err(AudioError::Disabled("PipeWire"))
}

#[cfg(feature = "pulse")]
fn start_pulse(
    analyzer: Analyzer,
    out: Arc<ArcSwap<AudioFrame>>,
) -> Result<AudioStream, AudioError> {
    pulse::start(analyzer, out)
}

#[cfg(not(feature = "pulse"))]
fn start_pulse(_: Analyzer, _: Arc<ArcSwap<AudioFrame>>) -> Result<AudioStream, AudioError> {
    Err(AudioError::Disabled("PulseAudio"))
}

/// Mixes interleaved samples of any channel count to interleaved stereo.
#[cfg(feature = "pipewire")]
pub(crate) fn to_stereo(samples: &[f32], channels: usize, stereo: &mut Vec<f32>) {
    stereo.clear();
    match channels {
        0 => {}
        1 => stereo.extend(samples.iter().flat_map(|&s| [s, s])),
        _ => stereo.extend(
            samples
                .chunks_exact(channels)
                .flat_map(|frame| [frame[0], frame[1]]),
        ),
    }
}

/// Decodes little-endian `f32` samples.
#[cfg(any(feature = "pipewire", feature = "pulse"))]
pub(crate) fn decode_f32le(bytes: &[u8], samples: &mut Vec<f32>) {
    samples.clear();
    samples.extend(
        bytes
            .chunks_exact(4)
            .map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])),
    );
}

#[cfg(all(test, any(feature = "pipewire", feature = "pulse")))]
mod tests {
    use super::*;

    #[cfg(feature = "pipewire")]
    #[test]
    fn mono_is_duplicated() {
        let mut out = Vec::new();
        to_stereo(&[0.1, 0.2], 1, &mut out);
        assert_eq!(out, vec![0.1, 0.1, 0.2, 0.2]);
    }

    #[cfg(feature = "pipewire")]
    #[test]
    fn surround_keeps_the_front_pair() {
        let mut out = Vec::new();
        to_stereo(&[1.0, 2.0, 3.0, 4.0, 5.0, 6.0], 3, &mut out);
        assert_eq!(out, vec![1.0, 2.0, 4.0, 5.0]);
    }

    #[cfg(any(feature = "pipewire", feature = "pulse"))]
    #[test]
    fn decodes_little_endian() {
        let mut bytes = Vec::new();
        bytes.extend(0.5f32.to_le_bytes());
        bytes.extend((-1.0f32).to_le_bytes());
        bytes.push(7);
        let mut out = Vec::new();
        decode_f32le(&bytes, &mut out);
        assert_eq!(out, vec![0.5, -1.0]);
    }
}
