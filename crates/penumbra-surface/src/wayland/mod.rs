//! The Wayland backend: four `zwlr_layer_shell_v1` surfaces per lit output.
//!
//! Each strip is an `Overlay` layer surface with exclusive zone `-1`, no keyboard interactivity
//! and an empty input region, so every click reaches the windows below. Frames follow the
//! compositor's frame callbacks while the glow is visible and stop at rest.

mod handlers;
mod setup;
mod strip;

use std::ffi::c_void;

use calloop::EventLoop;
use penumbra_render::EffectTarget;
use smithay_client_toolkit::compositor::{CompositorState, FrameCallbackData, Region};
use smithay_client_toolkit::output::OutputState;
use smithay_client_toolkit::registry::RegistryState;
use smithay_client_toolkit::shell::WaylandSurface;
use smithay_client_toolkit::shell::wlr_layer::{Anchor, KeyboardInteractivity, Layer, LayerShell};
use wayland_client::protocol::wl_output::WlOutput;
use wayland_client::protocol::wl_surface::WlSurface;
use wayland_client::{Connection, QueueHandle};
use wayland_protocols::wp::fractional_scale::v1::client::wp_fractional_scale_manager_v1::WpFractionalScaleManagerV1;
use wayland_protocols::wp::idle_inhibit::zv1::client::zwp_idle_inhibit_manager_v1::ZwpIdleInhibitManagerV1;
use wayland_protocols::wp::idle_inhibit::zv1::client::zwp_idle_inhibitor_v1::ZwpIdleInhibitorV1;
use wayland_protocols::wp::viewporter::client::wp_viewporter::WpViewporter;

use crate::context::{Context, Frame};
use crate::strip::{Edge, Rect, layout, output_scale, physical_size, to_physical};
use crate::{OutputInfo, SurfaceCommand, SurfaceError};

use self::handlers::{FracData, Ignore};
pub(crate) use self::setup::connect;
use self::setup::{create_surface, logical_size, output_name};
use self::strip::{Head, Strip};

/// The layer-shell namespace of every strip.
const NAMESPACE: &str = "penumbra";

/// A connected Wayland backend.
pub(crate) struct WaylandBackend {
    event_loop: EventLoop<'static, Wayland>,
    state: Wayland,
}

/// The state of the Wayland event loop.
///
/// Field order matters: heads drop before the connection that their surfaces live on.
pub(crate) struct Wayland {
    heads: Vec<Head>,
    inhibitor: Option<(WlSurface, ZwpIdleInhibitorV1)>,
    ctx: Context,
    qh: QueueHandle<Self>,
    registry: RegistryState,
    outputs: OutputState,
    compositor: CompositorState,
    layer_shell: LayerShell,
    fractional: Option<WpFractionalScaleManagerV1>,
    viewporter: Option<WpViewporter>,
    idle: Option<ZwpIdleInhibitManagerV1>,
    conn: Connection,
    exit: bool,
}

impl Wayland {
    fn command(&mut self, command: SurfaceCommand) {
        match command {
            SurfaceCommand::Configure(config) => {
                self.ctx.config = config;
                self.rebuild(None);
                self.wake();
            }
            SurfaceCommand::Wake => self.wake(),
            SurfaceCommand::Shutdown => self.exit = true,
        }
    }

    /// Matches the heads to the lit outputs. `gone` is an output that is being removed.
    fn rebuild(&mut self, gone: Option<&WlOutput>) {
        let band = self.ctx.frame().band();
        let mut wanted = Vec::new();
        for output in self.outputs.outputs() {
            if gone == Some(&output) {
                continue;
            }
            let Some(info) = self.outputs.info(&output) else {
                continue;
            };
            let name = output_name(&info);
            if let (true, Some(logical)) = (self.ctx.is_lit(&name), logical_size(&info)) {
                wanted.push((output, name, logical, info.scale_factor));
            }
        }
        self.heads.retain(|head| {
            head.band == band
                && wanted.iter().any(|(output, _, logical, _)| {
                    *output == head.output && *logical == head.logical
                })
        });
        for (output, name, logical, scale) in wanted {
            if !self.heads.iter().any(|head| head.output == output) {
                let head = self.new_head(output, name, logical, scale, band);
                self.heads.push(head);
            }
        }
        self.sync_inhibitor();
        self.emit_outputs(gone);
    }

    fn new_head(
        &self,
        output: WlOutput,
        name: String,
        logical: (u32, u32),
        scale: i32,
        band: u32,
    ) -> Head {
        let strips = Edge::ALL
            .iter()
            .filter_map(|&edge| {
                let rect = layout(edge, logical.0, logical.1, band)?;
                Some(self.new_strip(&output, edge, rect, scale))
            })
            .collect();
        tracing::debug!(name, ?logical, band, "created strips");
        Head {
            strips,
            output,
            name,
            logical,
            band,
        }
    }

    fn new_strip(&self, output: &WlOutput, edge: Edge, rect: Rect, scale: i32) -> Strip {
        let surface = self.compositor.create_surface(&self.qh);
        match Region::new(&self.compositor) {
            Ok(region) => surface.set_input_region(Some(region.wl_region())),
            Err(error) => tracing::warn!(%error, "cannot create an empty input region"),
        }
        let fractional = self.fractional.as_ref().map(|manager| {
            manager.get_fractional_scale(&surface, &self.qh, FracData(surface.clone()))
        });
        let viewport = self
            .viewporter
            .as_ref()
            .map(|viewporter| viewporter.get_viewport(&surface, &self.qh, Ignore));
        let layer = self.layer_shell.create_layer_surface(
            &self.qh,
            surface,
            Layer::Overlay,
            Some(NAMESPACE),
            Some(output),
        );
        let (anchor, size, margin) = match edge {
            Edge::Top => (
                Anchor::TOP | Anchor::LEFT | Anchor::RIGHT,
                (0, rect.height),
                0,
            ),
            Edge::Bottom => (
                Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT,
                (0, rect.height),
                0,
            ),
            Edge::Left => (
                Anchor::LEFT | Anchor::TOP | Anchor::BOTTOM,
                (rect.width, 0),
                rect.y,
            ),
            Edge::Right => (
                Anchor::RIGHT | Anchor::TOP | Anchor::BOTTOM,
                (rect.width, 0),
                rect.y,
            ),
        };
        // Side strips fill the height between the top and bottom strips.
        let margin = i32::try_from(margin).unwrap_or(i32::MAX);
        layer.set_anchor(anchor);
        layer.set_size(size.0, size.1);
        layer.set_margin(margin, 0, margin, 0);
        layer.set_exclusive_zone(-1);
        layer.set_keyboard_interactivity(KeyboardInteractivity::None);
        layer.commit();
        Strip {
            target: None,
            viewport,
            fractional,
            layer,
            edge,
            rect,
            configured: false,
            scale120: None,
            buffer_scale: scale.max(1),
            pending: false,
        }
    }

    fn find(&self, surface: &WlSurface) -> Option<(usize, usize)> {
        self.heads.iter().enumerate().find_map(|(h, head)| {
            head.strips
                .iter()
                .position(|strip| strip.surface() == surface)
                .map(|s| (h, s))
        })
    }

    /// Applies the size and scale of a strip, then draws it.
    fn refresh(&mut self, h: usize, s: usize) {
        if let Err(error) = self.apply_size(h, s) {
            tracing::warn!(%error, "cannot size a strip");
            return;
        }
        let frame = self.ctx.frame();
        self.draw(h, s, &frame);
    }

    fn apply_size(&mut self, h: usize, s: usize) -> Result<(), SurfaceError> {
        let (display, gpu, registry) = (
            self.conn.backend().display_ptr().cast::<c_void>(),
            self.ctx.gpu.clone(),
            self.ctx.registry.clone(),
        );
        let Some(strip) = self
            .heads
            .get_mut(h)
            .and_then(|head| head.strips.get_mut(s))
        else {
            return Ok(());
        };
        if !strip.configured {
            return Ok(());
        }
        let scale = strip.scale();
        let physical = to_physical(strip.rect, scale);
        match &strip.viewport {
            Some(viewport) => {
                strip.surface().set_buffer_scale(1);
                viewport.set_destination(strip.rect.width as i32, strip.rect.height as i32);
            }
            None => strip.surface().set_buffer_scale(strip.buffer_scale.max(1)),
        }
        // Without a viewport the buffer must be an exact multiple of the integer scale.
        let (width, height) = if strip.viewport.is_some() {
            (physical.width, physical.height)
        } else {
            let n = strip.buffer_scale.max(1) as u32;
            (strip.rect.width * n, strip.rect.height * n)
        };
        match &mut strip.target {
            Some(target) if target.size() == (width, height) => {}
            Some(target) => target.resize(width, height)?,
            None => {
                let surface = create_surface(&gpu, display, strip.surface())?;
                strip.target = Some(EffectTarget::new(gpu, registry, surface, width, height)?);
            }
        }
        Ok(())
    }

    /// Draws one strip. Requests the next frame callback while the glow is visible.
    fn draw(&mut self, h: usize, s: usize, frame: &Frame) {
        let effect = self.ctx.effect().to_owned();
        let qh = self.qh.clone();
        let Some(head) = self.heads.get_mut(h) else {
            return;
        };
        let logical = head.logical;
        let Some(strip) = head.strips.get_mut(s) else {
            return;
        };
        let scale = strip.scale();
        let Some(target) = strip.target.as_mut() else {
            return;
        };
        let origin = to_physical(strip.rect, scale);
        let u = frame.uniforms(origin, physical_size(logical, scale), scale);
        if frame.visible() && !strip.pending {
            let surface = strip.layer.wl_surface().clone();
            surface.frame(&qh, FrameCallbackData(surface.clone()));
            strip.pending = true;
        }
        if let Err(error) = target.render(&effect, &u) {
            tracing::warn!(%error, edge = ?strip.edge, "cannot draw a strip");
        }
    }

    /// Draws every idle strip once. Visible frames continue the callback chain.
    fn wake(&mut self) {
        let frame = self.ctx.frame();
        if self.heads.iter().any(|head| head.band != frame.band()) {
            self.rebuild(None);
        }
        for h in 0..self.heads.len() {
            for s in 0..self.heads[h].strips.len() {
                let strip = &self.heads[h].strips[s];
                if !strip.pending && strip.target.is_some() {
                    self.draw(h, s, &frame);
                }
            }
        }
    }

    fn on_frame(&mut self, surface: &WlSurface) {
        let Some((h, s)) = self.find(surface) else {
            return;
        };
        self.heads[h].strips[s].pending = false;
        let frame = self.ctx.frame();
        if self.heads[h].band != frame.band() {
            self.rebuild(None);
            return;
        }
        self.draw(h, s, &frame);
    }

    /// Holds the idle inhibitor on the top strip of the first lit output while `keep_awake`.
    fn sync_inhibitor(&mut self) {
        let wanted = self
            .ctx
            .config
            .keep_awake
            .then(|| {
                self.heads.first().and_then(|head| {
                    head.strips
                        .iter()
                        .find(|strip| strip.edge == Edge::Top)
                        .map(|strip| strip.surface().clone())
                })
            })
            .flatten();
        let current = self.inhibitor.as_ref().map(|(surface, _)| surface.clone());
        if wanted == current {
            return;
        }
        if let Some((_, inhibitor)) = self.inhibitor.take() {
            inhibitor.destroy();
        }
        if let (Some(surface), Some(idle)) = (wanted, &self.idle) {
            let inhibitor = idle.create_inhibitor(&surface, &self.qh, Ignore);
            self.inhibitor = Some((surface, inhibitor));
        }
    }

    /// Reports the outputs in physical px.
    ///
    /// With `wp_fractional_scale_v1` the report waits until every lit output has its preferred
    /// scale, so the integer scale never shows for an output with a fractional scale.
    fn emit_outputs(&self, gone: Option<&WlOutput>) {
        if self.fractional.is_some() && self.heads.iter().any(Head::waits_for_scale) {
            tracing::debug!("outputs wait for the fractional scale");
            return;
        }
        let outputs = self
            .outputs
            .outputs()
            .filter(|output| Some(output) != gone)
            .filter_map(|output| {
                let info = self.outputs.info(&output)?;
                let name = output_name(&info);
                let head = self.heads.iter().find(|head| head.output == output);
                let integer = head
                    .and_then(|head| head.strips.first())
                    .map_or(info.scale_factor, |strip| strip.buffer_scale);
                let scale = output_scale(head.and_then(Head::scale120), integer);
                let (width, height) = physical_size(logical_size(&info).unwrap_or_default(), scale);
                Some(OutputInfo {
                    lit: head.is_some(),
                    name,
                    width,
                    height,
                    scale,
                })
            })
            .collect();
        self.ctx.emit_outputs(outputs);
    }
}
