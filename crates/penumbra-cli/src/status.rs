//! The `status` command.

use penumbra_ipc::{Penumbra1Proxy, TrackInfo};
use serde_json::{Value, json};

use crate::error::{Exit, Failure};
use crate::template;

/// The daemon state that `status` prints.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Snapshot {
    pub(crate) status: String,
    pub(crate) enabled: bool,
    pub(crate) effect: String,
    pub(crate) suppressed: bool,
    pub(crate) palette: (String, String),
    pub(crate) palette_source: String,
    pub(crate) track: Option<TrackInfo>,
}

impl Snapshot {
    /// Reads the snapshot from the daemon.
    pub(crate) async fn read(proxy: &Penumbra1Proxy<'_>) -> Result<Self, Failure> {
        let (status, enabled, effect, suppressed, palette, palette_source, track) = tokio::try_join!(
            proxy.status(),
            proxy.enabled(),
            proxy.effect(),
            proxy.suppressed(),
            proxy.palette(),
            proxy.palette_source(),
            proxy.track(),
        )?;
        let track = TrackInfo::from_dict(&track).map_err(|err| {
            Failure::new(
                Exit::Bus,
                format!("the daemon sent an invalid track: {err}"),
            )
        })?;
        Ok(Self {
            status,
            enabled,
            effect,
            suppressed,
            palette,
            palette_source,
            track,
        })
    }

    /// Returns the value of a template key. A missing track gives empty values.
    pub(crate) fn value(&self, key: &str) -> String {
        let track = self.track.as_ref().map(|info| &info.track);
        match key {
            "title" => track.map(|t| t.title.clone()).unwrap_or_default(),
            "artist" => track.map(|t| t.artists.join(", ")).unwrap_or_default(),
            "album" => track.map(|t| t.album.clone()).unwrap_or_default(),
            "player" => track.map(|t| t.player.0.clone()).unwrap_or_default(),
            "status" => self.status.clone(),
            "color_a" => self.palette.0.clone(),
            "color_b" => self.palette.1.clone(),
            _ => String::new(),
        }
    }

    /// Fills a `--format` template.
    pub(crate) fn render(&self, template: &str) -> Result<String, Failure> {
        template::render(template, |key| self.value(key)).map_err(Failure::invalid)
    }

    /// Returns the `--json` object. The track uses the event JSON form plus `art_path`.
    pub(crate) fn to_json(&self) -> Result<Value, Failure> {
        let track = match &self.track {
            Some(info) => {
                let mut value = serde_json::to_value(&info.track)
                    .map_err(|err| Failure::new(Exit::Bus, err))?;
                if let (Some(object), Some(path)) = (value.as_object_mut(), &info.art_path) {
                    object.insert("art_path".into(), json!(path.to_string_lossy()));
                }
                value
            }
            None => Value::Null,
        };
        Ok(json!({
            "status": self.status,
            "enabled": self.enabled,
            "effect": self.effect,
            "suppressed": self.suppressed,
            "palette": [self.palette.0, self.palette.1],
            "palette_source": self.palette_source,
            "track": track,
        }))
    }

    /// Returns the lines of the plain output.
    pub(crate) fn lines(&self) -> Vec<String> {
        let mut lines = vec![format!("status: {}", self.status)];
        for key in ["title", "artist", "album", "player"] {
            let value = self.value(key);
            if !value.is_empty() {
                lines.push(format!("{key}: {value}"));
            }
        }
        lines.push(format!(
            "palette: {} {} ({})",
            self.palette.0, self.palette.1, self.palette_source
        ));
        lines.push(format!("effect: {}", self.effect));
        lines.push(format!("enabled: {}", self.enabled));
        lines.push(format!("suppressed: {}", self.suppressed));
        lines
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use penumbra_core::{PlayerId, Track};
    use rstest::rstest;

    fn snapshot(track: Option<TrackInfo>) -> Snapshot {
        Snapshot {
            status: "Playing".into(),
            enabled: true,
            effect: "glow".into(),
            suppressed: false,
            palette: ("#ff0000".into(), "#0000ff".into()),
            palette_source: "album".into(),
            track,
        }
    }

    fn track() -> TrackInfo {
        TrackInfo {
            track: Track {
                title: "Song".into(),
                artists: vec!["A".into(), "B".into()],
                album: "Album".into(),
                art_url: None,
                length: None,
                player: PlayerId("org.mpris.MediaPlayer2.fake".into()),
            },
            art_path: Some("/tmp/a.png".into()),
        }
    }

    #[rstest]
    #[case("{artist} - {title} ({album})", "A, B - Song (Album)")]
    #[case("{status} {color_a} {color_b}", "Playing #ff0000 #0000ff")]
    #[case("{player}", "org.mpris.MediaPlayer2.fake")]
    fn renders_keys(#[case] template: &str, #[case] expected: &str) {
        assert_eq!(snapshot(Some(track())).render(template).unwrap(), expected);
    }

    #[test]
    fn missing_track_gives_empty_values() {
        assert_eq!(snapshot(None).render("[{title}]").unwrap(), "[]");
    }

    #[test]
    fn unknown_key_is_invalid_input() {
        let err = snapshot(None).render("{nope}").unwrap_err();
        assert_eq!(err.exit, Exit::Invalid);
    }

    #[test]
    fn json_has_the_track() {
        let value = snapshot(Some(track())).to_json().unwrap();
        assert_eq!(value["track"]["title"], "Song");
        assert_eq!(value["track"]["artists"], json!(["A", "B"]));
        assert_eq!(value["track"]["art_path"], "/tmp/a.png");
        assert_eq!(value["palette"], json!(["#ff0000", "#0000ff"]));
        assert_eq!(snapshot(None).to_json().unwrap()["track"], Value::Null);
    }

    #[test]
    fn plain_lines_skip_empty_values() {
        let lines = snapshot(None).lines();
        assert_eq!(lines[0], "status: Playing");
        assert!(!lines.iter().any(|line| line.starts_with("title")));
    }
}
