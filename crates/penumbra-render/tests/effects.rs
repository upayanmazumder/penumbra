//! Offscreen tests of the edge effects.

mod common;

use penumbra_core::config::{GlowConfig, GlowMode, Motion};
use penumbra_core::{AudioFrame, Palette, Rgb};
use penumbra_render::{
    EffectRegistry, RenderError, RenderParams, frame_uniforms, render_offscreen,
};

const W: u32 = 400;
const H: u32 = 200;

fn params(opacity: f32) -> RenderParams {
    RenderParams {
        glow: GlowConfig {
            mode: GlowMode::Solid,
            motion: Motion::Static,
            thickness: 6,
            spread: 48,
            ..GlowConfig::default()
        },
        palette: Palette::new(Rgb::new(0xff, 0x4f, 0xd8), Rgb::new(0x5b, 0x8c, 0xff)),
        opacity,
        ..RenderParams::default()
    }
}

fn uniforms(opacity: f32) -> penumbra_core::EffectUniforms {
    frame_uniforms(
        &params(opacity),
        &AudioFrame::default(),
        0.0,
        [0.0, 0.0],
        [W as f32, H as f32],
    )
}

fn hue(r: u8, g: u8, b: u8) -> f32 {
    let (r, g, b) = (f32::from(r), f32::from(g), f32::from(b));
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let d = max - min;
    if d == 0.0 {
        return 0.0;
    }
    let h = if max == r {
        ((g - b) / d).rem_euclid(6.0)
    } else if max == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    h * 60.0
}

fn hue_gap(a: f32, b: f32) -> f32 {
    let d = (a - b).abs() % 360.0;
    d.min(360.0 - d)
}

#[test]
fn glow_edge_has_color_a_and_center_is_clear() {
    let Some(gpu) = common::gpu() else { return };
    let image = render_offscreen(&gpu, "glow", W, H, &uniforms(1.0)).unwrap();
    let edge = image.get_pixel(2, H / 2);
    assert!(edge[3] > 200, "edge alpha {}", edge[3]);
    let expected = hue(0xff, 0x4f, 0xd8);
    let got = hue(edge[0], edge[1], edge[2]);
    assert!(
        hue_gap(got, expected) < 8.0,
        "hue {got} vs {expected}, pixel {edge:?}"
    );
    let center = image.get_pixel(W / 2, H / 2);
    assert_eq!(center[3], 0, "center {center:?}");
}

#[test]
fn opacity_zero_is_fully_transparent() {
    let Some(gpu) = common::gpu() else { return };
    for effect in ["glow", "spectrum", "breathe"] {
        let image = render_offscreen(&gpu, effect, W, H, &uniforms(0.0)).unwrap();
        assert!(image.pixels().all(|p| p[3] == 0), "{effect}");
    }
}

#[test]
fn flash_draws_at_rest_without_restoring_the_base_glow() {
    let Some(gpu) = common::gpu() else { return };
    let mut u = uniforms(0.0);
    u.flash = [0.0, 1.0, 0.0, 1.0];
    let image = render_offscreen(&gpu, "glow", W, H, &u).unwrap();
    let edge = image.get_pixel(2, H / 2);
    assert_eq!(edge.0, [0, 255, 0, 255]);
    assert_eq!(image.get_pixel(W / 2, H / 2).0, [0; 4]);
}

#[test]
fn every_builtin_renders() {
    let Some(gpu) = common::gpu() else { return };
    let mut u = uniforms(1.0);
    for row in &mut u.spectrum {
        *row = [0.5; 4];
    }
    for effect in ["glow", "spectrum", "breathe"] {
        let image = render_offscreen(&gpu, effect, W, H, &u).unwrap();
        assert!(image.get_pixel(1, H / 2)[3] > 0, "{effect}");
    }
}

#[test]
fn strip_origin_shifts_the_glow() {
    let Some(gpu) = common::gpu() else { return };
    // A 400×60 strip at the bottom of a 400×200 output. Its last row is the output edge.
    let u = frame_uniforms(
        &params(1.0),
        &AudioFrame::default(),
        0.0,
        [0.0, 140.0],
        [W as f32, H as f32],
    );
    let image = render_offscreen(&gpu, "glow", W, 60, &u).unwrap();
    assert!(image.get_pixel(W / 2, 59)[3] > 200);
    assert_eq!(image.get_pixel(W / 2, 0)[3], 0);
}

#[test]
fn bad_user_file_is_reported_and_skipped() {
    let Some(gpu) = common::gpu() else { return };
    let dir = std::env::temp_dir().join(format!("penumbra-render-effects-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("good.wgsl"),
        "fn effect(px: vec2<f32>) -> vec4<f32> {\n  return vec4<f32>(p.color_a.rgb, 1.0);\n}\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("broken.wgsl"),
        "fn effect(px: vec2<f32>) -> vec4<f32> {\n  let x = 1.0\n  return vec4<f32>(x);\n}\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("glow.wgsl"),
        "fn effect(px: vec2<f32>) -> vec4<f32> { return vec4<f32>(1.0); }\n",
    )
    .unwrap();
    std::fs::write(dir.join("notes.txt"), "not an effect").unwrap();

    let (registry, failed) = EffectRegistry::with_user_dir(&gpu, &dir).unwrap();
    std::fs::remove_dir_all(&dir).unwrap();

    let names: Vec<&str> = registry.names().collect();
    assert_eq!(names, ["breathe", "glow", "good", "spectrum"]);
    assert_eq!(failed.len(), 2, "{failed:?}");
    let (name, err) = &failed[0];
    assert_eq!(name, "broken");
    match err {
        RenderError::Shader { file, line, .. } => {
            assert_eq!(file, "broken.wgsl");
            assert_eq!(*line, 3, "{err}");
        }
        other => panic!("unexpected {other}"),
    }
    assert!(matches!(failed[1].1, RenderError::Shadowed { .. }));

    let image = registry
        .render_offscreen(&gpu, "good", 8, 8, &uniforms(1.0))
        .unwrap();
    assert_eq!(image.get_pixel(4, 4)[3], 255);
}

#[test]
fn user_file_without_effect_is_reported_at_its_start() {
    let Some(gpu) = common::gpu() else { return };
    let mut registry = EffectRegistry::new(&gpu).unwrap();
    let err = registry
        .load_user(&gpu, "plain", "fn other() -> f32 {\n  return 1.0;\n}\n")
        .unwrap_err();
    assert_eq!(
        err.to_string(),
        "plain.wgsl:1:1: missing fn effect(px: vec2<f32>) -> vec4<f32>"
    );
    assert!(!registry.contains("plain"));
}

#[test]
fn reflected_uniform_size_is_240() {
    let Some(gpu) = common::gpu() else { return };
    let registry = EffectRegistry::new(&gpu).unwrap();
    for name in ["glow", "spectrum", "breathe"] {
        assert_eq!(registry.uniform_size(name), Some(240), "{name}");
    }
}

#[test]
fn unknown_effect_is_an_error() {
    let Some(gpu) = common::gpu() else { return };
    let err = render_offscreen(&gpu, "nope", 4, 4, &uniforms(1.0)).unwrap_err();
    assert!(matches!(err, RenderError::UnknownEffect(_)));
}
