//! Daemon events for hooks, plugins and D-Bus signals.

use serde::{Deserialize, Serialize};

use crate::color::Palette;
use crate::track::{PlaybackStatus, Track};

/// A change in daemon state.
///
/// The JSON form is `{"event": "<name>", "data": <payload>}`. Hooks receive it on stdin.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "event", content = "data", rename_all = "kebab-case")]
pub enum Event {
    TrackChanged(Option<Track>),
    PlaybackChanged(PlaybackStatus),
    PaletteChanged(Palette),
    EnabledChanged(bool),
    FullscreenChanged { output: String, fullscreen: bool },
    Beat(f32),
}

impl Event {
    /// Every event name, in declaration order.
    pub const NAMES: [&'static str; 6] = [
        "track-changed",
        "playback-changed",
        "palette-changed",
        "enabled-changed",
        "fullscreen-changed",
        "beat",
    ];

    /// Returns the kebab-case event name. Hook directories use this name.
    pub const fn name(&self) -> &'static str {
        match self {
            Self::TrackChanged(_) => "track-changed",
            Self::PlaybackChanged(_) => "playback-changed",
            Self::PaletteChanged(_) => "palette-changed",
            Self::EnabledChanged(_) => "enabled-changed",
            Self::FullscreenChanged { .. } => "fullscreen-changed",
            Self::Beat(_) => "beat",
        }
    }

    /// Returns true when hooks run for this event. The event `beat` has no hooks.
    pub const fn has_hooks(&self) -> bool {
        !matches!(self, Self::Beat(_))
    }

    /// Serializes the event to its JSON form.
    pub fn to_json(&self) -> Result<String, serde_json::Error> {
        serde_json::to_string(self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::color::Rgb;
    use crate::track::PlayerId;
    use rstest::rstest;
    use serde_json::{Value, json};

    fn palette() -> Palette {
        Palette::new(Rgb::new(0x11, 0x22, 0x33), Rgb::new(0x44, 0x55, 0x66))
    }

    #[test]
    fn palette_changed_json() {
        let json = Event::PaletteChanged(palette()).to_json().unwrap();
        assert_eq!(
            json,
            r##"{"event":"palette-changed","data":["#112233","#445566"]}"##
        );
    }

    #[rstest]
    #[case(Event::TrackChanged(None), json!({"event": "track-changed", "data": null}))]
    #[case(
        Event::PlaybackChanged(PlaybackStatus::Paused),
        json!({"event": "playback-changed", "data": "Paused"})
    )]
    #[case(Event::EnabledChanged(false), json!({"event": "enabled-changed", "data": false}))]
    #[case(
        Event::FullscreenChanged { output: "eDP-1".into(), fullscreen: true },
        json!({"event": "fullscreen-changed", "data": {"output": "eDP-1", "fullscreen": true}})
    )]
    #[case(Event::Beat(0.5), json!({"event": "beat", "data": 0.5}))]
    fn event_json(#[case] event: Event, #[case] expected: Value) {
        assert_eq!(serde_json::to_value(&event).unwrap(), expected);
        assert_eq!(serde_json::from_value::<Event>(expected).unwrap(), event);
    }

    #[test]
    fn names_match_serde_tags() {
        let events = [
            Event::TrackChanged(Some(Track {
                player: PlayerId("org.mpris.MediaPlayer2.fake".into()),
                ..Track::default()
            })),
            Event::PlaybackChanged(PlaybackStatus::Playing),
            Event::PaletteChanged(palette()),
            Event::EnabledChanged(true),
            Event::FullscreenChanged {
                output: "HEADLESS-1".into(),
                fullscreen: false,
            },
            Event::Beat(1.0),
        ];
        for (event, name) in events.iter().zip(Event::NAMES) {
            assert_eq!(event.name(), name);
            let value = serde_json::to_value(event).unwrap();
            assert_eq!(value["event"], name);
            assert_eq!(event.has_hooks(), name != "beat");
        }
    }
}
