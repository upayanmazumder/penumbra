//! Runs the D-Bus watchers against fake services on the session bus.
//!
//! Run these tests under `dbus-run-session`. They skip with a printed reason when no
//! session bus exists.

// The helpers below fail the test the same way the test bodies do. Clippy allows these only
// inside `#[test]` functions, so the file allows them for its helpers.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::HashMap;
use std::future::Future;
use std::time::Duration;

use penumbra_desktop::{GameModeWatcher, NotificationWatcher};
use zbus::object_server::SignalEmitter;
use zbus::{Connection, OwnedVariant};

const TIMEOUT: Duration = Duration::from_secs(5);
const GAMEMODE: &str = "com.feralinteractive.GameMode";
const GAMEMODE_PATH: &str = "/com/feralinteractive/GameMode";
const NOTIFICATIONS_PATH: &str = "/org/freedesktop/Notifications";

fn has_session_bus() -> bool {
    let found = std::env::var_os("DBUS_SESSION_BUS_ADDRESS").is_some();
    if !found {
        eprintln!("skipped: no session bus. Run the tests under dbus-run-session.");
    }
    found
}

async fn within<F: Future>(future: F) -> F::Output {
    tokio::time::timeout(TIMEOUT, future)
        .await
        .expect("the bus did not answer in time")
}

struct FakeNotifications;

#[zbus::interface(name = "org.freedesktop.Notifications")]
impl FakeNotifications {
    // The Notify signature has eight arguments.
    #[allow(clippy::too_many_arguments)]
    fn notify(
        &self,
        _app_name: String,
        _replaces_id: u32,
        _app_icon: String,
        _summary: String,
        _body: String,
        _actions: Vec<String>,
        _hints: HashMap<String, OwnedVariant>,
        _expire_timeout: i32,
    ) -> u32 {
        1
    }
}

#[tokio::test]
async fn notify_call_reaches_the_watcher() {
    if !has_session_bus() {
        return;
    }
    // The fake server keeps its unique name. A real notification daemon on the bus stays
    // untouched, and the monitor rule matches the call all the same.
    let server = within(Connection::session()).await.unwrap();
    within(
        server
            .object_server()
            .at(NOTIFICATIONS_PATH, FakeNotifications),
    )
    .await
    .unwrap();
    let destination = server.unique_name().unwrap().to_owned();

    let mut watcher = within(NotificationWatcher::new()).await.unwrap();

    let client = within(Connection::session()).await.unwrap();
    let hints: HashMap<&str, zbus::Variant<'_>> = HashMap::new();
    let body = (
        "penumbra-test",
        0u32,
        "",
        "Summary",
        "Body",
        Vec::<&str>::new(),
        hints,
        -1i32,
    );
    let reply = within(client.call_method(
        Some(destination.as_str()),
        NOTIFICATIONS_PATH,
        Some("org.freedesktop.Notifications"),
        "Notify",
        &body,
    ))
    .await
    .unwrap();
    assert_eq!(reply.body().deserialize::<u32>().unwrap(), 1);

    assert_eq!(
        within(watcher.next()).await.as_deref(),
        Some("penumbra-test")
    );
}

struct FakeGameMode {
    client_count: i32,
}

#[zbus::interface(name = "com.feralinteractive.GameMode")]
impl FakeGameMode {
    #[zbus(property)]
    fn client_count(&self) -> i32 {
        self.client_count
    }
}

async fn set_count(
    iface: &zbus::object_server::InterfaceRef<FakeGameMode>,
    count: i32,
) -> zbus::Result<()> {
    let emitter: &SignalEmitter<'_> = iface.signal_emitter();
    let mut fake = iface.get_mut().await;
    fake.client_count = count;
    fake.client_count_changed(emitter).await
}

#[tokio::test]
async fn fake_gamemode_toggles_the_state() {
    if !has_session_bus() {
        return;
    }
    let client = within(Connection::session()).await.unwrap();
    let mut watcher = within(GameModeWatcher::new(&client)).await.unwrap();
    assert_eq!(within(watcher.next()).await, Some(false), "missing service");

    let server = within(Connection::session()).await.unwrap();
    within(
        server
            .object_server()
            .at(GAMEMODE_PATH, FakeGameMode { client_count: 0 }),
    )
    .await
    .unwrap();
    if let Err(error) = within(server.request_name(GAMEMODE)).await {
        eprintln!("skipped: {GAMEMODE} has another owner on this bus: {error}");
        return;
    }
    let iface = within(
        server
            .object_server()
            .interface::<_, FakeGameMode>(GAMEMODE_PATH),
    )
    .await
    .unwrap();
    assert!(!within(watcher.active()).await);

    within(set_count(&iface, 1)).await.unwrap();
    assert_eq!(within(watcher.next()).await, Some(true));

    within(set_count(&iface, 0)).await.unwrap();
    assert_eq!(within(watcher.next()).await, Some(false));

    within(set_count(&iface, 2)).await.unwrap();
    assert_eq!(within(watcher.next()).await, Some(true));

    // The service leaves while a game runs. The state falls back to inactive.
    within(server.release_name(GAMEMODE)).await.unwrap();
    assert_eq!(within(watcher.next()).await, Some(false));
}
