//! The `a{sv}` form of a track.

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Duration;

use penumbra_core::{PlayerId, Track};
use zbus::{Array, OwnedVariant, Str};

/// The keys of the track dict.
const TITLE: &str = "title";
const ARTISTS: &str = "artists";
const ALBUM: &str = "album";
const ART_URL: &str = "art_url";
const ART_PATH: &str = "art_path";
const PLAYER: &str = "player";
const LENGTH_US: &str = "length_us";

/// An error from reading a track dict.
#[derive(Debug, thiserror::Error)]
pub enum TrackError {
    /// A key holds a value of the wrong D-Bus type.
    #[error("track key {key:?} must hold {expected}")]
    WrongType { key: String, expected: &'static str },
    /// `length_us` is negative.
    #[error("track key \"length_us\" must not be negative")]
    NegativeLength,
}

/// A track with the local path of its cached cover art.
///
/// This is the value of the `Track` property and the `TrackChanged` signal.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TrackInfo {
    pub track: Track,
    /// The cached cover art file, when the art cache holds one.
    pub art_path: Option<PathBuf>,
}

impl From<Track> for TrackInfo {
    fn from(track: Track) -> Self {
        Self {
            track,
            art_path: None,
        }
    }
}

impl TrackInfo {
    /// Converts the track to its dict. Missing values are absent keys.
    pub fn to_dict(&self) -> zbus::Result<HashMap<String, OwnedVariant>> {
        let mut dict = HashMap::new();
        let track = &self.track;
        let mut put_str = |key: &str, value: &str| {
            if !value.is_empty() {
                dict.insert(
                    key.to_owned(),
                    OwnedVariant::from(Str::from(value.to_owned())),
                );
            }
        };
        put_str(TITLE, &track.title);
        put_str(ALBUM, &track.album);
        put_str(ART_URL, track.art_url.as_deref().unwrap_or_default());
        put_str(PLAYER, &track.player.0);
        let art_path = self.art_path.as_ref().map(|p| p.to_string_lossy());
        put_str(ART_PATH, art_path.as_deref().unwrap_or_default());
        if !track.artists.is_empty() {
            let artists = OwnedVariant::try_from(Array::from(track.artists.clone()))?;
            dict.insert(ARTISTS.to_owned(), artists);
        }
        if let Some(length) = track.length {
            let micros = i64::try_from(length.as_micros()).unwrap_or(i64::MAX);
            dict.insert(LENGTH_US.to_owned(), OwnedVariant::from(micros));
        }
        Ok(dict)
    }

    /// Reads a track from its dict. Returns `None` for an empty dict. Ignores unknown keys.
    pub fn from_dict(dict: &HashMap<String, OwnedVariant>) -> Result<Option<Self>, TrackError> {
        if dict.is_empty() {
            return Ok(None);
        }
        let artists = match dict.get(ARTISTS) {
            Some(value) => read_artists(value)?,
            None => Vec::new(),
        };
        let length = match dict.get(LENGTH_US) {
            Some(value) => {
                let micros = i64::try_from(value).map_err(|_| wrong_type(LENGTH_US, "x"))?;
                let micros = u64::try_from(micros).map_err(|_| TrackError::NegativeLength)?;
                Some(Duration::from_micros(micros))
            }
            None => None,
        };
        let track = Track {
            title: read_str(dict, TITLE)?.unwrap_or_default(),
            artists,
            album: read_str(dict, ALBUM)?.unwrap_or_default(),
            art_url: read_str(dict, ART_URL)?,
            length,
            player: PlayerId(read_str(dict, PLAYER)?.unwrap_or_default()),
        };
        Ok(Some(Self {
            track,
            art_path: read_str(dict, ART_PATH)?.map(PathBuf::from),
        }))
    }
}

/// Converts an optional track to its dict. `None` gives the empty dict.
pub(crate) fn dict_of(track: Option<&TrackInfo>) -> zbus::Result<HashMap<String, OwnedVariant>> {
    track.map_or_else(|| Ok(HashMap::new()), TrackInfo::to_dict)
}

fn wrong_type(key: &str, expected: &'static str) -> TrackError {
    TrackError::WrongType {
        key: key.to_owned(),
        expected,
    }
}

fn read_str(dict: &HashMap<String, OwnedVariant>, key: &str) -> Result<Option<String>, TrackError> {
    dict.get(key)
        .map(|value| {
            <&str>::try_from(value)
                .map(str::to_owned)
                .map_err(|_| wrong_type(key, "s"))
        })
        .transpose()
}

fn read_artists(value: &OwnedVariant) -> Result<Vec<String>, TrackError> {
    let array = <&Array<'_>>::try_from(value).map_err(|_| wrong_type(ARTISTS, "as"))?;
    array
        .iter()
        .map(|item| {
            <&str>::try_from(item)
                .map(str::to_owned)
                .map_err(|_| wrong_type(ARTISTS, "as"))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> TrackInfo {
        TrackInfo {
            track: Track {
                title: "Song".into(),
                artists: vec!["A".into(), "B".into()],
                album: "Album".into(),
                art_url: Some("file:///tmp/a.png".into()),
                length: Some(Duration::from_micros(215_000_123)),
                player: PlayerId("org.mpris.MediaPlayer2.spotify".into()),
            },
            art_path: Some("/home/u/.cache/penumbra/art/a.png".into()),
        }
    }

    #[test]
    fn round_trip() {
        let dict = sample().to_dict().unwrap();
        assert_eq!(dict.len(), 7);
        assert_eq!(<&str>::try_from(&dict[TITLE]).unwrap(), "Song");
        assert_eq!(i64::try_from(&dict[LENGTH_US]).unwrap(), 215_000_123);
        assert_eq!(TrackInfo::from_dict(&dict).unwrap(), Some(sample()));
    }

    #[test]
    fn missing_values_are_absent_keys() {
        let info = TrackInfo::from(Track {
            title: "Song".into(),
            ..Track::default()
        });
        let dict = info.to_dict().unwrap();
        assert_eq!(dict.keys().collect::<Vec<_>>(), vec![TITLE]);
        assert_eq!(TrackInfo::from_dict(&dict).unwrap(), Some(info));
    }

    #[test]
    fn empty_dict_is_no_track() {
        assert_eq!(dict_of(None).unwrap().len(), 0);
        assert_eq!(TrackInfo::from_dict(&HashMap::new()).unwrap(), None);
    }

    #[test]
    fn wrong_type_is_an_error() {
        let dict = HashMap::from([(TITLE.to_owned(), OwnedVariant::from(3u32))]);
        assert!(matches!(
            TrackInfo::from_dict(&dict),
            Err(TrackError::WrongType { .. })
        ));
    }

    #[test]
    fn negative_length_is_an_error() {
        let dict = HashMap::from([(LENGTH_US.to_owned(), OwnedVariant::from(-1i64))]);
        assert!(matches!(
            TrackInfo::from_dict(&dict),
            Err(TrackError::NegativeLength)
        ));
    }
}
