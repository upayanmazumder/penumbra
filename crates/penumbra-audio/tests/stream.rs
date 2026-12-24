//! Tests of the capture threads that need no sound card.

use std::sync::Arc;
use std::time::{Duration, Instant};

use arc_swap::ArcSwap;
use penumbra_audio::{Analyzer, AudioError, SourceKind, start};
use penumbra_core::AudioFrame;

fn analyzer() -> Analyzer {
    Analyzer::new(48_000, 1.0, Duration::from_millis(180))
}

#[test]
fn synthetic_publishes_frames_and_stops_on_drop() {
    let out = Arc::new(ArcSwap::from_pointee(AudioFrame::default()));
    let stream = start(
        SourceKind::Synthetic { bpm: 120 },
        analyzer(),
        Arc::clone(&out),
    )
    .expect("the synthetic source starts");
    assert_eq!(stream.backend(), "synthetic");
    assert_eq!(out.load().level, 0.6);

    // Wait for the timer thread to publish a later frame. The loop yields and never sleeps.
    let deadline = Instant::now() + Duration::from_secs(5);
    while out.load().beat >= 1.0 && Instant::now() < deadline {
        std::thread::yield_now();
    }
    assert!(out.load().beat < 1.0);

    drop(stream);
    let last = **out.load();
    for _ in 0..1000 {
        std::thread::yield_now();
    }
    assert_eq!(**out.load(), last);
}

#[test]
fn auto_reports_both_backends_when_neither_starts() {
    let out = Arc::new(ArcSwap::from_pointee(AudioFrame::default()));
    match start(SourceKind::Auto, analyzer(), out) {
        Ok(stream) => println!("a {} server is running, so Auto started", stream.backend()),
        Err(AudioError::NoBackend { pipewire, pulse }) => {
            assert!(!pipewire.is_empty());
            assert!(!pulse.is_empty());
        }
        Err(other) => panic!("unexpected error: {other}"),
    }
}
