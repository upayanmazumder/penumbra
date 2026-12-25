//! Click-through overlay strips that draw the glow on the screen edges.
//!
//! Each lit output gets four strips: top and bottom span the full width, left and right fill the
//! height between them. The strips sit above all windows and pass every click through.
//!
//! The Wayland backend uses `zwlr_layer_shell_v1`. The X11 backend needs a compositing manager.
//! Both run a calloop loop on their own thread and draw only while the glow is visible.
//!
//! The effect contract is in `docs/spec/effects.md`. The `[glow]` and `[outputs]` sections of
//! `docs/spec/config.md` set the strip depth and the lit outputs.

// Without a backend feature the shared code has no caller.
#![cfg_attr(not(any(feature = "wayland", feature = "x11")), allow(dead_code))]

mod context;
mod error;
mod strip;
#[cfg(feature = "wayland")]
mod wayland;
#[cfg(feature = "x11")]
mod x11;

use std::collections::BTreeSet;
use std::sync::Arc;
use std::sync::mpsc;
use std::thread::JoinHandle;

use arc_swap::ArcSwap;
use penumbra_core::AudioFrame;
use penumbra_core::config::OutputsConfig;
use penumbra_render::{EffectRegistry, Gpu, RenderParams};
use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};

use crate::context::Context;
pub use crate::error::SurfaceError;

/// The display backend.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BackendKind {
    /// Wayland when `WAYLAND_DISPLAY` is set and the compositor has `zwlr_layer_shell_v1`.
    /// Otherwise X11 when `DISPLAY` is set.
    #[default]
    Auto,
    Wayland,
    X11,
}

/// State that other threads publish and the surface thread reads on every frame.
#[derive(Debug, Default)]
pub struct OverlayShared {
    pub audio: Arc<ArcSwap<AudioFrame>>,
    pub params: ArcSwap<RenderParams>,
}

/// Settings that change the set of strips or what they draw.
#[derive(Debug, Clone, PartialEq)]
pub struct OverlayConfig {
    /// The effect name. An unknown name draws `glow`.
    pub effect: String,
    /// The `[outputs]` section.
    pub outputs: OutputsConfig,
    /// Outputs hidden by a fullscreen window.
    pub suppressed_outputs: BTreeSet<String>,
    /// Hides all outputs, including any that connect later.
    pub suppress_all: bool,
    /// Holds an idle inhibitor while true. Wayland only.
    pub keep_awake: bool,
}

impl Default for OverlayConfig {
    fn default() -> Self {
        Self {
            effect: "glow".to_owned(),
            outputs: OutputsConfig::default(),
            suppressed_outputs: BTreeSet::new(),
            suppress_all: false,
            keep_awake: false,
        }
    }
}

impl OverlayConfig {
    pub(crate) fn is_lit(&self, name: &str) -> bool {
        !self.suppress_all
            && !self.suppressed_outputs.contains(name)
            && strip::is_lit(&self.outputs, name)
    }
}

/// A command for the surface thread.
#[derive(Debug, Clone, PartialEq)]
pub enum SurfaceCommand {
    /// Applies new settings.
    Configure(OverlayConfig),
    /// Draws one frame and keeps drawing while the glow is visible.
    Wake,
    /// Stops the surface thread.
    Shutdown,
}

/// One output as the backend sees it.
#[derive(Debug, Clone, PartialEq)]
pub struct OutputInfo {
    /// The connector name, for example `eDP-1`.
    pub name: String,
    /// Width in physical px.
    pub width: u32,
    /// Height in physical px.
    pub height: u32,
    pub scale: f64,
    /// True when the overlay draws on this output.
    pub lit: bool,
}

/// An event from the surface thread.
#[derive(Debug, Clone, PartialEq)]
pub enum OverlayEvent {
    /// The outputs changed, or the lit set changed.
    Outputs(Vec<OutputInfo>),
}

/// The handle to a running surface thread.
///
/// Dropping the handle stops the thread and waits for it.
#[derive(Debug)]
pub struct OverlayHandle {
    backend: BackendKind,
    commands: calloop::channel::Sender<SurfaceCommand>,
    events: UnboundedReceiver<OverlayEvent>,
    thread: Option<JoinHandle<Result<(), SurfaceError>>>,
}

impl OverlayHandle {
    /// Returns the backend that runs, never `Auto`.
    pub fn backend(&self) -> BackendKind {
        self.backend
    }

    /// Sends a command to the surface thread.
    pub fn send(&self, command: SurfaceCommand) -> Result<(), SurfaceError> {
        self.commands
            .send(command)
            .map_err(|_| SurfaceError::Closed)
    }

    /// Returns the event stream of the surface thread.
    pub fn events(&mut self) -> &mut UnboundedReceiver<OverlayEvent> {
        &mut self.events
    }

    /// Stops the surface thread and returns its result.
    pub fn join(mut self) -> Result<(), SurfaceError> {
        self.stop()
    }

    fn stop(&mut self) -> Result<(), SurfaceError> {
        let _ = self.commands.send(SurfaceCommand::Shutdown);
        match self.thread.take() {
            Some(thread) => thread.join().map_err(|_| SurfaceError::Closed)?,
            None => Ok(()),
        }
    }
}

impl Drop for OverlayHandle {
    fn drop(&mut self) {
        if let Err(error) = self.stop() {
            tracing::warn!(%error, "the surface thread failed");
        }
    }
}

/// The backends that `kind` tries, in order, given which display variables are set.
pub(crate) fn candidates(kind: BackendKind, wayland: bool, x11: bool) -> Vec<BackendKind> {
    match kind {
        BackendKind::Auto => [(wayland, BackendKind::Wayland), (x11, BackendKind::X11)]
            .into_iter()
            .filter_map(|(set, kind)| set.then_some(kind))
            .collect(),
        kind => vec![kind],
    }
}

fn env_set(name: &str) -> bool {
    std::env::var_os(name).is_some_and(|value| !value.is_empty())
}

/// Starts the overlay on its own thread.
///
/// The call returns once the backend has connected, so display errors such as
/// [`SurfaceError::NoDisplay`], [`SurfaceError::NoLayerShell`] and [`SurfaceError::NoCompositor`]
/// come back here.
pub fn spawn(
    kind: BackendKind,
    gpu: Arc<Gpu>,
    registry: Arc<EffectRegistry>,
    shared: Arc<OverlayShared>,
) -> Result<OverlayHandle, SurfaceError> {
    let order = candidates(kind, env_set("WAYLAND_DISPLAY"), env_set("DISPLAY"));
    if order.is_empty() {
        return Err(SurfaceError::NoDisplay);
    }
    let (commands, channel) = calloop::channel::channel();
    let (events_tx, events) = unbounded_channel();
    let (ready_tx, ready_rx) = mpsc::channel();
    let ctx = Context::new(gpu, registry, shared, events_tx);
    let thread = std::thread::Builder::new()
        .name("penumbra-surface".to_owned())
        .spawn(move || run(kind == BackendKind::Auto, &order, ctx, channel, ready_tx))
        .map_err(|err| SurfaceError::EventLoop(err.to_string()))?;
    match ready_rx.recv() {
        Ok(Ok(backend)) => Ok(OverlayHandle {
            backend,
            commands,
            events,
            thread: Some(thread),
        }),
        Ok(Err(error)) => {
            let _ = thread.join();
            Err(error)
        }
        Err(_) => match thread.join() {
            Ok(Err(error)) => Err(error),
            _ => Err(SurfaceError::Closed),
        },
    }
}

pub(crate) type Ready = mpsc::Sender<Result<BackendKind, SurfaceError>>;

fn run(
    auto: bool,
    order: &[BackendKind],
    ctx: Context,
    channel: calloop::channel::Channel<SurfaceCommand>,
    ready: Ready,
) -> Result<(), SurfaceError> {
    let mut last = SurfaceError::NoDisplay;
    for &kind in order {
        match start(kind, ctx.clone()) {
            Ok(backend) => {
                let _ = ready.send(Ok(kind));
                return backend.run(channel);
            }
            Err(error) => {
                tracing::debug!(%error, ?kind, "backend unavailable");
                // Auto falls back from Wayland quietly. It reports NoDisplay when nothing fits.
                if !(auto && kind == BackendKind::Wayland) {
                    last = error;
                }
            }
        }
    }
    let _ = ready.send(Err(last));
    Ok(())
}

/// A connected backend that runs until shutdown.
pub(crate) trait Backend {
    fn run(
        self: Box<Self>,
        channel: calloop::channel::Channel<SurfaceCommand>,
    ) -> Result<(), SurfaceError>;
}

fn start(kind: BackendKind, ctx: Context) -> Result<Box<dyn Backend>, SurfaceError> {
    match kind {
        #[cfg(feature = "wayland")]
        BackendKind::Wayland => wayland::connect(ctx).map(|b| Box::new(b) as Box<dyn Backend>),
        #[cfg(feature = "x11")]
        BackendKind::X11 => x11::connect(ctx).map(|b| Box::new(b) as Box<dyn Backend>),
        #[cfg(not(feature = "wayland"))]
        BackendKind::Wayland => Err(SurfaceError::Unsupported("Wayland")),
        #[cfg(not(feature = "x11"))]
        BackendKind::X11 => Err(SurfaceError::Unsupported("X11")),
        BackendKind::Auto => {
            drop(ctx);
            Err(SurfaceError::NoDisplay)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rstest::rstest;

    use BackendKind::{Auto, Wayland, X11};

    #[test]
    fn suppression_keeps_other_selected_outputs_lit() {
        let mut config = OverlayConfig::default();
        config.suppressed_outputs.insert("eDP-1".into());
        assert!(!config.is_lit("eDP-1"));
        assert!(config.is_lit("DP-1"));
        config.suppress_all = true;
        assert!(!config.is_lit("DP-1"));
        assert!(!config.is_lit("DP-new"));
    }

    #[rstest]
    #[case(Auto, true, true, vec![Wayland, X11])]
    #[case(Auto, false, true, vec![X11])]
    #[case(Auto, true, false, vec![Wayland])]
    #[case(Auto, false, false, vec![])]
    #[case(Wayland, false, false, vec![Wayland])]
    #[case(X11, true, false, vec![X11])]
    fn auto_prefers_wayland(
        #[case] kind: BackendKind,
        #[case] wayland: bool,
        #[case] x11: bool,
        #[case] expected: Vec<BackendKind>,
    ) {
        assert_eq!(candidates(kind, wayland, x11), expected);
    }
}
