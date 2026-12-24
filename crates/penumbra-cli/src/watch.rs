//! The `watch` command.

use futures_util::stream::{BoxStream, StreamExt, select_all};
use penumbra_core::{Event, Palette, PlaybackStatus, Rgb};
use penumbra_ipc::{INTERFACE_NAME, Penumbra1Proxy, TrackInfo};
use zbus::Connection;

use crate::cli::WatchArgs;
use crate::daemon;
use crate::error::{Exit, Failure};
use crate::output;

type Events = BoxStream<'static, Result<Option<Event>, Failure>>;

/// Prints a line for each signal until the daemon leaves the bus.
pub(crate) async fn run(connection: &Connection, args: &WatchArgs) -> Result<(), Failure> {
    let proxy = daemon::proxy(connection).await?;
    let streams = subscribe(connection, &proxy, args.beats).await?;

    // The subscriptions exist before this call, so no signal after it goes missing.
    proxy.version().await?;

    let mut events = select_all(streams);
    while let Some(item) = events.next().await {
        let Some(event) = item? else {
            continue;
        };
        let line = if args.json {
            event
                .to_json()
                .map_err(|err| Failure::new(Exit::Bus, err))?
        } else {
            plain(&event)
        };
        if !output::line(&line)? {
            return Ok(());
        }
    }
    Err(Failure::not_running())
}

/// Subscribes to every signal and maps each one to an event. `None` items carry no event.
async fn subscribe(
    connection: &Connection,
    proxy: &Penumbra1Proxy<'static>,
    beats: bool,
) -> Result<Vec<Events>, Failure> {
    let properties = daemon::properties(connection).await?;
    let track = proxy.receive_track_changed_signal().await?.map(|signal| {
        let args = signal.args()?;
        let track = TrackInfo::from_dict(args.track()).map_err(|err| {
            Failure::new(
                Exit::Bus,
                format!("the daemon sent an invalid track: {err}"),
            )
        })?;
        Ok(Some(Event::TrackChanged(track.map(|info| info.track))))
    });
    let playback = proxy.receive_playback_changed().await?.map(|signal| {
        let args = signal.args()?;
        Ok(parse_status(args.status()).map(Event::PlaybackChanged))
    });
    let palette = proxy.receive_palette_changed_signal().await?.map(|signal| {
        let args = signal.args()?;
        Ok(parse_palette(args.primary(), args.secondary()).map(Event::PaletteChanged))
    });
    let enabled = properties
        .receive_properties_changed()
        .await?
        .map(|signal| {
            let args = signal.args()?;
            if args.interface_name().as_str() != INTERFACE_NAME {
                return Ok(None);
            }
            Ok(args
                .changed_properties()
                .get("Enabled")
                .and_then(|value| bool::try_from(value).ok())
                .map(Event::EnabledChanged))
        });
    let owner = proxy
        .inner()
        .receive_owner_changed()
        .await?
        .map(|owner| match owner {
            Some(_) => Ok(None),
            None => Err(Failure::not_running()),
        });

    let mut streams: Vec<Events> = vec![
        track.boxed(),
        playback.boxed(),
        palette.boxed(),
        enabled.boxed(),
        owner.boxed(),
    ];
    if beats {
        let beat = proxy.receive_beat().await?.map(|signal| {
            let args = signal.args()?;
            // The event carries an f32. The strength is 0..1, so the cast keeps its value.
            let strength = *args.strength() as f32;
            Ok(Some(Event::Beat(strength)))
        });
        streams.push(beat.boxed());
    }

    Ok(streams)
}

fn parse_status(text: &str) -> Option<PlaybackStatus> {
    [
        PlaybackStatus::Playing,
        PlaybackStatus::Paused,
        PlaybackStatus::Stopped,
    ]
    .into_iter()
    .find(|status| status.as_str() == text)
}

fn parse_palette(primary: &str, secondary: &str) -> Option<Palette> {
    let primary: Rgb = primary.parse().ok()?;
    let secondary: Rgb = secondary.parse().ok()?;
    Some(Palette::new(primary, secondary))
}

/// Returns the plain line for an event.
pub(crate) fn plain(event: &Event) -> String {
    let data = match event {
        Event::TrackChanged(Some(track)) if track.artists.is_empty() => track.title.clone(),
        Event::TrackChanged(Some(track)) => {
            format!("{} - {}", track.artists.join(", "), track.title)
        }
        Event::TrackChanged(None) => "none".to_owned(),
        Event::PlaybackChanged(status) => status.to_string(),
        Event::PaletteChanged(palette) => format!("{} {}", palette.primary, palette.secondary),
        Event::EnabledChanged(enabled) => enabled.to_string(),
        Event::FullscreenChanged { output, fullscreen } => format!("{output} {fullscreen}"),
        Event::Beat(strength) => format!("{strength:.2}"),
    };
    format!("{}: {data}", event.name())
}

#[cfg(test)]
mod tests {
    use super::*;
    use penumbra_core::{PlayerId, Track};
    use rstest::rstest;

    #[rstest]
    #[case("Playing", Some(PlaybackStatus::Playing))]
    #[case("Paused", Some(PlaybackStatus::Paused))]
    #[case("Stopped", Some(PlaybackStatus::Stopped))]
    #[case("playing", None)]
    fn parses_status(#[case] text: &str, #[case] status: Option<PlaybackStatus>) {
        assert_eq!(parse_status(text), status);
    }

    #[test]
    fn parses_palette() {
        let palette = parse_palette("#ff0000", "#00f").unwrap();
        assert_eq!(palette.secondary, Rgb::new(0, 0, 255));
        assert_eq!(parse_palette("red", "#000"), None);
    }

    #[rstest]
    #[case(Event::Beat(0.8), "beat: 0.80")]
    #[case(Event::EnabledChanged(false), "enabled-changed: false")]
    #[case(
        Event::PlaybackChanged(PlaybackStatus::Paused),
        "playback-changed: Paused"
    )]
    #[case(Event::TrackChanged(None), "track-changed: none")]
    #[case(
        Event::TrackChanged(Some(Track {
            title: "Song".into(),
            artists: vec!["A".into(), "B".into()],
            player: PlayerId("p".into()),
            ..Track::default()
        })),
        "track-changed: A, B - Song"
    )]
    fn plain_lines(#[case] event: Event, #[case] line: &str) {
        assert_eq!(plain(&event), line);
    }
}
