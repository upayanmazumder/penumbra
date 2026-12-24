# Install layout

## Paths under `PREFIX=/usr`

- `bin/{penumbra,penumbrad,penumbra-settings,penumbra-cover,penumbra-lock}`
- `lib/systemd/user/penumbra.service`
- `share/dbus-1/services/dev.upayan.Penumbra.service`
- `share/applications/dev.upayan.Penumbra.{Settings,Cover}.desktop`
- `share/icons/hicolor/scalable/apps/dev.upayan.Penumbra.svg`
- `share/metainfo/dev.upayan.Penumbra.metainfo.xml`
- `share/penumbra/config.toml`
- `share/penumbra/examples/{hooks,plugins,effects}/…`
- `share/penumbra/contrib/…`
- `share/man/man1/penumbra.1`
- `share/bash-completion/completions/penumbra`
- `share/zsh/site-functions/_penumbra`
- `share/fish/vendor_completions.d/penumbra.fish`
- `share/licenses/penumbra/{LICENSE-MIT,LICENSE-APACHE}`

## Outside `PREFIX`

- `/etc/pam.d/penumbra-lock`, installed as `$(DESTDIR)/etc/pam.d/penumbra-lock`.

## Cargo features

For distro builds, `penumbrad` default features are `wayland, x11, pipewire, pulse, lua, wasm, tray`. Each one can be removed.
