//! What every backend shares: the GPU, the effects, the shared state and the settings.

use std::sync::Arc;
use std::time::Instant;

use penumbra_core::{AudioFrame, EffectUniforms};
use penumbra_render::{EffectRegistry, Gpu, RenderParams, frame_uniforms};
use tokio::sync::mpsc::UnboundedSender;

use crate::strip::{self, Rect};
use crate::{OutputInfo, OverlayConfig, OverlayEvent, OverlayShared};

/// The effect that draws when the configured one is unknown.
const FALLBACK_EFFECT: &str = "glow";

#[derive(Debug, Clone)]
pub(crate) struct Context {
    pub(crate) gpu: Arc<Gpu>,
    pub(crate) registry: Arc<EffectRegistry>,
    shared: Arc<OverlayShared>,
    events: UnboundedSender<OverlayEvent>,
    start: Instant,
    pub(crate) config: OverlayConfig,
}

/// The inputs of one frame, read once and used for every strip.
#[derive(Debug)]
pub(crate) struct Frame {
    pub(crate) params: Arc<RenderParams>,
    audio: Arc<AudioFrame>,
    time: f32,
}

impl Frame {
    /// True when this frame draws anything. See [`strip::is_visible`].
    pub(crate) fn visible(&self) -> bool {
        strip::is_visible(&self.params)
    }

    /// The strip depth in logical px.
    pub(crate) fn band(&self) -> u32 {
        strip::band(&self.params.glow)
    }

    /// Builds the uniforms of one strip.
    ///
    /// `strip` and `output` are in physical px. Config lengths are logical px, so `scale` turns
    /// them into physical px.
    pub(crate) fn uniforms(&self, strip: Rect, output: (u32, u32), scale: f64) -> EffectUniforms {
        let mut u = frame_uniforms(
            &self.params,
            &self.audio,
            self.time,
            [strip.x as f32, strip.y as f32],
            [output.0 as f32, output.1 as f32],
        );
        let scale = scale as f32;
        u.thickness *= scale;
        u.spread *= scale;
        u.corner_radius *= scale;
        u
    }
}

impl Context {
    pub(crate) fn new(
        gpu: Arc<Gpu>,
        registry: Arc<EffectRegistry>,
        shared: Arc<OverlayShared>,
        events: UnboundedSender<OverlayEvent>,
    ) -> Self {
        Self {
            gpu,
            registry,
            shared,
            events,
            start: Instant::now(),
            config: OverlayConfig::default(),
        }
    }

    /// Reads the latest params and audio.
    pub(crate) fn frame(&self) -> Frame {
        Frame {
            params: self.shared.params.load_full(),
            audio: self.shared.audio.load_full(),
            time: self.start.elapsed().as_secs_f32(),
        }
    }

    /// The effect to draw.
    pub(crate) fn effect(&self) -> &str {
        if self.registry.contains(&self.config.effect) {
            &self.config.effect
        } else {
            FALLBACK_EFFECT
        }
    }

    pub(crate) fn is_lit(&self, name: &str) -> bool {
        strip::is_lit(&self.config.outputs, name)
    }

    /// Reports the outputs. A closed receiver is not an error.
    pub(crate) fn emit_outputs(&self, outputs: Vec<OutputInfo>) {
        let _ = self.events.send(OverlayEvent::Outputs(outputs));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uniforms_scale_config_lengths() {
        let frame = Frame {
            params: Arc::new(RenderParams::default()),
            audio: Arc::new(AudioFrame::default()),
            time: 1.0,
        };
        let strip = Rect {
            x: 0,
            y: 81,
            width: 81,
            height: 918,
        };
        let u = frame.uniforms(strip, (1920, 1080), 1.5);
        assert_eq!(u.origin, [0.0, 81.0]);
        assert_eq!(u.resolution, [1920.0, 1080.0]);
        assert_eq!(u.thickness, 9.0);
        assert_eq!(u.spread, 72.0);
        assert_eq!(u.corner_radius, 18.0);
        assert!(frame.visible());
        assert_eq!(frame.band(), 54);
    }
}
