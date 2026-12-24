# End-to-end testing

## Headless Wayland

- Run `WLR_BACKENDS=headless WLR_LIBINPUT_NO_DEVICES=1 WLR_RENDERER=pixman sway -c tests/e2e/sway.conf` inside `dbus-run-session`.
- `sway.conf` sets output `HEADLESS-1` at 1280×720.
- Capture with `grim`.

## Headless X11

- Run `Xvfb :99 -screen 0 1280x720x24`.
- Run `picom --backend xrender`.
- Capture with `import -window root`.

## Fake media

`tests/e2e/fake_mpris.py` uses python3-dbus and GLib. It exposes `org.mpris.MediaPlayer2.fake` with a track. The `mpris:artUrl` of the track is a `file://` PNG that the script generates. The script accepts `play` and `pause` on a FIFO.

## Audio and GPU

- Audio: `audio.source = "synthetic"`.
- GPU: Mesa lavapipe.

## Pixel checks

Use the edge pixel at (2, 360) and the center pixel at (640, 360).
