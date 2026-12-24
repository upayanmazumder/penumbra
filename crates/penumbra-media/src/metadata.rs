//! MPRIS property values to contract types.

use std::collections::HashMap;
use std::time::Duration;

use penumbra_core::{PlaybackStatus, PlayerId, Track};
use zbus::{OwnedVariant, Variant};

/// Parses an MPRIS `PlaybackStatus` string. Unknown values mean stopped.
pub(crate) fn parse_status(value: &Variant<'_>) -> PlaybackStatus {
    match string(value).as_deref() {
        Some("Playing") => PlaybackStatus::Playing,
        Some("Paused") => PlaybackStatus::Paused,
        _ => PlaybackStatus::Stopped,
    }
}

/// Builds a track from an MPRIS `Metadata` dictionary. An empty dictionary means no track.
pub(crate) fn parse_track(player: &str, metadata: &HashMap<String, OwnedVariant>) -> Option<Track> {
    if metadata.is_empty() {
        return None;
    }
    let text = |key: &str| metadata.get(key).and_then(|v| string(v));
    Some(Track {
        title: text("xesam:title").unwrap_or_default(),
        artists: metadata
            .get("xesam:artist")
            .map(|v| strings(v))
            .unwrap_or_default(),
        album: text("xesam:album").unwrap_or_default(),
        art_url: text("mpris:artUrl").filter(|url| !url.is_empty()),
        length: metadata.get("mpris:length").and_then(|v| length(v)),
        player: PlayerId(player.to_owned()),
    })
}

/// Removes the variant wrappers around a value.
fn inner<'v, 'a>(value: &'v Variant<'a>) -> &'v Variant<'a> {
    match value {
        Variant::Variant(boxed) => inner(boxed),
        other => other,
    }
}

fn string(value: &Variant<'_>) -> Option<String> {
    match inner(value) {
        Variant::Str(s) => Some(s.as_str().to_owned()),
        Variant::ObjectPath(p) => Some(p.as_str().to_owned()),
        _ => None,
    }
}

/// Reads `as`. Some players send a single `s` instead.
fn strings(value: &Variant<'_>) -> Vec<String> {
    match inner(value) {
        Variant::Array(array) => array.inner().iter().filter_map(string).collect(),
        other => string(other).into_iter().collect(),
    }
}

/// Reads microseconds. MPRIS says `x`, but players also send other integer types.
fn length(value: &Variant<'_>) -> Option<Duration> {
    let micros: u64 = match *inner(value) {
        Variant::I64(v) => u64::try_from(v).ok()?,
        Variant::U64(v) => v,
        Variant::I32(v) => u64::try_from(v).ok()?,
        Variant::U32(v) => u64::from(v),
        Variant::F64(v) if v.is_finite() && v >= 0.0 => {
            let rounded = v.round();
            if rounded > u64::MAX as f64 {
                return None;
            }
            rounded as u64
        }
        _ => return None,
    };
    (micros > 0).then(|| Duration::from_micros(micros))
}

#[cfg(test)]
mod tests {
    use super::*;
    use rstest::rstest;

    fn owned(value: Variant<'_>) -> OwnedVariant {
        value.try_into_owned().unwrap()
    }

    fn sample() -> HashMap<String, OwnedVariant> {
        let mut map = HashMap::new();
        map.insert("xesam:title".to_owned(), owned(Variant::from("Song")));
        map.insert(
            "xesam:artist".to_owned(),
            owned(Variant::from(vec!["A".to_owned(), "B".to_owned()])),
        );
        map.insert("xesam:album".to_owned(), owned(Variant::from("Album")));
        map.insert(
            "mpris:artUrl".to_owned(),
            owned(Variant::from("https://example.org/a.jpg")),
        );
        map.insert(
            "mpris:length".to_owned(),
            owned(Variant::from(215_000_000i64)),
        );
        map
    }

    #[test]
    fn full_metadata() {
        let track = parse_track("org.mpris.MediaPlayer2.spotify", &sample()).unwrap();
        assert_eq!(
            track,
            Track {
                title: "Song".into(),
                artists: vec!["A".into(), "B".into()],
                album: "Album".into(),
                art_url: Some("https://example.org/a.jpg".into()),
                length: Some(Duration::from_secs(215)),
                player: PlayerId("org.mpris.MediaPlayer2.spotify".into()),
            }
        );
    }

    #[test]
    fn empty_metadata_is_no_track() {
        assert_eq!(parse_track("p", &HashMap::new()), None);
    }

    #[test]
    fn missing_values_stay_empty() {
        let mut map = HashMap::new();
        map.insert("xesam:title".to_owned(), owned(Variant::from("Only")));
        map.insert("mpris:artUrl".to_owned(), owned(Variant::from("")));
        let track = parse_track("p", &map).unwrap();
        assert_eq!(track.title, "Only");
        assert!(track.artists.is_empty());
        assert_eq!(track.art_url, None);
        assert_eq!(track.length, None);
    }

    #[test]
    fn single_artist_string() {
        let mut map = sample();
        map.insert("xesam:artist".to_owned(), owned(Variant::from("Solo")));
        assert_eq!(parse_track("p", &map).unwrap().artists, ["Solo"]);
    }

    #[rstest]
    #[case(Variant::from(5i64), Some(5))]
    #[case(Variant::from(5u64), Some(5))]
    #[case(Variant::from(5i32), Some(5))]
    #[case(Variant::from(5u32), Some(5))]
    #[case(Variant::from(5.4f64), Some(5))]
    #[case(Variant::from(-1i64), None)]
    #[case(Variant::from(0i64), None)]
    #[case(Variant::from("5"), None)]
    fn length_types(#[case] value: Variant<'static>, #[case] micros: Option<u64>) {
        assert_eq!(length(&value), micros.map(Duration::from_micros));
    }

    #[rstest]
    #[case("Playing", PlaybackStatus::Playing)]
    #[case("Paused", PlaybackStatus::Paused)]
    #[case("Stopped", PlaybackStatus::Stopped)]
    #[case("Buffering", PlaybackStatus::Stopped)]
    fn status_strings(#[case] text: &str, #[case] status: PlaybackStatus) {
        assert_eq!(parse_status(&Variant::from(text)), status);
    }

    #[test]
    fn nested_variant_is_unwrapped() {
        let value = Variant::Variant(Box::new(Variant::from("Playing")));
        assert_eq!(parse_status(&value), PlaybackStatus::Playing);
    }
}
