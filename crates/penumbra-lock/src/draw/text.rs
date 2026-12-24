//! Text lines drawn with glyphon.

use glyphon::cosmic_text::Align;
use glyphon::{
    Attrs, Buffer, Cache, Color, Family, FontSystem, Metrics, Resolution, Shaping, SwashCache,
    TextArea, TextAtlas, TextBounds, TextRenderer, Viewport, Weight, Wrap,
};
use penumbra_render::{Gpu, wgpu};

use crate::layout::Rect;

/// One centered line of text.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Label {
    pub(crate) text: String,
    pub(crate) rect: Rect,
    pub(crate) size: f32,
    pub(crate) bold: bool,
    /// sRGB with alpha.
    pub(crate) color: [u8; 4],
}

struct Slot {
    buffer: Buffer,
    shaped: Option<(String, u32, u32, bool)>,
}

/// A glyphon layer for many labels. It loads the system fonts once.
pub(crate) struct TextLayer {
    font_system: FontSystem,
    swash: SwashCache,
    viewport: Viewport,
    atlas: TextAtlas,
    renderer: TextRenderer,
    slots: Vec<Slot>,
}

impl std::fmt::Debug for TextLayer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TextLayer").finish_non_exhaustive()
    }
}

impl TextLayer {
    pub(crate) fn new(gpu: &Gpu, format: wgpu::TextureFormat, font_system: FontSystem) -> Self {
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
            slots: Vec::new(),
        }
    }

    /// Shapes the labels and uploads their glyphs.
    pub(crate) fn prepare(
        &mut self,
        gpu: &Gpu,
        target: (u32, u32),
        labels: &[Label],
    ) -> Result<(), glyphon::PrepareError> {
        while self.slots.len() < labels.len() {
            let buffer = Buffer::new(&mut self.font_system, Metrics::new(16.0, 20.0));
            self.slots.push(Slot {
                buffer,
                shaped: None,
            });
        }
        for (slot, label) in self.slots.iter_mut().zip(labels) {
            shape(&mut self.font_system, slot, label);
        }
        self.viewport.update(
            &gpu.queue,
            Resolution {
                width: target.0,
                height: target.1,
            },
        );
        let areas = self.slots.iter().zip(labels).map(|(slot, label)| {
            let line = label.size.max(1.0) * 1.25;
            let top = label.rect.y + (label.rect.h - line) * 0.5;
            let [r, g, b, a] = label.color;
            TextArea {
                buffer: &slot.buffer,
                left: label.rect.x,
                top,
                scale: 1.0,
                bounds: TextBounds {
                    left: label.rect.x as i32,
                    top: label.rect.y as i32,
                    right: (label.rect.x + label.rect.w) as i32,
                    bottom: (label.rect.y + label.rect.h) as i32,
                },
                default_color: Color::rgba(r, g, b, a),
                custom_glyphs: &[],
            }
        });
        self.renderer.prepare(
            &gpu.device,
            &gpu.queue,
            &mut self.font_system,
            &mut self.atlas,
            &self.viewport,
            areas,
            &mut self.swash,
        )
    }

    pub(crate) fn render(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
    ) -> Result<(), glyphon::RenderError> {
        self.renderer.render(&self.atlas, &self.viewport, pass)
    }

    pub(crate) fn trim(&mut self) {
        self.atlas.trim();
    }
}

fn shape(font_system: &mut FontSystem, slot: &mut Slot, label: &Label) {
    let key = (
        label.text.clone(),
        label.size.to_bits(),
        label.rect.w.to_bits(),
        label.bold,
    );
    if slot.shaped.as_ref() == Some(&key) {
        return;
    }
    let weight = if label.bold {
        Weight::BOLD
    } else {
        Weight::NORMAL
    };
    let size = label.size.max(1.0);
    slot.buffer.set_metrics(Metrics::new(size, size * 1.25));
    slot.buffer.set_wrap(Wrap::None);
    slot.buffer.set_size(Some(label.rect.w), Some(label.rect.h));
    slot.buffer.set_text(
        &label.text,
        &Attrs::new().family(Family::SansSerif).weight(weight),
        Shaping::Advanced,
        Some(Align::Center),
    );
    slot.buffer.shape_until_scroll(font_system, false);
    slot.shaped = Some(key);
}
