use std::sync::Arc;

use anyhow::Result;
use penumbra_core::config::PluginsConfig;
use penumbra_core::{Command, Event, Palette};
use penumbra_ipc::{PluginInfo, PluginKind, PluginState};
use penumbra_plugins::{PluginDirs, PluginSet, PluginStatus, StateSnapshot};
use tokio::sync::{mpsc, oneshot, watch};

mod files;

pub(crate) struct Plugins {
    work: mpsc::Sender<Work>,
    pub commands: mpsc::UnboundedReceiver<Command>,
    pub changes: mpsc::Receiver<()>,
}

enum Work {
    Dispatch(Event, Arc<StateSnapshot>),
    Transform(Palette, oneshot::Sender<Palette>),
    Reload(PluginsConfig, oneshot::Sender<()>),
}

impl Plugins {
    pub(crate) async fn start(
        dirs: PluginDirs,
        config: PluginsConfig,
    ) -> Result<(Self, watch::Receiver<Vec<PluginInfo>>)> {
        let (work, jobs) = mpsc::channel(16);
        let (command_tx, commands) = mpsc::unbounded_channel();
        let (change_tx, changes) = mpsc::channel(1);
        let (statuses, status_rx) = watch::channel(Vec::new());
        let (ready, initialized) = oneshot::channel();
        tokio::task::spawn_blocking(move || {
            worker(dirs, config, jobs, command_tx, change_tx, &statuses, ready);
        });
        initialized.await?;
        Ok((
            Self {
                work,
                commands,
                changes,
            },
            status_rx,
        ))
    }

    pub(crate) async fn dispatch(&self, event: Event, state: Arc<StateSnapshot>) {
        if self.work.send(Work::Dispatch(event, state)).await.is_err() {
            tracing::warn!("could not dispatch event: plugin worker stopped");
        }
    }

    pub(crate) async fn transform(&self, album: Palette) -> Option<Palette> {
        let (reply, response) = oneshot::channel();
        self.work.send(Work::Transform(album, reply)).await.ok()?;
        let transformed = response.await.ok()?;
        (album != transformed).then_some(transformed)
    }

    pub(crate) async fn reload(&self, config: PluginsConfig) {
        let (reply, completed) = oneshot::channel();
        if self.work.send(Work::Reload(config, reply)).await.is_err() || completed.await.is_err() {
            tracing::warn!("could not reload plugins: plugin worker stopped");
        }
    }
}

fn worker(
    dirs: PluginDirs,
    config: PluginsConfig,
    mut jobs: mpsc::Receiver<Work>,
    commands: mpsc::UnboundedSender<Command>,
    changes: mpsc::Sender<()>,
    statuses: &watch::Sender<Vec<PluginInfo>>,
    ready: oneshot::Sender<()>,
) {
    let mut watcher = files::watch(&dirs, changes.clone());
    let (mut plugins, mut pending) = load(&dirs, &config, statuses);
    drain_commands(&mut pending, &commands);
    let _ = ready.send(());
    while let Some(job) = jobs.blocking_recv() {
        match job {
            Work::Dispatch(event, state) => plugins.dispatch(&event, &state),
            Work::Transform(album, response) => {
                let palette = plugins.transform_palette(album);
                set_statuses(statuses, plugins.statuses());
                let _ = response.send(palette);
                drain_commands(&mut pending, &commands);
                continue;
            }
            Work::Reload(config, reply) => {
                watcher = files::watch(&dirs, changes.clone());
                (plugins, pending) = load(&dirs, &config, statuses);
                drain_commands(&mut pending, &commands);
                let _ = reply.send(());
                continue;
            }
        }
        set_statuses(statuses, plugins.statuses());
        drain_commands(&mut pending, &commands);
    }
    drop(watcher);
}

fn load(
    dirs: &PluginDirs,
    config: &PluginsConfig,
    statuses: &watch::Sender<Vec<PluginInfo>>,
) -> (PluginSet, Option<mpsc::Receiver<Command>>) {
    let (mut set, loaded) = PluginSet::load(dirs, config);
    set_statuses(statuses, loaded);
    let commands = set.commands();
    (set, commands)
}

fn drain_commands(
    pending: &mut Option<mpsc::Receiver<Command>>,
    output: &mpsc::UnboundedSender<Command>,
) {
    if let Some(pending) = pending {
        while let Ok(command) = pending.try_recv() {
            if output.send(command).is_err() {
                break;
            }
        }
    }
}

fn set_statuses(output: &watch::Sender<Vec<PluginInfo>>, statuses: Vec<PluginStatus>) {
    let statuses: Vec<_> = statuses.into_iter().map(plugin_info).collect();
    output.send_if_modified(|current| {
        if *current == statuses {
            false
        } else {
            *current = statuses;
            true
        }
    });
}

fn plugin_info(status: PluginStatus) -> PluginInfo {
    use penumbra_plugins::{PluginKind as Kind, PluginState as State};
    PluginInfo {
        name: status.name,
        kind: match status.kind {
            Kind::Hook => PluginKind::Hook,
            Kind::Lua => PluginKind::Lua,
            Kind::Wasm => PluginKind::Wasm,
        },
        state: match status.state {
            State::Ok => PluginState::Ok,
            State::Disabled(reason) => PluginState::Disabled(reason),
            State::Error(reason) => PluginState::Error(reason),
        },
    }
}

#[cfg(all(test, feature = "lua"))]
mod tests {
    use std::time::Duration;

    use super::*;
    use tempfile::tempdir;
    use tokio::time::timeout;

    #[tokio::test]
    async fn reloads_lua_palette_and_delivers_its_command() {
        let dir = tempdir().unwrap();
        let file = dir.path().join("colors.lua");
        std::fs::write(&file, "return {}").unwrap();
        let dirs = PluginDirs {
            plugins: vec![dir.path().to_owned()],
            hooks: Vec::new(),
        };
        let config = PluginsConfig {
            hooks: false,
            wasm: false,
            ..PluginsConfig::default()
        };
        let (mut plugins, statuses) = Plugins::start(dirs, config.clone()).await.unwrap();
        let album = Palette::new("#fff".parse().unwrap(), "#000".parse().unwrap());
        assert_eq!(plugins.transform(album).await, None);

        std::fs::write(
            &file,
            r##"
            return { on_palette = function(p)
                penumbra.set_effect("breathe")
                return { primary = p.primary, secondary = "#123456" }
            end }
        "##,
        )
        .unwrap();
        timeout(Duration::from_secs(2), plugins.changes.recv())
            .await
            .unwrap()
            .unwrap();
        plugins.reload(config).await;
        assert_eq!(
            plugins.transform(album).await,
            Some(Palette::new(album.primary, "#123456".parse().unwrap())),
        );
        let command = timeout(Duration::from_secs(2), plugins.commands.recv())
            .await
            .unwrap();
        assert!(matches!(command, Some(Command::SetEffect(effect)) if effect == "breathe"));
        assert_eq!(
            *statuses.borrow(),
            [PluginInfo {
                name: "colors.lua".into(),
                kind: PluginKind::Lua,
                state: PluginState::Ok
            }],
        );
    }
}
