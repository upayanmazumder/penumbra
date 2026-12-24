//! Cover art styles for the cover viewer and the lock screen.
//!
//! Each style draws the art in a centered square box at 92 % of the short side of the target.

mod art;
mod shaders;
mod text;

use std::collections::HashMap;

use bytemuck::{Pod, Zeroable};
pub use penumbra_core::config::CoverStyle;

use crate::pipeline::{self, OFFSCREEN_FORMAT};
use crate::{Gpu, RenderError};
pub use art::ASCII_RAMP;
use art::ArtTexture;
use shaders::{bind_group, bind_group_layout, create_pipeline};
use text::{TextLayer, TitleBox};

/// Every cover style in config order.
pub const COVER_STYLES: [CoverStyle; 5] = [
    CoverStyle::Original,
    CoverStyle::Dots,
    CoverStyle::Ascii,
    CoverStyle::Poster,
    CoverStyle::Mosaic,
];

/// The share of the short side that the art box fills.
pub const BOX_SHARE: f32 = 0.92;

/// Returns the config name of a style.
pub fn style_name(style: CoverStyle) -> &'static str {
    match style {
        CoverStyle::Original => "original",
        CoverStyle::Dots => "dots",
        CoverStyle::Ascii => "ascii",
        CoverStyle::Poster => "poster",
        CoverStyle::Mosaic => "mosaic",
    }
}

/// Time and beat for one cover frame.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct CoverFrame {
    /// Seconds since the viewer started.
    pub time: f32,
    /// `0..1`.
    pub beat: f32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
struct CoverUniforms {
    resolution: [f32; 2],
    box_origin: [f32; 2],
    box_size: [f32; 2],
    image_size: [f32; 2],
    time: f32,
    beat: f32,
    mip_count: f32,
    pad: f32,
}

/// Returns the art box `(origin, size)` in target px for art of `image` size.
pub fn art_box(target: (u32, u32), image: (u32, u32)) -> ([f32; 2], [f32; 2]) {
    let (tw, th) = (target.0 as f32, target.1 as f32);
    let side = BOX_SHARE * tw.min(th);
    let (iw, ih) = (image.0.max(1) as f32, image.1.max(1) as f32);
    let size = if iw >= ih {
        [side, side * ih / iw]
    } else {
        [side * iw / ih, side]
    };
    ([(tw - size[0]) * 0.5, (th - size[1]) * 0.5], size)
}

/// Draws cover art in one of the five styles into textures of one format.
#[derive(Debug)]
pub struct CoverRenderer {
    format: wgpu::TextureFormat,
    layout: wgpu::BindGroupLayout,
    pipeline_layout: wgpu::PipelineLayout,
    pipelines: HashMap<CoverStyle, wgpu::RenderPipeline>,
    sampler: wgpu::Sampler,
    glyphs: wgpu::TextureView,
    uniforms: wgpu::Buffer,
    art: ArtTexture,
    bind_group: wgpu::BindGroup,
    title: String,
    text: Option<TextLayer>,
}

impl CoverRenderer {
    /// Makes a renderer for targets of `format`. The art starts as one dark pixel.
    pub fn new(gpu: &Gpu, format: wgpu::TextureFormat) -> Result<Self, RenderError> {
        let layout = bind_group_layout(gpu);
        let pipeline_layout = gpu
            .device
            .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("penumbra cover"),
                bind_group_layouts: &[Some(&layout)],
                immediate_size: 0,
            });
        let sampler = gpu.device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("penumbra cover"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..Default::default()
        });
        let uniforms = gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("penumbra cover uniforms"),
            size: std::mem::size_of::<CoverUniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let glyphs = art::glyph_atlas(gpu);
        let placeholder = image::RgbaImage::from_pixel(1, 1, image::Rgba([16, 16, 16, 255]));
        let art = ArtTexture::new(gpu, &placeholder);
        let bind_group = bind_group(gpu, &layout, &uniforms, &art, &sampler, &glyphs);
        Ok(Self {
            format,
            layout,
            pipeline_layout,
            pipelines: HashMap::new(),
            sampler,
            glyphs,
            uniforms,
            art,
            bind_group,
            title: String::new(),
            text: None,
        })
    }

    /// Returns the target format.
    pub fn format(&self) -> wgpu::TextureFormat {
        self.format
    }

    /// Replaces the art.
    pub fn set_image(&mut self, gpu: &Gpu, image: &image::RgbaImage) {
        self.art = ArtTexture::new(gpu, image);
        self.bind_group = bind_group(
            gpu,
            &self.layout,
            &self.uniforms,
            &self.art,
            &self.sampler,
            &self.glyphs,
        );
    }

    /// Sets the title that the `poster` style shows.
    pub fn set_title(&mut self, title: &str) {
        title.clone_into(&mut self.title);
    }

    /// Draws one frame into `view`, a `width`×`height` texture of this renderer's format.
    pub fn render(
        &mut self,
        gpu: &Gpu,
        view: &wgpu::TextureView,
        width: u32,
        height: u32,
        style: CoverStyle,
        frame: &CoverFrame,
    ) -> Result<(), RenderError> {
        let encoder = self.encode(gpu, view, width, height, style, frame)?;
        gpu.queue.submit([encoder.finish()]);
        Ok(())
    }

    fn encode(
        &mut self,
        gpu: &Gpu,
        view: &wgpu::TextureView,
        width: u32,
        height: u32,
        style: CoverStyle,
        frame: &CoverFrame,
    ) -> Result<wgpu::CommandEncoder, RenderError> {
        gpu.check_size(width, height)?;
        let (box_origin, box_size) = self.write_uniforms(gpu, width, height, frame);
        let with_title = style == CoverStyle::Poster && !self.title.trim().is_empty();
        if with_title {
            self.prepare_title(gpu, (width, height), box_origin, box_size)?;
        }
        let pipeline = self.pipeline(gpu, style)?;
        let mut encoder = gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("penumbra cover"),
            });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("penumbra cover"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&pipeline);
            pass.set_bind_group(0, &self.bind_group, &[]);
            pass.draw(0..3, 0..1);
            if with_title && let Some(layer) = &self.text {
                layer.render(&mut pass)?;
            }
        }
        if let Some(layer) = &mut self.text {
            layer.trim();
        }
        Ok(encoder)
    }

    fn write_uniforms(
        &self,
        gpu: &Gpu,
        width: u32,
        height: u32,
        frame: &CoverFrame,
    ) -> ([f32; 2], [f32; 2]) {
        let (box_origin, box_size) = art_box((width, height), self.art.size);
        let u = CoverUniforms {
            resolution: [width as f32, height as f32],
            box_origin,
            box_size,
            image_size: [self.art.size.0 as f32, self.art.size.1 as f32],
            time: frame.time,
            beat: frame.beat.clamp(0.0, 1.0),
            mip_count: self.art.mip_count as f32,
            pad: 0.0,
        };
        gpu.queue
            .write_buffer(&self.uniforms, 0, bytemuck::bytes_of(&u));
        (box_origin, box_size)
    }

    /// Lays out the title over the bottom of the art box.
    fn prepare_title(
        &mut self,
        gpu: &Gpu,
        target: (u32, u32),
        box_origin: [f32; 2],
        box_size: [f32; 2],
    ) -> Result<(), RenderError> {
        let margin = box_size[0] * 0.06;
        let area = TitleBox {
            left: box_origin[0] + margin,
            top: box_origin[1] + box_size[1] * 0.62,
            width: box_size[0] - 2.0 * margin,
            height: box_size[1] * 0.38 - margin,
        };
        let format = self.format;
        let layer = self.text.get_or_insert_with(|| TextLayer::new(gpu, format));
        layer.prepare(gpu, target, &self.title, area)
    }

    fn pipeline(
        &mut self,
        gpu: &Gpu,
        style: CoverStyle,
    ) -> Result<wgpu::RenderPipeline, RenderError> {
        if let Some(pipeline) = self.pipelines.get(&style) {
            return Ok(pipeline.clone());
        }
        let pipeline = create_pipeline(gpu, &self.pipeline_layout, self.format, style)?;
        self.pipelines.insert(style, pipeline.clone());
        Ok(pipeline)
    }
}

/// Renders `image` in `style` into a `width`×`height` sRGB image.
pub fn render_cover_offscreen(
    gpu: &Gpu,
    image: &image::RgbaImage,
    title: &str,
    style: CoverStyle,
    width: u32,
    height: u32,
    frame: &CoverFrame,
) -> Result<image::RgbaImage, RenderError> {
    gpu.check_size(width, height)?;
    let mut renderer = CoverRenderer::new(gpu, OFFSCREEN_FORMAT)?;
    renderer.set_image(gpu, image);
    renderer.set_title(title);
    let texture = pipeline::offscreen_texture(gpu, width, height);
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    let encoder = renderer.encode(gpu, &view, width, height, style, frame)?;
    pipeline::read_back(gpu, encoder, &texture)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_style_validates() {
        for style in COVER_STYLES {
            shaders::validate_style(style).unwrap_or_else(|err| panic!("{err}"));
        }
    }

    #[test]
    fn art_box_is_92_percent_of_short_side() {
        let (origin, size) = art_box((1000, 500), (256, 256));
        assert_eq!(size, [460.0, 460.0]);
        assert_eq!(origin, [270.0, 20.0]);
        let (_, size) = art_box((500, 1000), (200, 100));
        assert_eq!(size, [460.0, 230.0]);
    }
}
