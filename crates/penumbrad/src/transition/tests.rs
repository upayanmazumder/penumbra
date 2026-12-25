use super::*;
use rstest::rstest;
use tokio::time::{advance, pause};

const FADE: Duration = Duration::from_millis(600);
const IDLE: Duration = Duration::from_secs(2);

#[tokio::test]
async fn pause_holds_opacity_then_fades_and_stops_scheduling() {
    pause();
    let mut fade = Fade::new(Instant::now());
    fade.set(true, PlaybackStatus::Playing, IDLE, FADE, Instant::now());
    advance(FADE).await;
    fade.set(true, PlaybackStatus::Paused, IDLE, FADE, Instant::now());
    assert_eq!(fade.next_frame(Instant::now()), Some(Instant::now() + IDLE));
    advance(IDLE).await;
    assert_eq!(fade.opacity(Instant::now()), 1.0);
    advance(FADE / 2).await;
    assert_eq!(fade.opacity(Instant::now()), 0.5);
    advance(FADE / 2).await;
    assert_eq!(fade.opacity(Instant::now()), 0.0);
    assert_eq!(fade.next_frame(Instant::now()), None);
}

#[tokio::test]
async fn restarting_mid_fade_uses_the_current_opacity() {
    pause();
    let mut fade = Fade::new(Instant::now());
    fade.set(true, PlaybackStatus::Playing, IDLE, FADE, Instant::now());
    advance(FADE).await;
    fade.set(true, PlaybackStatus::Stopped, IDLE, FADE, Instant::now());
    advance(IDLE + FADE / 2).await;
    fade.set(true, PlaybackStatus::Playing, IDLE, FADE, Instant::now());
    assert_eq!(fade.opacity(Instant::now()), 0.5);
    advance(FADE / 2).await;
    assert_eq!(fade.opacity(Instant::now()), 0.75);
    advance(FADE / 2).await;
    assert_eq!(fade.opacity(Instant::now()), 1.0);
}

#[tokio::test]
async fn changing_tracks_blends_both_colors_over_600_ms() {
    pause();
    let black = Rgb::default();
    let red = Rgb { r: 200, g: 0, b: 0 };
    let blue = Rgb { r: 0, g: 0, b: 200 };
    let mut fade = PaletteFade::new(Palette::new(black, black), Instant::now());
    fade.set(Palette::new(red, blue), Instant::now());
    assert_eq!(fade.palette(Instant::now()), Palette::new(black, black));
    advance(Duration::from_millis(300)).await;
    let midpoint = Palette::new(Rgb { r: 100, ..black }, Rgb { b: 100, ..black });
    assert_eq!(fade.palette(Instant::now()), midpoint);
    fade.set(Palette::new(blue, red), Instant::now());
    assert_eq!(fade.palette(Instant::now()), midpoint);
    advance(Duration::from_millis(600)).await;
    assert_eq!(fade.palette(Instant::now()), Palette::new(blue, red));
    assert_eq!(fade.next_frame(Instant::now()), None);
}

#[rstest]
#[case(true, true, true, true, PaletteSource::Override, 1)]
#[case(false, true, true, true, PaletteSource::Custom, 2)]
#[case(false, false, true, true, PaletteSource::Plugin, 3)]
#[case(false, false, false, true, PaletteSource::Album, 4)]
#[case(false, false, false, false, PaletteSource::Fallback, 5)]
fn palette_precedence(
    #[case] overridden: bool,
    #[case] custom: bool,
    #[case] plugin: bool,
    #[case] album: bool,
    #[case] source: PaletteSource,
    #[case] red: u8,
) {
    let palette = |r| Palette::new(Rgb { r, g: 0, b: 0 }, Rgb::default());
    assert_eq!(
        select_palette(
            overridden.then(|| palette(1)),
            custom.then(|| palette(2)),
            plugin.then(|| palette(3)),
            album.then(|| palette(4)),
            palette(5),
        ),
        (palette(red), source)
    );
}
