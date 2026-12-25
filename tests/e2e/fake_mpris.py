#!/usr/bin/env python3
"""Serve a fixed MPRIS track and accept play/pause lines on a FIFO."""

import argparse
import os
import struct
import zlib
from pathlib import Path

import dbus
import dbus.service
from dbus.mainloop.glib import DBusGMainLoop
from gi.repository import GLib

BUS_NAME = "org.mpris.MediaPlayer2.fake"
OBJECT_PATH = "/org/mpris/MediaPlayer2"
PLAYER = "org.mpris.MediaPlayer2.Player"
PROPERTIES = "org.freedesktop.DBus.Properties"
TITLE = "Penumbra Test Track"


def png_chunk(kind: bytes, data: bytes) -> bytes:
    return (
        struct.pack(">I", len(data))
        + kind
        + data
        + struct.pack(">I", zlib.crc32(kind + data))
    )


def write_red_art(path: Path) -> None:
    size = 64
    row = b"\x00" + b"\xff\x00\x00" * size
    path.write_bytes(
        b"\x89PNG\r\n\x1a\n"
        + png_chunk(b"IHDR", struct.pack(">IIBBBBB", size, size, 8, 2, 0, 0, 0))
        + png_chunk(b"IDAT", zlib.compress(row * size))
        + png_chunk(b"IEND", b"")
    )


class FakePlayer(dbus.service.Object):
    def __init__(self, name: dbus.service.BusName, art: Path) -> None:
        super().__init__(name, OBJECT_PATH)
        self.status = "Playing"
        self.metadata = dbus.Dictionary(
            {
                "mpris:trackid": dbus.ObjectPath(f"{OBJECT_PATH}/TestTrack"),
                "mpris:artUrl": art.resolve().as_uri(),
                "mpris:length": dbus.Int64(180_000_000),
                "xesam:title": TITLE,
                "xesam:artist": dbus.Array(["Penumbra Test Artist"], signature="s"),
                "xesam:album": "Penumbra Test Album",
            },
            signature="sv",
        )

    @dbus.service.method(PROPERTIES, in_signature="s", out_signature="a{sv}")
    def GetAll(self, interface: str) -> dict:
        if interface != PLAYER:
            raise dbus.exceptions.DBusException(
                interface, name="org.freedesktop.DBus.Error.UnknownInterface"
            )
        return {"PlaybackStatus": self.status, "Metadata": self.metadata}

    @dbus.service.method(PROPERTIES, in_signature="ss", out_signature="v")
    def Get(self, interface: str, name: str) -> object:
        properties = self.GetAll(interface)
        if name not in properties:
            raise dbus.exceptions.DBusException(
                name, name="org.freedesktop.DBus.Error.UnknownProperty"
            )
        return properties[name]

    @dbus.service.signal(PROPERTIES, signature="sa{sv}as")
    def PropertiesChanged(self, interface, changed, invalidated):
        pass

    def set_status(self, status: str) -> None:
        if status != self.status:
            self.status = status
            self.PropertiesChanged(PLAYER, {"PlaybackStatus": status}, [])


def serve(fifo: Path, art: Path) -> None:
    write_red_art(art)
    os.mkfifo(fifo, mode=0o600)
    # Keep the FIFO open between writers so a closed writer does not signal EOF.
    fd = os.open(fifo, os.O_RDWR | os.O_NONBLOCK)
    try:
        DBusGMainLoop(set_as_default=True)
        bus = dbus.SessionBus()
        name = dbus.service.BusName(BUS_NAME, bus=bus, do_not_queue=True)
        player = FakePlayer(name, art)
        pending = b""

        def on_command(source: int, _condition: GLib.IOCondition) -> bool:
            nonlocal pending
            *lines, pending = (pending + os.read(source, 4096)).split(b"\n")
            for line in lines:
                command = line.strip()
                if command == b"play":
                    player.set_status("Playing")
                elif command == b"pause":
                    player.set_status("Paused")
                else:
                    print(f"Unknown fake MPRIS command: {command!r}", flush=True)
            return GLib.SOURCE_CONTINUE

        GLib.io_add_watch(fd, GLib.PRIORITY_DEFAULT, GLib.IO_IN, on_command)
        GLib.MainLoop().run()
    finally:
        os.close(fd)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("fifo", type=Path, help="FIFO to create for play/pause commands")
    parser.add_argument("art", type=Path, help="PNG file to create for the track")
    args = parser.parse_args()
    serve(args.fifo, args.art)


if __name__ == "__main__":
    main()
