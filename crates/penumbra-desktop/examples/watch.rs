//! Prints fullscreen, GameMode and notification changes until Ctrl+C.
//!
//! Run it with `cargo run -p penumbra-desktop --example watch`. Press `SUPER+F` in a
//! compositor to see a fullscreen change.

use anyhow::Context as _;
use penumbra_desktop::{FullscreenWatcher, GameModeWatcher, NotificationWatcher};
use zbus::Connection;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let mut fullscreen = match FullscreenWatcher::spawn() {
        Ok(watcher) => {
            println!("fullscreen: watching on {:?}", watcher.backend());
            Some(watcher)
        }
        Err(error) => {
            println!("fullscreen: {error}");
            None
        }
    };
    let session = Connection::session()
        .await
        .context("could not connect to the session bus")?;
    let mut gamemode = GameModeWatcher::new(&session)
        .await
        .context("could not watch GameMode")?;
    let mut notifications = NotificationWatcher::new()
        .await
        .context("could not monitor notifications")?;

    loop {
        tokio::select! {
            change = next_fullscreen(&mut fullscreen) => match change {
                Some(change) => println!("fullscreen: {} {}", change.output, change.fullscreen),
                None => {
                    println!("fullscreen: the watcher stopped");
                    fullscreen = None;
                }
            },
            active = gamemode.next() => match active {
                Some(active) => println!("gamemode: active {active}"),
                None => anyhow::bail!("the session bus closed"),
            },
            app_name = notifications.next() => match app_name {
                Some(app_name) => println!("notification: {app_name}"),
                None => anyhow::bail!("the notification monitor closed"),
            },
            _ = tokio::signal::ctrl_c() => return Ok(()),
        }
    }
}

/// Waits forever when there is no fullscreen watcher.
async fn next_fullscreen(
    watcher: &mut Option<FullscreenWatcher>,
) -> Option<penumbra_desktop::FullscreenChange> {
    match watcher {
        Some(watcher) => watcher.recv().await,
        None => std::future::pending().await,
    }
}
