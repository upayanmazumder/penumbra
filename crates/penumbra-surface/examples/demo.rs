//! Shows the glow on every monitor for 30 s with a synthetic beat and a fixed palette.
//!
//! Run `cargo run -p penumbra-surface --example demo -- [seconds] [effect]`. Clicks pass through
//! the glow to the windows below. Set `PENUMBRA_BACKEND` to `wayland` or `x11` to force a backend.

use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::Context;
use penumbra_core::{AudioFrame, Palette, Rgb, SPECTRUM_BANDS};
use penumbra_render::{EffectRegistry, Gpu, RenderParams};
use penumbra_surface::{BackendKind, OverlayConfig, OverlayEvent, OverlayShared, SurfaceCommand};

/// The tempo of the synthetic source in beats per minute.
const BPM: f32 = 120.0;

/// A synthetic audio source: a kick on every beat and a moving spectrum.
fn synthetic(t: f32) -> AudioFrame {
    let phase = (t * BPM / 60.0).fract();
    let beat = (-phase * 6.0).exp();
    let mut spectrum = [0.0; SPECTRUM_BANDS];
    for (i, band) in spectrum.iter_mut().enumerate() {
        let x = i as f32 / SPECTRUM_BANDS as f32;
        let wave = 0.5 + 0.5 * (t * 2.0 + x * 9.0).sin();
        *band = (wave * (1.0 - x * 0.6) + beat * (1.0 - x)).clamp(0.0, 1.0);
    }
    AudioFrame {
        level: 0.4 + 0.5 * beat,
        beat,
        spectrum,
    }
}

fn backend() -> anyhow::Result<BackendKind> {
    match std::env::var("PENUMBRA_BACKEND").as_deref() {
        Err(_) | Ok("" | "auto") => Ok(BackendKind::Auto),
        Ok("wayland") => Ok(BackendKind::Wayland),
        Ok("x11") => Ok(BackendKind::X11),
        Ok(other) => anyhow::bail!("unknown backend {other:?}"),
    }
}

fn main() -> anyhow::Result<()> {
    let mut args = std::env::args().skip(1);
    let seconds: f32 = match args.next() {
        Some(arg) => arg
            .parse()
            .context("the first argument is the duration in seconds")?,
        None => 30.0,
    };
    let effect = args.next().unwrap_or_else(|| "glow".to_owned());

    let gpu = Arc::new(Gpu::new()?);
    println!("adapter: {}", gpu.adapter.get_info().name);
    let registry = Arc::new(EffectRegistry::new(&gpu)?);
    let shared = Arc::new(OverlayShared::default());
    shared.params.store(Arc::new(RenderParams {
        palette: Palette::new(Rgb::new(0xff, 0x4f, 0xd8), Rgb::new(0x5b, 0x8c, 0xff)),
        ..RenderParams::default()
    }));

    let mut overlay = penumbra_surface::spawn(backend()?, gpu, registry, shared.clone())?;
    println!("backend: {:?}", overlay.backend());
    overlay.send(SurfaceCommand::Configure(OverlayConfig {
        effect,
        ..OverlayConfig::default()
    }))?;

    let start = Instant::now();
    while start.elapsed().as_secs_f32() < seconds {
        shared
            .audio
            .store(Arc::new(synthetic(start.elapsed().as_secs_f32())));
        while let Ok(OverlayEvent::Outputs(outputs)) = overlay.events().try_recv() {
            for output in outputs {
                println!(
                    "output {} {}x{} scale {} lit {}",
                    output.name, output.width, output.height, output.scale, output.lit
                );
            }
        }
        std::thread::sleep(Duration::from_millis(10));
    }

    let mut params = (**shared.params.load()).clone();
    params.opacity = 0.0;
    shared.params.store(Arc::new(params));
    overlay.send(SurfaceCommand::Wake)?;
    std::thread::sleep(Duration::from_millis(200));
    overlay.join()?;
    Ok(())
}
