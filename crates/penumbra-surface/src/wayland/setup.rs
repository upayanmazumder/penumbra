//! Connecting to the compositor and creating wgpu surfaces.

use std::ffi::c_void;
use std::ptr::NonNull;

use calloop::EventLoop;
use calloop::channel::{Channel, Event as ChannelEvent};
use penumbra_render::wgpu;
use smithay_client_toolkit::compositor::CompositorState;
use smithay_client_toolkit::output::{OutputInfo as WlOutputInfo, OutputState};
use smithay_client_toolkit::reexports::calloop_wayland_source::WaylandSource;
use smithay_client_toolkit::registry::RegistryState;
use smithay_client_toolkit::shell::wlr_layer::LayerShell;
use wayland_client::globals::registry_queue_init;
use wayland_client::protocol::wl_output::Transform;
use wayland_client::protocol::wl_surface::WlSurface;
use wayland_client::{Connection, Proxy};

use super::handlers::Ignore;
use super::{Wayland, WaylandBackend};
use crate::context::Context;
use crate::{Backend, SurfaceCommand, SurfaceError};

/// Connects to the compositor and binds the globals.
pub(crate) fn connect(ctx: Context) -> Result<WaylandBackend, SurfaceError> {
    let conn = match Connection::connect_to_env() {
        Ok(conn) => conn,
        Err(err) => return Err(connect_error(err)),
    };
    let (globals, queue) = match registry_queue_init::<Wayland>(&conn) {
        Ok(pair) => pair,
        Err(err) => return Err(SurfaceError::Protocol(err.to_string())),
    };
    let qh = queue.handle();
    let layer_shell = match LayerShell::bind(&globals, &qh) {
        Ok(shell) => shell,
        Err(_) => return Err(SurfaceError::NoLayerShell),
    };
    let compositor = match CompositorState::bind(&globals, &qh) {
        Ok(compositor) => compositor,
        Err(err) => return Err(SurfaceError::Protocol(err.to_string())),
    };
    let event_loop = match EventLoop::try_new() {
        Ok(event_loop) => event_loop,
        Err(err) => return Err(SurfaceError::EventLoop(err.to_string())),
    };
    if let Err(err) = WaylandSource::new(conn.clone(), queue).insert(event_loop.handle()) {
        return Err(SurfaceError::EventLoop(err.to_string()));
    }
    let fractional = globals.bind(&qh, 1..=1, Ignore).ok();
    let viewporter = globals.bind(&qh, 1..=1, Ignore).ok();
    let idle = globals.bind(&qh, 1..=1, Ignore).ok();
    let state = Wayland {
        heads: Vec::new(),
        inhibitor: None,
        registry: RegistryState::new(&globals),
        outputs: OutputState::new(&globals, &qh),
        ctx,
        qh,
        compositor,
        layer_shell,
        fractional,
        viewporter,
        idle,
        conn,
        exit: false,
    };
    Ok(WaylandBackend { event_loop, state })
}

fn connect_error(err: wayland_client::ConnectError) -> SurfaceError {
    match err {
        wayland_client::ConnectError::NoCompositor => SurfaceError::NoDisplay,
        err => SurfaceError::Connect(err.to_string()),
    }
}

impl Backend for WaylandBackend {
    fn run(self: Box<Self>, channel: Channel<SurfaceCommand>) -> Result<(), SurfaceError> {
        let WaylandBackend {
            mut event_loop,
            mut state,
        } = *self;
        event_loop
            .handle()
            .insert_source(channel, |event, _, state: &mut Wayland| match event {
                ChannelEvent::Msg(command) => state.command(command),
                ChannelEvent::Closed => state.exit = true,
            })
            .map_err(|err| SurfaceError::EventLoop(err.to_string()))?;
        state.rebuild(None);
        while !state.exit {
            event_loop
                .dispatch(None, &mut state)
                .map_err(|err| SurfaceError::EventLoop(err.to_string()))?;
        }
        Ok(())
    }
}

/// The output size in logical px.
pub(super) fn logical_size(info: &WlOutputInfo) -> Option<(u32, u32)> {
    if let Some((width, height)) = info.logical_size {
        return Some((u32::try_from(width).ok()?, u32::try_from(height).ok()?));
    }
    let mode = info.modes.iter().find(|mode| mode.current)?;
    let scale = info.scale_factor.max(1);
    let (width, height) = (mode.dimensions.0 / scale, mode.dimensions.1 / scale);
    let (width, height) = match info.transform {
        Transform::_90 | Transform::_270 | Transform::Flipped90 | Transform::Flipped270 => {
            (height, width)
        }
        _ => (width, height),
    };
    Some((u32::try_from(width).ok()?, u32::try_from(height).ok()?))
}

pub(super) fn output_name(info: &WlOutputInfo) -> String {
    info.name
        .clone()
        .unwrap_or_else(|| format!("wl_output-{}", info.id))
}

/// Creates a wgpu surface on a strip's `wl_surface`.
pub(super) fn create_surface(
    gpu: &penumbra_render::Gpu,
    display: *mut c_void,
    surface: &WlSurface,
) -> Result<wgpu::Surface<'static>, SurfaceError> {
    let display = NonNull::new(display)
        .ok_or_else(|| SurfaceError::Protocol("no wl_display pointer".to_owned()))?;
    let window = NonNull::new(surface.id().as_ptr().cast())
        .ok_or_else(|| SurfaceError::Protocol("no wl_surface pointer".to_owned()))?;
    let target = wgpu::SurfaceTargetUnsafe::RawHandle {
        raw_display_handle: Some(wgpu::rwh::RawDisplayHandle::Wayland(
            wgpu::rwh::WaylandDisplayHandle::new(display),
        )),
        raw_window_handle: wgpu::rwh::RawWindowHandle::Wayland(
            wgpu::rwh::WaylandWindowHandle::new(window),
        ),
    };
    // SAFETY: `Wayland` owns the connection and drops its heads first, so the display outlives
    // the surface. The `wl_surface` belongs to the strip's layer surface, which the strip drops
    // after its target.
    unsafe { gpu.instance.create_surface_unsafe(target) }
        .map_err(|err| SurfaceError::Protocol(err.to_string()))
}
