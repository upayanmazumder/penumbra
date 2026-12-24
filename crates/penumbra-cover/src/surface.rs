//! The wgpu surface of the viewer window.

use std::sync::Arc;

use anyhow::Context;
use penumbra_render::cover::{CoverFrame, CoverRenderer, CoverScene};
use penumbra_render::{Gpu, wgpu};
use winit::event_loop::OwnedDisplayHandle;
use winit::window::Window;

/// Picks the surface format. sRGB formats win so that linear shader output encodes correctly.
fn choose_format(formats: &[wgpu::TextureFormat]) -> Option<wgpu::TextureFormat> {
    formats
        .iter()
        .copied()
        .find(wgpu::TextureFormat::is_srgb)
        .or_else(|| formats.first().copied())
}

/// Picks an opaque alpha mode when the surface has one.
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

/// The GPU, the window surface and the cover renderer.
pub(crate) struct Surface {
    gpu: Gpu,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    view_format: wgpu::TextureFormat,
    renderer: CoverRenderer,
}

impl Surface {
    pub(crate) fn new(display: OwnedDisplayHandle, window: Arc<Window>) -> anyhow::Result<Self> {
        let instance = wgpu::Instance::new(
            wgpu::InstanceDescriptor::new_with_display_handle_from_env(Box::new(display)),
        );
        let size = window.inner_size();
        let surface = instance
            .create_surface(window)
            .context("cannot create the window surface")?;
        let gpu = Gpu::with_instance(instance)?;
        let caps = surface.get_capabilities(&gpu.adapter);
        let format = choose_format(&caps.formats).context("the surface offers no format")?;
        let view_format = format.add_srgb_suffix();
        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            color_space: wgpu::SurfaceColorSpace::Auto,
            width: size.width.max(1),
            height: size.height.max(1),
            present_mode: wgpu::PresentMode::Fifo,
            desired_maximum_frame_latency: 2,
            alpha_mode: choose_alpha(&caps.alpha_modes),
            view_formats: if view_format == format {
                Vec::new()
            } else {
                vec![view_format]
            },
        };
        surface.configure(&gpu.device, &config);
        let renderer = CoverRenderer::new(&gpu, view_format)?;
        Ok(Self {
            gpu,
            surface,
            config,
            view_format,
            renderer,
        })
    }

    /// Returns the renderer and the GPU it draws with.
    pub(crate) fn renderer(&mut self) -> (&mut CoverRenderer, &Gpu) {
        (&mut self.renderer, &self.gpu)
    }

    /// Configures the surface for a new size. A zero size waits for the next one.
    pub(crate) fn resize(&mut self, width: u32, height: u32) {
        if width == 0 || height == 0 {
            return;
        }
        self.config.width = width;
        self.config.height = height;
        self.surface.configure(&self.gpu.device, &self.config);
    }

    /// Draws one frame and presents it. A timed-out or occluded surface skips the frame.
    pub(crate) fn draw(
        &mut self,
        window: &Window,
        scene: CoverScene,
        frame: &CoverFrame,
    ) -> anyhow::Result<()> {
        let texture = match self.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(texture)
            | wgpu::CurrentSurfaceTexture::Suboptimal(texture) => texture,
            wgpu::CurrentSurfaceTexture::Timeout | wgpu::CurrentSurfaceTexture::Occluded => {
                return Ok(());
            }
            wgpu::CurrentSurfaceTexture::Outdated => {
                self.surface.configure(&self.gpu.device, &self.config);
                return Ok(());
            }
            wgpu::CurrentSurfaceTexture::Lost => anyhow::bail!("the window surface is lost"),
            wgpu::CurrentSurfaceTexture::Validation => {
                anyhow::bail!("the window surface reported a validation error")
            }
        };
        let view = texture.texture.create_view(&wgpu::TextureViewDescriptor {
            format: Some(self.view_format),
            ..Default::default()
        });
        self.renderer.render_scene(
            &self.gpu,
            &view,
            self.config.width,
            self.config.height,
            scene,
            frame,
        )?;
        window.pre_present_notify();
        self.gpu.queue.present(texture);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wgpu::CompositeAlphaMode as M;
    use wgpu::TextureFormat as F;

    #[test]
    fn format_prefers_srgb() {
        assert_eq!(
            choose_format(&[F::Bgra8Unorm, F::Bgra8UnormSrgb]),
            Some(F::Bgra8UnormSrgb)
        );
        assert_eq!(choose_format(&[F::Rgba8Unorm]), Some(F::Rgba8Unorm));
        assert_eq!(choose_format(&[]), None);
    }

    #[test]
    fn alpha_prefers_opaque() {
        assert_eq!(choose_alpha(&[M::PreMultiplied, M::Opaque]), M::Opaque);
        assert_eq!(choose_alpha(&[M::PreMultiplied]), M::PreMultiplied);
        assert_eq!(choose_alpha(&[]), M::Auto);
    }
}
