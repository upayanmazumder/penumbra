//! What one frame shows: shapes and labels built from the lock state.

use super::shapes::{Kind, Shape};
use super::text::Label;
use crate::layout::{CONTROLS, Control, Layout, Rect};

/// The state that one frame draws.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Scene<'a> {
    pub(crate) layout: &'a Layout,
    pub(crate) clock: &'a str,
    pub(crate) title: &'a str,
    pub(crate) artists: &'a str,
    pub(crate) playing: bool,
    /// `0..=1` while the slider shows.
    pub(crate) volume: f32,
    pub(crate) dots: usize,
    pub(crate) checking: bool,
    pub(crate) wrong: bool,
    pub(crate) caps_lock: bool,
}

const WHITE: [f32; 4] = [1.0, 1.0, 1.0, 0.92];
const WHITE_TEXT: [u8; 4] = [255, 255, 255, 235];
const DIM_TEXT: [u8; 4] = [255, 255, 255, 150];
const WRONG_TEXT: [u8; 4] = [255, 120, 120, 255];

fn rect(r: Rect) -> [f32; 4] {
    [r.x, r.y, r.w, r.h]
}

/// Builds the shapes of a frame.
pub(crate) fn shapes(scene: &Scene<'_>) -> Vec<Shape> {
    let l = scene.layout;
    let u = l.unit;
    let mut out = vec![Shape::new(
        Kind::RoundedRect,
        rect(l.panel),
        [0.0, 0.0, 0.0, 0.55],
        3.0 * u,
    )];
    if let Some(buttons) = &l.controls {
        for (button, control) in buttons.iter().zip(CONTROLS) {
            out.push(Shape::new(
                Kind::RoundedRect,
                rect(*button),
                [1.0, 1.0, 1.0, 0.14],
                button.w * 0.5,
            ));
            icon(&mut out, *button, control, scene.playing);
        }
    }
    if let Some(slider) = l.slider {
        let filled = Rect {
            w: slider.w * scene.volume.clamp(0.0, 1.0),
            ..slider
        };
        out.push(Shape::new(
            Kind::RoundedRect,
            rect(slider),
            [1.0, 1.0, 1.0, 0.25],
            slider.h * 0.5,
        ));
        out.push(Shape::new(
            Kind::RoundedRect,
            rect(filled),
            WHITE,
            slider.h * 0.5,
        ));
        let knob = 2.2 * slider.h;
        let (cx, cy) = (slider.x + filled.w, slider.center().1);
        out.push(Shape::new(
            Kind::RoundedRect,
            [cx - knob * 0.5, cy - knob * 0.5, knob, knob],
            [1.0; 4],
            knob,
        ));
    }
    let field = l.field;
    out.push(Shape::new(
        Kind::RoundedRect,
        rect(field),
        [1.0, 1.0, 1.0, 0.10],
        field.h * 0.5,
    ));
    dots(&mut out, scene);
    out
}

fn dots(out: &mut Vec<Shape>, scene: &Scene<'_>) {
    let l = scene.layout;
    let (side, step) = (2.2 * l.unit, 3.6 * l.unit);
    let fits = ((l.field.w - 4.0 * l.unit) / step).max(0.0) as usize;
    let count = scene.dots.min(fits);
    let color = if scene.checking {
        [1.0, 1.0, 1.0, 0.45]
    } else {
        WHITE
    };
    let (cx, cy) = l.field.center();
    let start = cx - (count as f32 - 1.0) * step * 0.5;
    for i in 0..count {
        let x = start + i as f32 * step;
        out.push(Shape::new(
            Kind::RoundedRect,
            [x - side * 0.5, cy - side * 0.5, side, side],
            color,
            side,
        ));
    }
}

/// Adds the icon of a button. The seek buttons get text labels instead.
fn icon(out: &mut Vec<Shape>, b: Rect, control: Control, playing: bool) {
    let s = b.w;
    let (cx, cy) = b.center();
    let bar = |x: f32, w: f32, h: f32| {
        Shape::new(Kind::RoundedRect, [x, cy - h * 0.5, w, h], WHITE, w * 0.3)
    };
    let tri =
        |kind: Kind, x: f32, w: f32, h: f32| Shape::new(kind, [x, cy - h * 0.5, w, h], WHITE, 0.0);
    match control {
        Control::PlayPause if playing => {
            out.push(bar(cx - 0.17 * s, 0.12 * s, 0.4 * s));
            out.push(bar(cx + 0.05 * s, 0.12 * s, 0.4 * s));
        }
        Control::PlayPause => out.push(tri(Kind::TriangleRight, cx - 0.14 * s, 0.34 * s, 0.4 * s)),
        Control::Previous => {
            out.push(bar(cx - 0.18 * s, 0.07 * s, 0.34 * s));
            out.push(tri(Kind::TriangleLeft, cx - 0.11 * s, 0.28 * s, 0.34 * s));
        }
        Control::Next => {
            out.push(tri(Kind::TriangleRight, cx - 0.17 * s, 0.28 * s, 0.34 * s));
            out.push(bar(cx + 0.11 * s, 0.07 * s, 0.34 * s));
        }
        Control::Back | Control::Forward => {}
    }
}

/// Builds the labels of a frame.
pub(crate) fn labels(scene: &Scene<'_>) -> Vec<Label> {
    let l = scene.layout;
    let label = |text: &str, rect: Rect, size: f32, bold: bool, color: [u8; 4]| Label {
        text: text.to_owned(),
        rect,
        size,
        bold,
        color,
    };
    let mut out = vec![label(
        scene.clock,
        l.clock.rect,
        l.clock.size,
        true,
        WHITE_TEXT,
    )];
    if let Some(title) = l.title {
        out.push(label(scene.title, title.rect, title.size, true, WHITE_TEXT));
    }
    if let Some(artist) = l.artist {
        out.push(label(
            scene.artists,
            artist.rect,
            artist.size,
            false,
            DIM_TEXT,
        ));
    }
    if let Some(buttons) = &l.controls {
        let size = buttons[1].w * 0.3;
        out.push(label("\u{2212}15", buttons[1], size, true, WHITE_TEXT));
        out.push(label("+15", buttons[3], size, true, WHITE_TEXT));
    }
    if scene.dots == 0 && !scene.checking {
        out.push(label(
            "Type your password",
            l.field,
            2.6 * l.unit,
            false,
            DIM_TEXT,
        ));
    }
    let (status, color) = status(scene);
    out.push(label(&status, l.status.rect, l.status.size, false, color));
    out
}

fn status(scene: &Scene<'_>) -> (String, [u8; 4]) {
    let mut parts = Vec::new();
    if scene.checking {
        parts.push("Checking");
    } else if scene.wrong {
        parts.push("Wrong password");
    }
    if scene.caps_lock {
        parts.push("Caps Lock is on");
    }
    let color = if scene.wrong && !scene.checking {
        WRONG_TEXT
    } else {
        DIM_TEXT
    };
    (parts.join("  ·  "), color)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::{Show, layout};

    fn scene(layout: &Layout) -> Scene<'_> {
        Scene {
            layout,
            clock: "12:00",
            title: "Song",
            artists: "Band",
            playing: true,
            volume: 0.5,
            dots: 3,
            checking: false,
            wrong: false,
            caps_lock: false,
        }
    }

    #[test]
    fn shows_wrong_password_and_caps_lock() {
        let l = layout(1280, 720, Show::default());
        let mut s = scene(&l);
        s.wrong = true;
        s.caps_lock = true;
        let texts: Vec<String> = labels(&s).into_iter().map(|l| l.text).collect();
        assert!(
            texts
                .iter()
                .any(|t| t == "Wrong password  ·  Caps Lock is on")
        );
        assert!(!texts.iter().any(|t| t == "Song"));
    }

    #[test]
    fn draws_one_dot_per_character() {
        let l = layout(1280, 720, Show::default());
        let s = scene(&l);
        let field = shapes(&s).len();
        let s = Scene { dots: 5, ..s };
        assert_eq!(shapes(&s).len(), field + 2);
        let s = Scene { dots: 10_000, ..s };
        assert!(shapes(&s).len() < 200);
    }

    #[test]
    fn shows_controls_and_the_track() {
        let l = layout(
            1280,
            720,
            Show {
                track: true,
                controls: true,
                slider: true,
            },
        );
        let s = scene(&l);
        let texts: Vec<String> = labels(&s).into_iter().map(|l| l.text).collect();
        for text in ["12:00", "Song", "Band", "\u{2212}15", "+15"] {
            assert!(texts.iter().any(|t| t == text), "{text}");
        }
        assert!(shapes(&s).len() > 15);
    }
}
