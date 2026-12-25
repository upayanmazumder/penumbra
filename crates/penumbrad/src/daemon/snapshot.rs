use std::sync::Arc;

use penumbra_core::paths;
use penumbra_plugins::StateSnapshot;
use tokio::sync::mpsc;

use crate::export;
use crate::service::View;

pub(crate) struct Snapshots {
    current: Arc<StateSnapshot>,
    export: Option<mpsc::UnboundedSender<Job>>,
}

type Job = (Arc<StateSnapshot>, bool);

impl Snapshots {
    pub(crate) fn new(view: &View) -> Self {
        let export = match paths::runtime_dir() {
            Ok(runtime) => {
                let (sender, mut jobs) = mpsc::unbounded_channel::<Job>();
                tokio::task::spawn_blocking(move || {
                    while let Some((snapshot, refresh_cover)) = jobs.blocking_recv() {
                        if let Err(error) = export::publish(
                            &runtime,
                            snapshot.status,
                            snapshot.track.as_ref(),
                            snapshot.palette,
                            snapshot.enabled,
                            snapshot.art_path.as_deref(),
                            refresh_cover,
                        ) {
                            tracing::warn!(%error, "could not export the current theme");
                        }
                    }
                });
                Some(sender)
            }
            Err(error) => {
                tracing::warn!(%error, "theme export unavailable");
                None
            }
        };
        let snapshots = Self {
            current: Arc::new(snapshot(view)),
            export,
        };
        snapshots.send(true);
        snapshots
    }

    pub(crate) fn update(&mut self, view: &View, refresh_art: bool) {
        let track = view.track.as_ref().map(|info| &info.track);
        let path = view
            .track
            .as_ref()
            .and_then(|info| info.art_path.as_deref());
        let refresh_cover = refresh_art || self.current.art_path.as_deref() != path;
        if refresh_cover
            || self.current.track.as_ref() != track
            || self.current.status != view.status
            || self.current.palette != view.palette
            || self.current.enabled != view.config.enabled
        {
            self.current = Arc::new(snapshot(view));
            self.send(refresh_cover);
        }
    }

    pub(crate) fn current(&self) -> Arc<StateSnapshot> {
        Arc::clone(&self.current)
    }

    fn send(&self, refresh_cover: bool) {
        if let Some(sender) = &self.export {
            let _ = sender.send((self.current(), refresh_cover));
        }
    }
}

fn snapshot(view: &View) -> StateSnapshot {
    StateSnapshot {
        track: view.track.as_ref().map(|info| info.track.clone()),
        status: view.status,
        art_path: view.track.as_ref().and_then(|info| info.art_path.clone()),
        palette: view.palette,
        enabled: view.config.enabled,
    }
}
