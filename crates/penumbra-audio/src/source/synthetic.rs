//! A synthetic source for tests and CI. It needs no sound card.

use std::sync::Arc;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::{Duration, Instant};

use arc_swap::ArcSwap;
use penumbra_core::{AudioFrame, SPECTRUM_BANDS};

use super::{AudioStream, spawn};
use crate::error::AudioError;

const LEVEL: f32 = 0.6;
const TICK: Duration = Duration::from_millis(10);
const BEAT_BANDS: usize = 4;

/// A beat envelope at a fixed tempo with a level of 0.6.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SyntheticBeat {
    period: Duration,
    beat_decay: Duration,
}

impl SyntheticBeat {
    /// Creates a beat at `bpm` beats per minute. `bpm` is at least 1.
    pub fn new(bpm: u32, beat_decay: Duration) -> Self {
        Self {
            period: Duration::from_secs(60) / bpm.max(1),
            beat_decay,
        }
    }

    /// The time between two beats.
    pub fn period(&self) -> Duration {
        self.period
    }

    /// The frame at `elapsed` after the first beat.
    ///
    /// The beat jumps to 1 on each beat and decays with `beat_decay`.
    /// The lowest four bands follow the beat. The other bands sit at the level.
    pub fn frame_at(&self, elapsed: Duration) -> AudioFrame {
        let period = self.period.as_secs_f64();
        let since = (elapsed.as_secs_f64() % period) as f32;
        let decay = self.beat_decay.as_secs_f32();
        let beat = if decay > 0.0 {
            (-since / decay).exp()
        } else if since == 0.0 {
            1.0
        } else {
            0.0
        };
        let mut spectrum = [LEVEL; SPECTRUM_BANDS];
        for band in spectrum.iter_mut().take(BEAT_BANDS) {
            *band = LEVEL.max(beat);
        }
        AudioFrame {
            level: LEVEL,
            beat,
            spectrum,
        }
    }
}

pub(super) fn start(
    bpm: u32,
    beat_decay: Duration,
    out: Arc<ArcSwap<AudioFrame>>,
) -> Result<AudioStream, AudioError> {
    let beat = SyntheticBeat::new(bpm, beat_decay);
    let (stop_tx, stop_rx) = mpsc::channel::<()>();
    let stop = Box::new(move || {
        let _ = stop_tx.send(());
    });
    spawn("synthetic", stop, move |ready| {
        let started = Instant::now();
        out.store(Arc::new(beat.frame_at(Duration::ZERO)));
        let _ = ready.send(Ok(()));
        while let Err(RecvTimeoutError::Timeout) = stop_rx.recv_timeout(TICK) {
            out.store(Arc::new(beat.frame_at(started.elapsed())));
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use rstest::rstest;

    #[rstest]
    #[case(120, 500)]
    #[case(60, 1000)]
    #[case(0, 60_000)]
    fn period_follows_bpm(#[case] bpm: u32, #[case] millis: u64) {
        assert_eq!(
            SyntheticBeat::new(bpm, Duration::from_millis(180)).period(),
            Duration::from_millis(millis)
        );
    }

    #[test]
    fn beat_peaks_on_the_beat_and_decays() {
        let beat = SyntheticBeat::new(120, Duration::from_millis(100));
        assert_eq!(beat.frame_at(Duration::ZERO).beat, 1.0);
        assert_eq!(beat.frame_at(Duration::from_millis(500)).beat, 1.0);
        let later = beat.frame_at(Duration::from_millis(100)).beat;
        assert!((later - (-1.0f32).exp()).abs() < 1e-4);
        assert!(beat.frame_at(Duration::from_millis(499)).beat < 0.01);
        assert_eq!(beat.frame_at(Duration::from_millis(250)).level, 0.6);
    }
}
