# penumbra

Ambient edge lighting for Linux desktops that follows your music.

**Status:** pre-alpha.

## Features

- Click-through glow on the screen edges, colored from the album cover.
- Motion that follows the beat of system audio.
- Full-screen cover viewer with five art styles.
- Wayland lock screen with media controls.
- GTK settings app and tray icon.
- Plugin layers: D-Bus API, hook scripts, JSON event stream, WGSL effects, Lua and WASM.

## Supported desktops

| Desktop | Glow | Lock and fullscreen hide |
|---|---|---|
| Hyprland | yes | yes |
| Sway | yes | yes |
| niri | yes | yes |
| river | yes | yes |
| KDE Plasma Wayland | yes | no |
| COSMIC | yes | no |
| X11 with a compositor | yes | no |

GNOME is planned through a Shell extension on the D-Bus API.

## More

- Contributor and agent rules: [AGENTS.md](AGENTS.md)
- Design: [ARCHITECTURE.md](ARCHITECTURE.md)
- Specs: [docs/spec/](docs/spec/)

## License

`MIT OR Apache-2.0`. See `LICENSE-MIT` and `LICENSE-APACHE`.
