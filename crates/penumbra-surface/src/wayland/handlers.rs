//! Protocol handlers of the Wayland backend.

use smithay_client_toolkit::compositor::CompositorHandler;
use smithay_client_toolkit::dispatch2::Dispatch2;
use smithay_client_toolkit::output::{OutputHandler, OutputState};
use smithay_client_toolkit::registry::{ProvidesRegistryState, RegistryState};
use smithay_client_toolkit::shell::WaylandSurface;
use smithay_client_toolkit::shell::wlr_layer::{
    LayerShellHandler, LayerSurface, LayerSurfaceConfigure,
};
use smithay_client_toolkit::{delegate_dispatch2, delegate_registry, registry_handlers};
use wayland_client::protocol::wl_output::{Transform, WlOutput};
use wayland_client::protocol::wl_surface::WlSurface;
use wayland_client::{Connection, Proxy, QueueHandle};
use wayland_protocols::wp::fractional_scale::v1::client::wp_fractional_scale_manager_v1::WpFractionalScaleManagerV1;
use wayland_protocols::wp::fractional_scale::v1::client::wp_fractional_scale_v1::{
    self, WpFractionalScaleV1,
};
use wayland_protocols::wp::idle_inhibit::zv1::client::zwp_idle_inhibit_manager_v1::ZwpIdleInhibitManagerV1;
use wayland_protocols::wp::idle_inhibit::zv1::client::zwp_idle_inhibitor_v1::ZwpIdleInhibitorV1;
use wayland_protocols::wp::viewporter::client::wp_viewport::WpViewport;
use wayland_protocols::wp::viewporter::client::wp_viewporter::WpViewporter;

use super::Wayland;

/// User data for objects that send no events.
#[derive(Debug)]
pub(super) struct Ignore;

/// User data of a `wp_fractional_scale_v1`: the surface it scales.
#[derive(Debug)]
pub(super) struct FracData(pub(super) WlSurface);

macro_rules! ignore_events {
    ($($interface:ty),* $(,)?) => {
        $(
            impl Dispatch2<$interface, Wayland> for Ignore {
                fn event(
                    &self,
                    _: &mut Wayland,
                    _: &$interface,
                    _: <$interface as Proxy>::Event,
                    _: &Connection,
                    _: &QueueHandle<Wayland>,
                ) {
                }
            }
        )*
    };
}

ignore_events!(
    WpFractionalScaleManagerV1,
    WpViewporter,
    WpViewport,
    ZwpIdleInhibitManagerV1,
    ZwpIdleInhibitorV1,
);

impl Dispatch2<WpFractionalScaleV1, Wayland> for FracData {
    fn event(
        &self,
        state: &mut Wayland,
        _: &WpFractionalScaleV1,
        event: wp_fractional_scale_v1::Event,
        _: &Connection,
        _: &QueueHandle<Wayland>,
    ) {
        let wp_fractional_scale_v1::Event::PreferredScale { scale } = event else {
            return;
        };
        let Some((h, s)) = state.find(&self.0) else {
            return;
        };
        let before = state.heads[h].scale120();
        let strip = &mut state.heads[h].strips[s];
        if strip.scale120 == Some(scale) {
            return;
        }
        strip.scale120 = Some(scale);
        let changed = state.heads[h].scale120() != before;
        state.refresh(h, s);
        if changed {
            state.emit_outputs(None);
        }
    }
}

impl CompositorHandler for Wayland {
    fn scale_factor_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        surface: &WlSurface,
        factor: i32,
    ) {
        let Some((h, s)) = self.find(surface) else {
            return;
        };
        let strip = &mut self.heads[h].strips[s];
        if strip.buffer_scale == factor {
            return;
        }
        strip.buffer_scale = factor.max(1);
        if strip.scale120.is_some() {
            return;
        }
        self.refresh(h, s);
        if s == 0 && self.heads[h].scale120().is_none() {
            self.emit_outputs(None);
        }
    }

    fn transform_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlSurface,
        _: Transform,
    ) {
    }

    fn frame(&mut self, _: &Connection, _: &QueueHandle<Self>, surface: &WlSurface, _: u32) {
        self.on_frame(surface);
    }

    fn surface_enter(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlSurface,
        _: &WlOutput,
    ) {
    }

    fn surface_leave(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlSurface,
        _: &WlOutput,
    ) {
    }
}

impl OutputHandler for Wayland {
    fn output_state(&mut self) -> &mut OutputState {
        &mut self.outputs
    }

    fn new_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: WlOutput) {
        self.rebuild(None);
    }

    fn update_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: WlOutput) {
        self.rebuild(None);
    }

    fn output_destroyed(&mut self, _: &Connection, _: &QueueHandle<Self>, output: WlOutput) {
        self.heads.retain(|head| head.output != output);
        self.rebuild(Some(&output));
    }
}

impl LayerShellHandler for Wayland {
    fn closed(&mut self, _: &Connection, _: &QueueHandle<Self>, layer: &LayerSurface) {
        if let Some((h, _)) = self.find(layer.wl_surface()) {
            let head = self.heads.remove(h);
            tracing::debug!(name = head.name, "the compositor closed a strip");
            self.sync_inhibitor();
        }
    }

    fn configure(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        layer: &LayerSurface,
        configure: LayerSurfaceConfigure,
        _: u32,
    ) {
        let Some((h, s)) = self.find(layer.wl_surface()) else {
            return;
        };
        let strip = &mut self.heads[h].strips[s];
        let (width, height) = configure.new_size;
        if width > 0 {
            strip.rect.width = width;
        }
        if height > 0 {
            strip.rect.height = height;
        }
        strip.configured = true;
        self.refresh(h, s);
    }
}

impl ProvidesRegistryState for Wayland {
    fn registry(&mut self) -> &mut RegistryState {
        &mut self.registry
    }
    registry_handlers![OutputState];
}

delegate_registry!(Wayland);
delegate_dispatch2!(Wayland);
