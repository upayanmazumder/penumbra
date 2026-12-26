# AGENTS.md

penumbra is an open-source Rust daemon for Linux. It draws a click-through glow on the screen edges and colors it from the album cover of the playing track.
The glow follows the beat of system audio. A cover viewer, a lock screen, a settings app and plugin layers complete the project.

Read [ARCHITECTURE.md](ARCHITECTURE.md) for the design. Follow [docs/spec/](docs/spec/) exactly.

## Repository map

- `crates/penumbra-core`: shared contract types, config schema, events, commands, uniforms, XDG paths.
- `crates/penumbra-palette`: album art to two colors.
- `crates/penumbra-audio`: audio capture, beat, level and spectrum analysis, sink volume.
- `crates/penumbra-media`: MPRIS client, player rules, art cache.
- `crates/penumbra-render`: wgpu renderer, WGSL effects, cover styles.
- `crates/penumbra-ipc`: D-Bus proxy and interface for `dev.upayan.Penumbra1`.
- `crates/penumbra-plugins`: hook runner, Lua host, WASM host.
- `crates/penumbra-desktop`: fullscreen, GameMode and notification watchers.
- `crates/penumbra-surface`: overlay strips for Wayland layer-shell and X11.
- `crates/penumbrad`: daemon.
- `crates/penumbra-cli`, `penumbra-cover`, `penumbra-settings`, `penumbra-lock`: user programs.
- `xtask/`: man pages and completions.
- `dist/`, `contrib/`, `examples/`, `packaging/`, `tests/e2e/`: install files, snippets, examples, packages, end-to-end tests.

## Commands

- `make help` lists all targets.
- `make check` runs the CI checks: format, clippy and tests.
- Local checks use debug builds with `--workspace`. A `-p` subset or `--release` changes feature unification or the profile and rebuilds the dependencies.
- Do not set `RUSTFLAGS` for local checks. A different `RUSTFLAGS` value rebuilds everything. makepkg adds its own flags from `/etc/makepkg.conf.d/rust.conf`.
- Set `RUSTC_WRAPPER=sccache` to share compiled dependencies between checkouts and makepkg runs.
- `make e2e-wayland`, `make e2e-x11`, `make e2e-lock` run the end-to-end tests.
- `make install DESTDIR=...` installs the files in `docs/spec/install-layout.md`.

## Rules

- One issue, one PR. Branch `<type>/<issue>-<slug>` from `origin/main`.
- Never push to `main`. Never force-push. Never change repository settings.
- The PR body starts with `Closes #N`.
- Commits and PR titles use Conventional Commits with a past-tense subject of 72 characters or less.
- Run `make check`. Report only the commands you ran.
- Change a spec only in the PR that needs it. Say so in the summary.
- Do not use `unwrap()` or `expect()` outside tests and `main` startup.
- Library crates use `thiserror`. Binaries use `anyhow`.
- Items are `pub(crate)` by default.
- Review functions above 50 lines and handwritten files above 400 lines.
- Do not write TODO comments.
- Write docs and UI text in short active sentences. Do not use semicolons.
- Never name or link the commercial product that inspired penumbra.
- Add a dependency license to `deny.toml` only if it is OSI-approved permissive or MPL-2.0. Never add GPL, LGPL or AGPL.

## Testing

- Put unit tests next to the code. Put integration tests in `crates/<c>/tests/`.
- Use `rstest` for tables and `proptest` for parsers and color math.
- Do not use `sleep` in tests. Use `tokio::time::pause` or channels.
- Run D-Bus tests under `dbus-run-session`.
- GPU tests use the offscreen path of `penumbra-render`. They skip with a printed reason when no adapter exists.
- See `docs/spec/testing.md` for the end-to-end setup.
