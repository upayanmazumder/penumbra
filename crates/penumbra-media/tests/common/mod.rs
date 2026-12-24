// Each test binary uses only some of these helpers.
#![allow(dead_code)]
// These are test helpers. A failed setup step should fail the test at once.
#![allow(clippy::unwrap_used, clippy::expect_used)]

//! A fake MPRIS player on the session bus.
//!
//! Run the tests under `dbus-run-session`.

use std::collections::HashMap;
use std::time::Duration;

use penumbra_media::MediaEvent;
use tokio::sync::mpsc;
use zbus::object_server::InterfaceRef;
use zbus::{Connection, OwnedVariant, Variant, connection, interface};

const PATH: &str = "/org/mpris/MediaPlayer2";
const WAIT: Duration = Duration::from_secs(10);

pub struct FakePlayer {
    status: String,
    title: String,
    calls: mpsc::UnboundedSender<String>,
}

#[interface(name = "org.mpris.MediaPlayer2.Player")]
impl FakePlayer {
    fn play_pause(&self) {
        let _ = self.calls.send("PlayPause".to_owned());
    }

    fn next(&self) {
        let _ = self.calls.send("Next".to_owned());
    }

    fn previous(&self) {
        let _ = self.calls.send("Previous".to_owned());
    }

    fn seek(&self, offset: i64) {
        let _ = self.calls.send(format!("Seek {offset}"));
    }

    #[zbus(property)]
    fn playback_status(&self) -> String {
        self.status.clone()
    }

    #[zbus(property)]
    fn metadata(&self) -> HashMap<String, OwnedVariant> {
        let mut map = HashMap::new();
        let mut put = |key: &str, value: Variant<'_>| {
            map.insert(key.to_owned(), value.try_into_owned().unwrap());
        };
        put("xesam:title", Variant::from(self.title.as_str()));
        put(
            "xesam:artist",
            Variant::from(vec!["Fake Artist".to_owned()]),
        );
        put("xesam:album", Variant::from("Fake Album"));
        put("mpris:length", Variant::from(180_000_000i64));
        map
    }
}

/// A running fake player.
pub struct Fake {
    pub conn: Connection,
    pub name: String,
    iface: InterfaceRef<FakePlayer>,
    calls: mpsc::UnboundedReceiver<String>,
}

/// Starts `org.mpris.MediaPlayer2.<suffix>`.
pub async fn start(suffix: &str, title: &str, status: &str) -> Fake {
    let (tx, calls) = mpsc::unbounded_channel();
    let player = FakePlayer {
        status: status.to_owned(),
        title: title.to_owned(),
        calls: tx,
    };
    let name = format!("org.mpris.MediaPlayer2.{suffix}");
    let conn = connection::Builder::session()
        .serve_at(PATH, player)
        .build()
        .await
        .unwrap();
    conn.request_name(name.as_str()).await.unwrap();
    let iface = conn
        .object_server()
        .interface::<_, FakePlayer>(PATH)
        .await
        .unwrap();
    Fake {
        conn,
        name,
        iface,
        calls,
    }
}

impl Fake {
    pub async fn set_status(&self, status: &str) {
        self.iface.get_mut().await.status = status.to_owned();
        self.iface
            .get()
            .await
            .playback_status_changed(self.iface.signal_emitter())
            .await
            .unwrap();
    }

    pub async fn set_title(&self, title: &str) {
        self.iface.get_mut().await.title = title.to_owned();
        self.iface
            .get()
            .await
            .metadata_changed(self.iface.signal_emitter())
            .await
            .unwrap();
    }

    pub async fn next_call(&mut self) -> String {
        tokio::time::timeout(WAIT, self.calls.recv())
            .await
            .unwrap()
            .unwrap()
    }

    /// Releases the name. The bus has handled it when this returns.
    pub async fn stop(self) {
        self.conn.release_name(self.name.as_str()).await.unwrap();
    }
}

pub async fn client() -> Connection {
    Connection::session().await.unwrap()
}

pub async fn next_event(events: &mut mpsc::Receiver<MediaEvent>) -> MediaEvent {
    tokio::time::timeout(WAIT, events.recv())
        .await
        .expect("no media event in time")
        .expect("the media task stopped")
}

/// Returns the title of an `Active(Some(_))` event.
pub async fn next_title(events: &mut mpsc::Receiver<MediaEvent>) -> String {
    match next_event(events).await {
        MediaEvent::Active(Some(track)) => track.title,
        other => panic!("expected a track, got {other:?}"),
    }
}
