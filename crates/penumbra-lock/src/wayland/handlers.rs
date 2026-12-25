//! The smithay-client-toolkit handlers of [`App`].

use smithay_client_toolkit::compositor::CompositorHandler;
use smithay_client_toolkit::output::{OutputHandler, OutputState};
use smithay_client_toolkit::registry::{ProvidesRegistryState, RegistryState};
use smithay_client_toolkit::registry_handlers;
use smithay_client_toolkit::seat::{Capability, SeatHandler, SeatState};
use smithay_client_toolkit::session_lock::{
    SessionLock, SessionLockHandler, SessionLockSurface, SessionLockSurfaceConfigure,
};
use wayland_client::protocol::{wl_output, wl_seat, wl_surface};
use wayland_client::{Connection, QueueHandle};

use super::{App, Outcome};

impl SessionLockHandler for App {
    fn locked(&mut self, _: &Connection, _: &QueueHandle<Self>, _: SessionLock) {}

    fn finished(&mut self, _: &Connection, _: &QueueHandle<Self>, _: SessionLock) {
        eprintln!("penumbra-lock: the compositor refused or ended the lock");
        self.outcome = Some(Outcome::Refused);
    }

    fn configure(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        surface: SessionLockSurface,
        configure: SessionLockSurfaceConfigure,
        _: u32,
    ) {
        self.configure(surface.wl_surface(), configure.new_size);
    }
}

impl CompositorHandler for App {
    fn scale_factor_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        surface: &wl_surface::WlSurface,
        new_factor: i32,
    ) {
        self.set_scale(surface, new_factor);
    }

    fn transform_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: wl_output::Transform,
    ) {
    }

    fn frame(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        surface: &wl_surface::WlSurface,
        _: u32,
    ) {
        if let Some(view) = self.views.iter_mut().find(|v| v.is(surface)) {
            view.frame_pending = false;
        }
    }

    fn surface_enter(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: &wl_output::WlOutput,
    ) {
    }

    fn surface_leave(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: &wl_output::WlOutput,
    ) {
    }
}

impl OutputHandler for App {
    fn output_state(&mut self) -> &mut OutputState {
        &mut self.outputs
    }

    fn new_output(&mut self, _: &Connection, _: &QueueHandle<Self>, output: wl_output::WlOutput) {
        self.add_view(output);
    }

    fn update_output(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        output: wl_output::WlOutput,
    ) {
        let scale = self.outputs.info(&output).map(|info| info.scale_factor);
        if let (Some(scale), Some(view)) =
            (scale, self.views.iter_mut().find(|v| v.output == output))
        {
            view.scale = scale.max(1);
        }
    }

    fn output_destroyed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        output: wl_output::WlOutput,
    ) {
        self.views.retain(|v| v.output != output);
    }
}

impl SeatHandler for App {
    fn seat_state(&mut self) -> &mut SeatState {
        &mut self.seat
    }

    fn new_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat) {}

    fn new_capability(
        &mut self,
        _: &Connection,
        qh: &QueueHandle<Self>,
        seat: wl_seat::WlSeat,
        capability: Capability,
    ) {
        self.bind(qh, &seat, capability);
    }

    fn remove_capability(
        &mut self,
        _: &Connection,
        qh: &QueueHandle<Self>,
        seat: wl_seat::WlSeat,
        capability: Capability,
    ) {
        self.release(&seat, capability);
        self.rebind(qh, None);
    }

    fn remove_seat(&mut self, _: &Connection, qh: &QueueHandle<Self>, seat: wl_seat::WlSeat) {
        self.release(&seat, Capability::Keyboard);
        self.release(&seat, Capability::Pointer);
        // SCTK still lists the removed seat during this call, so skip it.
        self.rebind(qh, Some(&seat));
    }
}

impl App {
    /// Takes the keyboard or pointer of `seat` unless another seat already supplies one.
    fn bind(&mut self, qh: &QueueHandle<Self>, seat: &wl_seat::WlSeat, capability: Capability) {
        if capability == Capability::Keyboard && self.keyboard.is_none() {
            match self.seat.get_keyboard(qh, seat, None) {
                Ok(keyboard) => self.keyboard = Some((seat.clone(), keyboard)),
                Err(err) => eprintln!("penumbra-lock: cannot use the keyboard: {err}"),
            }
        }
        if capability == Capability::Pointer && self.pointer.is_none() {
            match self.seat.get_pointer(qh, seat) {
                Ok(pointer) => self.pointer = Some((seat.clone(), pointer)),
                Err(err) => eprintln!("penumbra-lock: cannot use the pointer: {err}"),
            }
        }
    }

    /// Releases the device of `capability` when `seat` owns it.
    fn release(&mut self, seat: &wl_seat::WlSeat, capability: Capability) {
        if capability == Capability::Keyboard
            && self
                .keyboard
                .as_ref()
                .is_some_and(|(owner, _)| owner == seat)
            && let Some((_, keyboard)) = self.keyboard.take()
        {
            keyboard.release();
        }
        if capability == Capability::Pointer
            && self
                .pointer
                .as_ref()
                .is_some_and(|(owner, _)| owner == seat)
            && let Some((_, pointer)) = self.pointer.take()
        {
            pointer.release();
            self.drag = None;
        }
    }

    /// Takes a missing keyboard or pointer from any seat that still has one, except `skip`.
    fn rebind(&mut self, qh: &QueueHandle<Self>, skip: Option<&wl_seat::WlSeat>) {
        let seats: Vec<wl_seat::WlSeat> = self.seat.seats().filter(|s| Some(s) != skip).collect();
        for seat in seats {
            let Some(info) = self.seat.info(&seat) else {
                continue;
            };
            if info.has_keyboard {
                self.bind(qh, &seat, Capability::Keyboard);
            }
            if info.has_pointer {
                self.bind(qh, &seat, Capability::Pointer);
            }
        }
    }
}

impl ProvidesRegistryState for App {
    fn registry(&mut self) -> &mut RegistryState {
        &mut self.registry
    }

    registry_handlers![OutputState, SeatState];
}

smithay_client_toolkit::delegate_registry!(App);
smithay_client_toolkit::delegate_dispatch2!(App);
