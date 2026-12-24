//! The X11 backend.
//!
//! It watches `_NET_ACTIVE_WINDOW` on the root window and reads `_NET_WM_STATE_FULLSCREEN` of
//! the active window. The window counts for the RandR output that contains its center.

use std::collections::BTreeMap;
use std::fmt::Display;
use std::thread;

use x11rb::connection::{Connection as _, RequestConnection as _};
use x11rb::protocol::Event;
use x11rb::protocol::randr::{self, ConnectionExt as _};
use x11rb::protocol::xproto::{
    Atom, AtomEnum, ChangeWindowAttributesAux, ConnectionExt as _, EventMask, Window,
};
use x11rb::rust_connection::RustConnection;

use super::Reporter;
use crate::DesktopError;

/// Connects, checks RandR and starts the watcher thread.
pub(super) fn spawn(reporter: Reporter) -> Result<(), DesktopError> {
    let mut watcher = Watcher::connect()?;
    watcher.refresh_outputs().map_err(x11_error)?;
    watcher.track_active();
    thread::Builder::new()
        .name("penumbra-fullscreen".into())
        .spawn(move || watcher.run(reporter))?;
    Ok(())
}

fn x11_error(error: impl Display) -> DesktopError {
    DesktopError::X11(error.to_string())
}

/// A rectangle in root window coordinates.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Rect {
    x: i32,
    y: i32,
    width: i32,
    height: i32,
}

impl Rect {
    fn contains(self, (x, y): (i32, i32)) -> bool {
        x >= self.x && y >= self.y && x < self.x + self.width && y < self.y + self.height
    }
}

/// Returns the state of each output when the active window is fullscreen with this center.
fn output_states(outputs: &[(String, Rect)], center: Option<(i32, i32)>) -> BTreeMap<String, bool> {
    let mut states = BTreeMap::new();
    for (name, rect) in outputs {
        let covered = center.is_some_and(|point| rect.contains(point));
        // Cloned outputs share one CRTC. Any match counts for the name.
        *states.entry(name.clone()).or_insert(false) |= covered;
    }
    states
}

#[derive(Debug, Clone, Copy)]
struct Atoms {
    active_window: Atom,
    wm_state: Atom,
    fullscreen: Atom,
}

impl Atoms {
    fn intern(connection: &RustConnection) -> Result<Self, DesktopError> {
        let intern = |name: &[u8]| -> Result<Atom, DesktopError> {
            Ok(connection
                .intern_atom(false, name)
                .map_err(x11_error)?
                .reply()
                .map_err(x11_error)?
                .atom)
        };
        Ok(Self {
            active_window: intern(b"_NET_ACTIVE_WINDOW")?,
            wm_state: intern(b"_NET_WM_STATE")?,
            fullscreen: intern(b"_NET_WM_STATE_FULLSCREEN")?,
        })
    }
}

struct Watcher {
    connection: RustConnection,
    root: Window,
    atoms: Atoms,
    active: Option<Window>,
    outputs: Vec<(String, Rect)>,
}

impl Watcher {
    fn connect() -> Result<Self, DesktopError> {
        let (connection, screen) = x11rb::connect(None).map_err(x11_error)?;
        let root = connection
            .setup()
            .roots
            .get(screen)
            .map(|screen| screen.root)
            .ok_or_else(|| DesktopError::X11(format!("screen {screen} does not exist")))?;
        if connection
            .extension_information(randr::X11_EXTENSION_NAME)
            .map_err(x11_error)?
            .is_none()
        {
            return Err(DesktopError::Unsupported("the X server lacks RandR".into()));
        }
        connection
            .randr_query_version(1, 3)
            .map_err(x11_error)?
            .reply()
            .map_err(x11_error)?;

        let atoms = Atoms::intern(&connection)?;
        let mask = ChangeWindowAttributesAux::new().event_mask(EventMask::PROPERTY_CHANGE);
        connection
            .change_window_attributes(root, &mask)
            .map_err(x11_error)?
            .check()
            .map_err(x11_error)?;
        connection
            .randr_select_input(root, randr::NotifyMask::SCREEN_CHANGE)
            .map_err(x11_error)?
            .check()
            .map_err(x11_error)?;

        Ok(Self {
            connection,
            root,
            atoms,
            active: None,
            outputs: Vec::new(),
        })
    }

    /// Reads the name and area of every output that drives a CRTC.
    fn refresh_outputs(&mut self) -> Result<(), x11rb::errors::ReplyError> {
        let resources = self
            .connection
            .randr_get_screen_resources_current(self.root)?
            .reply()?;
        let stamp = resources.config_timestamp;
        let mut outputs = Vec::new();
        for output in resources.outputs {
            let info = self
                .connection
                .randr_get_output_info(output, stamp)?
                .reply()?;
            if info.crtc == x11rb::NONE {
                continue;
            }
            let crtc = self
                .connection
                .randr_get_crtc_info(info.crtc, stamp)?
                .reply()?;
            let rect = Rect {
                x: i32::from(crtc.x),
                y: i32::from(crtc.y),
                width: i32::from(crtc.width),
                height: i32::from(crtc.height),
            };
            outputs.push((String::from_utf8_lossy(&info.name).into_owned(), rect));
        }
        self.outputs = outputs;
        Ok(())
    }

    /// Follows `_NET_ACTIVE_WINDOW` and listens to the state and size of that window.
    fn track_active(&mut self) {
        let active = self
            .connection
            .get_property(
                false,
                self.root,
                self.atoms.active_window,
                AtomEnum::WINDOW,
                0,
                1,
            )
            .ok()
            .and_then(|cookie| cookie.reply().ok())
            .and_then(|reply| reply.value32().and_then(|mut values| values.next()))
            .filter(|&window| window != x11rb::NONE);
        if active == self.active {
            return;
        }
        if let Some(old) = self.active {
            let mask = ChangeWindowAttributesAux::new().event_mask(EventMask::NO_EVENT);
            if let Ok(cookie) = self.connection.change_window_attributes(old, &mask) {
                cookie.ignore_error();
            }
        }
        if let Some(new) = active {
            let mask = ChangeWindowAttributesAux::new()
                .event_mask(EventMask::PROPERTY_CHANGE | EventMask::STRUCTURE_NOTIFY);
            if let Ok(cookie) = self.connection.change_window_attributes(new, &mask) {
                cookie.ignore_error();
            }
        }
        self.active = active;
    }

    /// Returns the center of the active window when it is fullscreen.
    fn fullscreen_center(&self) -> Option<(i32, i32)> {
        let window = self.active?;
        let state = self
            .connection
            .get_property(false, window, self.atoms.wm_state, AtomEnum::ATOM, 0, 1024)
            .ok()?
            .reply()
            .ok()?;
        if !state.value32()?.any(|atom| atom == self.atoms.fullscreen) {
            return None;
        }
        let geometry = self.connection.get_geometry(window).ok()?.reply().ok()?;
        let origin = self
            .connection
            .translate_coordinates(window, self.root, 0, 0)
            .ok()?
            .reply()
            .ok()?;
        Some((
            i32::from(origin.dst_x) + i32::from(geometry.width) / 2,
            i32::from(origin.dst_y) + i32::from(geometry.height) / 2,
        ))
    }

    fn current(&self) -> BTreeMap<String, bool> {
        output_states(&self.outputs, self.fullscreen_center())
    }

    fn run(mut self, mut reporter: Reporter) {
        if !reporter.publish(self.current()) {
            return;
        }
        loop {
            let Ok(event) = self.connection.wait_for_event() else {
                return;
            };
            if !self.handle(&event) {
                continue;
            }
            // Handle the events that queued up before computing the state once.
            while let Ok(Some(event)) = self.connection.poll_for_event() {
                self.handle(&event);
            }
            if !reporter.publish(self.current()) {
                return;
            }
        }
    }

    /// Applies one event. Returns true when the state may have changed.
    fn handle(&mut self, event: &Event) -> bool {
        match event {
            Event::PropertyNotify(event)
                if event.window == self.root && event.atom == self.atoms.active_window =>
            {
                self.track_active();
                true
            }
            Event::PropertyNotify(event) => {
                Some(event.window) == self.active && event.atom == self.atoms.wm_state
            }
            Event::ConfigureNotify(event) => Some(event.window) == self.active,
            Event::RandrScreenChangeNotify(_) => {
                // A failed read keeps the old outputs until the next change.
                let _ = self.refresh_outputs();
                true
            }
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::{Rect, output_states};

    fn outputs() -> Vec<(String, Rect)> {
        vec![
            (
                "eDP-1".into(),
                Rect {
                    x: 0,
                    y: 0,
                    width: 1920,
                    height: 1080,
                },
            ),
            (
                "HDMI-1".into(),
                Rect {
                    x: 1920,
                    y: 0,
                    width: 2560,
                    height: 1440,
                },
            ),
        ]
    }

    #[rstest]
    #[case(None, false, false)]
    #[case(Some((960, 540)), true, false)]
    #[case(Some((1919, 1079)), true, false)]
    #[case(Some((1920, 0)), false, true)]
    #[case(Some((3200, 720)), false, true)]
    #[case(Some((960, 1200)), false, false)]
    fn maps_the_center_to_one_output(
        #[case] center: Option<(i32, i32)>,
        #[case] internal: bool,
        #[case] external: bool,
    ) {
        let states = output_states(&outputs(), center);
        assert_eq!(states.get("eDP-1"), Some(&internal));
        assert_eq!(states.get("HDMI-1"), Some(&external));
    }

    #[test]
    fn a_clone_counts_for_its_name() {
        let mut outputs = outputs();
        outputs.push(("eDP-1".into(), outputs[1].1));
        let states = output_states(&outputs, Some((3200, 720)));
        assert_eq!(states.get("eDP-1"), Some(&true));
    }
}
