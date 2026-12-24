//! PulseAudio capture of `@DEFAULT_MONITOR@`.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use arc_swap::ArcSwap;
use libpulse_binding::def::BufferAttr;
use libpulse_binding::sample::{Format, Spec};
use libpulse_binding::stream::Direction;
use libpulse_simple_binding::Simple;
use penumbra_core::AudioFrame;

use super::{AudioStream, decode_f32le, spawn};
use crate::analysis::{Analyzer, HOP};
use crate::error::AudioError;

const RATE: u32 = 48_000;
const CHANNELS: u8 = 2;
const BYTES_PER_FRAME: usize = 4 * CHANNELS as usize;
const RETRY: Duration = Duration::from_secs(1);

fn connect() -> Result<Simple, String> {
    let spec = Spec {
        format: Format::F32le,
        channels: CHANNELS,
        rate: RATE,
    };
    let fragment = (HOP * BYTES_PER_FRAME) as u32;
    let attr = BufferAttr {
        maxlength: u32::MAX,
        tlength: u32::MAX,
        prebuf: u32::MAX,
        minreq: u32::MAX,
        fragsize: fragment,
    };
    Simple::new(
        None,
        "penumbra",
        Direction::Record,
        Some("@DEFAULT_MONITOR@"),
        "penumbra",
        &spec,
        None,
        Some(&attr),
    )
    .map_err(|error| format!("{error}"))
}

pub(super) fn start(
    mut analyzer: Analyzer,
    out: Arc<ArcSwap<AudioFrame>>,
) -> Result<AudioStream, AudioError> {
    let stopped = Arc::new(AtomicBool::new(false));
    let flag = Arc::clone(&stopped);
    let stop = Box::new(move || flag.store(true, Ordering::Release));
    spawn("pulse", stop, move |ready| {
        let mut simple = match connect() {
            Ok(simple) => simple,
            Err(error) => {
                let _ = ready.send(Err(AudioError::Pulse(error)));
                return;
            }
        };
        let _ = ready.send(Ok(()));
        let mut bytes = vec![0u8; HOP * BYTES_PER_FRAME];
        let mut samples = Vec::with_capacity(HOP * CHANNELS as usize);
        while !stopped.load(Ordering::Acquire) {
            if simple.read(&mut bytes).is_err() {
                // The server went away. Reconnect until it is back or the stream stops.
                loop {
                    std::thread::park_timeout(RETRY);
                    if stopped.load(Ordering::Acquire) {
                        return;
                    }
                    if let Ok(next) = connect() {
                        simple = next;
                        break;
                    }
                }
                continue;
            }
            decode_f32le(&bytes, &mut samples);
            if let Some(frame) = analyzer.push(&samples) {
                out.store(Arc::new(frame));
            }
        }
    })
}
