SHELL := /bin/bash
.DEFAULT_GOAL := help

PREFIX ?= /usr
DESTDIR ?=

.PHONY: help
help: ## List the targets
	@grep -hE '^[a-zA-Z0-9_-]+:.*## ' $(MAKEFILE_LIST) | awk 'BEGIN {FS = ":.*## "} {printf "  %-16s %s\n", $$1, $$2}'

.PHONY: check
check: ## Run the CI commands: format check, clippy and tests
	cargo fmt --all --check
	cargo clippy --workspace --all-targets --all-features --locked -- -D warnings
	dbus-run-session --config-file=tests/dbus-session.conf -- cargo test --workspace --all-features --locked

.PHONY: fmt
fmt: ## Format the code
	cargo fmt --all

.PHONY: test
test: ## Run the tests
	dbus-run-session --config-file=tests/dbus-session.conf -- cargo test --workspace --all-features --locked

.PHONY: deny
deny: ## Check licenses and advisories with cargo-deny
	cargo deny check

.PHONY: e2e-wayland
e2e-wayland: ## Run the headless Sway end-to-end test
	tests/e2e/e2e-wayland.sh

.PHONY: e2e-x11
e2e-x11: ## Run the Xvfb end-to-end test
	tests/e2e/e2e-x11.sh

.PHONY: e2e-lock
e2e-lock: ## Run the lock screen end-to-end test
	tests/e2e/e2e-lock.sh

ASSETS := target/dist-assets
INSTALL_DIR := install -d -m 0755
INSTALL_FILE := install -m 0644
INSTALL_BIN := install -m 0755
BINS := penumbra penumbrad penumbra-settings penumbra-cover penumbra-lock

.PHONY: build-release
build-release:
	cargo build --release --locked --workspace
	cargo xtask dist-assets --out $(ASSETS)

.PHONY: install
install: build-release ## Install to DESTDIR and PREFIX
	$(MAKE) install-assets
	$(INSTALL_DIR) $(DESTDIR)$(PREFIX)/bin
	for bin in $(BINS); do $(INSTALL_BIN) target/release/$$bin $(DESTDIR)$(PREFIX)/bin/$$bin; done

.PHONY: install-assets
install-assets: ## Install everything except the binaries
	@test -d $(ASSETS) || { echo "Run cargo xtask dist-assets --out $(ASSETS) first."; exit 1; }
	$(INSTALL_DIR) $(DESTDIR)$(PREFIX)/lib/systemd/user $(DESTDIR)$(PREFIX)/share/dbus-1/services \
		$(DESTDIR)$(PREFIX)/share/applications $(DESTDIR)$(PREFIX)/share/icons/hicolor/scalable/apps \
		$(DESTDIR)$(PREFIX)/share/metainfo $(DESTDIR)$(PREFIX)/share/penumbra \
		$(DESTDIR)$(PREFIX)/share/man/man1 $(DESTDIR)$(PREFIX)/share/bash-completion/completions \
		$(DESTDIR)$(PREFIX)/share/zsh/site-functions $(DESTDIR)$(PREFIX)/share/fish/vendor_completions.d \
		$(DESTDIR)$(PREFIX)/share/licenses/penumbra $(DESTDIR)/etc/pam.d
	$(INSTALL_FILE) dist/penumbra.service $(DESTDIR)$(PREFIX)/lib/systemd/user/penumbra.service
	$(INSTALL_FILE) dist/dev.upayan.Penumbra.service $(DESTDIR)$(PREFIX)/share/dbus-1/services/dev.upayan.Penumbra.service
	$(INSTALL_FILE) dist/dev.upayan.Penumbra.Settings.desktop dist/dev.upayan.Penumbra.Cover.desktop $(DESTDIR)$(PREFIX)/share/applications/
	$(INSTALL_FILE) dist/dev.upayan.Penumbra.svg $(DESTDIR)$(PREFIX)/share/icons/hicolor/scalable/apps/dev.upayan.Penumbra.svg
	$(INSTALL_FILE) dist/dev.upayan.Penumbra.metainfo.xml $(DESTDIR)$(PREFIX)/share/metainfo/dev.upayan.Penumbra.metainfo.xml
	$(INSTALL_FILE) $(ASSETS)/config.toml $(DESTDIR)$(PREFIX)/share/penumbra/config.toml
	$(INSTALL_FILE) $(ASSETS)/man/penumbra.1 $(DESTDIR)$(PREFIX)/share/man/man1/penumbra.1
	$(INSTALL_FILE) $(ASSETS)/completions/penumbra.bash $(DESTDIR)$(PREFIX)/share/bash-completion/completions/penumbra
	$(INSTALL_FILE) $(ASSETS)/completions/_penumbra $(DESTDIR)$(PREFIX)/share/zsh/site-functions/_penumbra
	$(INSTALL_FILE) $(ASSETS)/completions/penumbra.fish $(DESTDIR)$(PREFIX)/share/fish/vendor_completions.d/penumbra.fish
	$(INSTALL_FILE) LICENSE-MIT LICENSE-APACHE $(DESTDIR)$(PREFIX)/share/licenses/penumbra/
	$(INSTALL_FILE) dist/pam.d/penumbra-lock $(DESTDIR)/etc/pam.d/penumbra-lock
	$(INSTALL_DIR) $(DESTDIR)$(PREFIX)/share/penumbra/examples/effects $(DESTDIR)$(PREFIX)/share/penumbra/examples/plugins/lua \
		$(DESTDIR)$(PREFIX)/share/penumbra/examples/plugins/wasm/complement/src \
		$(DESTDIR)$(PREFIX)/share/penumbra/examples/hooks/palette-changed \
		$(DESTDIR)$(PREFIX)/share/penumbra/contrib/hooks/palette-changed \
		$(DESTDIR)$(PREFIX)/share/penumbra/contrib/hyprlock $(DESTDIR)$(PREFIX)/share/penumbra/contrib/quickshell \
		$(DESTDIR)$(PREFIX)/share/penumbra/contrib/waybar
	$(INSTALL_FILE) examples/effects/ribbons.wgsl $(DESTDIR)$(PREFIX)/share/penumbra/examples/effects/
	$(INSTALL_FILE) examples/plugins/lua/complement.lua $(DESTDIR)$(PREFIX)/share/penumbra/examples/plugins/lua/
	$(INSTALL_FILE) examples/plugins/wasm/complement/Cargo.lock examples/plugins/wasm/complement/Cargo.toml \
		$(DESTDIR)$(PREFIX)/share/penumbra/examples/plugins/wasm/complement/
	$(INSTALL_FILE) examples/plugins/wasm/complement/src/lib.rs $(DESTDIR)$(PREFIX)/share/penumbra/examples/plugins/wasm/complement/src/
	for hook in hyprland-border sway-border; do \
		$(INSTALL_BIN) contrib/hooks/palette-changed/$$hook $(DESTDIR)$(PREFIX)/share/penumbra/examples/hooks/palette-changed/$$hook; \
		$(INSTALL_BIN) contrib/hooks/palette-changed/$$hook $(DESTDIR)$(PREFIX)/share/penumbra/contrib/hooks/palette-changed/$$hook; \
	done
	$(INSTALL_FILE) contrib/hyprlock/penumbra.conf $(DESTDIR)$(PREFIX)/share/penumbra/contrib/hyprlock/
	$(INSTALL_FILE) contrib/quickshell/Penumbra.qml $(DESTDIR)$(PREFIX)/share/penumbra/contrib/quickshell/
	$(INSTALL_FILE) contrib/waybar/penumbra.jsonc $(DESTDIR)$(PREFIX)/share/penumbra/contrib/waybar/
