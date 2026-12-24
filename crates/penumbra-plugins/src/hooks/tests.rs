use super::*;
use penumbra_core::{Palette, PlaybackStatus, Rgb};
use rustix::process::{Pid, test_kill_process};
use std::fs;
use std::os::unix::fs::PermissionsExt;

fn snapshot() -> StateSnapshot {
    StateSnapshot {
        track: None,
        status: PlaybackStatus::Playing,
        art_path: None,
        palette: Palette::new(Rgb::new(0x11, 0x22, 0x33), Rgb::new(0x44, 0x55, 0x66)),
        enabled: true,
    }
}

fn write_hook(root: &Path, event: &str, name: &str, script: &str) {
    let dir = root.join(event);
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join(name);
    fs::write(&path, script).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
}

fn load(root: &Path, timeout: Duration) -> (HookRunner, mpsc::UnboundedReceiver<HookReport>) {
    let (tx, rx) = mpsc::unbounded_channel();
    let (runner, statuses) =
        HookRunner::load(&[root.to_owned()], timeout, &Handle::current(), Some(tx));
    assert!(statuses.iter().all(|s| s.state == PluginState::Ok));
    (runner, rx)
}

#[tokio::test]
async fn hook_gets_env_and_stdin() {
    let root = tempfile::tempdir().unwrap();
    let out = tempfile::tempdir().unwrap();
    let env_file = out.path().join("env");
    let stdin_file = out.path().join("stdin");
    let script = format!(
        "#!/bin/sh\nenv > '{}'\ncat > '{}'\n",
        env_file.display(),
        stdin_file.display()
    );
    write_hook(root.path(), "palette-changed", "10-env", &script);
    let (runner, mut reports) = load(root.path(), Duration::from_secs(30));
    let palette = Palette::new(Rgb::new(0xab, 0xcd, 0xef), Rgb::new(0, 0, 0));
    runner.dispatch(&Event::PaletteChanged(palette), &snapshot());

    let report = reports.recv().await.unwrap();
    assert_eq!(report.name, "palette-changed/10-env");
    assert!(matches!(report.outcome, HookOutcome::Exited(s) if s.success()));
    let env = fs::read_to_string(&env_file).unwrap();
    assert!(
        env.lines().any(|line| line == "PENUMBRA_COLOR_A=#abcdef"),
        "{env}"
    );
    assert!(
        env.lines()
            .any(|line| line == "PENUMBRA_EVENT=palette-changed")
    );
    let stdin = fs::read_to_string(&stdin_file).unwrap();
    assert_eq!(stdin, Event::PaletteChanged(palette).to_json().unwrap());
}

#[tokio::test]
async fn hook_past_the_timeout_is_killed() {
    let root = tempfile::tempdir().unwrap();
    write_hook(
        root.path(),
        "enabled-changed",
        "slow",
        "#!/bin/sh\nsleep 30\n",
    );
    let (runner, mut reports) = load(root.path(), Duration::from_millis(200));
    runner.dispatch(&Event::EnabledChanged(false), &snapshot());

    let report = reports.recv().await.unwrap();
    let HookOutcome::Killed { pid: Some(pid) } = report.outcome else {
        panic!("expected a kill, got {:?}", report.outcome);
    };
    let pid = Pid::from_raw(i32::try_from(pid).unwrap()).unwrap();
    assert!(test_kill_process(pid).is_err(), "the hook still runs");
}

#[tokio::test]
async fn beat_has_no_hooks() {
    let root = tempfile::tempdir().unwrap();
    write_hook(root.path(), "beat", "never", "#!/bin/sh\nexit 0\n");
    let (tx, _rx) = mpsc::unbounded_channel();
    let (_runner, statuses) = HookRunner::load(
        &[root.path().to_owned()],
        Duration::from_secs(1),
        &Handle::current(),
        Some(tx),
    );
    assert!(statuses.is_empty());
}

#[tokio::test]
async fn worker_keeps_only_the_latest_pending_job() {
    let (tx, rx) = watch::channel(None);
    let (started_tx, mut started) = mpsc::unbounded_channel();
    let (release_tx, release) = mpsc::unbounded_channel::<()>();
    let release = Arc::new(tokio::sync::Mutex::new(release));
    let task = tokio::spawn(worker(rx, move |job: Arc<HookJob>| {
        let started_tx = started_tx.clone();
        let release = Arc::clone(&release);
        async move {
            let _ = started_tx.send(job.json.clone());
            release.lock().await.recv().await;
        }
    }));
    let job = |json: &str| {
        Some(Arc::new(HookJob {
            json: json.to_owned(),
            env: Vec::new(),
        }))
    };

    tx.send_replace(job("1"));
    assert_eq!(started.recv().await.as_deref(), Some("1"));
    tx.send_replace(job("2"));
    tx.send_replace(job("3"));
    release_tx.send(()).unwrap();
    assert_eq!(started.recv().await.as_deref(), Some("3"));
    release_tx.send(()).unwrap();
    drop(tx);
    task.await.unwrap();
    assert!(started.try_recv().is_err());
}
