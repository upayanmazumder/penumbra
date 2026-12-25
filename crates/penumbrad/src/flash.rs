use std::time::Duration;

use penumbra_core::Rgb;
use penumbra_core::config::{FlashColor, NotificationsConfig};
use penumbra_render::Flash;
use tokio::time::Instant;

use crate::transition::FRAME;

const RISE: Duration = Duration::from_millis(60);

pub(crate) struct FlashFade {
    color: Rgb,
    start: Instant,
    peak: Instant,
    end: Instant,
}

impl FlashFade {
    pub(crate) fn new(color: Rgb, duration: Duration, start: Instant) -> Self {
        let rise = if duration > RISE { RISE } else { duration / 2 };
        Self {
            color,
            start,
            peak: start + rise,
            end: start + duration,
        }
    }

    pub(crate) fn flash(&self, now: Instant) -> Flash {
        let intensity = if now >= self.end || now < self.start {
            0.0
        } else if now < self.peak {
            (now - self.start).as_secs_f32() / (self.peak - self.start).as_secs_f32()
        } else {
            (self.end - now).as_secs_f32() / (self.end - self.peak).as_secs_f32()
        };
        Flash {
            color: self.color,
            intensity,
        }
    }

    pub(crate) fn next_frame(&self, now: Instant) -> Option<Instant> {
        if now < self.peak {
            Some((now + FRAME).min(self.peak))
        } else if now < self.end {
            Some((now + FRAME).min(self.end))
        } else {
            None
        }
    }
}

pub(crate) fn notification(
    config: &NotificationsConfig,
    app: &str,
) -> Option<(Option<Rgb>, Duration)> {
    if !config.flash || config.ignore_apps.iter().any(|ignored| ignored == app) {
        return None;
    }
    let color = match config.color {
        FlashColor::Palette => None,
        FlashColor::Custom(color) => Some(color),
    };
    Some((color, Duration::from_millis(u64::from(config.duration_ms))))
}

#[cfg(test)]
mod tests {
    use super::*;
    use rstest::rstest;

    #[rstest]
    #[case(100, 0, 0.0)]
    #[case(100, 30, 0.5)]
    #[case(100, 60, 1.0)]
    #[case(100, 80, 0.5)]
    #[case(100, 100, 0.0)]
    #[case(50, 25, 1.0)]
    #[case(50, 50, 0.0)]
    #[case(0, 0, 0.0)]
    fn envelope_fits_total_duration(#[case] duration: u64, #[case] t: u64, #[case] expected: f32) {
        let start = Instant::now();
        let fade = FlashFade::new(
            "#fb7".parse().unwrap(),
            Duration::from_millis(duration),
            start,
        );
        assert_eq!(
            fade.flash(start + Duration::from_millis(t)).intensity,
            expected
        );
    }

    #[test]
    fn ignored_notifications_do_not_flash() {
        let config = NotificationsConfig {
            flash: true,
            ignore_apps: vec!["Ignored".into()],
            ..NotificationsConfig::default()
        };
        assert_eq!(notification(&config, "Ignored"), None);
        assert_eq!(
            notification(&config, "Other"),
            Some((None, Duration::from_millis(450)))
        );
    }
}
