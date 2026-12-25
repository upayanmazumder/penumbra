use std::collections::BTreeSet;

use penumbra_core::config::{BehaviorConfig, OutputMode, OutputsConfig};
use penumbra_desktop::{
    DesktopError, FullscreenChange, FullscreenWatcher, GameModeWatcher, NotificationWatcher,
};
use penumbra_surface::BackendKind;
use tokio::sync::mpsc;
use tokio::task::{JoinHandle, JoinSet};
use zbus::Connection;

pub(crate) enum DesktopEvent {
    Fullscreen(FullscreenChange),
    FullscreenStopped,
    GameMode(bool),
    Notification(String),
}

pub(crate) struct Desktop {
    pub events: mpsc::Receiver<DesktopEvent>,
    sender: mpsc::Sender<DesktopEvent>,
    _watchers: JoinSet<()>,
    notifications: Option<JoinHandle<()>>,
    pub state: DesktopState,
}

impl Desktop {
    pub(crate) fn start(conn: Connection, backend: BackendKind, notifications: bool) -> Self {
        let (sender, events) = mpsc::channel(32);
        let mut watchers = JoinSet::new();
        watchers.spawn(fullscreen(backend, sender.clone()));
        watchers.spawn(gamemode(conn, sender.clone()));
        let mut desktop = Self {
            events,
            sender,
            _watchers: watchers,
            notifications: None,
            state: DesktopState::default(),
        };
        desktop.set_notifications(notifications);
        desktop
    }

    pub(crate) fn set_notifications(&mut self, enabled: bool) {
        match (enabled, &self.notifications) {
            (true, None) => {
                self.notifications = Some(tokio::spawn(notifications(self.sender.clone())))
            }
            (false, Some(task)) => {
                task.abort();
                self.notifications = None;
            }
            _ => {}
        }
    }
}

impl Drop for Desktop {
    fn drop(&mut self) {
        self.set_notifications(false);
    }
}

#[derive(Default)]
pub(crate) struct DesktopState {
    pub fullscreen: BTreeSet<String>,
    pub gamemode: bool,
}

impl DesktopState {
    pub(crate) fn suppressed(&self, behavior: &BehaviorConfig, outputs: &OutputsConfig) -> bool {
        self.hide_all(behavior)
            || (behavior.hide_on_fullscreen
                && match outputs.mode {
                    OutputMode::All => !self.fullscreen.is_empty(),
                    OutputMode::List => outputs
                        .list
                        .iter()
                        .any(|name| self.fullscreen.contains(name)),
                })
    }

    pub(crate) fn hide_all(&self, behavior: &BehaviorConfig) -> bool {
        behavior.hide_on_gamemode && self.gamemode
    }
}

async fn fullscreen(backend: BackendKind, events: mpsc::Sender<DesktopEvent>) {
    let result = tokio::task::spawn_blocking(move || match backend {
        BackendKind::Wayland => FullscreenWatcher::wayland(),
        BackendKind::X11 => FullscreenWatcher::x11(),
        BackendKind::Auto => FullscreenWatcher::spawn(),
    })
    .await;
    let mut watcher = match result {
        Ok(Ok(watcher)) => watcher,
        Ok(Err(error @ DesktopError::Unsupported(_))) => {
            tracing::info!(%error, "fullscreen detection unavailable");
            return;
        }
        Ok(Err(error)) => {
            tracing::warn!(%error, "could not watch fullscreen windows");
            return;
        }
        Err(error) => {
            tracing::warn!(%error, "could not start the fullscreen watcher");
            return;
        }
    };
    while let Some(change) = watcher.recv().await {
        if events.send(DesktopEvent::Fullscreen(change)).await.is_err() {
            return;
        }
    }
    let _ = events.send(DesktopEvent::FullscreenStopped).await;
}

async fn gamemode(conn: Connection, events: mpsc::Sender<DesktopEvent>) {
    let mut watcher = match GameModeWatcher::new(&conn).await {
        Ok(watcher) => watcher,
        Err(error) => {
            tracing::warn!(%error, "could not watch GameMode");
            return;
        }
    };
    while let Some(active) = watcher.next().await {
        if events.send(DesktopEvent::GameMode(active)).await.is_err() {
            return;
        }
    }
    let _ = events.send(DesktopEvent::GameMode(false)).await;
}

async fn notifications(events: mpsc::Sender<DesktopEvent>) {
    let mut watcher = match NotificationWatcher::new().await {
        Ok(watcher) => watcher,
        Err(error) => {
            tracing::warn!(%error, "could not watch notifications");
            return;
        }
    };
    while let Some(app) = watcher.next().await {
        if events.send(DesktopEvent::Notification(app)).await.is_err() {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fullscreen_is_local_but_gamemode_applies_to_all_outputs() {
        let behavior = BehaviorConfig::default();
        let mut desktop = DesktopState {
            fullscreen: BTreeSet::from(["HDMI-1".to_owned()]),
            gamemode: false,
        };
        let mut outputs = OutputsConfig {
            mode: OutputMode::List,
            list: vec!["DP-1".to_owned()],
        };
        assert!(!desktop.suppressed(&behavior, &outputs));
        outputs.list.push("HDMI-1".to_owned());
        assert!(desktop.suppressed(&behavior, &outputs));
        assert!(!desktop.hide_all(&behavior));
        outputs.list.pop();
        desktop.gamemode = true;
        assert!(desktop.suppressed(&behavior, &outputs));
        assert!(desktop.hide_all(&behavior));
    }
}
