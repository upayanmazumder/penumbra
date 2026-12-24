//! Where the parts of the lock UI go, in physical px.

/// An axis-aligned rectangle.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub(crate) struct Rect {
    pub(crate) x: f32,
    pub(crate) y: f32,
    pub(crate) w: f32,
    pub(crate) h: f32,
}

impl Rect {
    pub(crate) fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.x && x < self.x + self.w && y >= self.y && y < self.y + self.h
    }

    pub(crate) fn center(&self) -> (f32, f32) {
        (self.x + self.w * 0.5, self.y + self.h * 0.5)
    }
}

/// A media button.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Control {
    Previous,
    Back,
    PlayPause,
    Forward,
    Next,
}

/// The buttons from left to right.
pub(crate) const CONTROLS: [Control; 5] = [
    Control::Previous,
    Control::Back,
    Control::PlayPause,
    Control::Forward,
    Control::Next,
];

/// What a pointer press lands on.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Hit {
    Control(Control),
    /// The volume at the press, `0..=1`.
    Slider(f32),
}

/// What the UI shows besides the clock and the password field.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct Show {
    pub(crate) track: bool,
    pub(crate) controls: bool,
    pub(crate) slider: bool,
}

/// A text line: its box and its font size.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub(crate) struct Line {
    pub(crate) rect: Rect,
    pub(crate) size: f32,
}

/// The positions of every part.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct Layout {
    pub(crate) unit: f32,
    pub(crate) clock: Line,
    pub(crate) panel: Rect,
    pub(crate) title: Option<Line>,
    pub(crate) artist: Option<Line>,
    pub(crate) controls: Option<[Rect; 5]>,
    pub(crate) slider: Option<Rect>,
    pub(crate) field: Rect,
    pub(crate) status: Line,
}

enum Part {
    Title,
    Artist,
    Controls,
    Slider,
    Field,
    Status,
}

impl Part {
    /// The height in units.
    fn height(&self) -> f32 {
        match self {
            Part::Title => 5.5,
            Part::Artist => 4.5,
            Part::Controls => 10.0,
            Part::Slider => 5.0,
            Part::Field => 7.0,
            Part::Status => 4.5,
        }
    }
}

/// Lays out a `width`×`height` surface.
pub(crate) fn layout(width: u32, height: u32, show: Show) -> Layout {
    let (w, h) = (width as f32, height as f32);
    let unit = w.min(h) / 100.0;
    let mut parts = Vec::new();
    if show.track {
        parts.extend([Part::Title, Part::Artist]);
    }
    if show.controls {
        parts.push(Part::Controls);
    }
    if show.slider {
        parts.push(Part::Slider);
    }
    parts.extend([Part::Field, Part::Status]);
    let pad = 2.5 * unit;
    let panel_w = (w - 8.0 * unit).min(90.0 * unit);
    let left = (w - panel_w) * 0.5;
    let total: f32 = parts.iter().map(|part| part.height() * unit).sum();
    let mut top = h - 5.0 * unit - pad - total;
    let mut out = Layout {
        unit,
        clock: Line {
            rect: Rect {
                x: 0.0,
                y: 5.0 * unit,
                w,
                h: 18.0 * unit,
            },
            size: 14.0 * unit,
        },
        panel: Rect {
            x: left,
            y: top - pad,
            w: panel_w,
            h: total + 2.0 * pad,
        },
        ..Layout::default()
    };
    for part in &parts {
        let rect = Rect {
            x: left + pad,
            y: top,
            w: panel_w - 2.0 * pad,
            h: part.height() * unit,
        };
        place(&mut out, part, rect, unit);
        top += rect.h;
    }
    out
}

fn place(out: &mut Layout, part: &Part, rect: Rect, unit: f32) {
    let line = |size: f32| Line {
        rect,
        size: size * unit,
    };
    match part {
        Part::Title => out.title = Some(line(4.0)),
        Part::Artist => out.artist = Some(line(3.0)),
        Part::Controls => out.controls = Some(buttons(rect, unit)),
        Part::Slider => {
            let w = rect.w.min(60.0 * unit);
            out.slider = Some(Rect {
                x: rect.center().0 - w * 0.5,
                y: rect.y + 1.5 * unit,
                w,
                h: 2.0 * unit,
            });
        }
        Part::Field => out.field = rect,
        Part::Status => out.status = line(3.0),
    }
}

fn buttons(row: Rect, unit: f32) -> [Rect; 5] {
    let side = 8.0 * unit;
    let gap = 3.0 * unit;
    let start = row.center().0 - (5.0 * side + 4.0 * gap) * 0.5;
    let y = row.y + (row.h - side) * 0.5;
    std::array::from_fn(|i| Rect {
        x: start + i as f32 * (side + gap),
        y,
        w: side,
        h: side,
    })
}

impl Layout {
    /// Returns what a press at `(x, y)` hits.
    pub(crate) fn hit(&self, x: f32, y: f32) -> Option<Hit> {
        if let Some(buttons) = &self.controls
            && let Some(i) = buttons.iter().position(|b| b.contains(x, y))
        {
            return Some(Hit::Control(CONTROLS[i]));
        }
        let slider = self.slider?;
        let grab = Rect {
            x: slider.x - self.unit,
            y: slider.y - 1.5 * self.unit,
            w: slider.w + 2.0 * self.unit,
            h: slider.h + 3.0 * self.unit,
        };
        grab.contains(x, y)
            .then(|| Hit::Slider(self.slider_value(x)))
    }

    /// Returns the volume for a pointer at `x`. Zero without a slider.
    pub(crate) fn slider_value(&self, x: f32) -> f32 {
        self.slider
            .filter(|s| s.w > 0.0)
            .map_or(0.0, |s| ((x - s.x) / s.w).clamp(0.0, 1.0))
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    const ALL: Show = Show {
        track: true,
        controls: true,
        slider: true,
    };

    #[test]
    fn hides_controls_without_the_daemon() {
        let l = layout(1280, 720, Show::default());
        assert!(l.title.is_none() && l.controls.is_none() && l.slider.is_none());
        assert_eq!(l.hit(640.0, 600.0), None);
    }

    #[test]
    fn hits_every_button_and_the_slider() {
        let l = layout(1280, 720, ALL);
        let buttons = l.controls.unwrap();
        for (rect, control) in buttons.iter().zip(CONTROLS) {
            let (x, y) = rect.center();
            assert_eq!(l.hit(x, y), Some(Hit::Control(control)));
        }
        let slider = l.slider.unwrap();
        let (_, y) = slider.center();
        assert_eq!(
            l.hit(slider.x + slider.w * 0.25, y),
            Some(Hit::Slider(0.25))
        );
        assert_eq!(l.slider_value(slider.x - 100.0), 0.0);
        assert_eq!(l.slider_value(slider.x + slider.w + 100.0), 1.0);
    }

    proptest! {
        #[test]
        fn parts_stay_on_screen(width in 200u32..8000, height in 200u32..8000) {
            let l = layout(width, height, ALL);
            let (w, h) = (width as f32, height as f32);
            for r in [l.panel, l.field, l.status.rect, l.clock.rect, l.slider.unwrap()]
                .into_iter()
                .chain(l.controls.unwrap())
            {
                prop_assert!(r.x >= 0.0 && r.y >= 0.0 && r.x + r.w <= w + 0.01 && r.y + r.h <= h + 0.01);
            }
            prop_assert!(l.clock.rect.y + l.clock.rect.h <= l.panel.y);
        }
    }
}
