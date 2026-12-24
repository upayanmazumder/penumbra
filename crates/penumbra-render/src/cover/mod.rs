//! Cover art styles for the cover viewer and the lock screen.
//!
//! Each style draws the art in a centered square box at 92 % of the short side of the target.
//! The idle scene paints the palette while nothing plays. A caption can show the title and the
//! artist at the bottom left of every scene.

mod art;
mod overlay;
mod shaders;
mod text;

use std::collections::HashMap;

use bytemuck::{Pod, Zeroable};
pub use penumbra_core::config::CoverStyle;
use penumbra_core::{Palette, Rgb};

use crate::pipeline::{self, OFFSCREEN_FORMAT};
use crate::{Gpu, RenderError};
pub use art::ASCII_RAMP;
use art::ArtTexture;
use shaders::{bind_group, bind_group_layout, create_pipeline};
use text::{TextBlock, TextLayer};

/// The texture format of [`CoverRenderer::offscreen`]: sRGB-encoded RGBA8.
pub const IMAGE_FORMAT: wgpu::TextureFormat = OFFSCREEN_FORMAT;

/// What a cover frame shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CoverScene {
    /// The art in a style.
    Art(CoverStyle),
    /// The palette gradient and the idle message, for when nothing plays.
    Idle,
}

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
    primary: [f32; 4],
    secondary: [f32; 4],
}

fn linear(rgb: Rgb) -> [f32; 4] {
    let [r, g, b] = rgb.to_linear();
    [r, g, b, 1.0]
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
    pipelines: HashMap<CoverScene, wgpu::RenderPipeline>,
    sampler: wgpu::Sampler,
    glyphs: wgpu::TextureView,
    uniforms: wgpu::Buffer,
    art: ArtTexture,
    bind_group: wgpu::BindGroup,
    title: String,
    caption: (String, String),
    palette: Palette,
    idle_message: String,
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
            caption: (String::new(), String::new()),
            palette: Palette::new(Rgb::new(64, 64, 64), Rgb::new(16, 16, 16)),
            idle_message: String::new(),
            text: None,
        })
    }

    /// Makes a renderer for [`IMAGE_FORMAT`] targets, for [`Self::render_image`].
    pub fn offscreen(gpu: &Gpu) -> Result<Self, RenderError> {
        Self::new(gpu, IMAGE_FORMAT)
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

    /// Sets the caption at the bottom left. Empty strings hide it.
    pub fn set_caption(&mut self, title: &str, artist: &str) {
        title.clone_into(&mut self.caption.0);
        artist.clone_into(&mut self.caption.1);
    }

    /// Sets the palette that the idle scene paints.
    pub fn set_palette(&mut self, palette: Palette) {
        self.palette = palette;
    }

    /// Sets the message in the middle of the idle scene.
    pub fn set_idle_message(&mut self, message: &str) {
        message.clone_into(&mut self.idle_message);
    }

    /// Draws one frame of `style` into `view`, a `width`×`height` texture of this renderer's
    /// format.
    pub fn render(
        &mut self,
        gpu: &Gpu,
        view: &wgpu::TextureView,
        width: u32,
        height: u32,
        style: CoverStyle,
        frame: &CoverFrame,
    ) -> Result<(), RenderError> {
        self.render_scene(gpu, view, width, height, CoverScene::Art(style), frame)
    }

    /// Draws one frame of `scene` into `view`, a `width`×`height` texture of this renderer's
    /// format.
    pub fn render_scene(
        &mut self,
        gpu: &Gpu,
        view: &wgpu::TextureView,
        width: u32,
        height: u32,
        scene: CoverScene,
        frame: &CoverFrame,
    ) -> Result<(), RenderError> {
        let encoder = self.encode(gpu, view, width, height, scene, frame)?;
        gpu.queue.submit([encoder.finish()]);
        Ok(())
    }

    /// Draws one frame of `scene` into a new `width`×`height` sRGB image.
    ///
    /// The renderer must come from [`Self::offscreen`].
    pub fn render_image(
        &mut self,
        gpu: &Gpu,
        width: u32,
        height: u32,
        scene: CoverScene,
        frame: &CoverFrame,
    ) -> Result<image::RgbaImage, RenderError> {
        if self.format != IMAGE_FORMAT {
            return Err(RenderError::Gpu(format!(
                "render_image needs a {IMAGE_FORMAT:?} renderer, not {:?}",
                self.format
            )));
        }
        gpu.check_size(width, height)?;
        let texture = pipeline::offscreen_texture(gpu, width, height);
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let encoder = self.encode(gpu, &view, width, height, scene, frame)?;
        pipeline::read_back(gpu, encoder, &texture)
    }

    fn encode(
        &mut self,
        gpu: &Gpu,
        view: &wgpu::TextureView,
        width: u32,
        height: u32,
        scene: CoverScene,
        frame: &CoverFrame,
    ) -> Result<wgpu::CommandEncoder, RenderError> {
        gpu.check_size(width, height)?;
        let (box_origin, box_size) = self.write_uniforms(gpu, width, height, frame);
        let with_text = self.prepare_text(gpu, (width, height), scene, box_origin, box_size)?;
        let pipeline = self.pipeline(gpu, scene)?;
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
            if with_text && let Some(layer) = &self.text {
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
            primary: linear(self.palette.primary),
            secondary: linear(self.palette.secondary),
        };
        gpu.queue
            .write_buffer(&self.uniforms, 0, bytemuck::bytes_of(&u));
        (box_origin, box_size)
    }

    /// Lays out the text of `scene`. Returns `false` when the scene shows no text.
    fn prepare_text(
        &mut self,
        gpu: &Gpu,
        target: (u32, u32),
        scene: CoverScene,
        box_origin: [f32; 2],
        box_size: [f32; 2],
    ) -> Result<bool, RenderError> {
        let mut blocks: Vec<TextBlock<'_>> = Vec::with_capacity(3);
        match scene {
            CoverScene::Art(CoverStyle::Poster) => {
                blocks.push(overlay::poster_title(&self.title, box_origin, box_size));
            }
            CoverScene::Art(_) => {}
            CoverScene::Idle => blocks.push(overlay::idle_message(target, &self.idle_message)),
        }
        blocks.extend(overlay::caption(target, &self.caption.0, &self.caption.1));
        blocks.retain(|b| !b.text.trim().is_empty());
        if blocks.is_empty() {
            return Ok(false);
        }
        let format = self.format;
        let layer = self.text.get_or_insert_with(|| TextLayer::new(gpu, format));
        layer.prepare(gpu, target, &blocks)?;
        Ok(true)
    }

    fn pipeline(
        &mut self,
        gpu: &Gpu,
        scene: CoverScene,
    ) -> Result<wgpu::RenderPipeline, RenderError> {
        if let Some(pipeline) = self.pipelines.get(&scene) {
            return Ok(pipeline.clone());
        }
        let pipeline = create_pipeline(gpu, &self.pipeline_layout, self.format, scene)?;
        self.pipelines.insert(scene, pipeline.clone());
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
    let mut renderer = CoverRenderer::offscreen(gpu)?;
    renderer.set_image(gpu, image);
    renderer.set_title(title);
    renderer.render_image(gpu, width, height, CoverScene::Art(style), frame)
}

#[cfg(test)]
mod tests;
