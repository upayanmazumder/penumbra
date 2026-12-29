# Config

File: `config_file()` (`~/.config/penumbra/config.toml`). A missing file means defaults. Unknown keys are errors.

Defaults and ranges:

```toml
enabled = true
effect = "glow"                 # built-in (glow, spectrum, breathe) or a file stem in effects/. Pattern ^[a-z0-9][a-z0-9_-]{0,63}$
tray = true
keep_awake_while_playing = true

[glow]
mode = "gradient"               # solid | gradient
motion = "beat"                 # beat | static | breathe
thickness = 4                   # px, 1..=64
spread = 72                     # px, 0..=256
brightness = 1.0                # 0.0..=2.0
corner_radius = 12              # px, 0..=64
beat_decay_ms = 180             # 50..=2000
gradient_speed = 0.05           # turns per second, 0.0..=1.0

[colors]
source = "album"                # album | custom
custom = ["#ff4fd8", "#5b8cff"]
fallback = ["#7c5cff", "#ff5c8a"]

[audio]
source = "auto"                 # auto | pipewire | pulse | synthetic
sensitivity = 1.0               # 0.1..=4.0
synthetic_bpm = 120             # 30..=300

[outputs]
mode = "all"                    # all | list
list = []                       # connector names, for example "eDP-1". Must be non-empty when mode = "list"

[players]
prefer = []                     # globs on the bus name suffix, in priority order, for example "spotify"
ignore = []                     # globs, for example "firefox*". playerctld is always ignored

[behavior]
hide_on_fullscreen = true
hide_on_gamemode = true
idle_timeout_ms = 2000          # 0..=60000
fade_ms = 600                   # 0..=5000

[notifications]
flash = false
color = "palette"               # palette | #rrggbb
duration_ms = 450               # 50..=5000
ignore_apps = []

[cover]
style = "original"              # original | dots | ascii | poster | mosaic

[lock]
style = "original"              # original | dots | ascii | poster | mosaic
clock_format = "%H:%M"          # chrono format, must format without error
show_controls = true

[plugins]
hooks = true
lua = true
wasm = true
hook_timeout_ms = 10000         # 100..=60000
call_budget_ms = 50             # 1..=1000
```
