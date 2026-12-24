//! Running one hook process.

use std::path::Path;
use std::process::{ExitStatus, Stdio};
use std::time::Duration;

use rustix::process::{Pid, Signal, kill_process_group};
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWriteExt, BufReader};
use tokio::process::{Child, Command};

/// The input of one hook run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct HookJob {
    /// The event JSON for stdin.
    pub(crate) json: String,
    pub(crate) env: Vec<(&'static str, String)>,
}

/// How one hook run ended.
#[derive(Debug)]
pub(crate) enum HookOutcome {
    Exited(ExitStatus),
    /// The hook ran past the timeout and got `SIGKILL`.
    Killed {
        pid: Option<u32>,
    },
    Failed(std::io::Error),
}

/// Runs one hook with the job on stdin and kills its process group after the timeout.
pub(crate) async fn run_hook(
    path: &Path,
    name: &str,
    job: &HookJob,
    timeout: Duration,
    home: Option<&Path>,
) -> HookOutcome {
    let mut command = Command::new(path);
    command
        .envs(job.env.iter().map(|(key, value)| (key, value)))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .process_group(0)
        .kill_on_drop(true);
    if let Some(home) = home {
        command.current_dir(home);
    }
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(err) => return HookOutcome::Failed(err),
    };
    let pid = child.id();
    forward_output(child.stdout.take(), name, "stdout");
    forward_output(child.stderr.take(), name, "stderr");
    match tokio::time::timeout(timeout, feed_and_wait(&mut child, &job.json)).await {
        Ok(Ok(status)) => HookOutcome::Exited(status),
        Ok(Err(err)) => HookOutcome::Failed(err),
        Err(_) => {
            kill_group(pid);
            match child.kill().await {
                Ok(()) => HookOutcome::Killed { pid },
                Err(err) => HookOutcome::Failed(err),
            }
        }
    }
}

async fn feed_and_wait(child: &mut Child, json: &str) -> std::io::Result<ExitStatus> {
    if let Some(mut stdin) = child.stdin.take() {
        // A hook may exit without reading stdin. A broken pipe is not an error.
        let _ = stdin.write_all(json.as_bytes()).await;
    }
    child.wait().await
}

/// Sends `SIGKILL` to the process group of the hook.
fn kill_group(pid: Option<u32>) {
    let pid = pid
        .and_then(|pid| i32::try_from(pid).ok())
        .and_then(Pid::from_raw);
    if let Some(pid) = pid
        && let Err(err) = kill_process_group(pid, Signal::KILL)
    {
        tracing::debug!("could not kill hook group {pid:?}: {err}");
    }
}

fn forward_output<R>(stream: Option<R>, name: &str, label: &'static str)
where
    R: AsyncRead + Unpin + Send + 'static,
{
    let Some(stream) = stream else { return };
    let name = name.to_owned();
    tokio::spawn(async move {
        let mut lines = BufReader::new(stream).lines();
        while let Ok(Some(line)) = lines.next_line().await {
            tracing::debug!(hook = %name, stream = label, "{line}");
        }
    });
}
