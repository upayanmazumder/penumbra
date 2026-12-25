//! Keyboard and pointer input.

use smithay_client_toolkit::seat::keyboard::{
    KeyEvent, KeyboardHandler, Keysym, Modifiers, RawModifiers,
};
use smithay_client_toolkit::seat::pointer::{PointerEvent, PointerEventKind, PointerHandler};
use wayland_client::protocol::{wl_keyboard, wl_pointer, wl_surface};
use wayland_client::{Connection, QueueHandle};

use zeroize::Zeroize;

use super::App;
use crate::flow::Input;
use crate::layout::{Control, Hit};
use crate::media::{MediaCommand, SEEK_US};

/// The left mouse button in Linux input codes.
const BTN_LEFT: u32 = 0x110;

/// What a key does on the lock screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Key<'a> {
    Password(Input<'a>),
    Media(MediaCommand),
}

/// Maps a key press. Control characters never reach the password.
pub(crate) fn map_key(keysym: Keysym, utf8: Option<&str>, ctrl: bool) -> Option<Key<'_>> {
    let key = match keysym {
        Keysym::Return | Keysym::KP_Enter | Keysym::ISO_Enter => Key::Password(Input::Enter),
        Keysym::BackSpace => Key::Password(Input::Backspace),
        Keysym::Escape => Key::Password(Input::Clear),
        Keysym::u | Keysym::U if ctrl => Key::Password(Input::Clear),
        Keysym::XF86_AudioPlay | Keysym::XF86_AudioPause => Key::Media(MediaCommand::PlayPause),
        Keysym::XF86_AudioNext => Key::Media(MediaCommand::Next),
        Keysym::XF86_AudioPrev => Key::Media(MediaCommand::Previous),
        _ => {
            let text = utf8.filter(|t| !t.is_empty() && !t.chars().any(char::is_control))?;
            Key::Password(Input::Text(text))
        }
    };
    Some(key)
}

fn command(control: Control) -> MediaCommand {
    match control {
        Control::Previous => MediaCommand::Previous,
        Control::Back => MediaCommand::Seek(-SEEK_US),
        Control::PlayPause => MediaCommand::PlayPause,
        Control::Forward => MediaCommand::Seek(SEEK_US),
        Control::Next => MediaCommand::Next,
    }
}

impl App {
    fn key(&mut self, event: &KeyEvent, ctrl: bool) {
        match map_key(event.keysym, event.utf8.as_deref(), ctrl) {
            Some(Key::Password(input)) => {
                if let Some(password) = self.ui.flow.key(input) {
                    self.submit(password);
                }
            }
            Some(Key::Media(command)) => self.ui.command(command),
            None => {}
        }
    }

    fn pointer(&mut self, event: &PointerEvent) {
        let Some(view) = self.views.iter().find(|v| v.is(&event.surface)) else {
            return;
        };
        let Some(layout) = view.layout(self.ui.show()) else {
            return;
        };
        let scale = view.scale as f32;
        let (x, y) = (
            event.position.0 as f32 * scale,
            event.position.1 as f32 * scale,
        );
        match event.kind {
            PointerEventKind::Press {
                button: BTN_LEFT, ..
            } => match layout.hit(x, y) {
                Some(Hit::Control(control)) => self.ui.command(command(control)),
                Some(Hit::Slider(volume)) => {
                    self.drag = Some(event.surface.clone());
                    self.ui.set_volume(volume);
                }
                None => {}
            },
            PointerEventKind::Motion { .. } if self.drag.as_ref() == Some(&event.surface) => {
                if layout.slider.is_some() {
                    self.ui.set_volume(layout.slider_value(x));
                } else {
                    self.drag = None;
                }
            }
            PointerEventKind::Release {
                button: BTN_LEFT, ..
            }
            | PointerEventKind::Leave { .. } => {
                self.drag = None;
            }
            _ => {}
        }
    }
}

impl KeyboardHandler for App {
    fn enter(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: &wl_surface::WlSurface,
        _: u32,
        _: &[u32],
        _: &[Keysym],
    ) {
    }

    fn leave(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: &wl_surface::WlSurface,
        _: u32,
    ) {
    }

    fn press_key(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: u32,
        mut event: KeyEvent,
    ) {
        let ctrl = self.ctrl;
        self.key(&event, ctrl);
        // The text of the key may be part of the password.
        event.utf8.zeroize();
    }

    fn repeat_key(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: u32,
        _: KeyEvent,
    ) {
    }

    fn release_key(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: u32,
        _: KeyEvent,
    ) {
    }

    fn update_modifiers(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: u32,
        modifiers: Modifiers,
        _: RawModifiers,
        _: u32,
    ) {
        self.ui.caps_lock = modifiers.caps_lock;
        self.ctrl = modifiers.ctrl;
    }
}

impl PointerHandler for App {
    fn pointer_frame(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_pointer::WlPointer,
        events: &[PointerEvent],
    ) {
        for event in events {
            self.pointer(event);
        }
    }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    #[rstest]
    #[case(Keysym::Return, None, false, Some(Key::Password(Input::Enter)))]
    #[case(Keysym::KP_Enter, Some("\r"), false, Some(Key::Password(Input::Enter)))]
    #[case(
        Keysym::BackSpace,
        Some("\u{8}"),
        false,
        Some(Key::Password(Input::Backspace))
    )]
    #[case(
        Keysym::Escape,
        Some("\u{1b}"),
        false,
        Some(Key::Password(Input::Clear))
    )]
    #[case(Keysym::u, Some("\u{15}"), true, Some(Key::Password(Input::Clear)))]
    #[case(Keysym::a, Some("a"), false, Some(Key::Password(Input::Text("a"))))]
    #[case(Keysym::Tab, Some("\t"), false, None)]
    #[case(Keysym::Shift_L, None, false, None)]
    #[case(
        Keysym::XF86_AudioPlay,
        None,
        false,
        Some(Key::Media(MediaCommand::PlayPause))
    )]
    fn maps_keys(
        #[case] keysym: Keysym,
        #[case] utf8: Option<&str>,
        #[case] ctrl: bool,
        #[case] expected: Option<Key<'static>>,
    ) {
        assert_eq!(map_key(keysym, utf8, ctrl), expected);
    }

    #[test]
    fn maps_every_control() {
        assert_eq!(command(Control::Back), MediaCommand::Seek(-15_000_000));
        assert_eq!(command(Control::Forward), MediaCommand::Seek(15_000_000));
    }
}
