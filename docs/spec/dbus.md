# D-Bus API

- Bus: session bus.
- Name: `dev.upayan.Penumbra`
- Path: `/dev/upayan/Penumbra`
- Interface: `dev.upayan.Penumbra1`

All properties emit `PropertiesChanged`.

## Properties

- `Enabled b` (rw).
- `Effect s` (rw). An invalid name returns `InvalidArgument`.
- `Status s`: `Playing`, `Paused` or `Stopped`.
- `Track a{sv}`: keys `title s`, `artists as`, `album s`, `art_url s`, `art_path s`, `player s`, `length_us x`. Missing values are absent keys. The dict is empty when no track plays.
- `Palette (ss)`: hex colors.
- `PaletteSource s`: `override`, `custom`, `plugin`, `album` or `fallback`.
- `Suppressed b`.
- `ConfigError s`: empty when the config is valid.
- `Version s`.

## Methods

- `Reload()`
- `SetPalette(s primary, s secondary)`
- `ClearPalette()`
- `SetSetting(s key, s toml_value)`
- `GetConfig() → s`: effective TOML.
- `ListEffects() → a(ss)`: name, then `builtin` or file path.
- `ListOutputs() → a(sb)`: connector, lit.
- `ListPlugins() → a(sss)`: name, `hook`, `lua` or `wasm`, then `ok`, `disabled: <reason>` or `error: <message>`.
- `PlayPause()`
- `Next()`
- `Previous()`
- `Seek(x offset_us)`
- `Flash(s color, u duration_ms)`: an empty color means palette.
- `ShowCover()`: spawns `penumbra-cover`.

## Signals

- `TrackChanged(a{sv})`
- `PlaybackChanged(s)`
- `PaletteChanged(s primary, s secondary)`
- `Beat(d strength)`: at most 8 per second.

## Errors

- `dev.upayan.Penumbra1.Error.InvalidArgument`
- `dev.upayan.Penumbra1.Error.NoPlayer`
- `dev.upayan.Penumbra1.Error.Config`
