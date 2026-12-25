//! Strip geometry, output selection and frame pacing rules.

use penumbra_core::config::{GlowConfig, OutputMode, OutputsConfig};
use penumbra_render::RenderParams;

/// One screen edge.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Edge {
    Top,
    Bottom,
    Left,
    Right,
}

impl Edge {
    /// The four edges in creation order.
    pub(crate) const ALL: [Edge; 4] = [Edge::Top, Edge::Bottom, Edge::Left, Edge::Right];
}

/// A rectangle in output coordinates.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Rect {
    pub(crate) x: u32,
    pub(crate) y: u32,
    pub(crate) width: u32,
    pub(crate) height: u32,
}

/// The strip depth: `thickness + spread`.
pub(crate) fn band(glow: &GlowConfig) -> u32 {
    glow.thickness.saturating_add(glow.spread).max(1)
}

/// Places the strip of `edge` on an output of `width`×`height`.
///
/// Top and bottom span the full width with height `band`. Left and right fill the height between
/// them. The band is clamped to half the output. An edge with no room gives `None`.
pub(crate) fn layout(edge: Edge, width: u32, height: u32, band: u32) -> Option<Rect> {
    let across = band.min(height / 2);
    let side = band.min(width / 2);
    let rect = match edge {
        Edge::Top => Rect {
            x: 0,
            y: 0,
            width,
            height: across,
        },
        Edge::Bottom => Rect {
            x: 0,
            y: height - across,
            width,
            height: across,
        },
        Edge::Left => Rect {
            x: 0,
            y: across,
            width: side,
            height: height.saturating_sub(2 * across),
        },
        Edge::Right => Rect {
            x: width - side,
            y: across,
            width: side,
            height: height.saturating_sub(2 * across),
        },
    };
    (rect.width > 0 && rect.height > 0).then_some(rect)
}

#[cfg(feature = "wayland")]
fn scaled(value: u32, scale: f64) -> u32 {
    (f64::from(value) * scale).round() as u32
}

/// Converts a logical rectangle to physical px. Only Wayland has fractional scales.
///
/// Both edges are rounded so that neighbouring strips meet without a gap.
#[cfg(feature = "wayland")]
pub(crate) fn to_physical(rect: Rect, scale: f64) -> Rect {
    let x = scaled(rect.x, scale);
    let y = scaled(rect.y, scale);
    Rect {
        x,
        y,
        width: scaled(rect.x + rect.width, scale).saturating_sub(x).max(1),
        height: scaled(rect.y + rect.height, scale).saturating_sub(y).max(1),
    }
}

/// The scale of an output on Wayland.
///
/// `scale120` is the preferred scale × 120 from `wp_fractional_scale_v1`. Without that protocol
/// the integer `wl_output` scale applies.
#[cfg(feature = "wayland")]
pub(crate) fn output_scale(scale120: Option<u32>, integer: i32) -> f64 {
    match scale120 {
        Some(scale) => f64::from(scale) / 120.0,
        None => f64::from(integer.max(1)),
    }
}

/// The size in physical px of an output that is `logical` px large at `scale`.
#[cfg(feature = "wayland")]
pub(crate) fn physical_size(logical: (u32, u32), scale: f64) -> (u32, u32) {
    let rect = to_physical(
        Rect {
            x: 0,
            y: 0,
            width: logical.0,
            height: logical.1,
        },
        scale,
    );
    (rect.width, rect.height)
}

/// Returns true when the `[outputs]` section lights the output `name`.
pub(crate) fn is_lit(outputs: &OutputsConfig, name: &str) -> bool {
    match outputs.mode {
        OutputMode::All => true,
        OutputMode::List => outputs.list.iter().any(|entry| entry == name),
    }
}

/// Returns true when a frame with these params draws anything.
///
/// The surface keeps its frame chain alive while this is true. The first frame where it turns
/// false is drawn fully transparent and ends the chain, so the overlay idles at 0 fps.
pub(crate) fn is_visible(params: &RenderParams) -> bool {
    params.opacity > 0.0 || params.flash.intensity > 0.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;
    use rstest::rstest;

    fn rect(x: u32, y: u32, width: u32, height: u32) -> Rect {
        Rect {
            x,
            y,
            width,
            height,
        }
    }

    #[rstest]
    #[case(Edge::Top, rect(0, 0, 1280, 54))]
    #[case(Edge::Bottom, rect(0, 666, 1280, 54))]
    #[case(Edge::Left, rect(0, 54, 54, 612))]
    #[case(Edge::Right, rect(1226, 54, 54, 612))]
    fn strips_cover_the_edges(#[case] edge: Edge, #[case] expected: Rect) {
        assert_eq!(layout(edge, 1280, 720, 54), Some(expected));
    }

    #[test]
    fn a_huge_band_leaves_no_side_strips() {
        assert_eq!(layout(Edge::Top, 100, 60, 500), Some(rect(0, 0, 100, 30)));
        assert_eq!(
            layout(Edge::Bottom, 100, 60, 500),
            Some(rect(0, 30, 100, 30))
        );
        assert_eq!(layout(Edge::Left, 100, 60, 500), None);
        assert_eq!(layout(Edge::Right, 100, 60, 500), None);
    }

    #[test]
    fn band_adds_thickness_and_spread() {
        let glow = GlowConfig::default();
        assert_eq!(band(&glow), 54);
        let zero = GlowConfig {
            thickness: 0,
            spread: 0,
            ..GlowConfig::default()
        };
        assert_eq!(band(&zero), 1);
    }

    #[cfg(feature = "wayland")]
    #[rstest]
    #[case(Some(180), 2, 1.5, (2880, 1800))]
    #[case(Some(120), 2, 1.0, (1920, 1200))]
    #[case(None, 2, 2.0, (3840, 2400))]
    #[case(None, 0, 1.0, (1920, 1200))]
    fn output_size_uses_the_fractional_scale(
        #[case] scale120: Option<u32>,
        #[case] integer: i32,
        #[case] scale: f64,
        #[case] size: (u32, u32),
    ) {
        assert_eq!(output_scale(scale120, integer), scale);
        assert_eq!(physical_size((1920, 1200), scale), size);
    }

    #[cfg(feature = "wayland")]
    #[test]
    fn physical_rects_scale_both_edges() {
        assert_eq!(
            to_physical(rect(0, 54, 54, 612), 2.0),
            rect(0, 108, 108, 1224)
        );
        assert_eq!(to_physical(rect(3, 0, 3, 1), 1.5), rect(5, 0, 4, 2));
    }

    #[rstest]
    #[case(OutputMode::All, &[], "eDP-1", true)]
    #[case(OutputMode::List, &["eDP-1"], "eDP-1", true)]
    #[case(OutputMode::List, &["eDP-1"], "HDMI-A-1", false)]
    fn outputs_light_by_mode(
        #[case] mode: OutputMode,
        #[case] list: &[&str],
        #[case] name: &str,
        #[case] lit: bool,
    ) {
        let outputs = OutputsConfig {
            mode,
            list: list.iter().map(|entry| (*entry).to_owned()).collect(),
        };
        assert_eq!(is_lit(&outputs, name), lit);
    }

    #[test]
    fn visibility_follows_opacity_and_flash() {
        let mut params = RenderParams::default();
        assert!(is_visible(&params));
        params.opacity = 0.0;
        assert!(!is_visible(&params));
        params.flash.intensity = 0.3;
        assert!(is_visible(&params));
    }

    proptest! {
        #[test]
        fn strips_tile_the_border(width in 2u32..4000, height in 2u32..4000, band in 1u32..400) {
            let strips: Vec<Rect> = Edge::ALL
                .iter()
                .filter_map(|&edge| layout(edge, width, height, band))
                .collect();
            let area: u64 = strips.iter().map(|r| u64::from(r.width) * u64::from(r.height)).sum();
            let across = band.min(height / 2);
            let side = band.min(width / 2);
            let inner_w = u64::from(width - 2 * side);
            let inner_h = u64::from(height - 2 * across);
            let border = u64::from(width) * u64::from(height) - inner_w * inner_h;
            prop_assert_eq!(area, border);
            for r in &strips {
                prop_assert!(r.x + r.width <= width && r.y + r.height <= height);
            }
        }

        #[cfg(feature = "wayland")]
        #[test]
        fn physical_strips_stay_adjacent(y in 0u32..2000, h in 1u32..2000, scale in 1.0f64..3.0) {
            let a = to_physical(rect(0, 0, 10, y.max(1)), scale);
            let b = to_physical(rect(0, y.max(1), 10, h), scale);
            prop_assert_eq!(a.y + a.height, b.y);
        }
    }
}
