//! A window surface that draws effects.

use std::sync::Arc;

use penumbra_core::EffectUniforms;

use crate::pipeline::{self, EffectBinding, EffectPipelines};
use crate::{EffectRegistry, Gpu, RenderError};

/// Picks the surface alpha mode.
///
/// `PreMultiplied` wins, then `PostMultiplied`. The flag is true when the shader must turn its
/// premultiplied output into straight alpha.
pub fn choose_alpha_mode(
    modes: &[wgpu::CompositeAlphaMode],
) -> Result<(wgpu::CompositeAlphaMode, bool), RenderError> {
    if modes.contains(&wgpu::CompositeAlphaMode::PreMultiplied) {
        Ok((wgpu::CompositeAlphaMode::PreMultiplied, false))
    } else if modes.contains(&wgpu::CompositeAlphaMode::PostMultiplied) {
        Ok((wgpu::CompositeAlphaMode::PostMultiplied, true))
    } else {
        Err(RenderError::NoAlpha)
    }
}

/// Picks the surface format. sRGB formats win so that linear shader output encodes correctly.
fn choose_format(formats: &[wgpu::TextureFormat]) -> Result<wgpu::TextureFormat, RenderError> {
    formats
        .iter()
        .copied()
        .find(wgpu::TextureFormat::is_srgb)
        .or_else(|| formats.first().copied())
        .ok_or(RenderError::NoFormat)
}

/// One overlay strip: a `wgpu::Surface` and its own uniform buffer.
#[derive(Debug)]
pub struct EffectTarget {
    gpu: Arc<Gpu>,
    registry: Arc<EffectRegistry>,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    view_format: wgpu::TextureFormat,
    pipelines: EffectPipelines,
    binding: EffectBinding,
}

impl EffectTarget {
    /// Configures `surface` at `width`×`height` physical px.
    pub fn new(
        gpu: Arc<Gpu>,
        registry: Arc<EffectRegistry>,
        surface: wgpu::Surface<'static>,
        width: u32,
        height: u32,
    ) -> Result<Self, RenderError> {
        gpu.check_size(width, height)?;
        let caps = surface.get_capabilities(&gpu.adapter);
        let (alpha_mode, unpremultiply) = choose_alpha_mode(&caps.alpha_modes)?;
        let format = choose_format(&caps.formats)?;
        let view_format = format.add_srgb_suffix();
        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            color_space: wgpu::SurfaceColorSpace::Auto,
            width,
            height,
            present_mode: wgpu::PresentMode::Fifo,
            desired_maximum_frame_latency: 2,
            alpha_mode,
            view_formats: if view_format == format {
                Vec::new()
            } else {
                vec![view_format]
            },
        };
        surface.configure(&gpu.device, &config);
        let pipelines = EffectPipelines::new(&gpu, view_format, unpremultiply);
        let binding = pipelines.binding(&gpu);
        Ok(Self {
            gpu,
            registry,
            surface,
            config,
            view_format,
            pipelines,
            binding,
        })
    }

    /// Returns the chosen alpha mode.
    pub fn alpha_mode(&self) -> wgpu::CompositeAlphaMode {
        self.config.alpha_mode
    }

    /// Returns the size in physical px.
    pub fn size(&self) -> (u32, u32) {
        (self.config.width, self.config.height)
    }

    /// Changes the size. A size of 0 or above the device limit is an error.
    pub fn resize(&mut self, width: u32, height: u32) -> Result<(), RenderError> {
        self.gpu.check_size(width, height)?;
        self.config.width = width;
        self.config.height = height;
        self.surface.configure(&self.gpu.device, &self.config);
        Ok(())
    }

    /// Replaces the registry, for example after the effects directory changed.
    pub fn set_registry(&mut self, registry: Arc<EffectRegistry>) {
        self.registry = registry;
        self.pipelines.clear();
    }

    /// Draws one frame of `effect` and presents it.
    ///
    /// A timed-out or occluded surface skips the frame. An outdated surface is configured again
    /// and drawn once more.
    pub fn render(&mut self, effect: &str, u: &EffectUniforms) -> Result<(), RenderError> {
        for _ in 0..2 {
            let frame = match self.surface.get_current_texture() {
                wgpu::CurrentSurfaceTexture::Success(frame)
                | wgpu::CurrentSurfaceTexture::Suboptimal(frame) => frame,
                wgpu::CurrentSurfaceTexture::Timeout | wgpu::CurrentSurfaceTexture::Occluded => {
                    return Ok(());
                }
                wgpu::CurrentSurfaceTexture::Outdated => {
                    self.surface.configure(&self.gpu.device, &self.config);
                    continue;
                }
                wgpu::CurrentSurfaceTexture::Lost => {
                    return Err(RenderError::Surface("the surface is lost".to_owned()));
                }
                wgpu::CurrentSurfaceTexture::Validation => {
                    return Err(RenderError::Surface("validation error".to_owned()));
                }
            };
            let view = frame.texture.create_view(&wgpu::TextureViewDescriptor {
                format: Some(self.view_format),
                ..Default::default()
            });
            let encoder = pipeline::draw_effect(
                &self.gpu,
                &mut self.pipelines,
                &self.registry,
                &self.binding,
                &view,
                effect,
                u,
            )?;
            self.gpu.queue.submit([encoder.finish()]);
            self.gpu.queue.present(frame);
            return Ok(());
        }
        Err(RenderError::Surface(
            "the surface stays outdated".to_owned(),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wgpu::CompositeAlphaMode as M;

    #[test]
    fn alpha_mode_prefers_premultiplied() {
        assert_eq!(
            choose_alpha_mode(&[M::Opaque, M::PostMultiplied, M::PreMultiplied]).unwrap(),
            (M::PreMultiplied, false)
        );
        assert_eq!(
            choose_alpha_mode(&[M::Opaque, M::PostMultiplied]).unwrap(),
            (M::PostMultiplied, true)
        );
        assert!(matches!(
            choose_alpha_mode(&[M::Opaque, M::Inherit]),
            Err(RenderError::NoAlpha)
        ));
    }

    #[test]
    fn format_prefers_srgb() {
        use wgpu::TextureFormat as F;
        assert_eq!(
            choose_format(&[F::Bgra8Unorm, F::Bgra8UnormSrgb]).unwrap(),
            F::Bgra8UnormSrgb
        );
        assert_eq!(choose_format(&[F::Rgba8Unorm]).unwrap(), F::Rgba8Unorm);
        assert!(choose_format(&[]).is_err());
    }
}
