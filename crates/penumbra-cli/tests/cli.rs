//! Runs the `penumbra` binary against a mock daemon on the session bus.
//!
//! Run these tests under `dbus-run-session`. They skip with a printed reason when no session
//! bus exists. The tests take turns, because each mock owns the daemon bus name.

// The helpers below fail the test the same way the test bodies do. Clippy allows these only
// inside `#[test]` functions, so the file allows them for its helpers.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::process::{Output, Stdio};

use common::{Daemon, has_session_bus, sample_track, within};
use penumbra_core::{Config, Palette, PlaybackStatus, Rgb};
use penumbra_ipc::{
    PenumbraService, Property, emit_beat, emit_palette_changed, emit_playback_changed,
    emit_track_changed, notify_property_changed,
};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, BufReader, Lines};
use tokio::process::{ChildStdout, Command};

const NOT_RUNNING: &str =
    "penumbrad is not running. Start it with: systemctl --user start penumbra\n";

static TURN: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

fn penumbra() -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_penumbra"));
    command.kill_on_drop(true);
    command
}

async fn run(args: &[&str]) -> Output {
    within(penumbra().args(args).output()).await.unwrap()
}

async fn next_line(lines: &mut Lines<BufReader<ChildStdout>>) -> String {
    within(lines.next_line())
        .await
        .unwrap()
        .expect("the command ended its output")
}

fn stdout(output: &Output) -> String {
    String::from_utf8(output.stdout.clone()).unwrap()
}

fn stderr(output: &Output) -> String {
    String::from_utf8(output.stderr.clone()).unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn status_json_prints_the_mock_track() {
    if !has_session_bus() {
        return;
    }
    let _turn = TURN.lock().await;
    let daemon = Daemon::start().await;

    let output = run(&["status", "--json"]).await;
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    let value: Value = serde_json::from_str(&stdout(&output)).unwrap();
    assert_eq!(value["status"], "Playing");
    assert_eq!(value["palette"], json!(["#ff0000", "#0000ff"]));
    assert_eq!(
        value["track"],
        json!({
            "title": "Song",
            "artists": ["A", "B"],
            "album": "Album",
            "art_url": "file:///tmp/a.png",
            "length_us": 200_000_000u64,
            "player": "org.mpris.MediaPlayer2.fake",
            "art_path": "/tmp/art/a.png",
        })
    );

    let output = run(&["status", "--format", "{artist} - {title} [{color_a}]"]).await;
    assert_eq!(stdout(&output), "A, B - Song [#ff0000]\n");

    let output = run(&["status", "--format", "{nope}"]).await;
    assert_eq!(output.status.code(), Some(1));

    daemon.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn set_and_get_change_the_config() {
    if !has_session_bus() {
        return;
    }
    let _turn = TURN.lock().await;
    let daemon = Daemon::start().await;

    for args in [
        ["set", "glow.thickness", "80"],
        ["set", "glow.thickness", "gradient"],
        ["set", "glow.nope", "1"],
    ] {
        let output = run(&args).await;
        assert_eq!(output.status.code(), Some(1), "{args:?}");
        assert!(stderr(&output).starts_with("penumbra: "), "{args:?}");
    }

    let output = run(&["set", "glow.thickness", "12"]).await;
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert_eq!(stdout(&run(&["get", "glow.thickness"]).await), "12\n");
    assert_eq!(stdout(&run(&["get", "glow.mode"]).await), "\"gradient\"\n");
    let config = stdout(&run(&["get"]).await);
    assert_eq!(Config::from_toml_str(&config).unwrap().glow.thickness, 12);
    assert_eq!(run(&["get", "glow.nope"]).await.status.code(), Some(1));

    daemon.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn commands_reach_the_daemon() {
    if !has_session_bus() {
        return;
    }
    let _turn = TURN.lock().await;
    let daemon = Daemon::start().await;
    let mock = daemon.mock().await;

    for args in [
        &["reload"][..],
        &["palette", "#f00", "#00ff00"],
        &["palette", "--clear"],
        &["play-pause"],
        &["next"],
        &["prev"],
        &["seek", "-5"],
        &["seek", "+2.5"],
        &["flash"],
        &["flash", "#fff", "--ms", "150"],
        &["cover"],
    ] {
        let output = run(args).await;
        assert_eq!(
            output.status.code(),
            Some(0),
            "{args:?}: {}",
            stderr(&output)
        );
    }
    assert_eq!(
        mock.with(|s| s.calls.clone()),
        [
            "reload",
            "palette #ff0000 #00ff00",
            "clear_palette",
            "play_pause",
            "next",
            "previous",
            "seek -5000000",
            "seek 2500000",
            "flash palette 450",
            "flash #ffffff 150",
            "show_cover",
        ]
    );

    assert_eq!(run(&["disable"]).await.status.code(), Some(0));
    assert!(!mock.enabled().await);
    assert_eq!(stdout(&run(&["toggle"]).await), "enabled\n");
    assert!(mock.enabled().await);
    assert_eq!(run(&["enable"]).await.status.code(), Some(0));
    assert!(mock.enabled().await);

    assert_eq!(run(&["effect", "mine"]).await.status.code(), Some(0));
    assert_eq!(mock.effect().await, "mine");
    assert_eq!(run(&["effect", "missing"]).await.status.code(), Some(1));
    assert_eq!(run(&["effect", "Bad Name"]).await.status.code(), Some(1));
    assert_eq!(
        run(&["palette", "red", "#000"]).await.status.code(),
        Some(1)
    );

    let output = run(&["effects", "list"]).await;
    assert_eq!(stdout(&output), "glow  builtin\nmine  /fx/mine.wgsl\n");

    mock.with(|s| s.has_player = false);
    let output = run(&["next"]).await;
    assert_eq!(output.status.code(), Some(3));
    assert_eq!(stderr(&output), "penumbra: no player is active\n");

    daemon.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn watch_prints_event_json() {
    if !has_session_bus() {
        return;
    }
    let _turn = TURN.lock().await;
    let daemon = Daemon::start().await;
    let mock = daemon.mock().await;
    let emitter = daemon.iface.signal_emitter().clone();

    let mut child = penumbra()
        .args(["watch", "--json", "--beats"])
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
    // The command reads the version after it subscribes to every signal.
    within(mock.version_read.notified()).await;

    emit_beat(&emitter, 0.8).await.unwrap();
    assert_eq!(
        next_line(&mut lines).await,
        r#"{"event":"beat","data":0.8}"#
    );
    emit_playback_changed(&emitter, PlaybackStatus::Paused)
        .await
        .unwrap();
    assert_eq!(
        next_line(&mut lines).await,
        r#"{"event":"playback-changed","data":"Paused"}"#
    );
    let palette = Palette::new(Rgb::new(0x11, 0x22, 0x33), Rgb::new(0x44, 0x55, 0x66));
    emit_palette_changed(&emitter, palette).await.unwrap();
    assert_eq!(
        next_line(&mut lines).await,
        r##"{"event":"palette-changed","data":["#112233","#445566"]}"##
    );
    emit_track_changed(&emitter, None).await.unwrap();
    assert_eq!(
        next_line(&mut lines).await,
        r#"{"event":"track-changed","data":null}"#
    );
    emit_track_changed(&emitter, Some(&sample_track()))
        .await
        .unwrap();
    let value: Value = serde_json::from_str(&next_line(&mut lines).await).unwrap();
    assert_eq!(value["event"], "track-changed");
    assert_eq!(value["data"]["title"], "Song");
    mock.with(|s| s.config.enabled = false);
    notify_property_changed(&daemon.iface, Property::Enabled)
        .await
        .unwrap();
    assert_eq!(
        next_line(&mut lines).await,
        r#"{"event":"enabled-changed","data":false}"#
    );

    daemon.stop().await;
    let status = within(child.wait()).await.unwrap();
    assert_eq!(status.code(), Some(2));
}

#[tokio::test(flavor = "multi_thread")]
async fn watch_hides_beats_by_default() {
    if !has_session_bus() {
        return;
    }
    let _turn = TURN.lock().await;
    let daemon = Daemon::start().await;
    let mock = daemon.mock().await;
    let emitter = daemon.iface.signal_emitter().clone();

    let mut child = penumbra()
        .args(["watch"])
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
    within(mock.version_read.notified()).await;

    emit_beat(&emitter, 0.8).await.unwrap();
    emit_playback_changed(&emitter, PlaybackStatus::Playing)
        .await
        .unwrap();
    assert_eq!(next_line(&mut lines).await, "playback-changed: Playing");

    daemon.stop().await;
    assert_eq!(within(child.wait()).await.unwrap().code(), Some(2));
}

#[tokio::test(flavor = "multi_thread")]
async fn without_the_daemon_commands_exit_2() {
    if !has_session_bus() {
        return;
    }
    let _turn = TURN.lock().await;
    for args in [
        &["status"][..],
        &["enable"],
        &["set", "enabled", "true"],
        &["watch"],
    ] {
        let output = run(args).await;
        assert_eq!(output.status.code(), Some(2), "{args:?}");
        assert_eq!(stderr(&output), NOT_RUNNING, "{args:?}");
    }
}

#[tokio::test]
async fn effects_check_reports_the_file_position() {
    let dir = std::env::temp_dir().join(format!("penumbra-cli-check-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let good = dir.join("good.wgsl");
    std::fs::write(
        &good,
        "fn effect(px: vec2<f32>) -> vec4<f32> {\n  return vec4<f32>(palette_at(px), 1.0);\n}\n",
    )
    .unwrap();
    let bad = dir.join("bad.wgsl");
    std::fs::write(
        &bad,
        "fn effect(px: vec2<f32>) -> vec4<f32> {\n  let a = ;\n  return vec4<f32>(0.0);\n}\n",
    )
    .unwrap();

    let output = run(&["effects", "check", good.to_str().unwrap()]).await;
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));

    let output = run(&["effects", "check", bad.to_str().unwrap()]).await;
    assert_eq!(output.status.code(), Some(1));
    let prefix = format!("{}:2:", bad.display());
    assert!(stderr(&output).starts_with(&prefix), "{}", stderr(&output));

    let missing = dir.join("missing.wgsl");
    let output = run(&["effects", "check", missing.to_str().unwrap()]).await;
    assert_eq!(output.status.code(), Some(1));

    std::fs::remove_dir_all(&dir).unwrap();
}

#[tokio::test]
async fn effects_check_reports_a_missing_effect_in_the_user_file() {
    let output = run(&["effects", "check", "/dev/null"]).await;
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(
        stderr(&output),
        "/dev/null:1:1: missing fn effect(px: vec2<f32>) -> vec4<f32>\n"
    );
}

#[tokio::test]
async fn usage_errors_exit_1_and_help_exits_0() {
    assert_eq!(run(&["frobnicate"]).await.status.code(), Some(1));
    assert_eq!(run(&["palette", "#fff"]).await.status.code(), Some(1));
    assert_eq!(run(&["--help"]).await.status.code(), Some(0));
    let output = run(&["completions", "bash"]).await;
    assert_eq!(output.status.code(), Some(0));
    assert!(stdout(&output).contains("penumbra"));
}
