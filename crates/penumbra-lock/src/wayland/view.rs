//! One lock surface and its renderer.

use std::ffi::c_void;
use std::ptr::NonNull;

use anyhow::Context as _;
use penumbra_render::cover::CoverFrame;
use penumbra_render::{Gpu, wgpu};
use smithay_client_toolkit::compositor::FrameCallbackData;
use smithay_client_toolkit::session_lock::SessionLockSurface;
use wayland_client::Proxy;
use wayland_client::protocol::wl_output::WlOutput;
use wayland_client::protocol::wl_surface::WlSurface;

use super::App;
use crate::clock;
use crate::draw::{Scene, SurfaceRenderer};
use crate::flow::Phase;
use crate::layout::{Layout, Show, layout};

/// A lock surface on one output.
pub(super) struct View {
    /// First, so that the wgpu surface drops before the `wl_surface`.
    renderer: Option<SurfaceRenderer>,
    pub(super) surface: SessionLockSurface,
    pub(super) output: WlOutput,
    /// The configured size in logical px.
    size: Option<(u32, u32)>,
    pub(super) scale: i32,
    /// True from a commit until the compositor asks for the next frame.
    pub(super) frame_pending: bool,
}

impl View {
    /// The size in physical px.
    fn physical(&self) -> Option<(u32, u32)> {
        let scale = u32::try_from(self.scale.max(1)).unwrap_or(1);
        self.size.map(|(w, h)| (w * scale, h * scale))
    }

    /// The layout in physical px.
    pub(super) fn layout(&self, show: Show) -> Option<Layout> {
        self.physical().map(|(w, h)| layout(w, h, show))
    }

    pub(super) fn is(&self, surface: &WlSurface) -> bool {
        self.surface.wl_surface() == surface
    }
}

impl App {
    /// Adds a lock surface for every output that has none.
    pub(super) fn add_views(&mut self) {
        let outputs: Vec<WlOutput> = self.outputs.outputs().collect();
        for output in outputs {
            self.add_view(output);
        }
    }

    pub(super) fn add_view(&mut self, output: WlOutput) {
        let Some(lock) = self.session.lock.as_deref() else {
            return;
        };
        if self.session.release != super::Release::Locked
            || self.views.iter().any(|v| v.output == output)
        {
            return;
        }
        let scale = self
            .outputs
            .info(&output)
            .map_or(1, |info| info.scale_factor.max(1));
        let surface = self.compositor.create_surface(&self.qh);
        let surface = lock.create_lock_surface(surface, &output, &self.qh);
        self.views.push(View {
            renderer: None,
            surface,
            output,
            size: None,
            scale,
            frame_pending: false,
        });
    }

    /// Takes a new size from the compositor and draws at once.
    pub(super) fn configure(&mut self, surface: &WlSurface, size: (u32, u32)) {
        let Some(i) = self.views.iter().position(|v| v.is(surface)) else {
            return;
        };
        self.views[i].size = Some(size);
        self.views[i].frame_pending = false;
        if let Err(err) = self.ensure_renderer(i) {
            eprintln!("penumbra-lock: cannot draw the lock surface: {err:#}");
            return;
        }
        let show = self.ui.show();
        if let Err(err) = self.draw(i, show) {
            eprintln!("penumbra-lock: cannot draw: {err:#}");
        }
    }

    /// Changes the buffer scale of a view.
    pub(super) fn set_scale(&mut self, surface: &WlSurface, scale: i32) {
        if let Some(view) = self.views.iter_mut().find(|v| v.is(surface)) {
            view.scale = scale.max(1);
        }
    }

    fn ensure_renderer(&mut self, i: usize) -> anyhow::Result<()> {
        let view = &mut self.views[i];
        let physical = view.physical().context("the view has no size")?;
        view.surface.wl_surface().set_buffer_scale(view.scale);
        match &mut view.renderer {
            Some(renderer) => renderer.resize(&self.gpu, physical),
            None => {
                let target = create_surface(&self.gpu, &self.conn, view.surface.wl_surface())?;
                view.renderer = Some(SurfaceRenderer::new(
                    &self.gpu,
                    &self.fonts,
                    target,
                    physical,
                )?);
            }
        }
        Ok(())
    }

    /// Draws view `i` unless its last frame is still pending.
    pub(super) fn draw(&mut self, i: usize, show: Show) -> anyhow::Result<()> {
        if self.views[i]
            .renderer
            .as_ref()
            .is_some_and(SurfaceRenderer::is_lost)
        {
            // A lost wgpu surface cannot recover. The next line makes a new one.
            self.views[i].renderer = None;
        }
        if self.views[i].frame_pending || self.views[i].size.is_none() {
            return Ok(());
        }
        self.ensure_renderer(i)?;
        let ui = &self.ui;
        let view = &mut self.views[i];
        let Some(layout) = view.layout(show) else {
            return Ok(());
        };
        let clock = clock::now(&ui.config.clock_format);
        let now = std::time::Instant::now();
        let scene = Scene {
            layout: &layout,
            clock: &clock,
            title: &ui.media.title,
            artists: &ui.media.artists,
            playing: ui.media.playing,
            volume: ui.volume.unwrap_or(0.0),
            dots: ui.flow.dots(),
            checking: ui.flow.phase() == Phase::Checking,
            wrong: ui.flow.shows_wrong(now),
            caps_lock: ui.caps_lock,
        };
        let frame = CoverFrame {
            time: ui.seconds(),
            beat: 0.0,
        };
        let wl_surface = view.surface.wl_surface().clone();
        let qh = &self.qh;
        let pending = &mut view.frame_pending;
        let Some(renderer) = view.renderer.as_mut() else {
            return Ok(());
        };
        let art = if show.track {
            ui.media.art.as_ref()
        } else {
            None
        };
        renderer.set_art(&self.gpu, art, &ui.media.title);
        renderer.draw(&self.gpu, ui.config.style, &frame, &scene, || {
            wl_surface.frame(qh, FrameCallbackData(wl_surface.clone()));
            *pending = true;
        })
    }
}

/// Creates a wgpu surface on a lock surface's `wl_surface`.
fn create_surface(
    gpu: &Gpu,
    conn: &wayland_client::Connection,
    surface: &WlSurface,
) -> anyhow::Result<wgpu::Surface<'static>> {
    let display = NonNull::new(conn.backend().display_ptr().cast::<c_void>())
        .context("no wl_display pointer")?;
    let window =
        NonNull::new(surface.id().as_ptr().cast::<c_void>()).context("no wl_surface pointer")?;
    let target = wgpu::SurfaceTargetUnsafe::RawHandle {
        raw_display_handle: Some(wgpu::rwh::RawDisplayHandle::Wayland(
            wgpu::rwh::WaylandDisplayHandle::new(display),
        )),
        raw_window_handle: wgpu::rwh::RawWindowHandle::Wayland(
            wgpu::rwh::WaylandWindowHandle::new(window),
        ),
    };
    // SAFETY: `App` owns the connection and drops its views first. A view drops its renderer,
    // and so the wgpu surface, before its `wl_surface`.
    unsafe { gpu.instance.create_surface_unsafe(target) }.context("cannot create the wgpu surface")
}
