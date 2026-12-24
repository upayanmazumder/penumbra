//! Fullscreen state per output.
//!
//! Wayland uses `zwlr_foreign_toplevel_manager_v1`. X11 uses `_NET_ACTIVE_WINDOW`,
//! `_NET_WM_STATE_FULLSCREEN` and RandR. Each backend runs on its own thread.

#[cfg(feature = "wayland")]
mod wayland;
#[cfg(feature = "x11")]
mod x11;

use std::collections::BTreeMap;

use penumbra_core::Event;
use tokio::sync::mpsc;

use crate::DesktopError;

/// The display server that a [`FullscreenWatcher`] watches.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Backend {
    /// A wlroots compositor with `zwlr_foreign_toplevel_manager_v1`.
    Wayland,
    /// An X11 server with an EWMH window manager.
    X11,
}

/// A change of the fullscreen state of one output.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FullscreenChange {
    /// The output name, for example `eDP-1`.
    pub output: String,
    /// True while the output shows a fullscreen window.
    pub fullscreen: bool,
}

impl From<FullscreenChange> for Event {
    fn from(change: FullscreenChange) -> Self {
        Event::FullscreenChanged {
            output: change.output,
            fullscreen: change.fullscreen,
        }
    }
}

/// Watches which outputs show a fullscreen window.
///
/// The first changes report every known output. Later changes report only the outputs that
/// changed. [`FullscreenWatcher::recv`] returns `None` when the backend thread stops.
#[derive(Debug)]
pub struct FullscreenWatcher {
    backend: Backend,
    changes: mpsc::UnboundedReceiver<FullscreenChange>,
}

impl FullscreenWatcher {
    /// Starts the watcher for the current session.
    ///
    /// It picks Wayland when `WAYLAND_DISPLAY` is set and X11 when `DISPLAY` is set.
    /// It returns [`DesktopError::Unsupported`] when neither works.
    pub fn spawn() -> Result<Self, DesktopError> {
        if std::env::var_os("WAYLAND_DISPLAY").is_some() {
            return Self::wayland();
        }
        if std::env::var_os("DISPLAY").is_some() {
            return Self::x11();
        }
        Err(DesktopError::Unsupported(
            "neither WAYLAND_DISPLAY nor DISPLAY is set".into(),
        ))
    }

    /// Starts the Wayland watcher.
    ///
    /// It returns [`DesktopError::Unsupported`] when the compositor lacks
    /// `zwlr_foreign_toplevel_manager_v1`, as KDE does.
    pub fn wayland() -> Result<Self, DesktopError> {
        #[cfg(feature = "wayland")]
        {
            let (sender, changes) = mpsc::unbounded_channel();
            wayland::spawn(Reporter::new(sender))?;
            Ok(Self {
                backend: Backend::Wayland,
                changes,
            })
        }
        #[cfg(not(feature = "wayland"))]
        {
            Err(DesktopError::Unsupported(
                "penumbra-desktop was built without the wayland feature".into(),
            ))
        }
    }

    /// Starts the X11 watcher.
    pub fn x11() -> Result<Self, DesktopError> {
        #[cfg(feature = "x11")]
        {
            let (sender, changes) = mpsc::unbounded_channel();
            x11::spawn(Reporter::new(sender))?;
            Ok(Self {
                backend: Backend::X11,
                changes,
            })
        }
        #[cfg(not(feature = "x11"))]
        {
            Err(DesktopError::Unsupported(
                "penumbra-desktop was built without the x11 feature".into(),
            ))
        }
    }

    /// Returns the backend that this watcher uses.
    pub fn backend(&self) -> Backend {
        self.backend
    }

    /// Waits for the next change.
    pub async fn recv(&mut self) -> Option<FullscreenChange> {
        self.changes.recv().await
    }
}

/// Sends the outputs whose state differs from the last report.
// Only the backends use it, so a build without both features leaves it unused.
#[cfg_attr(not(any(feature = "wayland", feature = "x11")), allow(dead_code))]
#[derive(Debug)]
pub(crate) struct Reporter {
    sender: mpsc::UnboundedSender<FullscreenChange>,
    last: BTreeMap<String, bool>,
}

#[cfg_attr(not(any(feature = "wayland", feature = "x11")), allow(dead_code))]
impl Reporter {
    pub(crate) fn new(sender: mpsc::UnboundedSender<FullscreenChange>) -> Self {
        Self {
            sender,
            last: BTreeMap::new(),
        }
    }

    /// Takes the full current state. Outputs that are gone drop out silently.
    ///
    /// Returns false when the receiver is gone and the thread should stop.
    pub(crate) fn publish(&mut self, current: BTreeMap<String, bool>) -> bool {
        for (output, &fullscreen) in &current {
            if self.last.get(output) == Some(&fullscreen) {
                continue;
            }
            let change = FullscreenChange {
                output: output.clone(),
                fullscreen,
            };
            if self.sender.send(change).is_err() {
                return false;
            }
        }
        self.last = current;
        !self.sender.is_closed()
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use penumbra_core::Event;
    use tokio::sync::mpsc;

    use super::{FullscreenChange, Reporter};

    fn state(entries: &[(&str, bool)]) -> BTreeMap<String, bool> {
        entries
            .iter()
            .map(|&(name, fullscreen)| (name.to_owned(), fullscreen))
            .collect()
    }

    fn drain(receiver: &mut mpsc::UnboundedReceiver<FullscreenChange>) -> Vec<(String, bool)> {
        let mut out = Vec::new();
        while let Ok(change) = receiver.try_recv() {
            out.push((change.output, change.fullscreen));
        }
        out
    }

    #[test]
    fn reporter_sends_all_outputs_first_and_then_only_changes() {
        let (sender, mut receiver) = mpsc::unbounded_channel();
        let mut reporter = Reporter::new(sender);

        assert!(reporter.publish(state(&[("DP-1", false), ("eDP-1", false)])));
        assert_eq!(
            drain(&mut receiver),
            vec![("DP-1".into(), false), ("eDP-1".into(), false)]
        );

        assert!(reporter.publish(state(&[("DP-1", false), ("eDP-1", true)])));
        assert_eq!(drain(&mut receiver), vec![("eDP-1".into(), true)]);

        assert!(reporter.publish(state(&[("DP-1", false), ("eDP-1", true)])));
        assert!(drain(&mut receiver).is_empty());
    }

    #[test]
    fn reporter_reports_a_returning_output_again() {
        let (sender, mut receiver) = mpsc::unbounded_channel();
        let mut reporter = Reporter::new(sender);

        reporter.publish(state(&[("HDMI-A-1", true)]));
        reporter.publish(state(&[]));
        reporter.publish(state(&[("HDMI-A-1", true)]));
        assert_eq!(
            drain(&mut receiver),
            vec![("HDMI-A-1".into(), true), ("HDMI-A-1".into(), true)]
        );
    }

    #[test]
    fn reporter_stops_when_the_receiver_is_gone() {
        let (sender, receiver) = mpsc::unbounded_channel();
        let mut reporter = Reporter::new(sender);
        drop(receiver);
        assert!(!reporter.publish(state(&[("eDP-1", true)])));
    }

    #[test]
    fn change_converts_to_the_event() {
        let change = FullscreenChange {
            output: "eDP-1".into(),
            fullscreen: true,
        };
        assert_eq!(
            Event::from(change),
            Event::FullscreenChanged {
                output: "eDP-1".into(),
                fullscreen: true
            }
        );
    }
}
