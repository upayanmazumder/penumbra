//! WASM plugins through the public API. Each test builds an example guest.

#![cfg(feature = "wasm")]

mod common;

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;

use penumbra_plugins::{PluginKind, PluginState};
use tempfile::TempDir;

use common::{complemented, examples_dir, load, palette};

/// Builds the guest with the target from `rust-toolchain.toml` and returns the component.
fn build_guest(name: &str, target_dir: &Path) -> io::Result<PathBuf> {
    let manifest = examples_dir().join(format!("plugins/wasm/{name}/Cargo.toml"));
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let status = Command::new(cargo)
        .args([
            "build",
            "--release",
            "--target",
            "wasm32-wasip2",
            "--manifest-path",
        ])
        .arg(&manifest)
        .arg("--target-dir")
        .arg(target_dir)
        .status()?;
    if !status.success() {
        return Err(io::Error::other(format!(
            "building the {name} guest failed"
        )));
    }
    Ok(target_dir.join(format!("wasm32-wasip2/release/{name}.wasm")))
}

/// Builds the guest into a temporary target dir and copies it into a plugin dir.
fn install_guest(name: &str) -> io::Result<(TempDir, TempDir)> {
    let target = tempfile::tempdir()?;
    let wasm = build_guest(name, target.path())?;
    let plugins = tempfile::tempdir()?;
    fs::copy(wasm, plugins.path().join(format!("{name}.wasm")))?;
    Ok((target, plugins))
}

#[test]
fn complement_guest_returns_the_complement() {
    let (_target, plugins) = install_guest("complement").unwrap();
    let (mut set, statuses) = load(plugins.path(), 50);
    assert_eq!(statuses.len(), 1);
    assert_eq!(statuses[0].name, "complement.wasm");
    assert_eq!(statuses[0].kind, PluginKind::Wasm);
    assert_eq!(statuses[0].state, PluginState::Ok);
    assert_eq!(set.transform_palette(palette()), complemented(palette()));
}

#[test]
fn spin_guest_runs_out_of_fuel_and_is_disabled_after_three_calls() {
    let (_target, plugins) = install_guest("spin").unwrap();
    let (mut set, statuses) = load(plugins.path(), 1000);
    assert_eq!(statuses[0].state, PluginState::Ok);
    for call in 1..=3 {
        assert_eq!(set.transform_palette(palette()), palette(), "call {call}");
        let state = set.statuses()[0].state.clone();
        if call < 3 {
            assert_eq!(state, PluginState::Ok);
        } else {
            assert_eq!(state, PluginState::Disabled("out of fuel".into()));
        }
    }
}

#[test]
fn not_a_component_reports_an_error() {
    let plugins = tempfile::tempdir().unwrap();
    fs::write(plugins.path().join("junk.wasm"), b"not wasm").unwrap();
    let (_, statuses) = load(plugins.path(), 50);
    assert!(matches!(&statuses[0].state, PluginState::Error(_)));
}
