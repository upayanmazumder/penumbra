#!/usr/bin/env bash
set -euo pipefail

exec dbus-run-session -- bash "$(dirname -- "${BASH_SOURCE[0]}")/run.sh" wayland
