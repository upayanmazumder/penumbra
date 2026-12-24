//! Runs the `penumbra-cover` binary against a mock daemon on the session bus.
//!
//! Run these tests under `dbus-run-session`. They skip with a printed reason when no session
//! bus or no GPU adapter exists.

// The helpers below fail the test the same way the test bodies do. Clippy allows these only
// inside `#[test]` functions, so the file allows them for its helpers.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::path::{Path, PathBuf};
use std::process::ExitStatus;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use common::mock::{Mock, has_session_bus, serve_mock};
use penumbra_core::config::CoverStyle;
use penumbra_core::{PlayerId, Track};
use penumbra_ipc::TrackInfo;
use penumbra_render::{Gpu, image};
use zbus::Connection;

/// The tests share the well-known names of the session bus, so they run one at a time.
static BUS: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

const TIMEOUT: Duration = Duration::from_secs(60);

fn has_gpu() -> bool {
    match Gpu::new() {
        Ok(_) => true,
        Err(err) => {
            println!("skipped: {err}");
            false
        }
    }
}

/// Writes a colorful test cover and returns its path.
fn write_art(dir: &Path) -> PathBuf {
    let path = dir.join("cover.png");
    let art = image::RgbaImage::from_fn(256, 256, |x, y| {
        let r = x as u8;
        let g = y as u8;
        image::Rgba([r, g, 255 - r / 2, 255])
    });
    art.save(&path).unwrap();
    path
}

fn track(art: Option<PathBuf>) -> TrackInfo {
    TrackInfo {
        track: Track {
            title: "Gradient Song".into(),
            artists: vec!["Test Artist".into()],
            player: PlayerId("org.mpris.MediaPlayer2.fake".into()),
            ..Track::default()
        },
        art_path: art,
    }
}

async fn run_viewer(args: &[&str]) -> ExitStatus {
    let mut child = tokio::process::Command::new(env!("CARGO_BIN_EXE_penumbra-cover"))
        .args(args)
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    tokio::time::timeout(TIMEOUT, child.wait())
        .await
        .expect("penumbra-cover did not exit in time")
        .unwrap()
}

/// Serves `mock`, runs `--windowed --screenshot` and returns the PNG.
async fn screenshot(mock: Mock, out: &Path) -> image::RgbaImage {
    let (_server, _iface) = serve_mock(mock).await.unwrap();
    let out_arg = out.to_str().unwrap();
    let status = run_viewer(&["--windowed", "--screenshot", out_arg]).await;
    assert!(status.success(), "penumbra-cover exited with {status}");
    image::open(out).unwrap().to_rgba8()
}

fn is_uniform(image: &image::RgbaImage) -> bool {
    let first = image.get_pixel(0, 0);
    image.pixels().all(|p| p == first)
}

fn mock_with_style(art: &Path, style: CoverStyle) -> Mock {
    let mock = Mock::default();
    mock.with(|s| {
        s.track = Some(track(Some(art.to_owned())));
        s.config.cover.style = style;
    });
    mock
}

#[tokio::test(flavor = "multi_thread")]
async fn screenshot_renders_the_track_of_the_mock() {
    if !has_session_bus() || !has_gpu() {
        return;
    }
    let _bus = BUS.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let art = write_art(dir.path());
    let shot = screenshot(
        mock_with_style(&art, CoverStyle::Original),
        &dir.path().join("a.png"),
    )
    .await;
    assert_eq!(shot.dimensions(), (1280, 720));
    assert!(!is_uniform(&shot), "the frame is one color");
    // The center of the art box shows the art, not the black clear color.
    let center = shot.get_pixel(640, 360);
    assert!(center[0] > 64 && center[2] > 64, "{center:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn style_switch_changes_pixels() {
    if !has_session_bus() || !has_gpu() {
        return;
    }
    let _bus = BUS.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let art = write_art(dir.path());
    let original = screenshot(
        mock_with_style(&art, CoverStyle::Original),
        &dir.path().join("original.png"),
    )
    .await;
    let dots = screenshot(
        mock_with_style(&art, CoverStyle::Dots),
        &dir.path().join("dots.png"),
    )
    .await;
    assert!(!is_uniform(&dots), "the dots frame is one color");
    let changed = original
        .pixels()
        .zip(dots.pixels())
        .filter(|(a, b)| a != b)
        .count();
    assert!(changed > 10_000, "only {changed} pixels changed");
}

#[tokio::test(flavor = "multi_thread")]
async fn nothing_playing_shows_the_palette_gradient() {
    if !has_session_bus() || !has_gpu() {
        return;
    }
    let _bus = BUS.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let shot = screenshot(Mock::default(), &dir.path().join("idle.png")).await;
    assert!(!is_uniform(&shot), "the frame is one color");
    // The mock palette runs from orange at the top left to blue at the bottom right.
    let top_left = shot.get_pixel(2, 2);
    let bottom_right = shot.get_pixel(1277, 717);
    assert!(top_left[0] > top_left[2], "{top_left:?}");
    assert!(bottom_right[2] > bottom_right[0], "{bottom_right:?}");
}

/// A running viewer that counts `Raise` calls.
struct RunningViewer {
    raised: Arc<AtomicUsize>,
}

#[zbus::interface(name = "dev.upayan.Penumbra.Cover1")]
impl RunningViewer {
    fn raise(&self) {
        self.raised.fetch_add(1, Ordering::SeqCst);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn second_viewer_raises_the_first_and_exits_0() {
    if !has_session_bus() {
        return;
    }
    let _bus = BUS.lock().await;
    let raised = Arc::new(AtomicUsize::new(0));
    let running = Connection::session().await.unwrap();
    running
        .object_server()
        .at(
            "/dev/upayan/Penumbra/Cover",
            RunningViewer {
                raised: Arc::clone(&raised),
            },
        )
        .await
        .unwrap();
    running
        .request_name("dev.upayan.Penumbra.Cover")
        .await
        .unwrap();
    let status = run_viewer(&[]).await;
    assert!(status.success(), "penumbra-cover exited with {status}");
    assert_eq!(raised.load(Ordering::SeqCst), 1);
}
