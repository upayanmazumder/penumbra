//! Render parameters and the CPU side of the uniform block.

use penumbra_core::config::{GlowConfig, GlowMode, Motion};
use penumbra_core::{AudioFrame, EffectUniforms, Palette, Rgb, SPECTRUM_BANDS};

/// The period of the `breathe` motion in seconds.
pub const BREATHE_PERIOD_S: f32 = 4.0;

/// A notification flash.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Flash {
    pub color: Rgb,
    /// `0.0..=1.0`. 0 means no flash.
    pub intensity: f32,
}

/// Everything except audio and time that a glow frame needs.
#[derive(Debug, Clone, PartialEq)]
pub struct RenderParams {
    pub glow: GlowConfig,
    pub palette: Palette,
    /// `0.0..=1.0` fade.
    pub opacity: f32,
    pub flash: Flash,
}

impl Default for RenderParams {
    fn default() -> Self {
        Self {
            glow: GlowConfig::default(),
            palette: penumbra_core::config::ColorsConfig::default().fallback,
            opacity: 1.0,
            flash: Flash::default(),
        }
    }
}

/// Maps the configured motion to the `beat` uniform.
///
/// `static` gives 0. `breathe` gives `0.5 + 0.5·sin(2π·t / 4 s)`. `beat` passes the audio beat.
pub fn motion_beat(motion: Motion, audio_beat: f32, time: f32) -> f32 {
    match motion {
        Motion::Static => 0.0,
        Motion::Breathe => 0.5 + 0.5 * (std::f32::consts::TAU * time / BREATHE_PERIOD_S).sin(),
        Motion::Beat => audio_beat.clamp(0.0, 1.0),
    }
}

fn linear(color: Rgb) -> [f32; 4] {
    let [r, g, b] = color.to_linear();
    [r, g, b, 1.0]
}

/// Builds the uniform block for one strip.
///
/// `strip_origin` is the top-left of the strip in output px. `output_size` is the output size in
/// physical px.
pub fn frame_uniforms(
    params: &RenderParams,
    audio: &AudioFrame,
    time: f32,
    strip_origin: [f32; 2],
    output_size: [f32; 2],
) -> EffectUniforms {
    let glow = &params.glow;
    let intensity = params.flash.intensity.clamp(0.0, 1.0);
    let [fr, fg, fb] = params.flash.color.to_linear();
    let mut spectrum = [[0.0; 4]; 8];
    for (i, value) in audio.spectrum.iter().take(SPECTRUM_BANDS).enumerate() {
        spectrum[i / 4][i % 4] = value.clamp(0.0, 1.0);
    }
    EffectUniforms {
        resolution: output_size,
        origin: strip_origin,
        time,
        beat: motion_beat(glow.motion, audio.beat, time),
        level: audio.level.clamp(0.0, 1.0),
        opacity: params.opacity.clamp(0.0, 1.0),
        thickness: glow.thickness as f32,
        spread: glow.spread as f32,
        corner_radius: glow.corner_radius as f32,
        brightness: glow.brightness as f32,
        color_a: linear(params.palette.primary),
        color_b: linear(params.palette.secondary),
        flash: [fr * intensity, fg * intensity, fb * intensity, intensity],
        params: [
            match glow.mode {
                GlowMode::Solid => 0.0,
                GlowMode::Gradient => 1.0,
            },
            glow.gradient_speed as f32,
            0.0,
            0.0,
        ],
        spectrum,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;
    use rstest::rstest;

    #[rstest]
    #[case(Motion::Static, 0.8, 1.0, 0.0)]
    #[case(Motion::Beat, 0.8, 1.0, 0.8)]
    #[case(Motion::Breathe, 0.8, 0.0, 0.5)]
    #[case(Motion::Breathe, 0.0, 1.0, 1.0)]
    #[case(Motion::Breathe, 0.0, 3.0, 0.0)]
    fn motion_mapping(
        #[case] motion: Motion,
        #[case] audio: f32,
        #[case] time: f32,
        #[case] expected: f32,
    ) {
        let beat = motion_beat(motion, audio, time);
        assert!((beat - expected).abs() < 1e-5, "{beat} != {expected}");
    }

    #[test]
    fn uniforms_pack_spectrum_and_colors() {
        let mut audio = AudioFrame::default();
        for (i, band) in audio.spectrum.iter_mut().enumerate() {
            *band = i as f32 / 31.0;
        }
        let params = RenderParams {
            palette: Palette::new(Rgb::new(255, 0, 0), Rgb::new(0, 0, 255)),
            flash: Flash {
                color: Rgb::new(255, 255, 255),
                intensity: 0.5,
            },
            ..RenderParams::default()
        };
        let u = frame_uniforms(&params, &audio, 2.0, [0.0, 10.0], [400.0, 200.0]);
        assert_eq!(u.resolution, [400.0, 200.0]);
        assert_eq!(u.origin, [0.0, 10.0]);
        assert_eq!(u.color_a, [1.0, 0.0, 0.0, 1.0]);
        assert_eq!(u.color_b, [0.0, 0.0, 1.0, 1.0]);
        assert_eq!(u.flash, [0.5, 0.5, 0.5, 0.5]);
        assert_eq!(u.params[0], 1.0);
        assert_eq!(u.spectrum[7][3], 1.0);
        assert_eq!(u.spectrum[0][1], 1.0 / 31.0);
        assert_eq!(u.thickness, 6.0);
        assert_eq!(u.spread, 48.0);
    }

    proptest! {
        #[test]
        fn beat_stays_in_unit_range(audio in -2.0f32..2.0, time in 0.0f32..10_000.0) {
            for motion in [Motion::Static, Motion::Beat, Motion::Breathe] {
                let beat = motion_beat(motion, audio, time);
                prop_assert!((0.0..=1.0).contains(&beat));
            }
        }
    }
}
