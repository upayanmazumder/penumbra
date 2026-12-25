//! The strips of one output.

use penumbra_render::EffectTarget;
use smithay_client_toolkit::shell::WaylandSurface;
use smithay_client_toolkit::shell::wlr_layer::LayerSurface;
use wayland_client::protocol::wl_output::WlOutput;
use wayland_client::protocol::wl_surface::WlSurface;
use wayland_protocols::wp::fractional_scale::v1::client::wp_fractional_scale_v1::WpFractionalScaleV1;
use wayland_protocols::wp::viewporter::client::wp_viewport::WpViewport;

use crate::strip::{Edge, Rect, output_scale};

/// The strips of one lit output.
pub(super) struct Head {
    pub(super) strips: Vec<Strip>,
    pub(super) output: WlOutput,
    pub(super) name: String,
    /// The output size in logical px.
    pub(super) logical: (u32, u32),
    pub(super) band: u32,
}

impl Head {
    /// The preferred fractional scale × 120 of the first strip that has one.
    pub(super) fn scale120(&self) -> Option<u32> {
        self.strips.iter().find_map(|strip| strip.scale120)
    }

    /// True while `wp_fractional_scale_v1` has not yet sent a scale for any strip.
    pub(super) fn waits_for_scale(&self) -> bool {
        !self.strips.is_empty() && self.scale120().is_none()
    }
}

/// One layer surface and the target that draws into it.
///
/// Field order matters: the target drops before the surface that it points at.
pub(super) struct Strip {
    pub(super) target: Option<EffectTarget>,
    pub(super) viewport: Option<WpViewport>,
    pub(super) fractional: Option<WpFractionalScaleV1>,
    pub(super) layer: LayerSurface,
    pub(super) edge: Edge,
    /// The strip in output logical px.
    pub(super) rect: Rect,
    pub(super) configured: bool,
    /// The preferred scale × 120 from `wp_fractional_scale_v1`.
    pub(super) scale120: Option<u32>,
    pub(super) buffer_scale: i32,
    /// True while a frame callback is outstanding.
    pub(super) pending: bool,
}

impl Strip {
    pub(super) fn scale(&self) -> f64 {
        output_scale(self.scale120, self.buffer_scale)
    }

    pub(super) fn surface(&self) -> &WlSurface {
        self.layer.wl_surface()
    }
}

impl Drop for Strip {
    fn drop(&mut self) {
        self.target = None;
        if let Some(viewport) = self.viewport.take() {
            viewport.destroy();
        }
        if let Some(fractional) = self.fractional.take() {
            fractional.destroy();
        }
    }
}
