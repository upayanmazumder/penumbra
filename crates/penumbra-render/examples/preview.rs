//! Writes PNG previews of every built-in effect and cover style.
//!
//! Run `cargo run -p penumbra-render --example preview -- [out-dir]`. The default directory is
//! `target/preview`.

use std::path::PathBuf;

use anyhow::Context;
use penumbra_core::config::GlowMode;
use penumbra_core::{AudioFrame, Palette, Rgb};
use penumbra_render::cover::{COVER_STYLES, CoverFrame, render_cover_offscreen, style_name};
use penumbra_render::{
    BUILTIN_EFFECTS, Gpu, RenderParams, frame_uniforms, image, render_offscreen,
};

const WIDTH: u32 = 1280;
const HEIGHT: u32 = 720;

fn art() -> image::RgbaImage {
    image::RgbaImage::from_fn(512, 512, |x, y| {
        let dx = x as f32 - 256.0;
        let dy = y as f32 - 256.0;
        let ring = ((dx * dx + dy * dy).sqrt() / 24.0).sin() * 0.5 + 0.5;
        let r = (x * 255 / 511) as u8;
        let b = (y * 255 / 511) as u8;
        image::Rgba([r, (ring * 200.0) as u8, b, 255])
    })
}

fn main() -> anyhow::Result<()> {
    let out = std::env::args()
        .nth(1)
        .map_or_else(|| PathBuf::from("target/preview"), PathBuf::from);
    std::fs::create_dir_all(&out).with_context(|| format!("create {}", out.display()))?;
    let gpu = Gpu::new()?;
    println!("adapter: {}", gpu.adapter.get_info().name);

    let params = RenderParams {
        palette: Palette::new(Rgb::new(0xff, 0x4f, 0xd8), Rgb::new(0x5b, 0x8c, 0xff)),
        ..RenderParams::default()
    };
    let mut audio = AudioFrame {
        level: 0.6,
        beat: 0.4,
        ..AudioFrame::default()
    };
    for (i, band) in audio.spectrum.iter_mut().enumerate() {
        *band = 1.0 - i as f32 / 40.0;
    }
    for (name, _) in BUILTIN_EFFECTS {
        let u = frame_uniforms(
            &params,
            &audio,
            1.5,
            [0.0, 0.0],
            [WIDTH as f32, HEIGHT as f32],
        );
        let image = render_offscreen(&gpu, name, WIDTH, HEIGHT, &u)?;
        save(&image, &out, &format!("effect-{name}.png"))?;
    }
    let mut solid = params.clone();
    solid.glow.mode = GlowMode::Solid;
    let u = frame_uniforms(
        &solid,
        &audio,
        0.0,
        [0.0, 0.0],
        [WIDTH as f32, HEIGHT as f32],
    );
    save(
        &render_offscreen(&gpu, "glow", WIDTH, HEIGHT, &u)?,
        &out,
        "effect-glow-solid.png",
    )?;

    let art = art();
    let frame = CoverFrame {
        time: 5.0,
        beat: 0.5,
    };
    for style in COVER_STYLES {
        let image =
            render_cover_offscreen(&gpu, &art, "Preview Track", style, WIDTH, HEIGHT, &frame)?;
        save(&image, &out, &format!("cover-{}.png", style_name(style)))?;
    }
    Ok(())
}

fn save(image: &image::RgbaImage, dir: &std::path::Path, name: &str) -> anyhow::Result<()> {
    let path = dir.join(name);
    image
        .save(&path)
        .with_context(|| format!("write {}", path.display()))?;
    println!("wrote {}", path.display());
    Ok(())
}
