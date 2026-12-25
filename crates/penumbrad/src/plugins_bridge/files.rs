use std::collections::BTreeMap;
use std::path::Path;

use notify::{RecommendedWatcher, RecursiveMode, Watcher};
use penumbra_plugins::PluginDirs;
use tokio::sync::mpsc;

pub(super) fn watch(dirs: &PluginDirs, changes: mpsc::Sender<()>) -> Option<RecommendedWatcher> {
    let roots: Vec<_> = dirs.plugins.iter().chain(&dirs.hooks).cloned().collect();
    let mut watches = BTreeMap::new();
    for root in &roots {
        // Watch the nearest existing ancestor so new directories work without a restart.
        if let Some(path) = root.ancestors().find(|path| path.is_dir()) {
            let mode = watches
                .entry(path.to_owned())
                .or_insert(RecursiveMode::NonRecursive);
            if path == root {
                *mode = RecursiveMode::Recursive;
            }
        }
    }
    let mut watcher =
        match notify::recommended_watcher(move |event: notify::Result<notify::Event>| match event {
            Ok(event) => {
                if event.need_rescan()
                    || (!event.kind.is_access()
                        && event
                            .paths
                            .iter()
                            .any(|path| roots.iter().any(|root| related(path, root))))
                {
                    let _ = changes.try_send(());
                }
            }
            Err(error) => tracing::warn!(%error, "plugin directory watcher failed"),
        }) {
            Ok(watcher) => watcher,
            Err(error) => {
                tracing::warn!(%error, "could not watch plugin directories");
                return None;
            }
        };
    for (path, mode) in watches {
        if let Err(error) = watcher.watch(&path, mode) {
            tracing::warn!(%error, path = %path.display(), "could not watch plugin directory");
        }
    }
    Some(watcher)
}

fn related(event: &Path, root: &Path) -> bool {
    event.starts_with(root) || root.starts_with(event)
}
