//! Errors from the overlay surface.

use penumbra_render::RenderError;

/// An error from the overlay surface.
#[derive(Debug, thiserror::Error)]
pub enum SurfaceError {
    /// Neither `WAYLAND_DISPLAY` nor `DISPLAY` points to a usable display.
    #[error("no Wayland or X11 display is available")]
    NoDisplay,
    /// The Wayland compositor has no `zwlr_layer_shell_v1`.
    #[error("the Wayland compositor has no zwlr_layer_shell_v1")]
    NoLayerShell,
    /// No X11 compositing manager owns `_NET_WM_CM_S<screen>`.
    #[error("no X11 compositing manager is running")]
    NoCompositor,
    /// The X11 screen has no 32-bit TrueColor visual.
    #[error("the X11 screen has no 32-bit ARGB visual")]
    NoArgbVisual,
    /// The X11 server lacks a required extension.
    #[error("the X11 server has no {0} extension")]
    MissingExtension(&'static str),
    /// The crate was built without this backend.
    #[error("this build has no {0} backend")]
    Unsupported(&'static str),
    /// The connection to the display failed.
    #[error("cannot connect to the display: {0}")]
    Connect(String),
    /// The display server reported an error.
    #[error("display protocol error: {0}")]
    Protocol(String),
    /// The renderer failed.
    #[error(transparent)]
    Render(#[from] RenderError),
    /// The event loop failed.
    #[error("event loop error: {0}")]
    EventLoop(String),
    /// The surface thread is gone.
    #[error("the surface thread has stopped")]
    Closed,
}
