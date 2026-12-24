//! Hook scripts that run on daemon events.

mod env;
mod run;

use std::collections::BTreeMap;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use penumbra_core::Event;
use tokio::runtime::Handle;
use tokio::sync::{mpsc, watch};

use crate::StateSnapshot;
use crate::discover;
use crate::status::{PluginKind, PluginState, PluginStatus};

pub(crate) use env::hook_env;
pub(crate) use run::{HookJob, HookOutcome, run_hook};

/// The report of one finished hook run.
#[derive(Debug)]
#[cfg_attr(not(test), expect(dead_code, reason = "only tests read the reports"))]
pub(crate) struct HookReport {
    pub(crate) name: String,
    pub(crate) outcome: HookOutcome,
}

/// One hook file and the channel to its worker.
#[derive(Debug)]
struct Hook {
    name: String,
    pending: watch::Sender<Option<Arc<HookJob>>>,
}

/// Runs the hook files of each event.
#[derive(Debug, Default)]
pub(crate) struct HookRunner {
    hooks: BTreeMap<&'static str, Vec<Hook>>,
}

impl HookRunner {
    /// Finds the hooks under `<dir>/<event>/` and starts one worker per hook.
    pub(crate) fn load(
        dirs: &[PathBuf],
        timeout: Duration,
        handle: &Handle,
        reports: Option<mpsc::UnboundedSender<HookReport>>,
    ) -> (Self, Vec<PluginStatus>) {
        let home = std::env::var_os("HOME").map(PathBuf::from);
        let mut runner = Self::default();
        let mut statuses = Vec::new();
        for event in Event::NAMES.into_iter().filter(|name| *name != "beat") {
            let event_dirs: Vec<PathBuf> = dirs.iter().map(|dir| dir.join(event)).collect();
            for (file, path) in discover::collect(&event_dirs, discover::is_executable) {
                let name = format!("{event}/{file}");
                let (pending, rx) = watch::channel(None);
                let ctx = WorkerContext {
                    path,
                    name: name.clone(),
                    timeout,
                    home: home.clone(),
                    reports: reports.clone(),
                };
                handle.spawn(worker(rx, move |job| ctx.clone().run(job)));
                statuses.push(PluginStatus {
                    name: name.clone(),
                    kind: PluginKind::Hook,
                    state: PluginState::Ok,
                });
                runner
                    .hooks
                    .entry(event)
                    .or_default()
                    .push(Hook { name, pending });
            }
        }
        (runner, statuses)
    }

    /// Queues the event for each of its hooks. A hook that runs keeps only the latest event.
    pub(crate) fn dispatch(&self, event: &Event, snapshot: &StateSnapshot) {
        let Some(hooks) = self.hooks.get(event.name()) else {
            return;
        };
        let json = match event.to_json() {
            Ok(json) => json,
            Err(err) => {
                tracing::warn!("could not serialize the {} event: {err}", event.name());
                return;
            }
        };
        let job = Arc::new(HookJob {
            json,
            env: hook_env(event, snapshot),
        });
        for hook in hooks {
            hook.pending.send_replace(Some(Arc::clone(&job)));
            tracing::trace!(hook = %hook.name, "queued");
        }
    }
}

#[derive(Debug, Clone)]
struct WorkerContext {
    path: PathBuf,
    name: String,
    timeout: Duration,
    home: Option<PathBuf>,
    reports: Option<mpsc::UnboundedSender<HookReport>>,
}

impl WorkerContext {
    async fn run(self, job: Arc<HookJob>) {
        let home = self.home.as_deref();
        let outcome = run_hook(&self.path, &self.name, &job, self.timeout, home).await;
        log_outcome(&self.name, &self.path, &outcome);
        if let Some(reports) = &self.reports {
            let _ = reports.send(HookReport {
                name: self.name,
                outcome,
            });
        }
    }
}

fn log_outcome(name: &str, path: &Path, outcome: &HookOutcome) {
    match outcome {
        HookOutcome::Exited(status) if status.success() => tracing::debug!(hook = %name, "done"),
        HookOutcome::Exited(status) => tracing::warn!(hook = %name, "exited with {status}"),
        HookOutcome::Killed { pid } => {
            tracing::warn!(hook = %name, ?pid, "timed out and was killed");
        }
        HookOutcome::Failed(err) => {
            tracing::warn!(hook = %name, "could not run {}: {err}", path.display());
        }
    }
}

/// Runs one job at a time. A job that arrives during a run replaces any older pending job.
async fn worker<F, Fut>(mut pending: watch::Receiver<Option<Arc<HookJob>>>, mut run: F)
where
    F: FnMut(Arc<HookJob>) -> Fut,
    Fut: Future<Output = ()>,
{
    while pending.changed().await.is_ok() {
        let job = pending.borrow_and_update().clone();
        if let Some(job) = job {
            run(job).await;
        }
    }
}

#[cfg(test)]
mod tests;
