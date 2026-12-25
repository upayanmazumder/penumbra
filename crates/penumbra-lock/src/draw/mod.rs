//! Drawing one lock surface: the cover style, then shapes and text on top.

mod scene;
mod shapes;
mod text;

use std::sync::Arc;

use anyhow::Context as _;
use glyphon::FontSystem;
use penumbra_core::config::CoverStyle;
use penumbra_render::cover::{CoverFrame, CoverRenderer};
use penumbra_render::image::RgbaImage;
use penumbra_render::{Gpu, wgpu};

pub(crate) use scene::Scene;
use shapes::ShapePipeline;
use text::TextLayer;

/// The art shown when no track plays.
fn placeholder() -> RgbaImage {
    RgbaImage::from_pixel(1, 1, penumbra_render::image::Rgba([16, 16, 20, 255]))
}

/// Picks the surface format. sRGB formats win so that linear shader output encodes correctly.
fn choose_format(formats: &[wgpu::TextureFormat]) -> Option<wgpu::TextureFormat> {
    formats
        .iter()
        .copied()
        .find(wgpu::TextureFormat::is_srgb)
        .or_else(|| formats.first().copied())
}

/// Mailbox wins so that a slow output never blocks the lock. Fifo is always there.
fn choose_present_mode(modes: &[wgpu::PresentMode]) -> wgpu::PresentMode {
    if modes.contains(&wgpu::PresentMode::Mailbox) {
        wgpu::PresentMode::Mailbox
    } else {
        wgpu::PresentMode::Fifo
    }
}

fn choose_alpha(modes: &[wgpu::CompositeAlphaMode]) -> wgpu::CompositeAlphaMode {
    if modes.contains(&wgpu::CompositeAlphaMode::Opaque) {
        wgpu::CompositeAlphaMode::Opaque
    } else {
        modes
            .first()
            .copied()
            .unwrap_or(wgpu::CompositeAlphaMode::Auto)
    }
}

/// The fonts, loaded once and copied into each surface.
pub(crate) struct Fonts(FontSystem);

impl Fonts {
    pub(crate) fn load() -> Self {
        Self(FontSystem::new())
    }

    fn copy(&self) -> FontSystem {
        FontSystem::new_with_locale_and_db(self.0.locale().to_owned(), self.0.db().clone())
    }
}

/// The renderer of one lock surface.
pub(crate) struct SurfaceRenderer {
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    view_format: wgpu::TextureFormat,
    cover: CoverRenderer,
    shapes: ShapePipeline,
    text: TextLayer,
    art: Option<Arc<RgbaImage>>,
    lost: bool,
}

impl SurfaceRenderer {
    /// Configures `surface` at `size` physical px.
    pub(crate) fn new(
        gpu: &Gpu,
        fonts: &Fonts,
        surface: wgpu::Surface<'static>,
        size: (u32, u32),
    ) -> anyhow::Result<Self> {
        let caps = surface.get_capabilities(&gpu.adapter);
        let format = choose_format(&caps.formats).context("the lock surface offers no format")?;
        let view_format = format.add_srgb_suffix();
        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            color_space: wgpu::SurfaceColorSpace::Auto,
            width: size.0.max(1),
            height: size.1.max(1),
            present_mode: choose_present_mode(&caps.present_modes),
            desired_maximum_frame_latency: 2,
            alpha_mode: choose_alpha(&caps.alpha_modes),
            view_formats: if view_format == format {
                Vec::new()
            } else {
                vec![view_format]
            },
        };
        surface.configure(&gpu.device, &config);
        let mut cover = CoverRenderer::new(gpu, view_format)?;
        cover.set_image(gpu, &placeholder());
        Ok(Self {
            surface,
            config,
            view_format,
            cover,
            shapes: ShapePipeline::new(gpu, view_format),
            text: TextLayer::new(gpu, view_format, fonts.copy()),
            art: None,
            lost: false,
        })
    }

    /// True when the wgpu surface is lost. The owner must make a new renderer.
    pub(crate) fn is_lost(&self) -> bool {
        self.lost
    }

    /// Configures the surface for a new size.
    pub(crate) fn resize(&mut self, gpu: &Gpu, size: (u32, u32)) {
        if size.0 == 0 || size.1 == 0 || (size.0, size.1) == (self.config.width, self.config.height)
        {
            return;
        }
        self.config.width = size.0;
        self.config.height = size.1;
        self.surface.configure(&gpu.device, &self.config);
    }

    /// Shows `art`, or the placeholder for `None`.
    pub(crate) fn set_art(&mut self, gpu: &Gpu, art: Option<&Arc<RgbaImage>>, title: &str) {
        self.cover.set_title(title);
        let same = match (&self.art, art) {
            (Some(old), Some(new)) => Arc::ptr_eq(old, new),
            (None, None) => true,
            _ => false,
        };
        if same {
            return;
        }
        match art {
            Some(image) => self.cover.set_image(gpu, image),
            None => self.cover.set_image(gpu, &placeholder()),
        }
        self.art = art.cloned();
    }

    /// Draws one frame. `before_present` runs right before the frame commits.
    pub(crate) fn draw(
        &mut self,
        gpu: &Gpu,
        style: CoverStyle,
        frame: &CoverFrame,
        scene: &Scene<'_>,
        before_present: impl FnOnce(),
    ) -> anyhow::Result<()> {
        let Some(texture) = self.acquire(gpu)? else {
            return Ok(());
        };
        let view = texture.texture.create_view(&wgpu::TextureViewDescriptor {
            format: Some(self.view_format),
            ..Default::default()
        });
        let size = (self.config.width, self.config.height);
        self.cover
            .render(gpu, &view, size.0, size.1, style, frame)?;
        self.shapes.prepare(gpu, size, &scene::shapes(scene));
        self.text.prepare(gpu, size, &scene::labels(scene))?;
        let mut encoder = gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("penumbra-lock overlay"),
            });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("penumbra-lock overlay"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            self.shapes.render(&mut pass);
            self.text.render(&mut pass)?;
        }
        gpu.queue.submit([encoder.finish()]);
        self.text.trim();
        before_present();
        gpu.queue.present(texture);
        Ok(())
    }

    /// Returns the next texture, or `None` to skip this frame.
    fn acquire(&mut self, gpu: &Gpu) -> anyhow::Result<Option<wgpu::SurfaceTexture>> {
        match self.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(texture)
            | wgpu::CurrentSurfaceTexture::Suboptimal(texture) => Ok(Some(texture)),
            wgpu::CurrentSurfaceTexture::Timeout | wgpu::CurrentSurfaceTexture::Occluded => {
                Ok(None)
            }
            wgpu::CurrentSurfaceTexture::Outdated => {
                self.surface.configure(&gpu.device, &self.config);
                Ok(None)
            }
            wgpu::CurrentSurfaceTexture::Lost => {
                self.lost = true;
                Ok(None)
            }
            wgpu::CurrentSurfaceTexture::Validation => {
                anyhow::bail!("the lock surface reported a validation error")
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wgpu::PresentMode as P;
    use wgpu::TextureFormat as F;

    #[test]
    fn prefers_srgb_and_mailbox() {
        assert_eq!(
            choose_format(&[F::Bgra8Unorm, F::Bgra8UnormSrgb]),
            Some(F::Bgra8UnormSrgb)
        );
        assert_eq!(choose_format(&[]), None);
        assert_eq!(choose_present_mode(&[P::Fifo, P::Mailbox]), P::Mailbox);
        assert_eq!(choose_present_mode(&[P::Immediate]), P::Fifo);
    }
}
