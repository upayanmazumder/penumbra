# Plugins

## Load order

Plugins load from `data_dirs()/plugins` and then `plugins_dir()`. A user file with the same name overrides a system one.

## Lua

Files `*.lua` return a table with optional functions:

- `on_track(track)`
- `on_playback(status)`
- `on_palette(palette) -> palette|nil`
- `on_beat(strength)`

The global `penumbra` table provides:

- `log(msg)`
- `set_palette(a, b)`
- `clear_palette()`
- `set_effect(name)`
- `set_enabled(bool)`
- `set_setting(key, toml_value) -> ok, err`

Data shapes:

- Track: `{title, artists, album, art_url, length_us, player}`.
- Palette: `{primary = "#rrggbb", secondary = "#rrggbb"}`.
- Status: a string.

## WASM

Files `*.wasm` are components of world `plugin` in [wit/plugin.wit](../../wit/plugin.wit).

## Order and limits

- Palette transforms run in load order, Lua before WASM.
- Lua memory limit: 16 MiB.
- WASM linear memory limit: 16 MiB.
- Per-call time: `plugins.call_budget_ms`.
- WASM fuel: 50 000 000 per call.
- No filesystem, network or env access.
- Three consecutive failures disable the plugin until reload.
