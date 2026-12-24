//! Text over the cover, drawn with glyphon: the `poster` title, the caption and the idle message.

use glyphon::cosmic_text::Align;
use glyphon::{
    Attrs, Buffer, Cache, Color, Family, FontSystem, Metrics, Resolution, Shaping, SwashCache,
    TextArea, TextAtlas, TextBounds, TextRenderer, Viewport, Weight, Wrap,
};

use crate::{Gpu, RenderError};

/// Where a text block goes, in target px.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct TitleBox {
    pub(crate) left: f32,
    pub(crate) top: f32,
    pub(crate) width: f32,
    pub(crate) height: f32,
}

/// One block of text to lay out.
#[derive(Debug, Clone, Copy)]
pub(crate) struct TextBlock<'a> {
    pub(crate) text: &'a str,
    pub(crate) area: TitleBox,
    /// The font size in px.
    pub(crate) size: f32,
    pub(crate) bold: bool,
    /// Wraps the text over several lines. Otherwise the area clips one line.
    pub(crate) wrap: bool,
    pub(crate) centered: bool,
    pub(crate) color: [u8; 3],
}

/// The shaping inputs of a buffer. Equal keys skip shaping.
#[derive(Debug, Clone, PartialEq)]
struct ShapeKey {
    text: String,
    size: u32,
    width: u32,
    height: u32,
    bold: bool,
    wrap: bool,
    centered: bool,
}

impl ShapeKey {
    fn of(block: &TextBlock<'_>) -> Self {
        Self {
            text: block.text.to_owned(),
            size: block.size.to_bits(),
            width: block.area.width.to_bits(),
            height: block.area.height.to_bits(),
            bold: block.bold,
            wrap: block.wrap,
            centered: block.centered,
        }
    }
}

/// A glyphon text layer. It loads the system fonts once and keeps one buffer per block.
pub(crate) struct TextLayer {
    font_system: FontSystem,
    swash: SwashCache,
    viewport: Viewport,
    atlas: TextAtlas,
    renderer: TextRenderer,
    buffers: Vec<(Buffer, Option<ShapeKey>)>,
}

impl std::fmt::Debug for TextLayer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TextLayer").finish_non_exhaustive()
    }
}

impl TextLayer {
    pub(crate) fn new(gpu: &Gpu, format: wgpu::TextureFormat) -> Self {
        let font_system = FontSystem::new();
        let cache = Cache::new(&gpu.device);
        let viewport = Viewport::new(&gpu.device, &cache);
        let mut atlas = TextAtlas::new(&gpu.device, &gpu.queue, &cache, format);
        let renderer = TextRenderer::new(
            &mut atlas,
            &gpu.device,
            wgpu::MultisampleState::default(),
            None,
        );
        Self {
            font_system,
            swash: SwashCache::new(),
            viewport,
            atlas,
            renderer,
            buffers: Vec::new(),
        }
    }

    fn shape(&mut self, index: usize, block: &TextBlock<'_>) {
        while self.buffers.len() <= index {
            let buffer = Buffer::new(&mut self.font_system, Metrics::new(32.0, 38.0));
            self.buffers.push((buffer, None));
        }
        let key = ShapeKey::of(block);
        let (buffer, shaped) = &mut self.buffers[index];
        if shaped.as_ref() == Some(&key) {
            return;
        }
        buffer.set_metrics(Metrics::new(block.size, block.size * 1.1));
        buffer.set_wrap(if block.wrap {
            Wrap::WordOrGlyph
        } else {
            Wrap::None
        });
        buffer.set_size(Some(block.area.width), Some(block.area.height));
        let weight = if block.bold {
            Weight::BOLD
        } else {
            Weight::NORMAL
        };
        buffer.set_text(
            block.text,
            &Attrs::new().family(Family::SansSerif).weight(weight),
            Shaping::Advanced,
            block.centered.then_some(Align::Center),
        );
        buffer.shape_until_scroll(&mut self.font_system, false);
        *shaped = Some(key);
    }

    /// Lays out `blocks` and uploads the glyphs. Empty blocks draw nothing.
    pub(crate) fn prepare(
        &mut self,
        gpu: &Gpu,
        target: (u32, u32),
        blocks: &[TextBlock<'_>],
    ) -> Result<(), RenderError> {
        let blocks: Vec<&TextBlock<'_>> = blocks
            .iter()
            .filter(|b| !b.text.trim().is_empty())
            .collect();
        for (index, block) in blocks.iter().enumerate() {
            self.shape(index, block);
        }
        self.viewport.update(
            &gpu.queue,
            Resolution {
                width: target.0,
                height: target.1,
            },
        );
        let areas = blocks
            .iter()
            .zip(&self.buffers)
            .map(|(block, (buffer, _))| {
                let a = block.area;
                let [r, g, b] = block.color;
                TextArea {
                    buffer,
                    left: a.left,
                    top: a.top,
                    scale: 1.0,
                    bounds: TextBounds {
                        left: a.left as i32,
                        top: a.top as i32,
                        right: (a.left + a.width) as i32,
                        bottom: (a.top + a.height) as i32,
                    },
                    default_color: Color::rgb(r, g, b),
                    custom_glyphs: &[],
                }
            });
        self.renderer
            .prepare(
                &gpu.device,
                &gpu.queue,
                &mut self.font_system,
                &mut self.atlas,
                &self.viewport,
                areas,
                &mut self.swash,
            )
            .map_err(|err| RenderError::Text(err.to_string()))
    }

    pub(crate) fn render(&self, pass: &mut wgpu::RenderPass<'_>) -> Result<(), RenderError> {
        self.renderer
            .render(&self.atlas, &self.viewport, pass)
            .map_err(|err| RenderError::Text(err.to_string()))
    }

    pub(crate) fn trim(&mut self) {
        self.atlas.trim();
    }
}
