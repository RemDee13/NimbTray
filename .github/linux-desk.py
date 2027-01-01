#!/usr/bin/env python3
"""What a desktop without a panel lacks in the Linux trial, see docs/linux.md.

linux-desk.py bar     collects the icons of programs, as the bar of a desktop does
linux-desk.py player  plays a track that nobody hears, with the picture COVER
linux-desk.py lid     is a lid that `close` and `open` on the input move. Needs root

Each line on the output is something that NimbTray has done.
"""

import fcntl
import struct
import sys

import gi

gi.require_version("Gio", "2.0")
from gi.repository import Gio, GLib  # noqa: E402

BAR = """
<node><interface name="org.kde.StatusNotifierWatcher">
  <method name="RegisterStatusNotifierItem"><arg type="s" direction="in"/></method>
  <method name="RegisterStatusNotifierHost"><arg type="s" direction="in"/></method>
  <property name="RegisteredStatusNotifierItems" type="as" access="read"/>
  <property name="IsStatusNotifierHostRegistered" type="b" access="read"/>
  <property name="ProtocolVersion" type="i" access="read"/>
  <signal name="StatusNotifierItemRegistered"><arg type="s"/></signal>
  <signal name="StatusNotifierItemUnregistered"><arg type="s"/></signal>
  <signal name="StatusNotifierHostRegistered"/>
</interface></node>"""

PLAYER = """
<node>
<interface name="org.mpris.MediaPlayer2">
  <method name="Raise"/><method name="Quit"/>
  <property name="CanQuit" type="b" access="read"/>
  <property name="CanRaise" type="b" access="read"/>
  <property name="HasTrackList" type="b" access="read"/>
  <property name="Identity" type="s" access="read"/>
  <property name="DesktopEntry" type="s" access="read"/>
  <property name="SupportedUriSchemes" type="as" access="read"/>
  <property name="SupportedMimeTypes" type="as" access="read"/>
</interface>
<interface name="org.mpris.MediaPlayer2.Player">
  <method name="Next"/><method name="Previous"/><method name="Pause"/>
  <method name="PlayPause"/><method name="Stop"/><method name="Play"/>
  <method name="Seek"><arg type="x" direction="in"/></method>
  <method name="SetPosition">
    <arg type="o" direction="in"/><arg type="x" direction="in"/>
  </method>
  <method name="OpenUri"><arg type="s" direction="in"/></method>
  <signal name="Seeked"><arg type="x"/></signal>
  <property name="PlaybackStatus" type="s" access="read"/>
  <property name="Rate" type="d" access="readwrite"/>
  <property name="Metadata" type="a{sv}" access="read"/>
  <property name="Volume" type="d" access="readwrite"/>
  <property name="Position" type="x" access="read"/>
  <property name="MinimumRate" type="d" access="read"/>
  <property name="MaximumRate" type="d" access="read"/>
  <property name="CanGoNext" type="b" access="read"/>
  <property name="CanGoPrevious" type="b" access="read"/>
  <property name="CanPlay" type="b" access="read"/>
  <property name="CanPause" type="b" access="read"/>
  <property name="CanSeek" type="b" access="read"/>
  <property name="CanControl" type="b" access="read"/>
</interface></node>"""

SECOND = 1_000_000

# From linux/uinput.h and linux/input-event-codes.h.
UI_SET_EVBIT = 0x40045564
UI_SET_SWBIT = 0x4004556D
UI_DEV_SETUP = 0x405C5503
UI_DEV_CREATE = 0x5501
EV_SYN = 0
EV_SW = 5
SW_LID = 0
BUS_VIRTUAL = 6


def say(*words):
    print(*words, flush=True)


def offer(bus, path, text, called, asked):
    """Answers questions about everything in this description."""
    for interface in Gio.DBusNodeInfo.new_for_xml(text).interfaces:
        bus.register_object(path, interface, called, asked, None)


def be_a_lid():
    with open("/dev/uinput", "wb", buffering=0) as device:
        fcntl.ioctl(device, UI_SET_EVBIT, EV_SW)
        fcntl.ioctl(device, UI_SET_SWBIT, SW_LID)
        about = struct.pack("HHHH80sI", BUS_VIRTUAL, 1, 1, 1, b"Lid of the trial", 0)
        fcntl.ioctl(device, UI_DEV_SETUP, about)
        fcntl.ioctl(device, UI_DEV_CREATE)
        say("lid")
        for line in sys.stdin:
            closed = int(line.strip() == "close")
            for event in ((EV_SW, SW_LID, closed), (EV_SYN, 0, 0)):
                device.write(struct.pack("llHHi", 0, 0, *event))
            say("closed" if closed else "opened")


class Bar:
    NAME = "org.kde.StatusNotifierWatcher"
    PATH = "/StatusNotifierWatcher"

    def __init__(self, bus):
        self.bus = bus
        self.items = []
        offer(bus, self.PATH, BAR, self.called, self.asked)

    def called(self, _bus, sender, _path, _interface, method, words, call):
        call.return_value(None)
        if method != "RegisterStatusNotifierItem":
            return
        name = words.unpack()[0]
        # Some give the name of their service, and others only the path of the icon.
        owner, path = (sender, name) if name.startswith("/") else (name, "/StatusNotifierItem")
        self.items.append(owner + path)
        self.tell("StatusNotifierItemRegistered", owner + path)
        Gio.bus_watch_name_on_connection(
            self.bus, sender, Gio.BusNameWatcherFlags.NONE, None,
            lambda _bus, _name: self.gone(owner + path),
        )
        self.bus.call(
            owner, path, "org.freedesktop.DBus.Properties", "GetAll",
            GLib.Variant("(s)", ("org.kde.StatusNotifierItem",)), None,
            Gio.DBusCallFlags.NONE, 5000, None, lambda bus, result: self.told(owner, path, result),
        )

    def told(self, owner, path, result):
        about = self.bus.call_finish(result).unpack()[0]
        pictures = about.get("IconPixmap", [])
        size = max(((width, height) for width, height, _ in pictures), default=None)
        say("icon", owner, path, about.get("Menu"), about.get("Title"), size)
        for width, height, points in pictures:
            points = bytes(points)
            parts = [points[place : place + 4] for place in range(0, len(points), 4)]
            shown = [part[1:] for part in parts if part[0] > 128]
            light = sum(map(sum, shown)) / max(len(shown) * 3, 1)
            say("picture", f"{width}x{height}", len(shown), "points", round(light), "light")

    def gone(self, item):
        if item in self.items:
            self.items.remove(item)
            self.tell("StatusNotifierItemUnregistered", item)
            say("gone", item)

    def tell(self, signal, item):
        words = GLib.Variant("(s)", (item,))
        self.bus.emit_signal(None, self.PATH, self.NAME, signal, words)

    def asked(self, _bus, _sender, _path, _interface, name):
        return {
            "RegisteredStatusNotifierItems": GLib.Variant("as", self.items),
            "IsStatusNotifierHostRegistered": GLib.Variant("b", True),
            "ProtocolVersion": GLib.Variant("i", 0),
        }[name]


class Player:
    NAME = "org.mpris.MediaPlayer2.trial"
    PATH = "/org/mpris/MediaPlayer2"
    TRACKS = ["First song", "Second song", "Third song"]

    def __init__(self, bus):
        self.bus = bus
        self.playing = True
        self.track = 0
        self.position = 30 * SECOND
        self.since = GLib.get_monotonic_time()
        offer(bus, self.PATH, PLAYER, self.called, self.asked)

    def now(self):
        passed = GLib.get_monotonic_time() - self.since if self.playing else 0
        return self.position + passed

    def set(self, playing, position):
        self.playing, self.position = playing, position
        self.since = GLib.get_monotonic_time()

    def called(self, _bus, _sender, _path, _interface, method, words, call):
        call.return_value(None)
        say(method, *words.unpack())
        if method in ("Play", "Pause", "PlayPause"):
            self.set(not self.playing if method == "PlayPause" else method == "Play", self.now())
            self.changed("PlaybackStatus")
        elif method in ("Next", "Previous"):
            self.track = (self.track + (1 if method == "Next" else -1)) % len(self.TRACKS)
            self.set(self.playing, 0)
            self.changed("Metadata")
        elif method in ("Seek", "SetPosition"):
            place = words.unpack()[-1]
            self.set(self.playing, max(self.now() + place if method == "Seek" else place, 0))
            words = GLib.Variant("(x)", (self.position,))
            self.bus.emit_signal(None, self.PATH, self.NAME_PLAYER, "Seeked", words)

    NAME_PLAYER = "org.mpris.MediaPlayer2.Player"

    def changed(self, name):
        new = {name: self.asked(None, None, None, None, name)}
        words = GLib.Variant("(sa{sv}as)", (self.NAME_PLAYER, new, []))
        properties = "org.freedesktop.DBus.Properties"
        self.bus.emit_signal(None, self.PATH, properties, "PropertiesChanged", words)

    def asked(self, _bus, _sender, _path, _interface, name):
        if name == "Metadata":
            about = {
                "mpris:trackid": GLib.Variant("o", f"/track/{self.track}"),
                "mpris:length": GLib.Variant("x", 200 * SECOND),
                "xesam:title": GLib.Variant("s", self.TRACKS[self.track]),
                "xesam:artist": GLib.Variant("as", ["The Trial"]),
                "xesam:album": GLib.Variant("s", "Without a display"),
            }
            if len(sys.argv) > 2:
                picture = GLib.filename_to_uri(sys.argv[2])
                about["mpris:artUrl"] = GLib.Variant("s", picture)
            return GLib.Variant("a{sv}", about)
        return {
            "PlaybackStatus": GLib.Variant("s", "Playing" if self.playing else "Paused"),
            "Position": GLib.Variant("x", self.now()),
            "Identity": GLib.Variant("s", "Trial player"),
            "DesktopEntry": GLib.Variant("s", "nimbtray-trial"),
            "SupportedUriSchemes": GLib.Variant("as", []),
            "SupportedMimeTypes": GLib.Variant("as", []),
            "HasTrackList": GLib.Variant("b", False),
            "Volume": GLib.Variant("d", 1.0),
            "Rate": GLib.Variant("d", 1.0),
            "MinimumRate": GLib.Variant("d", 1.0),
            "MaximumRate": GLib.Variant("d", 1.0),
        }.get(name, GLib.Variant("b", True))


def main():
    if sys.argv[1] == "lid":
        be_a_lid()
        return
    bus = Gio.bus_get_sync(Gio.BusType.SESSION)
    desk = {"bar": Bar, "player": Player}[sys.argv[1]](bus)
    lost = lambda _bus, name: sys.exit(f"somebody else has {name}")  # noqa: E731
    Gio.bus_own_name_on_connection(bus, desk.NAME, Gio.BusNameOwnerFlags.NONE, None, lost)
    GLib.MainLoop().run()


main()
