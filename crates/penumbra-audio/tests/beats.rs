//! Acceptance tests of the analyzer on generated signals.

use std::f32::consts::PI;
use std::time::Duration;

use penumbra_audio::Analyzer;
use penumbra_audio::analysis::HOP;
use penumbra_core::AudioFrame;
use proptest::prelude::*;
use rstest::rstest;

const RATE: u32 = 48_000;

/// A small deterministic generator, so the tests need no `rand` crate.
struct Noise(u64);

impl Noise {
    fn white(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 40) as f32 / (1u64 << 23) as f32 - 1.0
    }
}

/// Pink-ish noise from a Paul Kellet filter, scaled to `rms`.
fn pinkish(seconds: f32, rms: f32, seed: u64) -> Vec<f32> {
    let mut noise = Noise(seed.max(1));
    let (mut b0, mut b1, mut b2) = (0.0f32, 0.0f32, 0.0f32);
    let raw: Vec<f32> = (0..(seconds * RATE as f32) as usize)
        .map(|_| {
            let white = noise.white();
            b0 = 0.99765 * b0 + white * 0.099_046;
            b1 = 0.96300 * b1 + white * 0.296_516_4;
            b2 = 0.57000 * b2 + white * 1.052_691_3;
            b0 + b1 + b2 + white * 0.1848
        })
        .collect();
    let actual = (raw.iter().map(|s| s * s).sum::<f32>() / raw.len() as f32).sqrt();
    raw.iter().map(|s| s * rms / actual).collect()
}

/// Adds a 60 Hz sine burst of 50 ms at each onset.
fn add_kicks(signal: &mut [f32], onsets: impl IntoIterator<Item = f32>, amplitude: f32) {
    let burst = (0.05 * RATE as f32) as usize;
    for onset in onsets {
        let start = (onset * RATE as f32) as usize;
        for n in 0..burst {
            if let Some(sample) = signal.get_mut(start + n) {
                *sample += amplitude * (2.0 * PI * 60.0 * n as f32 / RATE as f32).sin();
            }
        }
    }
}

fn kick_track(seconds: f32, bpm: f32) -> Vec<f32> {
    kick_track_with(seconds, bpm, 7, 0.0)
}

/// Kicks at `bpm` from `offset` seconds over pink-ish noise at −30 dB.
fn kick_track_with(seconds: f32, bpm: f32, seed: u64, offset: f32) -> Vec<f32> {
    let mut signal = pinkish(seconds, 10f32.powf(-30.0 / 20.0), seed);
    let period = 60.0 / bpm;
    let onsets = (0..)
        .map(|i| offset + i as f32 * period)
        .take_while(|&t| t < seconds);
    add_kicks(&mut signal, onsets, 0.8);
    signal
}

fn sine(seconds: f32, hz: f32, amplitude: f32) -> Vec<f32> {
    (0..(seconds * RATE as f32) as usize)
        .map(|n| amplitude * (2.0 * PI * hz * n as f32 / RATE as f32).sin())
        .collect()
}

/// Runs a mono signal through the analyzer one hop at a time.
fn frames(signal: &[f32], sensitivity: f32) -> Vec<AudioFrame> {
    let mut analyzer = Analyzer::new(RATE, sensitivity, Duration::from_millis(1));
    let stereo: Vec<f32> = signal.iter().flat_map(|&s| [s, s]).collect();
    stereo
        .chunks(2 * HOP)
        .filter_map(|hop| analyzer.push(hop))
        .collect()
}

/// Counts beats as rises of the envelope. A 1 ms decay empties it between hops.
fn beats(frames: &[AudioFrame]) -> usize {
    let mut previous = 0.0;
    let mut count = 0;
    for frame in frames {
        if frame.beat >= 0.3 && previous < 0.3 {
            count += 1;
        }
        previous = frame.beat;
    }
    count
}

#[rstest]
#[case(7, 0.0, 1.0)]
#[case(11, 0.013, 1.0)]
#[case(23, 0.137, 1.0)]
#[case(42, 0.29, 1.0)]
#[case(7, 0.0, 0.5)]
#[case(7, 0.0, 2.0)]
fn kicks_at_120_bpm_give_20_beats_in_10_seconds(
    #[case] seed: u64,
    #[case] offset: f32,
    #[case] sensitivity: f32,
) {
    let count = beats(&frames(
        &kick_track_with(10.0, 120.0, seed, offset),
        sensitivity,
    ));
    assert!((19..=21).contains(&count), "{count} beats");
}

#[test]
fn a_sustained_1_khz_sine_gives_no_beats() {
    let frames = frames(&sine(10.0, 1000.0, 0.5), 1.0);
    assert_eq!(beats(&frames), 0);
    assert!(frames.iter().all(|frame| frame.beat == 0.0));
}

#[test]
fn silence_gives_no_level_and_no_beat() {
    let frames = frames(&vec![0.0; 3 * RATE as usize], 1.0);
    assert!(!frames.is_empty());
    for frame in &frames {
        assert!(frame.level < 0.02);
        assert_eq!(frame.beat, 0.0);
    }
}

#[test]
fn silence_after_music_gates_the_beat() {
    let mut signal = kick_track(2.0, 120.0);
    signal.extend(vec![0.0; RATE as usize]);
    let frames = frames(&signal, 1.0);
    let tail = &frames[frames.len() - 20..];
    assert!(
        tail.iter()
            .all(|frame| frame.level < 0.02 && frame.beat == 0.0)
    );
}

#[test]
fn values_stay_in_range() {
    for frame in frames(&kick_track(3.0, 128.0), 2.0) {
        assert!((0.0..=1.0).contains(&frame.level));
        assert!((0.0..=1.0).contains(&frame.beat));
        assert!(frame.spectrum.iter().all(|band| (0.0..=1.0).contains(band)));
    }
}

#[test]
fn a_low_tone_lights_low_bands_and_a_high_tone_lights_high_bands() {
    let low = *frames(&sine(1.0, 100.0, 0.5), 1.0)
        .last()
        .unwrap_or(&AudioFrame::default());
    let high = *frames(&sine(1.0, 8000.0, 0.5), 1.0)
        .last()
        .unwrap_or(&AudioFrame::default());
    let peak = |frame: &AudioFrame| {
        frame
            .spectrum
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.total_cmp(b.1))
            .map(|(index, _)| index)
            .unwrap_or_default()
    };
    assert!(peak(&low) < 8, "low peak at {}", peak(&low));
    assert!(peak(&high) > 24, "high peak at {}", peak(&high));
}

#[test]
fn level_tracks_loudness() {
    let quiet = frames(&sine(1.0, 440.0, 0.01), 1.0);
    let loud = frames(&sine(1.0, 440.0, 0.5), 1.0);
    let last = |frames: &[AudioFrame]| frames.last().map(|f| f.level).unwrap_or_default();
    assert!(last(&quiet) < last(&loud));
    assert!(last(&loud) > 0.8);
}

#[test]
fn the_envelope_decays_with_beat_decay() {
    let signal = kick_track(1.0, 120.0);
    let stereo: Vec<f32> = signal.iter().flat_map(|&s| [s, s]).collect();
    let mut analyzer = Analyzer::new(RATE, 1.0, Duration::from_millis(100));
    let frames: Vec<AudioFrame> = stereo
        .chunks(2 * HOP)
        .filter_map(|hop| analyzer.push(hop))
        .collect();
    let peak = frames
        .iter()
        .position(|frame| frame.beat >= 0.3)
        .unwrap_or_default();
    let ratio = frames[peak + 1].beat / frames[peak].beat;
    let expected = (-analyzer.hop_seconds() / 0.1).exp();
    assert!((ratio - expected).abs() < 1e-3, "{ratio} vs {expected}");
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]

    #[test]
    fn higher_sensitivity_never_gives_fewer_beats(
        seed in 1u64..u64::MAX,
        onsets in proptest::collection::vec(0.0f32..3.0, 0..12),
        amplitude in 0.05f32..1.0,
        low in 0.1f32..4.0,
        high in 0.1f32..4.0,
    ) {
        let (low, high) = if low <= high { (low, high) } else { (high, low) };
        let mut signal = pinkish(3.0, 0.03, seed);
        add_kicks(&mut signal, onsets, amplitude);
        prop_assert!(beats(&frames(&signal, high)) >= beats(&frames(&signal, low)));
    }
}
