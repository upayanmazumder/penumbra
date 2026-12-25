#!/usr/bin/env bash
# Locks a headless Sway session with penumbra-lock, checks the lock screen and unlocks it.
#
# Needs sway, grim, wtype, python3 and dbus-run-session.
# PENUMBRA_E2E_SHOT names a PNG file for the screenshot of the lock screen.
# Needs the PAM service in PENUMBRA_LOCK_PAM_SERVICE (default penumbra-lock-test) in /etc/pam.d.
# Only the CI job creates /etc/pam.d/penumbra-lock-test. It permits every password.
set -euo pipefail

if [ -z "${PENUMBRA_E2E_IN_DBUS:-}" ]; then
  export PENUMBRA_E2E_IN_DBUS=1
  exec dbus-run-session -- "$0" "$@"
fi

root="$(cd "$(dirname "$0")/../.." && pwd)"
service="${PENUMBRA_LOCK_PAM_SERVICE:-penumbra-lock-test}"
if [ ! -f "/etc/pam.d/$service" ]; then
  echo "e2e-lock: /etc/pam.d/$service does not exist. The CI job creates it." >&2
  exit 1
fi
for tool in sway grim wtype python3; do
  command -v "$tool" > /dev/null || { echo "e2e-lock: $tool is missing" >&2; exit 1; }
done

cargo build --locked --manifest-path "$root/Cargo.toml" -p penumbra-lock
lock_bin="$root/target/debug/penumbra-lock"

work="$(mktemp -d)"
sway_pid=""
lock_pid=""
cleanup() {
  [ -n "$lock_pid" ] && kill -KILL "$lock_pid" 2> /dev/null || true
  [ -n "$sway_pid" ] && kill "$sway_pid" 2> /dev/null || true
  rm -rf "$work"
}
trap cleanup EXIT

export XDG_RUNTIME_DIR="$work/run"
export XDG_CONFIG_HOME="$work/config"
export XDG_CACHE_HOME="$work/cache"
mkdir -m 0700 "$XDG_RUNTIME_DIR"
mkdir -p "$XDG_CONFIG_HOME"
unset WAYLAND_DISPLAY DISPLAY
cat > "$work/sway.conf" << 'CONF'
output HEADLESS-1 resolution 1280x720
CONF

WLR_BACKENDS=headless WLR_LIBINPUT_NO_DEVICES=1 WLR_RENDERER=pixman \
  sway -c "$work/sway.conf" > "$work/sway.log" 2>&1 &
sway_pid=$!

# Waits up to 20 s for a command to succeed.
wait_for() {
  for _ in $(seq 200); do
    if "$@"; then
      return 0
    fi
    sleep 0.1
  done
  return 1
}

socket_ready() {
  local socket
  socket="$(find "$XDG_RUNTIME_DIR" -maxdepth 1 -name 'wayland-*' ! -name '*.lock' -print -quit)"
  [ -n "$socket" ] && export WAYLAND_DISPLAY="${socket##*/}"
}
wait_for socket_ready || { cat "$work/sway.log" >&2; echo "e2e-lock: sway did not start" >&2; exit 1; }

# Compares screenshots. "varied A" is true when A is not one color. "same A B" is true when A
# and B hold the same pixels.
pixels() {
  python3 - "$@" << 'PY'
import sys


def read(path):
    data = open(path, "rb").read()
    parts = data.split(maxsplit=4)
    assert parts[0] == b"P6", "grim must write binary PPM"
    width, height = int(parts[1]), int(parts[2])
    return parts[4][: width * height * 3]


mode = sys.argv[1]
first = read(sys.argv[2])
samples = range(0, len(first) - 2, 3 * 97)
if mode == "varied":
    ok = len({first[i : i + 3] for i in samples}) > 1
else:
    ok = first == read(sys.argv[3])
sys.exit(0 if ok else 1)
PY
}

grim -t ppm "$work/before.ppm"

"$lock_bin" --pam-service "$service" > "$work/lock.log" 2>&1 &
lock_pid=$!

lock_visible() {
  kill -0 "$lock_pid" 2> /dev/null || return 1
  grim -t ppm "$work/shot.ppm" 2> /dev/null || return 1
  ! pixels same "$work/shot.ppm" "$work/before.ppm" && pixels varied "$work/shot.ppm"
}
if ! wait_for lock_visible; then
  cat "$work/lock.log" >&2
  echo "e2e-lock: the lock UI did not show" >&2
  exit 1
fi
echo "e2e-lock: the lock UI shows"
if [ -n "${PENUMBRA_E2E_SHOT:-}" ]; then
  grim "$PENUMBRA_E2E_SHOT"
fi

# wtype waits before typing, so that the lock binds the new virtual keyboard first.
wtype -s 500 hunter2 -k Return

status=0
if ! wait_for bash -c "! kill -0 $lock_pid 2> /dev/null"; then
  cat "$work/lock.log" >&2
  echo "e2e-lock: penumbra-lock did not exit after Enter" >&2
  exit 1
fi
wait "$lock_pid" || status=$?
lock_pid=""
cat "$work/lock.log"
if [ "$status" -ne 0 ]; then
  echo "e2e-lock: penumbra-lock exited with $status, expected 0" >&2
  exit 1
fi
echo "e2e-lock: penumbra-lock exited with 0"

# The compositor shows the desktop again only when it released the lock. A locker that exits
# without unlocking leaves Sway on its locked screen.
desktop_back() {
  grim -t ppm "$work/after.ppm" 2> /dev/null && pixels same "$work/after.ppm" "$work/before.ppm"
}
if ! wait_for desktop_back; then
  echo "e2e-lock: the compositor still shows a locked screen" >&2
  exit 1
fi
echo "e2e-lock: the compositor released the lock"
