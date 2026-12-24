//! D-Bus tests against the mock daemon. Run them under `dbus-run-session`.

use std::time::Duration;

use penumbra_core::{Palette, PlayerId, Rgb, Track};
use penumbra_ipc::{emit_beat, emit_palette_changed, emit_track_changed};
use tokio::sync::mpsc;

use super::*;

#[path = "../../tests/common/mock.rs"]
mod mock;

use mock::{Mock, has_session_bus, serve_mock};

/// The tests share the well-known names of the session bus, so they run one at a time.
static BUS: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

const TIMEOUT: Duration = Duration::from_secs(5);

fn sample() -> TrackInfo {
    TrackInfo {
        track: Track {
            title: "Song".into(),
            artists: vec!["A".into(), "B".into()],
            player: PlayerId("org.mpris.MediaPlayer2.fake".into()),
            ..Track::default()
        },
        art_path: None,
    }
}

#[tokio::test]
async fn snapshot_reads_track_palette_and_style() {
    if !has_session_bus() {
        return;
    }
    let _bus = BUS.lock().await;
    let mock = Mock::default();
    mock.with(|s| {
        s.track = Some(sample());
        s.palette = Some(Palette::new(Rgb::new(1, 2, 3), Rgb::new(4, 5, 6)));
        s.config.cover.style = CoverStyle::Mosaic;
    });
    let (_server, _iface) = serve_mock(mock).await.unwrap();
    let client = Connection::session().await.unwrap();
    let proxy = Penumbra1Proxy::new(&client).await.unwrap();
    let snapshot = snapshot(&proxy).await.unwrap();
    assert_eq!(snapshot.track, Some(sample()));
    assert_eq!(
        snapshot.palette,
        Some(Palette::new(Rgb::new(1, 2, 3), Rgb::new(4, 5, 6)))
    );
    assert_eq!(snapshot.style, CoverStyle::Mosaic);
}

#[tokio::test]
async fn commands_reach_the_daemon() {
    if !has_session_bus() {
        return;
    }
    let _bus = BUS.lock().await;
    let (_server, iface) = serve_mock(Mock::default()).await.unwrap();
    let client = Connection::session().await.unwrap();
    let proxy = Penumbra1Proxy::new(&client).await.unwrap();
    for command in [
        Command::PlayPause,
        Command::Seek(-15_000_000),
        Command::Seek(15_000_000),
        Command::Previous,
        Command::Next,
        Command::SaveStyle(CoverStyle::Dots),
    ] {
        execute(&proxy, command).await.unwrap();
    }
    let calls = iface.get().await.service().calls();
    assert_eq!(
        calls,
        [
            "play_pause",
            "seek -15000000",
            "seek 15000000",
            "previous",
            "next",
            "set_setting cover.style \"dots\"",
        ]
    );
}

#[tokio::test]
async fn second_claim_raises_the_first() {
    if !has_session_bus() {
        return;
    }
    let _bus = BUS.lock().await;
    let first = Connection::session().await.unwrap();
    let (tx, mut rx) = mpsc::unbounded_channel();
    assert_eq!(claim(&first, tx).await.unwrap(), Claim::Owned);

    let second = Connection::session().await.unwrap();
    let (tx2, _rx2) = mpsc::unbounded_channel();
    assert_eq!(claim(&second, tx2).await.unwrap(), Claim::Raised);
    let update = tokio::time::timeout(TIMEOUT, rx.recv()).await.unwrap();
    assert!(matches!(update, Some(Update::Raise)), "{update:?}");
}

#[tokio::test]
async fn listen_forwards_the_signals() {
    if !has_session_bus() {
        return;
    }
    let _bus = BUS.lock().await;
    let (_server, iface) = serve_mock(Mock::default()).await.unwrap();
    let client = Connection::session().await.unwrap();
    let proxy = Penumbra1Proxy::new(&client).await.unwrap();
    let (tx, mut rx) = mpsc::unbounded_channel();
    // The match rules are in place once the streams exist, so listen first.
    let (ready_tx, ready_rx) = tokio::sync::oneshot::channel();
    tokio::spawn(async move {
        let _ = ready_tx.send(());
        listen(proxy, tx).await
    });
    ready_rx.await.unwrap();

    let emitter = iface.signal_emitter();
    let palette = Palette::new(Rgb::new(255, 0, 0), Rgb::new(0, 0, 255));
    // Emit until the listener answers, since its match rules may land after the first signal.
    let received = tokio::time::timeout(TIMEOUT, async {
        loop {
            emit_palette_changed(emitter, palette).await.unwrap();
            if let Ok(Some(update)) =
                tokio::time::timeout(Duration::from_millis(100), rx.recv()).await
            {
                return update;
            }
        }
    })
    .await
    .unwrap();
    assert!(
        matches!(received, Update::Palette(p) if p == palette),
        "{received:?}"
    );

    emit_track_changed(emitter, Some(&sample())).await.unwrap();
    let update = recv_other_than_palette(&mut rx).await;
    match update {
        Some(Update::Track { info, art }) => {
            assert_eq!(info, Some(sample()));
            assert!(art.is_none());
        }
        other => panic!("expected a track, got {other:?}"),
    }

    emit_beat(emitter, 0.5).await.unwrap();
    let update = recv_other_than_palette(&mut rx).await;
    assert!(
        matches!(update, Some(Update::Beat(b)) if (b - 0.5).abs() < 1e-6),
        "{update:?}"
    );
}

/// Skips the palette updates that the retry loop above may leave behind.
async fn recv_other_than_palette(rx: &mut mpsc::UnboundedReceiver<Update>) -> Option<Update> {
    tokio::time::timeout(TIMEOUT, async {
        loop {
            match rx.recv().await {
                Some(Update::Palette(_)) => {}
                other => return other,
            }
        }
    })
    .await
    .unwrap()
}

#[test]
fn style_value_is_a_toml_string() {
    assert_eq!(style_value(CoverStyle::Ascii), "\"ascii\"");
}
