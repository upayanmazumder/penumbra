//! Large title text for the `poster` style, drawn with glyphon.

use glyphon::{
    Attrs, Buffer, Cache, Color, Family, FontSystem, Metrics, Resolution, Shaping, SwashCache,
    TextArea, TextAtlas, TextBounds, TextRenderer, Viewport, Weight, Wrap,
};

use crate::{Gpu, RenderError};

/// Where the title goes, in target px.
#[derive(Debug, Clone, Copy)]
pub(crate) struct TitleBox {
    pub(crate) left: f32,
    pub(crate) top: f32,
    pub(crate) width: f32,
    pub(crate) height: f32,
}

/// A glyphon text layer. It loads the system fonts once.
pub(crate) struct TextLayer {
    font_system: FontSystem,
    swash: SwashCache,
    viewport: Viewport,
    atlas: TextAtlas,
    renderer: TextRenderer,
    buffer: Buffer,
    shaped: Option<(String, u32, u32)>,
}

impl std::fmt::Debug for TextLayer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TextLayer").finish_non_exhaustive()
    }
}

impl TextLayer {
    pub(crate) fn new(gpu: &Gpu, format: wgpu::TextureFormat) -> Self {
        let mut font_system = FontSystem::new();
        let cache = Cache::new(&gpu.device);
        let viewport = Viewport::new(&gpu.device, &cache);
        let mut atlas = TextAtlas::new(&gpu.device, &gpu.queue, &cache, format);
        let renderer = TextRenderer::new(
            &mut atlas,
            &gpu.device,
            wgpu::MultisampleState::default(),
            None,
        );
        let buffer = Buffer::new(&mut font_system, Metrics::new(32.0, 38.0));
        Self {
            font_system,
            swash: SwashCache::new(),
            viewport,
            atlas,
            renderer,
            buffer,
            shaped: None,
        }
    }

    /// Lays out `title` in `area` and uploads the glyphs.
    pub(crate) fn prepare(
        &mut self,
        gpu: &Gpu,
        target: (u32, u32),
        title: &str,
        area: TitleBox,
    ) -> Result<(), RenderError> {
        let size = (area.height / 3.0).max(8.0);
        let key = (title.to_owned(), size.to_bits(), area.width.to_bits());
        if self.shaped.as_ref() != Some(&key) {
            self.buffer.set_metrics(Metrics::new(size, size * 1.1));
            self.buffer.set_wrap(Wrap::WordOrGlyph);
            self.buffer.set_size(Some(area.width), Some(area.height));
            self.buffer.set_text(
                title,
                &Attrs::new().family(Family::SansSerif).weight(Weight::BOLD),
                Shaping::Advanced,
                None,
            );
            self.buffer.shape_until_scroll(&mut self.font_system, false);
            self.shaped = Some(key);
        }
        self.viewport.update(
            &gpu.queue,
            Resolution {
                width: target.0,
                height: target.1,
            },
        );
        let bounds = TextBounds {
            left: area.left as i32,
            top: area.top as i32,
            right: (area.left + area.width) as i32,
            bottom: (area.top + area.height) as i32,
        };
        self.renderer
            .prepare(
                &gpu.device,
                &gpu.queue,
                &mut self.font_system,
                &mut self.atlas,
                &self.viewport,
                [TextArea {
                    buffer: &self.buffer,
                    left: area.left,
                    top: area.top,
                    scale: 1.0,
                    bounds,
                    default_color: Color::rgb(255, 255, 255),
                    custom_glyphs: &[],
                }],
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
