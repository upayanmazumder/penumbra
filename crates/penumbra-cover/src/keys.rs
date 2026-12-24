//! The keyboard map of the viewer.

use winit::keyboard::{Key, NamedKey};

/// The seek step of `Left` and `Right` in microseconds.
pub(crate) const SEEK_STEP_US: i64 = 15_000_000;

/// What a key press does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Action {
    PlayPause,
    /// Moves the position by a signed offset in microseconds.
    Seek(i64),
    Previous,
    Next,
    NextStyle,
    ToggleFullscreen,
    Quit,
}

/// Maps a key press to its action. `repeat` is true for a held key, which only seeks.
pub(crate) fn action(key: &Key, shift: bool, repeat: bool) -> Option<Action> {
    let action = match key {
        Key::Named(NamedKey::Space) => Action::PlayPause,
        Key::Named(NamedKey::ArrowLeft) if shift => Action::Previous,
        Key::Named(NamedKey::ArrowRight) if shift => Action::Next,
        Key::Named(NamedKey::ArrowLeft) => Action::Seek(-SEEK_STEP_US),
        Key::Named(NamedKey::ArrowRight) => Action::Seek(SEEK_STEP_US),
        Key::Named(NamedKey::Escape) => Action::Quit,
        Key::Character(c) => match c.to_lowercase().as_str() {
            "s" => Action::NextStyle,
            "f" => Action::ToggleFullscreen,
            "q" => Action::Quit,
            _ => return None,
        },
        _ => return None,
    };
    if repeat && !matches!(action, Action::Seek(_)) {
        return None;
    }
    Some(action)
}

#[cfg(test)]
mod tests {
    use rstest::rstest;
    use winit::keyboard::SmolStr;

    use super::*;

    fn ch(c: &str) -> Key {
        Key::Character(SmolStr::new(c))
    }

    #[rstest]
    #[case(Key::Named(NamedKey::Space), false, Some(Action::PlayPause))]
    #[case(Key::Named(NamedKey::ArrowLeft), false, Some(Action::Seek(-15_000_000)))]
    #[case(
        Key::Named(NamedKey::ArrowRight),
        false,
        Some(Action::Seek(15_000_000))
    )]
    #[case(Key::Named(NamedKey::ArrowLeft), true, Some(Action::Previous))]
    #[case(Key::Named(NamedKey::ArrowRight), true, Some(Action::Next))]
    #[case(ch("s"), false, Some(Action::NextStyle))]
    #[case(ch("S"), true, Some(Action::NextStyle))]
    #[case(ch("f"), false, Some(Action::ToggleFullscreen))]
    #[case(Key::Named(NamedKey::Escape), false, Some(Action::Quit))]
    #[case(ch("q"), false, Some(Action::Quit))]
    #[case(ch("x"), false, None)]
    #[case(Key::Named(NamedKey::Enter), false, None)]
    fn maps_keys(#[case] key: Key, #[case] shift: bool, #[case] expected: Option<Action>) {
        assert_eq!(action(&key, shift, false), expected);
    }

    #[test]
    fn a_held_key_only_seeks() {
        let right = Key::Named(NamedKey::ArrowRight);
        assert_eq!(
            action(&right, false, true),
            Some(Action::Seek(SEEK_STEP_US))
        );
        assert_eq!(action(&right, true, true), None);
        assert_eq!(action(&Key::Named(NamedKey::Space), false, true), None);
        assert_eq!(action(&ch("s"), false, true), None);
    }
}
