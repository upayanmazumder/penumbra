//! Lua plugins through the public API.

#![cfg(feature = "lua")]

mod common;

use std::fs;

use penumbra_core::{Command, Event, Palette, Rgb};
use penumbra_plugins::{PluginKind, PluginState};

use common::{complemented, examples_dir, load, palette};

#[test]
fn example_replaces_secondary_with_the_complement() {
    let dir = tempfile::tempdir().unwrap();
    let example = examples_dir().join("plugins/lua/complement.lua");
    fs::copy(example, dir.path().join("complement.lua")).unwrap();
    let (mut set, statuses) = load(dir.path(), 50);
    assert_eq!(statuses.len(), 1);
    assert_eq!(statuses[0].name, "complement.lua");
    assert_eq!(statuses[0].kind, PluginKind::Lua);
    assert_eq!(statuses[0].state, PluginState::Ok);
    assert_eq!(set.transform_palette(palette()), complemented(palette()));
}

#[test]
fn infinite_loop_is_aborted_and_disabled_after_three_calls() {
    let dir = tempfile::tempdir().unwrap();
    let source = "return { on_palette = function(p) while true do end end }";
    fs::write(dir.path().join("spin.lua"), source).unwrap();
    let (mut set, _) = load(dir.path(), 20);
    for call in 1..=3 {
        assert_eq!(set.transform_palette(palette()), palette(), "call {call}");
        let state = set.statuses()[0].state.clone();
        if call < 3 {
            assert_eq!(state, PluginState::Ok);
        } else {
            assert_eq!(state, PluginState::Disabled("call budget exceeded".into()));
        }
    }
    assert_eq!(
        set.statuses()[0].state.to_string(),
        "disabled: call budget exceeded"
    );
}

#[test]
fn plugins_chain_in_name_order() {
    let dir = tempfile::tempdir().unwrap();
    let swap = "return { on_palette = function(p)
        return { primary = p.secondary, secondary = p.primary } end }";
    let white = "return { on_palette = function(p)
        return { primary = '#ffffff', secondary = p.secondary } end }";
    fs::write(dir.path().join("a-swap.lua"), swap).unwrap();
    fs::write(dir.path().join("b-white.lua"), white).unwrap();
    let (mut set, _) = load(dir.path(), 50);
    let input = Palette::new(Rgb::new(1, 2, 3), Rgb::new(4, 5, 6));
    let expected = Palette::new(Rgb::new(255, 255, 255), Rgb::new(1, 2, 3));
    assert_eq!(set.transform_palette(input), expected);
}

#[test]
fn broken_file_reports_an_error() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("bad.lua"), "return {").unwrap();
    let (_, statuses) = load(dir.path(), 50);
    assert!(matches!(&statuses[0].state, PluginState::Error(_)));
}

#[test]
fn dispatch_reaches_the_command_receiver() {
    let dir = tempfile::tempdir().unwrap();
    let source =
        "return { on_beat = function(s) if s > 0.5 then penumbra.set_effect('pulse') end end }";
    fs::write(dir.path().join("beat.lua"), source).unwrap();
    let (mut set, _) = load(dir.path(), 50);
    let mut commands = set.commands().unwrap();
    assert!(set.commands().is_none());
    let snapshot = penumbra_plugins::StateSnapshot {
        track: None,
        status: penumbra_core::PlaybackStatus::Playing,
        art_path: None,
        palette: palette(),
        enabled: true,
    };
    set.dispatch(&Event::Beat(0.2), &snapshot);
    set.dispatch(&Event::Beat(0.9), &snapshot);
    assert_eq!(
        commands.try_recv().ok(),
        Some(Command::SetEffect("pulse".into()))
    );
    assert!(commands.try_recv().is_err());
}
