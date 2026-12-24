//! Prints a live bar of the level, the beat and the 8 lowest bands.
//!
//! Run `cargo run -p penumbra-audio --example meter` while music plays.
//! Pass `pipewire`, `pulse` or `synthetic` to pick a backend.

use std::io::Write;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Result, bail};
use arc_swap::ArcSwap;
use penumbra_audio::{Analyzer, SourceKind, start};
use penumbra_core::AudioFrame;

const WIDTH: usize = 20;

fn bar(value: f32, width: usize) -> String {
    let filled = ((value.clamp(0.0, 1.0) * width as f32).round() as usize).min(width);
    format!("{}{}", "#".repeat(filled), ".".repeat(width - filled))
}

fn column(value: f32) -> char {
    const STEPS: [char; 5] = [' ', '.', ':', '|', '#'];
    STEPS[((value.clamp(0.0, 1.0) * 4.0).round() as usize).min(4)]
}

fn main() -> Result<()> {
    let kind = match std::env::args().nth(1).as_deref() {
        None | Some("auto") => SourceKind::Auto,
        Some("pipewire") => SourceKind::PipeWire,
        Some("pulse") => SourceKind::Pulse,
        Some("synthetic") => SourceKind::Synthetic { bpm: 120 },
        Some(other) => bail!("unknown source {other}. Use auto, pipewire, pulse or synthetic"),
    };
    let out = Arc::new(ArcSwap::from_pointee(AudioFrame::default()));
    let analyzer = Analyzer::new(48_000, 1.0, Duration::from_millis(180));
    let stream = start(kind, analyzer, Arc::clone(&out))?;
    eprintln!("capturing with {}. Press Ctrl+C to stop.", stream.backend());

    let mut stdout = std::io::stdout();
    loop {
        let frame = out.load();
        let bands: String = frame.spectrum[..8].iter().map(|&b| column(b)).collect();
        let beat = if frame.beat > 0.5 { "BEAT" } else { "    " };
        write!(
            stdout,
            "\rlevel [{}] beat [{}] {beat} bands [{bands}]",
            bar(frame.level, WIDTH),
            bar(frame.beat, WIDTH / 2),
        )?;
        stdout.flush()?;
        std::thread::sleep(Duration::from_millis(30));
    }
}
