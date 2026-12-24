//! Pure analysis of interleaved stereo samples into [`AudioFrame`]s.
//!
//! The analyzer mixes to mono, applies a Hann window and runs a real FFT of
//! [`FFT_SIZE`] samples every [`HOP`] samples. Each hop yields one frame.

use std::collections::VecDeque;
use std::f32::consts::PI;
use std::sync::Arc;
use std::time::Duration;

use penumbra_core::{AudioFrame, SPECTRUM_BANDS};
use realfft::num_complex::Complex32;
use realfft::{RealFftPlanner, RealToComplex};

/// The FFT size in samples.
pub const FFT_SIZE: usize = 1024;
/// The hop size in samples. One frame comes out per hop.
pub const HOP: usize = 512;

const LEVEL_ATTACK: Duration = Duration::from_millis(10);
const LEVEL_RELEASE: Duration = Duration::from_millis(150);
const SPECTRUM_RELEASE: Duration = Duration::from_millis(120);
const SPECTRUM_LOW_HZ: f32 = 40.0;
const SPECTRUM_HIGH_HZ: f32 = 16_000.0;
const BEAT_LOW_HZ: f32 = 40.0;
const BEAT_HIGH_HZ: f32 = 160.0;
const BEAT_HISTORY: Duration = Duration::from_millis(1500);
const BEAT_MIN_GAP: Duration = Duration::from_millis(250);
const BEAT_STRENGTH_MIN: f32 = 0.3;
/// Flux below −60 dB of bin amplitude never counts as an onset.
const BEAT_MIN_FLUX: f32 = 0.001;
const SILENCE_LEVEL: f32 = 0.02;
const SILENCE_HOLD: Duration = Duration::from_millis(300);
const SENSITIVITY_MIN: f32 = 0.1;
const SENSITIVITY_MAX: f32 = 4.0;

/// Maps a linear amplitude to `0.0..=1.0` over the range −60 dB to 0 dB.
pub(crate) fn db_map(amplitude: f32) -> f32 {
    if amplitude <= 0.0 || !amplitude.is_finite() {
        return 0.0;
    }
    ((20.0 * amplitude.log10() + 60.0) / 60.0).clamp(0.0, 1.0)
}

/// The smoothing coefficient of a one-pole filter with time constant `tau`.
fn pole(dt: f32, tau: Duration) -> f32 {
    let tau = tau.as_secs_f32();
    if tau <= 0.0 { 0.0 } else { (-dt / tau).exp() }
}

/// Moves `current` toward `target` with separate attack and release poles.
fn smooth(current: f32, target: f32, attack: f32, release: f32) -> f32 {
    let coef = if target > current { attack } else { release };
    target + (current - target) * coef
}

/// The FFT bin range `[start, end)` of each of the 32 log-spaced bands.
fn band_bins(sample_rate: u32) -> [(usize, usize); SPECTRUM_BANDS] {
    let bin_hz = sample_rate as f32 / FFT_SIZE as f32;
    let last = FFT_SIZE / 2;
    let ratio = SPECTRUM_HIGH_HZ / SPECTRUM_LOW_HZ;
    let mut bands = [(0, 1); SPECTRUM_BANDS];
    for (index, band) in bands.iter_mut().enumerate() {
        let low = SPECTRUM_LOW_HZ * ratio.powf(index as f32 / SPECTRUM_BANDS as f32);
        let high = SPECTRUM_LOW_HZ * ratio.powf((index + 1) as f32 / SPECTRUM_BANDS as f32);
        let start = ((low / bin_hz).round() as usize).clamp(1, last);
        let end = ((high / bin_hz).round() as usize).clamp(start + 1, last + 1);
        *band = (start, end);
    }
    bands
}

/// The FFT bin range `[start, end)` that covers 40 Hz to 160 Hz.
fn beat_bins(sample_rate: u32) -> (usize, usize) {
    let bin_hz = sample_rate as f32 / FFT_SIZE as f32;
    let last = FFT_SIZE / 2;
    let start = ((BEAT_LOW_HZ / bin_hz).ceil() as usize).clamp(1, last);
    let end = ((BEAT_HIGH_HZ / bin_hz).floor() as usize + 1).clamp(start + 1, last + 1);
    (start, end)
}

/// Turns interleaved stereo samples into level, beat and spectrum frames.
#[derive(Clone)]
pub struct Analyzer {
    beat_decay: Duration,
    fft: Arc<dyn RealToComplex<f32>>,
    window: Vec<f32>,
    input: Vec<f32>,
    output: Vec<Complex32>,
    scratch: Vec<Complex32>,
    mono: Vec<f32>,
    carry: Option<f32>,
    dt: f32,
    sensitivity: f32,
    bands: [(usize, usize); SPECTRUM_BANDS],
    beat_range: (usize, usize),
    level_attack: f32,
    level_release: f32,
    spectrum_release: f32,
    beat_pole: f32,
    previous_bins: Vec<f32>,
    primed: bool,
    flux_history: VecDeque<f32>,
    history_len: usize,
    hops_since_beat: usize,
    min_gap_hops: usize,
    silent_hops: usize,
    silence_hops: usize,
    frame: AudioFrame,
}

impl Analyzer {
    /// Creates an analyzer for `sample_rate` Hz.
    ///
    /// `sensitivity` is clamped to `0.1..=4.0`. A higher value detects more beats.
    /// `beat_decay` is the time constant of the beat envelope.
    pub fn new(sample_rate: u32, sensitivity: f32, beat_decay: Duration) -> Self {
        let sample_rate = sample_rate.max(1);
        let fft = RealFftPlanner::<f32>::new().plan_fft_forward(FFT_SIZE);
        let input = fft.make_input_vec();
        let output = fft.make_output_vec();
        let scratch = fft.make_scratch_vec();
        let window = (0..FFT_SIZE)
            .map(|n| 0.5 - 0.5 * (2.0 * PI * n as f32 / FFT_SIZE as f32).cos())
            .collect();
        let dt = HOP as f32 / sample_rate as f32;
        let hops = |duration: Duration| (duration.as_secs_f32() / dt).ceil() as usize;
        let beat_range = beat_bins(sample_rate);
        let sensitivity = if sensitivity.is_finite() {
            sensitivity.clamp(SENSITIVITY_MIN, SENSITIVITY_MAX)
        } else {
            1.0
        };
        Self {
            beat_decay,
            fft,
            window,
            input,
            output,
            scratch,
            mono: vec![0.0; FFT_SIZE - HOP],
            carry: None,
            dt,
            sensitivity,
            bands: band_bins(sample_rate),
            beat_range,
            level_attack: pole(dt, LEVEL_ATTACK),
            level_release: pole(dt, LEVEL_RELEASE),
            spectrum_release: pole(dt, SPECTRUM_RELEASE),
            beat_pole: pole(dt, beat_decay),
            previous_bins: vec![0.0; beat_range.1 - beat_range.0],
            primed: false,
            flux_history: VecDeque::new(),
            history_len: hops(BEAT_HISTORY).max(1),
            hops_since_beat: usize::MAX,
            min_gap_hops: hops(BEAT_MIN_GAP),
            silent_hops: 0,
            silence_hops: hops(SILENCE_HOLD),
            frame: AudioFrame::default(),
        }
    }

    /// The time constant of the beat envelope.
    pub fn beat_decay(&self) -> Duration {
        self.beat_decay
    }

    /// The duration of one hop in seconds.
    pub fn hop_seconds(&self) -> f32 {
        self.dt
    }

    /// Feeds interleaved stereo samples.
    ///
    /// Returns the frame of the last hop that completed during this call.
    /// Returns `None` when no hop completed.
    pub fn push(&mut self, interleaved_stereo: &[f32]) -> Option<AudioFrame> {
        let mut samples = interleaved_stereo;
        let mut latest = None;
        if let Some(left) = self.carry.take() {
            match samples.split_first() {
                Some((right, rest)) => {
                    latest = self.push_mono(0.5 * (left + right)).or(latest);
                    samples = rest;
                }
                None => self.carry = Some(left),
            }
        }
        let mut pairs = samples.chunks_exact(2);
        for pair in &mut pairs {
            latest = self.push_mono(0.5 * (pair[0] + pair[1])).or(latest);
        }
        if let [left] = pairs.remainder() {
            self.carry = Some(*left);
        }
        latest
    }

    fn push_mono(&mut self, sample: f32) -> Option<AudioFrame> {
        self.mono.push(sample);
        if self.mono.len() < FFT_SIZE {
            return None;
        }
        let frame = self.analyze();
        self.mono.drain(..HOP);
        Some(frame)
    }

    fn analyze(&mut self) -> AudioFrame {
        let block = &self.mono[..FFT_SIZE];
        let rms = (block.iter().map(|s| s * s).sum::<f32>() / FFT_SIZE as f32).sqrt();
        for ((dst, src), w) in self.input.iter_mut().zip(block).zip(&self.window) {
            *dst = src * w;
        }
        let transformed = self
            .fft
            .process_with_scratch(&mut self.input, &mut self.output, &mut self.scratch)
            .is_ok();
        if !transformed {
            return self.frame;
        }

        let level = smooth(
            self.frame.level,
            db_map(rms),
            self.level_attack,
            self.level_release,
        );
        self.frame.level = level;
        self.update_spectrum();
        let flux = self.flux();
        self.update_beat(flux, level);
        self.frame
    }

    /// Band values as the RMS of the band content, by Parseval with a Hann window.
    fn update_spectrum(&mut self) {
        let scale = (16.0_f32 / 3.0).sqrt() / FFT_SIZE as f32;
        for (value, &(start, end)) in self.frame.spectrum.iter_mut().zip(&self.bands) {
            let power: f32 = self.output[start..end].iter().map(|c| c.norm_sqr()).sum();
            let target = db_map(power.sqrt() * scale);
            *value = smooth(*value, target, 0.0, self.spectrum_release);
        }
    }

    /// The positive spectral flux of the bin amplitudes from 40 Hz to 160 Hz.
    fn flux(&mut self) -> f32 {
        let scale = 4.0 / FFT_SIZE as f32;
        let (start, end) = self.beat_range;
        let mut flux = 0.0;
        for (previous, bin) in self.previous_bins.iter_mut().zip(&self.output[start..end]) {
            let amplitude = bin.norm() * scale;
            flux += (amplitude - *previous).max(0.0);
            *previous = amplitude;
        }
        flux
    }

    fn threshold(&self) -> f32 {
        let count = self.flux_history.len();
        if count == 0 {
            return 0.0;
        }
        let mean = self.flux_history.iter().sum::<f32>() / count as f32;
        let variance = self
            .flux_history
            .iter()
            .map(|f| (f - mean) * (f - mean))
            .sum::<f32>()
            / count as f32;
        mean + (1.5 / self.sensitivity) * variance.sqrt()
    }

    fn update_beat(&mut self, flux: f32, level: f32) {
        if level < SILENCE_LEVEL {
            self.silent_hops = self.silent_hops.saturating_add(1);
        } else {
            self.silent_hops = 0;
        }
        let silent = self.silent_hops >= self.silence_hops;

        // The first frame has no previous spectrum to compare against.
        if !self.primed {
            self.primed = true;
            return;
        }
        let threshold = self.threshold();
        self.flux_history.push_back(flux);
        while self.flux_history.len() > self.history_len {
            self.flux_history.pop_front();
        }
        self.hops_since_beat = self.hops_since_beat.saturating_add(1);

        self.frame.beat *= self.beat_pole;
        if silent {
            self.frame.beat = 0.0;
            return;
        }
        if flux > threshold && flux > BEAT_MIN_FLUX && self.hops_since_beat >= self.min_gap_hops {
            let strength = if threshold > 0.0 {
                flux / threshold - 1.0
            } else {
                1.0
            };
            self.frame.beat = strength.clamp(BEAT_STRENGTH_MIN, 1.0);
            self.hops_since_beat = 0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;
    use rstest::rstest;

    #[rstest]
    #[case(0.0, 0.0)]
    #[case(-1.0, 0.0)]
    #[case(1.0, 1.0)]
    #[case(2.0, 1.0)]
    #[case(0.001, 0.0)]
    #[case(0.01, 1.0 / 3.0)]
    #[case(0.1, 2.0 / 3.0)]
    fn db_map_table(#[case] amplitude: f32, #[case] expected: f32) {
        assert!((db_map(amplitude) - expected).abs() < 1e-5);
    }

    proptest! {
        #[test]
        fn db_map_is_monotonic_and_bounded(a in 0.0f32..2.0, b in 0.0f32..2.0) {
            let (low, high) = if a <= b { (a, b) } else { (b, a) };
            prop_assert!(db_map(low) <= db_map(high));
            prop_assert!((0.0..=1.0).contains(&db_map(a)));
        }
    }

    #[rstest]
    #[case(44_100)]
    #[case(48_000)]
    #[case(96_000)]
    fn bands_are_ordered_and_non_empty(#[case] rate: u32) {
        let bands = band_bins(rate);
        for (start, end) in bands {
            assert!(start >= 1 && start < end && end <= FFT_SIZE / 2 + 1);
        }
        for pair in bands.windows(2) {
            assert!(pair[0].0 <= pair[1].0);
        }
    }

    #[test]
    fn beat_bins_cover_40_to_160_hz_at_48k() {
        assert_eq!(beat_bins(48_000), (1, 4));
    }

    #[test]
    fn one_frame_per_hop() {
        let mut analyzer = Analyzer::new(48_000, 1.0, Duration::from_millis(180));
        assert!(analyzer.push(&[0.0; 2 * (HOP - 1)]).is_none());
        assert!(analyzer.push(&[0.0; 2]).is_some());
        assert!(analyzer.push(&[0.0; 2 * (HOP - 1)]).is_none());
        assert!(analyzer.push(&[0.0, 0.0]).is_some());
    }

    #[test]
    fn odd_sample_counts_carry_over() {
        let mut analyzer = Analyzer::new(48_000, 1.0, Duration::from_millis(180));
        let mut frames = 0;
        for _ in 0..(2 * HOP) {
            frames += usize::from(analyzer.push(&[0.0]).is_some());
        }
        assert_eq!(frames, 1);
    }

    #[test]
    fn zero_decay_drops_the_envelope_at_once() {
        assert_eq!(pole(0.01, Duration::ZERO), 0.0);
    }
}
