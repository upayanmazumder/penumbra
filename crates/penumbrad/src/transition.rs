use std::time::Duration;

use penumbra_core::{Palette, PlaybackStatus, Rgb};
use penumbra_render::Flash;
use tokio::time::Instant;

#[cfg(test)]
mod tests;

const FRAME: Duration = Duration::from_millis(16);
const CROSSFADE: Duration = Duration::from_millis(600);
const FLASH_RISE: Duration = Duration::from_millis(60);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PaletteSource {
    Override,
    Custom,
    Plugin,
    Album,
    Fallback,
}

impl PaletteSource {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Override => "override",
            Self::Custom => "custom",
            Self::Plugin => "plugin",
            Self::Album => "album",
            Self::Fallback => "fallback",
        }
    }
}

pub(crate) fn select_palette(
    override_palette: Option<Palette>,
    custom: Option<Palette>,
    transformed: Option<Palette>,
    album: Option<Palette>,
    fallback: Palette,
) -> (Palette, PaletteSource) {
    override_palette
        .map(|p| (p, PaletteSource::Override))
        .or_else(|| custom.map(|p| (p, PaletteSource::Custom)))
        .or_else(|| transformed.map(|p| (p, PaletteSource::Plugin)))
        .or_else(|| album.map(|p| (p, PaletteSource::Album)))
        .unwrap_or((fallback, PaletteSource::Fallback))
}

#[derive(Clone, Copy)]
struct Ramp {
    start: Instant,
    duration: Duration,
}

impl Ramp {
    fn progress(self, now: Instant) -> f32 {
        if now < self.start {
            0.0
        } else if self.duration.is_zero() {
            1.0
        } else {
            (now.duration_since(self.start).as_secs_f32() / self.duration.as_secs_f32()).min(1.0)
        }
    }

    fn next_frame(self, now: Instant) -> Option<Instant> {
        let end = self.start + self.duration;
        if now < self.start {
            Some(self.start)
        } else {
            (now < end).then(|| (now + FRAME).min(end))
        }
    }
}

pub(crate) struct Fade {
    inactive_since: Option<Instant>,
    plan: Option<(bool, bool, Duration, Duration)>,
    ramp: Ramp,
    from: f32,
    to: f32,
}

impl Fade {
    pub(crate) fn new(now: Instant) -> Self {
        Self {
            inactive_since: Some(now),
            plan: None,
            ramp: Ramp {
                start: now,
                duration: Duration::ZERO,
            },
            from: 0.0,
            to: 0.0,
        }
    }

    pub(crate) fn set(
        &mut self,
        enabled: bool,
        status: PlaybackStatus,
        idle: Duration,
        duration: Duration,
        now: Instant,
    ) {
        let playing = status == PlaybackStatus::Playing;
        let plan = (enabled, playing, idle, duration);
        if self.plan == Some(plan) {
            return;
        }
        self.plan = Some(plan);
        let previously_playing = self.inactive_since.is_none();
        if playing {
            self.inactive_since = None;
        } else if previously_playing {
            self.inactive_since = Some(now);
        }
        let start = if enabled && !playing {
            self.inactive_since.unwrap_or(now) + idle
        } else {
            now
        };
        self.begin(
            if enabled && playing { 1.0 } else { 0.0 },
            start.max(now),
            duration,
            now,
        );
    }

    pub(crate) fn shutdown(&mut self, now: Instant, duration: Duration) {
        self.begin(0.0, now, duration, now);
    }

    fn begin(&mut self, to: f32, start: Instant, duration: Duration, now: Instant) {
        self.from = self.opacity(now);
        self.to = to;
        self.ramp = Ramp { start, duration };
    }

    pub(crate) fn opacity(&self, now: Instant) -> f32 {
        self.from + (self.to - self.from) * self.ramp.progress(now)
    }

    pub(crate) fn next_frame(&self, now: Instant) -> Option<Instant> {
        (self.from != self.to)
            .then(|| self.ramp.next_frame(now))
            .flatten()
    }
}

pub(crate) struct PaletteFade {
    from: Palette,
    to: Palette,
    ramp: Ramp,
}

impl PaletteFade {
    pub(crate) fn new(palette: Palette, now: Instant) -> Self {
        Self {
            from: palette,
            to: palette,
            ramp: Ramp {
                start: now,
                duration: Duration::ZERO,
            },
        }
    }

    pub(crate) fn set(&mut self, palette: Palette, now: Instant) {
        if palette != self.to {
            self.from = self.palette(now);
            self.to = palette;
            self.ramp = Ramp {
                start: now,
                duration: CROSSFADE,
            };
        }
    }

    pub(crate) fn palette(&self, now: Instant) -> Palette {
        let t = self.ramp.progress(now);
        if t == 1.0 {
            return self.to;
        }
        let mix = |a: u8, b: u8| (f32::from(a) + (f32::from(b) - f32::from(a)) * t).round() as u8;
        let rgb = |a: Rgb, b: Rgb| Rgb {
            r: mix(a.r, b.r),
            g: mix(a.g, b.g),
            b: mix(a.b, b.b),
        };
        Palette::new(
            rgb(self.from.primary, self.to.primary),
            rgb(self.from.secondary, self.to.secondary),
        )
    }

    pub(crate) fn next_frame(&self, now: Instant) -> Option<Instant> {
        self.ramp.next_frame(now)
    }
}

pub(crate) struct FlashFade {
    color: Rgb,
    ramp: Ramp,
}

impl FlashFade {
    pub(crate) fn new(color: Rgb, duration: Duration, now: Instant) -> Self {
        Self {
            color,
            ramp: Ramp {
                start: now,
                duration,
            },
        }
    }

    pub(crate) fn flash(&self, now: Instant) -> Flash {
        let elapsed = now.saturating_duration_since(self.ramp.start);
        let rise = FLASH_RISE.min(self.ramp.duration / 2);
        let intensity = if elapsed >= self.ramp.duration {
            0.0
        } else if elapsed < rise {
            elapsed.as_secs_f32() / rise.as_secs_f32()
        } else {
            (self.ramp.duration - elapsed).as_secs_f32() / (self.ramp.duration - rise).as_secs_f32()
        };
        Flash {
            color: self.color,
            intensity,
        }
    }

    pub(crate) fn next_frame(&self, now: Instant) -> Option<Instant> {
        self.ramp.next_frame(now)
    }
}
