# Architecture

## Crates

See the repository map in [AGENTS.md](AGENTS.md) for the one-line role of each crate.

## Dependency rule

- `penumbra-core` is a dependency of every crate.
- `penumbra-render` is a dependency of `penumbra-surface`, `penumbra-cover` and `penumbra-lock`.
- `penumbra-ipc` is a dependency of `penumbra-cli`, `penumbra-settings`, `penumbra-cover`, `penumbra-lock` and `penumbrad`.
- Only `penumbrad` depends on `penumbra-media`, `penumbra-audio`, `penumbra-palette`, `penumbra-plugins`, `penumbra-desktop` and `penumbra-surface`.
- `penumbra-lock` also depends on `penumbra-audio` for volume only.
- No other edges exist.

## Runtime threads of `penumbrad`

- A tokio runtime runs D-Bus, media, plugins and the config watch.
- One audio capture thread runs the analyzer.
- One surface thread per backend runs a calloop loop.

## State flow

```mermaid
flowchart LR
    M[Media event] --> A[Art fetch]
    A --> P[Palette]
    P --> T[Plugin palette transform]
    T --> R[Render params]
    AU[Audio thread] --> S[ArcSwap AudioFrame]
    S --> F[Surface thread frame]
    R --> F
```

The audio thread publishes each `AudioFrame` through `ArcSwap`. The surface thread reads the latest frame on every redraw.
Render params reach the surface thread the same way. The surface thread draws only while the glow is visible or animating.

## Contracts

- Config: [docs/spec/config.md](docs/spec/config.md)
- D-Bus: [docs/spec/dbus.md](docs/spec/dbus.md)
- Effects: [docs/spec/effects.md](docs/spec/effects.md)
- Plugins and hooks: [docs/spec/plugins.md](docs/spec/plugins.md), [docs/spec/hooks.md](docs/spec/hooks.md)
- Install layout and tests: [docs/spec/install-layout.md](docs/spec/install-layout.md), [docs/spec/testing.md](docs/spec/testing.md)
