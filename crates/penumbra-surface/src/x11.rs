//! The X11 backend: four override-redirect ARGB windows per lit output.
//!
//! The windows need a compositing manager for their alpha. Each one has the dock window type and
//! an empty input shape, so every click reaches the windows below. RandR reports the outputs.

mod image;
mod setup;

use std::sync::Arc;
use std::time::Duration;

use calloop::timer::{TimeoutAction, Timer};
use calloop::{EventLoop, LoopHandle};
use penumbra_render::{EffectTarget, wgpu};
use x11rb::connection::Connection as _;
use x11rb::protocol::Event;
use x11rb::protocol::randr::{self, ConnectionExt as _};
use x11rb::protocol::shape::{self, ConnectionExt as _};
use x11rb::protocol::xproto::{
    AtomEnum, ClipOrdering, ConnectionExt as _, CreateWindowAux, PropMode, Window, WindowClass,
};
use x11rb::wrapper::ConnectionExt as _;
use x11rb::xcb_ffi::XCBConnection;

use crate::context::{Context, Frame};
use crate::strip::{Edge, Rect, layout};
use crate::{OutputInfo, SurfaceCommand, SurfaceError};

use self::image::ImageTarget;
pub(crate) use self::setup::connect;

/// The frame interval while the glow is visible.
const GPU_INTERVAL: Duration = Duration::from_micros(16_667);
/// The frame interval of the `PutImage` fallback, capped at 30 fps.
const IMAGE_INTERVAL: Duration = Duration::from_micros(33_334);

fn protocol(err: impl std::fmt::Display) -> SurfaceError {
    SurfaceError::Protocol(err.to_string())
}

/// A connected X11 backend.
pub(crate) struct X11Backend {
    event_loop: EventLoop<'static, X11>,
    state: X11,
}

/// The state of the X11 event loop. Heads drop before the connection.
pub(crate) struct X11 {
    heads: Vec<Head>,
    ctx: Context,
    conn: Arc<XCBConnection>,
    screen: usize,
    root: Window,
    visual: u32,
    colormap: u32,
    window_type: u32,
    dock: u32,
    handle: LoopHandle<'static, X11>,
    ticking: bool,
    exit: bool,
}

/// One output in root window coordinates.
#[derive(Debug, Clone, PartialEq)]
struct Output {
    name: String,
    x: i16,
    y: i16,
    width: u32,
    height: u32,
}

struct Head {
    strips: Vec<Strip>,
    output: Output,
    band: u32,
}

enum Target {
    Gpu(Box<EffectTarget>),
    Image(ImageTarget),
}

/// One window and the target that draws into it. The target drops before the window.
struct Strip {
    target: Option<Target>,
    conn: Arc<XCBConnection>,
    window: Window,
    rect: Rect,
}

impl Drop for Strip {
    fn drop(&mut self) {
        self.target = None;
        let _ = self.conn.destroy_window(self.window);
    }
}

impl X11 {
    fn command(&mut self, command: SurfaceCommand) {
        match command {
            SurfaceCommand::Configure(config) => {
                self.ctx.config = config;
                self.rebuild();
                self.wake();
            }
            SurfaceCommand::Wake => self.wake(),
            SurfaceCommand::Shutdown => self.exit = true,
        }
    }

    fn drain_events(&mut self) {
        let mut changed = false;
        loop {
            match self.conn.poll_for_event() {
                Ok(Some(Event::RandrScreenChangeNotify(_) | Event::RandrNotify(_))) => {
                    changed = true;
                }
                Ok(Some(Event::Error(error))) => tracing::debug!(?error, "X11 error"),
                Ok(Some(_)) => {}
                Ok(None) => break,
                Err(error) => {
                    tracing::warn!(%error, "the X11 connection failed");
                    self.exit = true;
                    return;
                }
            }
        }
        if changed {
            self.rebuild();
            self.wake();
        }
    }

    /// Reads the connected outputs. A server without CRTCs gives the whole screen.
    fn read_outputs(&self) -> Result<Vec<Output>, SurfaceError> {
        let conn = &*self.conn;
        let resources = conn
            .randr_get_screen_resources_current(self.root)
            .map_err(protocol)?
            .reply()
            .map_err(protocol)?;
        let mut outputs = Vec::new();
        for &output in &resources.outputs {
            let info = conn
                .randr_get_output_info(output, resources.config_timestamp)
                .map_err(protocol)?
                .reply()
                .map_err(protocol)?;
            if info.connection != randr::Connection::CONNECTED || info.crtc == x11rb::NONE {
                continue;
            }
            let crtc = conn
                .randr_get_crtc_info(info.crtc, resources.config_timestamp)
                .map_err(protocol)?
                .reply()
                .map_err(protocol)?;
            if crtc.width == 0 || crtc.height == 0 {
                continue;
            }
            outputs.push(Output {
                name: String::from_utf8_lossy(&info.name).into_owned(),
                x: crtc.x,
                y: crtc.y,
                width: u32::from(crtc.width),
                height: u32::from(crtc.height),
            });
        }
        if outputs.is_empty() {
            let screen = &conn.setup().roots[self.screen];
            outputs.push(Output {
                name: "screen".to_owned(),
                x: 0,
                y: 0,
                width: u32::from(screen.width_in_pixels),
                height: u32::from(screen.height_in_pixels),
            });
        }
        Ok(outputs)
    }

    fn rebuild(&mut self) {
        let outputs = match self.read_outputs() {
            Ok(outputs) => outputs,
            Err(error) => {
                tracing::warn!(%error, "cannot read the X11 outputs");
                return;
            }
        };
        let band = self.ctx.frame().band();
        let lit: Vec<&Output> = outputs
            .iter()
            .filter(|output| self.ctx.is_lit(&output.name))
            .collect();
        self.heads
            .retain(|head| head.band == band && lit.contains(&&head.output));
        for output in lit {
            if !self.heads.iter().any(|head| head.output == *output) {
                match self.new_head(output.clone(), band) {
                    Ok(head) => self.heads.push(head),
                    Err(error) => {
                        tracing::warn!(%error, output = output.name, "cannot create strips")
                    }
                }
            }
        }
        let _ = self.conn.flush();
        let info = outputs
            .into_iter()
            .map(|output| OutputInfo {
                lit: self.heads.iter().any(|head| head.output == output),
                name: output.name,
                width: output.width,
                height: output.height,
                scale: 1.0,
            })
            .collect();
        self.ctx.emit_outputs(info);
    }

    fn new_head(&self, output: Output, band: u32) -> Result<Head, SurfaceError> {
        let mut strips = Vec::new();
        for edge in Edge::ALL {
            if let Some(rect) = layout(edge, output.width, output.height, band) {
                strips.push(self.new_strip(&output, rect)?);
            }
        }
        tracing::debug!(name = output.name, band, "created strips");
        Ok(Head {
            strips,
            output,
            band,
        })
    }

    fn new_strip(&self, output: &Output, rect: Rect) -> Result<Strip, SurfaceError> {
        let conn = &*self.conn;
        let window = conn.generate_id().map_err(protocol)?;
        let aux = CreateWindowAux::new()
            .background_pixel(0)
            .border_pixel(0)
            .colormap(self.colormap)
            .override_redirect(1);
        conn.create_window(
            32,
            window,
            self.root,
            output.x.saturating_add(rect.x as i16),
            output.y.saturating_add(rect.y as i16),
            rect.width as u16,
            rect.height as u16,
            0,
            WindowClass::INPUT_OUTPUT,
            self.visual,
            &aux,
        )
        .map_err(protocol)?;
        let mut strip = Strip {
            target: None,
            conn: self.conn.clone(),
            window,
            rect,
        };
        conn.change_property32(
            PropMode::REPLACE,
            window,
            self.window_type,
            AtomEnum::ATOM,
            &[self.dock],
        )
        .map_err(protocol)?;
        conn.change_property8(
            PropMode::REPLACE,
            window,
            AtomEnum::WM_CLASS,
            AtomEnum::STRING,
            b"penumbra\0penumbra\0",
        )
        .map_err(protocol)?;
        conn.shape_rectangles(
            shape::SO::SET,
            shape::SK::INPUT,
            ClipOrdering::UNSORTED,
            window,
            0,
            0,
            &[],
        )
        .map_err(protocol)?;
        conn.map_window(window).map_err(protocol)?;
        conn.flush().map_err(protocol)?;
        strip.target = Some(self.new_target(window, rect)?);
        Ok(strip)
    }

    fn new_target(&self, window: Window, rect: Rect) -> Result<Target, SurfaceError> {
        let gpu = self.ctx.gpu.clone();
        let surface = self.create_surface(window)?;
        match EffectTarget::new(
            gpu,
            self.ctx.registry.clone(),
            surface,
            rect.width,
            rect.height,
        ) {
            Ok(target) => Ok(Target::Gpu(Box::new(target))),
            Err(error) => {
                tracing::debug!(%error, "using the PutImage fallback");
                Ok(Target::Image(ImageTarget::new(&self.conn, window, rect)?))
            }
        }
    }

    fn create_surface(&self, window: Window) -> Result<wgpu::Surface<'static>, SurfaceError> {
        let connection = std::ptr::NonNull::new(self.conn.get_raw_xcb_connection());
        let window = std::num::NonZeroU32::new(window)
            .ok_or_else(|| SurfaceError::Protocol("window id 0".to_owned()))?;
        let mut handle = wgpu::rwh::XcbWindowHandle::new(window);
        handle.visual_id = std::num::NonZeroU32::new(self.visual);
        let target = wgpu::SurfaceTargetUnsafe::RawHandle {
            raw_display_handle: Some(wgpu::rwh::RawDisplayHandle::Xcb(
                wgpu::rwh::XcbDisplayHandle::new(connection, self.screen as i32),
            )),
            raw_window_handle: wgpu::rwh::RawWindowHandle::Xcb(handle),
        };
        // SAFETY: every strip holds the connection, and the strip drops its target before it
        // destroys the window.
        unsafe { self.ctx.gpu.instance.create_surface_unsafe(target) }.map_err(protocol)
    }

    /// Draws every strip once. Returns true when the frame was visible.
    fn draw_all(&mut self) -> bool {
        let frame = self.ctx.frame();
        if self.heads.iter().any(|head| head.band != frame.band()) {
            self.rebuild();
        }
        for head in &mut self.heads {
            let output = (head.output.width, head.output.height);
            for strip in &mut head.strips {
                draw(&self.ctx, &frame, strip, output);
            }
        }
        let _ = self.conn.flush();
        frame.visible()
    }

    fn interval(&self) -> Duration {
        let image = self
            .heads
            .iter()
            .flat_map(|head| &head.strips)
            .any(|strip| matches!(strip.target, Some(Target::Image(_))));
        if image { IMAGE_INTERVAL } else { GPU_INTERVAL }
    }

    /// Draws one frame and keeps a frame timer running while the glow is visible.
    fn wake(&mut self) {
        if self.ticking || !self.draw_all() {
            return;
        }
        self.ticking = true;
        let timer = Timer::from_duration(self.interval());
        let inserted = self.handle.insert_source(timer, |_, _, state: &mut X11| {
            if !state.exit && state.draw_all() {
                TimeoutAction::ToDuration(state.interval())
            } else {
                state.ticking = false;
                TimeoutAction::Drop
            }
        });
        if let Err(error) = inserted {
            tracing::warn!(%error, "cannot start the frame timer");
            self.ticking = false;
        }
    }
}

fn draw(ctx: &Context, frame: &Frame, strip: &mut Strip, output: (u32, u32)) {
    let u = frame.uniforms(strip.rect, output, 1.0);
    let result = match &mut strip.target {
        Some(Target::Gpu(target)) => target.render(ctx.effect(), &u).map_err(SurfaceError::from),
        Some(Target::Image(target)) => target.render(ctx, &u),
        None => Ok(()),
    };
    if let Err(error) = result {
        tracing::warn!(%error, "cannot draw a strip");
    }
}
