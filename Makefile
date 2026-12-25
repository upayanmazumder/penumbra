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
	dbus-run-session -- cargo test --workspace --all-features --locked

.PHONY: fmt
fmt: ## Format the code
	cargo fmt --all

.PHONY: test
test: ## Run the tests
	dbus-run-session -- cargo test --workspace --all-features --locked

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

.PHONY: install
install: ## Install to DESTDIR and PREFIX
	@echo "install arrives in the packaging issue"
	@exit 1
