//! Rendering into memory for tests and previews.

use penumbra_core::EffectUniforms;

use crate::pipeline::{self, EffectPipelines, OFFSCREEN_FORMAT};
use crate::{EffectRegistry, Gpu, RenderError};

/// Renders the built-in `effect` once into a `width`×`height` image.
///
/// The image is sRGB with straight alpha, ready to save as PNG. Use
/// [`EffectRegistry::render_offscreen`] for user effects.
pub fn render_offscreen(
    gpu: &Gpu,
    effect: &str,
    width: u32,
    height: u32,
    u: &EffectUniforms,
) -> Result<image::RgbaImage, RenderError> {
    EffectRegistry::new(gpu)?.render_offscreen(gpu, effect, width, height, u)
}

impl EffectRegistry {
    /// Renders any effect of this registry once into a `width`×`height` image.
    ///
    /// The image is sRGB with straight alpha.
    pub fn render_offscreen(
        &self,
        gpu: &Gpu,
        effect: &str,
        width: u32,
        height: u32,
        u: &EffectUniforms,
    ) -> Result<image::RgbaImage, RenderError> {
        gpu.check_size(width, height)?;
        let mut pipelines = EffectPipelines::new(gpu, OFFSCREEN_FORMAT, true);
        let binding = pipelines.binding(gpu);
        let texture = pipeline::offscreen_texture(gpu, width, height);
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let encoder = pipeline::draw_effect(gpu, &mut pipelines, self, &binding, &view, effect, u)?;
        pipeline::read_back(gpu, encoder, &texture)
    }
}
