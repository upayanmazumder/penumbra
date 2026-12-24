//! Connecting to the X server.

use std::os::fd::{AsFd, BorrowedFd};
use std::sync::Arc;

use calloop::channel::{Channel, Event as ChannelEvent};
use calloop::generic::Generic;
use calloop::{EventLoop, Interest, Mode, PostAction};
use x11rb::connection::{Connection as _, RequestConnection as _};
use x11rb::protocol::randr::{self, ConnectionExt as _};
use x11rb::protocol::shape;
use x11rb::protocol::xproto::{ColormapAlloc, ConnectionExt as _, Screen, VisualClass, Window};
use x11rb::xcb_ffi::XCBConnection;

use super::{X11, X11Backend, protocol};
use crate::context::Context;
use crate::{Backend, SurfaceCommand, SurfaceError};

struct ConnFd(Arc<XCBConnection>);

impl AsFd for ConnFd {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.0.as_fd()
    }
}

/// Connects to the X server and checks for a compositing manager.
pub(crate) fn connect(ctx: Context) -> Result<X11Backend, SurfaceError> {
    build(setup()?, ctx)
}

struct Setup {
    conn: Arc<XCBConnection>,
    screen: usize,
    root: Window,
    visual: u32,
    colormap: u32,
    window_type: u32,
    dock: u32,
}

fn setup() -> Result<Setup, SurfaceError> {
    let (conn, screen) = XCBConnection::connect(None).map_err(|err| match err {
        x11rb::errors::ConnectError::DisplayParsingError(_) => SurfaceError::NoDisplay,
        err => SurfaceError::Connect(err.to_string()),
    })?;
    let root = conn.setup().roots[screen].root;
    check_compositor(&conn, screen)?;
    for (name, label) in [
        (randr::X11_EXTENSION_NAME, "RandR"),
        (shape::X11_EXTENSION_NAME, "SHAPE"),
    ] {
        if conn
            .extension_information(name)
            .map_err(protocol)?
            .is_none()
        {
            return Err(SurfaceError::MissingExtension(label));
        }
    }
    conn.randr_query_version(1, 5)
        .map_err(protocol)?
        .reply()
        .map_err(protocol)?;
    let visual = argb_visual(&conn.setup().roots[screen]).ok_or(SurfaceError::NoArgbVisual)?;
    let colormap = conn.generate_id().map_err(protocol)?;
    conn.create_colormap(ColormapAlloc::NONE, colormap, root, visual)
        .map_err(protocol)?;
    let notify = randr::NotifyMask::SCREEN_CHANGE
        | randr::NotifyMask::OUTPUT_CHANGE
        | randr::NotifyMask::CRTC_CHANGE;
    conn.randr_select_input(root, notify).map_err(protocol)?;
    Ok(Setup {
        window_type: atom(&conn, "_NET_WM_WINDOW_TYPE")?,
        dock: atom(&conn, "_NET_WM_WINDOW_TYPE_DOCK")?,
        conn: Arc::new(conn),
        screen,
        root,
        visual,
        colormap,
    })
}

fn atom(conn: &XCBConnection, name: &str) -> Result<u32, SurfaceError> {
    Ok(conn
        .intern_atom(false, name.as_bytes())
        .map_err(protocol)?
        .reply()
        .map_err(protocol)?
        .atom)
}

/// Fails with [`SurfaceError::NoCompositor`] when nobody owns `_NET_WM_CM_S<screen>`.
fn check_compositor(conn: &XCBConnection, screen: usize) -> Result<(), SurfaceError> {
    let selection = atom(conn, &format!("_NET_WM_CM_S{screen}"))?;
    let owner = conn
        .get_selection_owner(selection)
        .map_err(protocol)?
        .reply()
        .map_err(protocol)?
        .owner;
    if owner == x11rb::NONE {
        return Err(SurfaceError::NoCompositor);
    }
    Ok(())
}

/// The first 32-bit TrueColor visual of the screen.
fn argb_visual(screen: &Screen) -> Option<u32> {
    screen
        .allowed_depths
        .iter()
        .filter(|depth| depth.depth == 32)
        .flat_map(|depth| &depth.visuals)
        .find(|visual| visual.class == VisualClass::TRUE_COLOR)
        .map(|visual| visual.visual_id)
}

fn build(setup: Setup, ctx: Context) -> Result<X11Backend, SurfaceError> {
    let event_loop: EventLoop<'static, X11> = match EventLoop::try_new() {
        Ok(event_loop) => event_loop,
        Err(err) => return Err(SurfaceError::EventLoop(err.to_string())),
    };
    let source = Generic::new(ConnFd(setup.conn.clone()), Interest::READ, Mode::Level);
    let inserted = event_loop
        .handle()
        .insert_source(source, |_, _, state: &mut X11| {
            state.drain_events();
            Ok(PostAction::Continue)
        });
    if let Err(err) = inserted {
        return Err(SurfaceError::EventLoop(err.to_string()));
    }
    let state = X11 {
        heads: Vec::new(),
        ctx,
        conn: setup.conn,
        screen: setup.screen,
        root: setup.root,
        visual: setup.visual,
        colormap: setup.colormap,
        window_type: setup.window_type,
        dock: setup.dock,
        handle: event_loop.handle(),
        ticking: false,
        exit: false,
    };
    Ok(X11Backend { event_loop, state })
}

impl Backend for X11Backend {
    fn run(self: Box<Self>, channel: Channel<SurfaceCommand>) -> Result<(), SurfaceError> {
        let X11Backend {
            mut event_loop,
            mut state,
        } = *self;
        event_loop
            .handle()
            .insert_source(channel, |event, _, state: &mut X11| match event {
                ChannelEvent::Msg(command) => state.command(command),
                ChannelEvent::Closed => state.exit = true,
            })
            .map_err(|err| SurfaceError::EventLoop(err.to_string()))?;
        state.rebuild();
        while !state.exit {
            // libxcb may hold read events that the fd no longer signals.
            state.drain_events();
            let _ = state.conn.flush();
            event_loop
                .dispatch(None, &mut state)
                .map_err(|err| SurfaceError::EventLoop(err.to_string()))?;
        }
        Ok(())
    }
}
