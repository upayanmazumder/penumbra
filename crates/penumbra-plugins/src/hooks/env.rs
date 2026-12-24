//! The hook environment.

use penumbra_core::Event;

use crate::StateSnapshot;

/// Builds the `PENUMBRA_*` variables for one event.
///
/// Values from the event override the snapshot.
pub(crate) fn hook_env(event: &Event, snapshot: &StateSnapshot) -> Vec<(&'static str, String)> {
    let mut state = snapshot.clone();
    match event {
        Event::TrackChanged(track) => state.track.clone_from(track),
        Event::PlaybackChanged(status) => state.status = *status,
        Event::PaletteChanged(palette) => state.palette = *palette,
        Event::EnabledChanged(enabled) => state.enabled = *enabled,
        Event::FullscreenChanged { .. } | Event::Beat(_) => {}
    }
    let track = state.track.as_ref();
    let text = |f: fn(&penumbra_core::Track) -> String| track.map(f).unwrap_or_default();
    let mut env = vec![
        ("PENUMBRA_EVENT", event.name().to_owned()),
        ("PENUMBRA_STATUS", state.status.to_string()),
        ("PENUMBRA_PLAYER", text(|t| t.player.to_string())),
        ("PENUMBRA_TITLE", text(|t| t.title.clone())),
        ("PENUMBRA_ARTIST", text(|t| t.artists.join(", "))),
        ("PENUMBRA_ALBUM", text(|t| t.album.clone())),
        (
            "PENUMBRA_ART_PATH",
            state
                .art_path
                .as_ref()
                .map(|path| path.display().to_string())
                .unwrap_or_default(),
        ),
        ("PENUMBRA_COLOR_A", state.palette.primary.to_string()),
        ("PENUMBRA_COLOR_B", state.palette.secondary.to_string()),
        ("PENUMBRA_ENABLED", flag(state.enabled)),
    ];
    if let Event::FullscreenChanged { output, fullscreen } = event {
        env.push(("PENUMBRA_OUTPUT", output.clone()));
        env.push(("PENUMBRA_FULLSCREEN", flag(*fullscreen)));
    }
    env
}

fn flag(on: bool) -> String {
    if on { "1" } else { "0" }.to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use penumbra_core::{Palette, PlaybackStatus, PlayerId, Rgb, Track};
    use std::collections::HashMap;
    use std::path::PathBuf;

    fn snapshot() -> StateSnapshot {
        StateSnapshot {
            track: Some(Track {
                title: "Song".into(),
                artists: vec!["A".into(), "B".into()],
                album: "Album".into(),
                art_url: None,
                length: None,
                player: PlayerId("org.mpris.MediaPlayer2.fake".into()),
            }),
            status: PlaybackStatus::Playing,
            art_path: Some(PathBuf::from("/tmp/art.png")),
            palette: Palette::new(Rgb::new(0x11, 0x22, 0x33), Rgb::new(0x44, 0x55, 0x66)),
            enabled: true,
        }
    }

    fn env_map(event: &Event, snapshot: &StateSnapshot) -> HashMap<&'static str, String> {
        hook_env(event, snapshot).into_iter().collect()
    }

    #[test]
    fn track_values() {
        let env = env_map(&Event::PlaybackChanged(PlaybackStatus::Paused), &snapshot());
        assert_eq!(env["PENUMBRA_EVENT"], "playback-changed");
        assert_eq!(env["PENUMBRA_STATUS"], "Paused");
        assert_eq!(env["PENUMBRA_PLAYER"], "org.mpris.MediaPlayer2.fake");
        assert_eq!(env["PENUMBRA_TITLE"], "Song");
        assert_eq!(env["PENUMBRA_ARTIST"], "A, B");
        assert_eq!(env["PENUMBRA_ALBUM"], "Album");
        assert_eq!(env["PENUMBRA_ART_PATH"], "/tmp/art.png");
        assert_eq!(env["PENUMBRA_COLOR_A"], "#112233");
        assert_eq!(env["PENUMBRA_COLOR_B"], "#445566");
        assert_eq!(env["PENUMBRA_ENABLED"], "1");
        assert!(!env.contains_key("PENUMBRA_OUTPUT"));
    }

    #[test]
    fn no_track_gives_empty_values() {
        let env = env_map(&Event::TrackChanged(None), &snapshot());
        assert_eq!(env["PENUMBRA_TITLE"], "");
        assert_eq!(env["PENUMBRA_ARTIST"], "");
        assert_eq!(env["PENUMBRA_PLAYER"], "");
    }

    #[test]
    fn event_values_override_the_snapshot() {
        let palette = Palette::new(Rgb::new(1, 2, 3), Rgb::new(4, 5, 6));
        let env = env_map(&Event::PaletteChanged(palette), &snapshot());
        assert_eq!(env["PENUMBRA_COLOR_A"], "#010203");
        let env = env_map(&Event::EnabledChanged(false), &snapshot());
        assert_eq!(env["PENUMBRA_ENABLED"], "0");
    }

    #[test]
    fn fullscreen_adds_output() {
        let event = Event::FullscreenChanged {
            output: "eDP-1".into(),
            fullscreen: true,
        };
        let env = env_map(
            &event,
            &StateSnapshot {
                art_path: None,
                ..snapshot()
            },
        );
        assert_eq!(env["PENUMBRA_OUTPUT"], "eDP-1");
        assert_eq!(env["PENUMBRA_FULLSCREEN"], "1");
        assert_eq!(env["PENUMBRA_ART_PATH"], "");
    }
}
