use super::*;
use penumbra_core::{Command, PlayerId, Rgb};
use tokio::sync::mpsc;

fn load(source: &str) -> (Result<LuaPlugin, PluginError>, mpsc::Receiver<Command>) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("test.lua");
    std::fs::write(&path, source).unwrap();
    let (tx, rx) = mpsc::channel(16);
    let plugin = LuaPlugin::load(&path, Host::new("test.lua", tx), Duration::from_millis(50));
    (plugin, rx)
}

fn palette() -> Palette {
    Palette::new(Rgb::new(0x10, 0x20, 0x30), Rgb::new(0, 0, 0))
}

#[test]
fn sandbox_hides_files_and_os() {
    let (plugin, _rx) = load(
        "return { on_palette = function(p)
            assert(io == nil and os == nil and require == nil and debug == nil)
            assert(dofile == nil and loadfile == nil and load == nil)
            assert(coroutine == nil and package == nil)
            assert(string and table and math and utf8)
            return nil
        end }",
    );
    assert_eq!(plugin.unwrap().on_palette(palette()), Ok(None));
}

#[test]
fn file_must_return_a_table() {
    let (plugin, _rx) = load("return 1");
    assert_eq!(
        plugin.unwrap_err(),
        PluginError::BadReturn("expected a table, got integer".into())
    );
}

#[test]
fn top_level_loop_hits_the_budget() {
    let (plugin, _rx) = load("while true do end");
    assert_eq!(plugin.unwrap_err(), PluginError::Budget);
}

#[test]
fn memory_limit_stops_large_strings() {
    let (plugin, _rx) =
        load("return { on_beat = function() local s = string.rep('x', 32 * 1024 * 1024) end }");
    assert_eq!(
        plugin.unwrap().on_event(&Event::Beat(1.0)),
        Err(PluginError::Memory)
    );
}

#[test]
fn api_sends_commands() {
    let (plugin, mut rx) = load(
        "return { on_track = function(t)
            penumbra.log('playing ' .. t.title)
            penumbra.set_palette('#ff0000', '#00ff00')
            penumbra.set_effect('pulse')
            penumbra.set_enabled(false)
            penumbra.clear_palette()
            local ok, err = penumbra.set_setting('nope', '1')
            assert(not ok and err)
            assert(penumbra.set_setting('plugins.call_budget_ms', '20'))
            assert(t.artists[2] == 'B' and t.length_us == 5 and t.art_url == nil)
        end }",
    );
    let track = Track {
        title: "Song".into(),
        artists: vec!["A".into(), "B".into()],
        length: Some(Duration::from_micros(5)),
        player: PlayerId("fake".into()),
        ..Track::default()
    };
    plugin
        .unwrap()
        .on_event(&Event::TrackChanged(Some(track)))
        .unwrap();
    let mut commands = Vec::new();
    while let Ok(command) = rx.try_recv() {
        commands.push(command);
    }
    assert_eq!(
        commands,
        vec![
            Command::SetPalette(Palette::new(Rgb::new(255, 0, 0), Rgb::new(0, 255, 0))),
            Command::SetEffect("pulse".into()),
            Command::SetEnabled(false),
            Command::ClearPalette,
            Command::SetSetting {
                key: "plugins.call_budget_ms".into(),
                value: toml::Value::Integer(20),
            },
        ]
    );
}

#[test]
fn bad_palette_return_is_an_error() {
    let (plugin, _rx) = load("return { on_palette = function(p) return { primary = 'red' } end }");
    assert!(matches!(
        plugin.unwrap().on_palette(palette()),
        Err(PluginError::BadReturn(_))
    ));
}

#[test]
fn playback_gets_the_status_string() {
    let (plugin, _rx) = load("return { on_playback = function(s) assert(s == 'Paused') end }");
    let event = Event::PlaybackChanged(PlaybackStatus::Paused);
    assert_eq!(plugin.unwrap().on_event(&event), Ok(()));
}
