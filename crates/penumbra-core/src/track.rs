//! Media tracks and playback state.

use std::fmt;
use std::time::Duration;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// The MPRIS playback status.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum PlaybackStatus {
    Playing,
    Paused,
    #[default]
    Stopped,
}

impl PlaybackStatus {
    /// Returns the MPRIS string.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Playing => "Playing",
            Self::Paused => "Paused",
            Self::Stopped => "Stopped",
        }
    }
}

impl fmt::Display for PlaybackStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// The D-Bus bus name of a media player.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Default, Serialize, Deserialize)]
#[serde(transparent)]
pub struct PlayerId(pub String);

impl fmt::Display for PlayerId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// The track that a player plays.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Track {
    pub title: String,
    pub artists: Vec<String>,
    pub album: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub art_url: Option<String>,
    #[serde(
        rename = "length_us",
        default,
        skip_serializing_if = "Option::is_none",
        serialize_with = "serialize_length",
        deserialize_with = "deserialize_length"
    )]
    pub length: Option<Duration>,
    pub player: PlayerId,
}

fn serialize_length<S: Serializer>(
    length: &Option<Duration>,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    let micros = length.map(|d| u64::try_from(d.as_micros()).unwrap_or(u64::MAX));
    micros.serialize(serializer)
}

fn deserialize_length<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<Duration>, D::Error> {
    Ok(Option::<u64>::deserialize(deserializer)?.map(Duration::from_micros))
}

#[cfg(test)]
mod tests {
    use super::*;
    use rstest::rstest;

    #[rstest]
    #[case(PlaybackStatus::Playing, "Playing")]
    #[case(PlaybackStatus::Paused, "Paused")]
    #[case(PlaybackStatus::Stopped, "Stopped")]
    fn status_strings(#[case] status: PlaybackStatus, #[case] text: &str) {
        assert_eq!(status.to_string(), text);
        assert_eq!(
            serde_json::to_string(&status).unwrap(),
            format!("\"{text}\"")
        );
        assert_eq!(
            serde_json::from_str::<PlaybackStatus>(&format!("\"{text}\"")).unwrap(),
            status
        );
    }

    fn sample() -> Track {
        Track {
            title: "Song".into(),
            artists: vec!["A".into(), "B".into()],
            album: "Album".into(),
            art_url: Some("file:///tmp/a.png".into()),
            length: Some(Duration::from_micros(215_000_123)),
            player: PlayerId("org.mpris.MediaPlayer2.spotify".into()),
        }
    }

    #[test]
    fn track_json_uses_length_us() {
        let value = serde_json::to_value(sample()).unwrap();
        assert_eq!(
            value,
            serde_json::json!({
                "title": "Song",
                "artists": ["A", "B"],
                "album": "Album",
                "art_url": "file:///tmp/a.png",
                "length_us": 215_000_123u64,
                "player": "org.mpris.MediaPlayer2.spotify",
            })
        );
        let back: Track = serde_json::from_value(value).unwrap();
        assert_eq!(back, sample());
    }

    #[test]
    fn missing_values_are_absent_keys() {
        let track = Track {
            art_url: None,
            length: None,
            ..sample()
        };
        let value = serde_json::to_value(&track).unwrap();
        assert!(value.get("art_url").is_none());
        assert!(value.get("length_us").is_none());
        assert_eq!(serde_json::from_value::<Track>(value).unwrap(), track);
    }
}
