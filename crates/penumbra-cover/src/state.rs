//! What the viewer shows, and how it feeds the cover renderer.

use std::time::{Duration, Instant};

use penumbra_core::{Palette, Rgb};
use penumbra_ipc::TrackInfo;
use penumbra_render::cover::{COVER_STYLES, CoverRenderer, CoverScene, CoverStyle};
use penumbra_render::{Gpu, image};

/// The text that shows when no track plays.
pub(crate) const NOTHING_PLAYING: &str = "Nothing playing";

/// The palette until the daemon tells another one.
pub(crate) const FALLBACK_PALETTE: Palette =
    Palette::new(Rgb::new(0x5b, 0x6c, 0xff), Rgb::new(0xff, 0x5b, 0xa8));

/// How fast a beat fades. The level halves about every 120 ms.
const BEAT_DECAY: Duration = Duration::from_millis(180);

/// A change that reaches the window from D-Bus.
#[derive(Debug)]
pub(crate) enum Update {
    /// A new track, or `None` when nothing plays, with its decoded art.
    Track {
        info: Option<TrackInfo>,
        art: Option<image::RgbaImage>,
    },
    Palette(Palette),
    Beat(f32),
    /// Another `penumbra-cover` asked this one to come to the front.
    Raise,
}

/// Returns the style after `style`, wrapping around.
pub(crate) fn next_style(style: CoverStyle) -> CoverStyle {
    let index = COVER_STYLES.iter().position(|s| *s == style).unwrap_or(0);
    COVER_STYLES[(index + 1) % COVER_STYLES.len()]
}

/// Returns the caption of a track: the title, then the artists joined by commas.
pub(crate) fn caption(info: &TrackInfo) -> (String, String) {
    (info.track.title.clone(), info.track.artists.join(", "))
}

/// A beat level that jumps on each beat and fades out.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct BeatEnvelope {
    hit: Option<(Instant, f32)>,
}

impl BeatEnvelope {
    /// Records a beat of `strength` in `0..1` at `now`.
    pub(crate) fn hit(&mut self, strength: f32, now: Instant) {
        let strength = if strength.is_finite() {
            strength.clamp(0.0, 1.0)
        } else {
            0.0
        };
        self.hit = Some((now, strength.max(self.level(now))));
    }

    /// Returns the level at `now`.
    pub(crate) fn level(&self, now: Instant) -> f32 {
        self.hit.map_or(0.0, |(at, strength)| {
            let age = now.saturating_duration_since(at).as_secs_f32();
            strength * (-age / BEAT_DECAY.as_secs_f32()).exp()
        })
    }
}

/// The state of one viewer.
#[derive(Debug)]
pub(crate) struct ViewState {
    pub(crate) track: Option<TrackInfo>,
    pub(crate) palette: Palette,
    pub(crate) style: CoverStyle,
    pub(crate) beat: BeatEnvelope,
    /// Art that the renderer has not received yet.
    pending_art: Option<image::RgbaImage>,
    has_art: bool,
    dirty: bool,
}

impl ViewState {
    pub(crate) fn new(palette: Palette, style: CoverStyle) -> Self {
        Self {
            track: None,
            palette,
            style,
            beat: BeatEnvelope::default(),
            pending_art: None,
            has_art: false,
            dirty: true,
        }
    }

    /// Applies an update. `Raise` changes nothing here.
    pub(crate) fn apply(&mut self, update: Update, now: Instant) {
        match update {
            Update::Track { info, art } => self.set_track(info, art),
            Update::Palette(palette) => {
                self.palette = palette;
                self.dirty = true;
            }
            Update::Beat(strength) => self.beat.hit(strength, now),
            Update::Raise => {}
        }
    }

    pub(crate) fn set_track(&mut self, info: Option<TrackInfo>, art: Option<image::RgbaImage>) {
        // Art without a track means nothing.
        let art = info.as_ref().and(art);
        self.has_art = art.is_some();
        self.pending_art = art;
        self.track = info;
        self.dirty = true;
    }

    /// Switches to the next style and returns it.
    pub(crate) fn cycle_style(&mut self) -> CoverStyle {
        self.style = next_style(self.style);
        self.style
    }

    /// The scene to draw: the art in the current style, or the idle gradient without art.
    pub(crate) fn scene(&self) -> CoverScene {
        if self.has_art {
            CoverScene::Art(self.style)
        } else {
            CoverScene::Idle
        }
    }

    /// Hands the changes since the last call to `renderer`.
    pub(crate) fn sync(&mut self, renderer: &mut CoverRenderer, gpu: &Gpu) {
        if let Some(art) = self.pending_art.take() {
            renderer.set_image(gpu, &art);
        }
        if !self.dirty {
            return;
        }
        self.dirty = false;
        renderer.set_palette(self.palette);
        match &self.track {
            Some(info) => {
                let (title, artist) = caption(info);
                renderer.set_title(&title);
                renderer.set_caption(&title, &artist);
                renderer.set_idle_message("");
            }
            None => {
                renderer.set_title("");
                renderer.set_caption("", "");
                renderer.set_idle_message(NOTHING_PLAYING);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use penumbra_core::Track;

    use super::*;

    fn info(title: &str, artists: &[&str]) -> TrackInfo {
        TrackInfo::from(Track {
            title: title.into(),
            artists: artists.iter().map(|a| (*a).to_owned()).collect(),
            ..Track::default()
        })
    }

    #[test]
    fn styles_cycle_in_config_order() {
        let mut style = CoverStyle::Original;
        let mut seen = Vec::new();
        for _ in 0..5 {
            style = next_style(style);
            seen.push(style);
        }
        assert_eq!(
            seen,
            [
                CoverStyle::Dots,
                CoverStyle::Ascii,
                CoverStyle::Poster,
                CoverStyle::Mosaic,
                CoverStyle::Original
            ]
        );
    }

    #[test]
    fn caption_joins_artists() {
        let caption = caption(&info("Song", &["A", "B"]));
        assert_eq!(caption, ("Song".to_owned(), "A, B".to_owned()));
    }

    #[test]
    fn beat_jumps_and_fades() {
        let start = Instant::now();
        let mut beat = BeatEnvelope::default();
        assert_eq!(beat.level(start), 0.0);
        beat.hit(0.8, start);
        assert!((beat.level(start) - 0.8).abs() < 1e-6);
        let later = beat.level(start + Duration::from_millis(500));
        assert!(later < 0.06, "{later}");
        beat.hit(f32::NAN, start);
        assert!(beat.level(start) <= 0.8);
        beat.hit(3.0, start);
        assert!((beat.level(start) - 1.0).abs() < 1e-6);
    }

    #[test]
    fn scene_follows_the_art() {
        let mut state = ViewState::new(FALLBACK_PALETTE, CoverStyle::Dots);
        assert_eq!(state.scene(), CoverScene::Idle);
        let art = image::RgbaImage::new(2, 2);
        state.set_track(Some(info("Song", &[])), Some(art.clone()));
        assert_eq!(state.scene(), CoverScene::Art(CoverStyle::Dots));
        state.set_track(Some(info("Song", &[])), None);
        assert_eq!(state.scene(), CoverScene::Idle);
        state.set_track(None, Some(art));
        assert_eq!(state.scene(), CoverScene::Idle);
    }
}
