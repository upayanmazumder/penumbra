#!/usr/bin/env bash
set -euo pipefail

# Run through make e2e-wayland or make e2e-x11.
# Set PENUMBRA_BIN_DIR to use prebuilt binaries. Otherwise build the two bins.
# PENUMBRA_E2E_PYTHON can select a Python with dbus and GLib bindings.
# Mesa lavapipe is the default. VK_DRIVER_FILES can select another ICD.
# WGPU_BACKEND can select another wgpu backend.

backend=$1
test_dir=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
cd -- "$test_dir/../.."
python=${PENUMBRA_E2E_PYTHON:-/usr/bin/python3}

fail() {
    printf '%s: %s\n' "$backend" "$*" >&2
    exit 1
}

require() {
    local tool
    for tool in "$@"; do
        command -v "$tool" >/dev/null || fail "Missing required tool: $tool"
    done
}

require timeout dbus-send "$python"
"$python" -c 'import dbus; from gi.repository import GLib' || fail 'Python needs dbus and GLib bindings'
if command -v magick >/dev/null; then
    image=(magick)
    x_capture=(magick import)
else
    require convert
    [[ $backend != x11 ]] || require import
    image=(convert)
    x_capture=(import)
fi
case $backend in
    wayland) require sway swaymsg grim ;;
    x11) require Xvfb picom xauth ;;
    *) fail "Unknown desktop backend: $backend" ;;
esac

export WGPU_BACKEND=${WGPU_BACKEND:-vulkan}
export LIBGL_ALWAYS_SOFTWARE=1
if [[ $WGPU_BACKEND == vulkan && -z ${VK_DRIVER_FILES:-} && -z ${VK_ICD_FILENAMES:-} ]]; then
    for icd in /usr/share/vulkan/icd.d/lvp_icd{,.$(uname -m)}.json; do
        if [[ -r $icd ]]; then
            export VK_DRIVER_FILES=$icd
            break
        fi
    done
    [[ -n ${VK_DRIVER_FILES:-} ]] || fail 'Install Mesa lavapipe or set VK_DRIVER_FILES'
fi

if [[ -n ${PENUMBRA_BIN_DIR:-} ]]; then
    bin_dir=$PENUMBRA_BIN_DIR
else
    require cargo
    target_dir=${CARGO_TARGET_DIR:-target}
    cargo build --locked --target-dir "$target_dir" -p penumbrad -p penumbra-cli \
        --bin penumbrad --bin penumbra --no-default-features --features "penumbrad/$backend"
    bin_dir=$target_dir/debug
fi
[[ -x $bin_dir/penumbrad && -x $bin_dir/penumbra ]] || fail "No built binaries in $bin_dir"

work=$(mktemp -d /tmp/penumbra-e2e.XXXXXXXX)
pids=()
cleanup() {
    local status=$1 index pid log
    trap '' INT TERM
    for ((index=${#pids[@]}-1; index>=0; index--)); do
        pid=${pids[index]}
        # timeout forwards TERM to the process group and bounds shutdown.
        kill "$pid" 2>/dev/null || true
        wait "$pid" 2>/dev/null || true
    done
    if ((status != 0)); then
        for log in "$work"/*.log "$work/status.json"; do
            if [[ -s $log ]]; then
                printf '\n--- %s ---\n' "${log##*/}" >&2
                cat "$log" >&2
            fi
        done
    fi
    rm -rf -- "$work"
}
trap 'cleanup "$?"' EXIT
trap 'exit 130' INT
trap 'exit 143' TERM

unset DISPLAY WAYLAND_DISPLAY WAYLAND_SOCKET SWAYSOCK XAUTHORITY
export HOME=$work/home XDG_RUNTIME_DIR=$work/runtime
export XDG_CONFIG_HOME=$work/config XDG_CACHE_HOME=$work/cache
export XDG_DATA_HOME=$work/data XDG_DATA_DIRS=$work/system-data
export XDG_STATE_HOME=$work/state
# Keep even unexpected audio fallback off the host's audio servers.
export PIPEWIRE_RUNTIME_DIR=$XDG_RUNTIME_DIR PIPEWIRE_REMOTE=penumbra-e2e-no-pipewire
export PULSE_SERVER=unix:$XDG_RUNTIME_DIR/no-pulse
mkdir -m 700 -- "$HOME" "$XDG_RUNTIME_DIR" "$XDG_CONFIG_HOME"

# Allow short intervals between probes without assuming a startup or fade time.
mkfifo -m 600 -- "$work/probe-wakeup"
exec {probe_fd}<>"$work/probe-wakeup"

start() {
    local log_name=$1
    shift
    timeout --kill-after=2s 120s "$@" >"$work/$log_name.log" 2>&1 &
    pids+=("$!")
}

wait_for() {
    local seconds=$1 description=$2
    shift 2
    local deadline=$((SECONDS + seconds))
    until "$@"; do
        ((SECONDS < deadline)) || fail "Timed out waiting for $description"
        read -r -t 0.1 -u "$probe_fd" || true
    done
}

wayland_ready() {
    local display ipc
    for display in "$XDG_RUNTIME_DIR"/wayland-*; do
        [[ -S $display ]] || continue
        for ipc in "$XDG_RUNTIME_DIR"/sway-ipc.*.sock; do
            [[ -S $ipc ]] || continue
            if timeout --kill-after=1s 2s swaymsg -s "$ipc" -t get_outputs >/dev/null 2>&1; then
                export WAYLAND_DISPLAY=${display##*/}
                return 0
            fi
        done
    done
    return 1
}

start_wayland() {
    start sway env WLR_BACKENDS=headless WLR_HEADLESS_OUTPUTS=1 WLR_LIBINPUT_NO_DEVICES=1 \
        WLR_RENDERER=pixman sway -c "$test_dir/sway.conf"
    wait_for 10 'the private Wayland display' wayland_ready
}

x11_display_ready() {
    [[ -s $work/display ]] || return 1
    local number
    number=$(<"$work/display")
    [[ $number =~ ^[0-9]+$ ]] || return 1
    export DISPLAY=:$number
}

x11_compositor_ready() {
    timeout --kill-after=1s 2s "$python" - 2>"$work/x11-readiness.log" <<'PY'
from ctypes import CDLL, c_char_p, c_int, c_ulong, c_void_p

x11 = CDLL("libX11.so.6")
x11.XOpenDisplay.argtypes = [c_char_p]
x11.XOpenDisplay.restype = c_void_p
x11.XInternAtom.argtypes = [c_void_p, c_char_p, c_int]
x11.XInternAtom.restype = c_ulong
x11.XGetSelectionOwner.argtypes = [c_void_p, c_ulong]
x11.XGetSelectionOwner.restype = c_ulong
x11.XCloseDisplay.argtypes = [c_void_p]
display = x11.XOpenDisplay(None)
if not display:
    raise SystemExit("Cannot open the private X11 display")
selection = x11.XInternAtom(display, b"_NET_WM_CM_S0", 0)
owner = x11.XGetSelectionOwner(display, selection)
x11.XCloseDisplay(display)
raise SystemExit(0 if owner else "Picom has not claimed the compositor selection")
PY
}

start_x11() {
    local cookie
    cookie=$(od -An -N16 -tx1 /dev/urandom | tr -d ' \n')
    touch "$work/server.auth" "$work/client.auth"
    # The server reads the cookie before it allocates a display number.
    xauth -q -f "$work/server.auth" add :0 . "$cookie"
    start Xvfb Xvfb -displayfd 3 -screen 0 1280x720x24 -br -noreset -nolisten tcp \
        -auth "$work/server.auth" 3>"$work/display"
    wait_for 10 'the private X11 display' x11_display_ready
    export XAUTHORITY=$work/client.auth
    xauth -q add "$DISPLAY" . "$cookie"
    start picom picom --config /dev/null --backend xrender
    wait_for 10 'picom to claim the compositor selection' x11_compositor_ready
}

capture() {
    local path=$1
    case $backend in
        wayland) timeout --kill-after=1s 3s grim -o HEADLESS-1 "$path" ;;
        x11) timeout --kill-after=1s 3s "${x_capture[@]}" -window root "$path" ;;
    esac 2>"$work/capture.log"
}

sample() {
    local path=$1 x channel format='%w %h'
    capture "$path" || return 1
    for x in 2 640; do
        for channel in r g b; do
            format+=" %[fx:int(255*p{$x,360}.$channel+0.5)]"
        done
    done
    "${image[@]}" "$path" -alpha off -format "$format" info:
}

baseline_ready() {
    baseline=$(sample "$work/baseline.png") && [[ $baseline == '1280 720 '* ]]
}

pixels_match() {
    local expected=$1 actual width height r g b cr cg cb
    actual=$(sample "$work/$expected.png") || return 1
    printf 'Baseline and %s (size, edge RGB, center RGB):\n%s\n%s\n' \
        "$expected" "$baseline" "$actual" >"$work/pixels.log"
    if [[ $expected == resting ]]; then
        [[ $actual == "$baseline" ]]
        return
    fi
    read -r width height r g b cr cg cb <<<"$actual"
    # Captures are composited and opaque. Unchanged RGB means no visible overlay.
    [[ $width == 1280 && $height == 720 && "$cr $cg $cb" == "$base_center" ]] &&
        ((r >= base_red + 24 && r >= g + 24 && r >= b + 24))
}

mpris_ready() {
    dbus-send --session --type=method_call --print-reply --reply-timeout=500 \
        --dest=org.mpris.MediaPlayer2.fake /org/mpris/MediaPlayer2 \
        org.freedesktop.DBus.Properties.Get string:org.mpris.MediaPlayer2.Player \
        string:PlaybackStatus >/dev/null 2>"$work/mpris-ready.log"
}

cli() {
    timeout --kill-after=1s 3s "$bin_dir/penumbra" "$@"
}

status_is() {
    cli status --json >"$work/status.json" 2>"$work/status.log" || return 1
    "$python" - "$1" "$work/status.json" <<'PY'
import json
import sys
from pathlib import Path

expected, payload = sys.argv[1:]
status = json.loads(Path(payload).read_text())
track = status.get("track") or {}
raise SystemExit(not (
    status.get("status") == expected
    and status.get("palette_source") == "album"
    and track.get("title") == "Penumbra Test Track"
    and track.get("player") == "org.mpris.MediaPlayer2.fake"
))
PY
}

reject_invalid_config() {
    local code=0
    cli set glow.thickness 80 >"$work/set.log" 2>&1 || code=$?
    [[ $code == 1 ]] || fail "Expected invalid glow.thickness to exit 1, got $code"
}

"start_$backend"
wait_for 10 'the baseline screenshot' baseline_ready
read -r _ _ base_red _ _ base_center <<<"$baseline"

start fake-mpris "$python" "$test_dir/fake_mpris.py" "$work/player.fifo" "$work/cover.png"
wait_for 10 'the fake MPRIS player' mpris_ready
# Opening both ends also keeps a later write from blocking if the service dies.
exec {player_fd}<>"$work/player.fifo"
cat >"$XDG_CONFIG_HOME/test.toml" <<'TOML'
keep_awake_while_playing = false
tray = false

[glow]
mode = "solid"
motion = "static"

[colors]
fallback = ["#0040ff", "#0040ff"]

[audio]
source = "synthetic"

[behavior]
idle_timeout_ms = 300
fade_ms = 250

[plugins]
lua = false
wasm = false
TOML

if [[ $backend == wayland ]]; then
    export PENUMBRA_TEST_HOOK_RESULT=$work/hook.log
    hook_dir=$XDG_CONFIG_HOME/penumbra/hooks/palette-changed
    mkdir -p -- "$hook_dir"
    cat >"$hook_dir/record" <<'HOOK'
#!/bin/sh
printf '%s %s\n' "$PENUMBRA_EVENT" "$PENUMBRA_COLOR_A" >>"$PENUMBRA_TEST_HOOK_RESULT"
HOOK
    chmod +x -- "$hook_dir/record"
fi
hook_received_red() {
    [[ -s $PENUMBRA_TEST_HOOK_RESULT ]] || return 1
    "$python" - "$PENUMBRA_TEST_HOOK_RESULT" <<'PY'
import re
import sys
from pathlib import Path

for line in Path(sys.argv[1]).read_text().splitlines():
    match = re.fullmatch(r"palette-changed #([0-9a-f]{2})([0-9a-f]{2})([0-9a-f]{2})", line)
    if match:
        red, green, blue = (int(channel, 16) for channel in match.groups())
        if red >= max(green, blue) + 64:
            raise SystemExit(0)
raise SystemExit(1)
PY
}

start penumbrad "$bin_dir/penumbrad" --config "$XDG_CONFIG_HOME/test.toml"
wait_for 15 'the playing test track and its album palette' status_is Playing
if [[ $backend == wayland ]]; then
    wait_for 10 'palette-changed hook to receive the red fixture palette' hook_received_red
fi
wait_for 10 'a red glow with an unchanged center pixel' pixels_match playing
reject_invalid_config

printf 'pause\n' >&"$player_fd"
wait_for 10 'the paused test track' status_is Paused
wait_for 10 'the edge and center to return to baseline' pixels_match resting

printf 'play\n' >&"$player_fd"
wait_for 10 'the resumed test track' status_is Playing
wait_for 10 'the red glow to return after resuming' pixels_match playing

printf '%s: glow, fade, resume and CLI checks passed\n' "$backend"
