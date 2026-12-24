# Hooks

## Directories

Hooks live in `hooks_dir()/<event>/` and `data_dirs()/hooks/<event>/`. A user file with the same name overrides a system one.

Events: `track-changed`, `playback-changed`, `palette-changed`, `enabled-changed`, `fullscreen-changed`. The event `beat` has no hooks.

## Execution

- Every executable regular file runs, in name order, with cwd `$HOME`.
- Stdin receives the event JSON.
- Stdout and stderr go to the daemon log at debug level.
- The timeout is `plugins.hook_timeout_ms`. After it, the daemon sends SIGKILL.
- One run per hook at a time. While a hook runs, only the latest pending event for it is kept.

## Environment

- `PENUMBRA_EVENT`
- `PENUMBRA_STATUS`
- `PENUMBRA_PLAYER`
- `PENUMBRA_TITLE`
- `PENUMBRA_ARTIST`: artists joined with `, `.
- `PENUMBRA_ALBUM`
- `PENUMBRA_ART_PATH`: empty when none.
- `PENUMBRA_COLOR_A`, `PENUMBRA_COLOR_B`: `#rrggbb`.
- `PENUMBRA_ENABLED`: `0` or `1`.
- `PENUMBRA_OUTPUT` and `PENUMBRA_FULLSCREEN` (`0` or `1`): only for `fullscreen-changed`.
