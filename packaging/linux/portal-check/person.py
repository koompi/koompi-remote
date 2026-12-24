# The person at the computer, through Mutter's own remote desktop calls (not the portal's):
#   person.py click <x> <y> [<x> <y>...]     person.py shot <file.png>
import sys, time, subprocess, dbus, dbus.mainloop.glib
from gi.repository import GLib
dbus.mainloop.glib.DBusGMainLoop(set_as_default=True)
bus = dbus.SessionBus()
rd = dbus.Interface(bus.get_object("org.gnome.Mutter.RemoteDesktop", "/org/gnome/Mutter/RemoteDesktop"), "org.gnome.Mutter.RemoteDesktop")
sc = dbus.Interface(bus.get_object("org.gnome.Mutter.ScreenCast", "/org/gnome/Mutter/ScreenCast"), "org.gnome.Mutter.ScreenCast")
sp = rd.CreateSession(); so = bus.get_object("org.gnome.Mutter.RemoteDesktop", sp)
sid = so.Get("org.gnome.Mutter.RemoteDesktop.Session", "SessionId", dbus_interface="org.freedesktop.DBus.Properties")
s = dbus.Interface(so, "org.gnome.Mutter.RemoteDesktop.Session")
cp = sc.CreateSession(dbus.Dictionary({"remote-desktop-session-id": sid}, signature="sv"))
c = dbus.Interface(bus.get_object("org.gnome.Mutter.ScreenCast", cp), "org.gnome.Mutter.ScreenCast.Session")
st = c.RecordMonitor("", dbus.Dictionary({"cursor-mode": dbus.UInt32(1)}, signature="sv"))
node = []; loop = GLib.MainLoop()
bus.get_object("org.gnome.Mutter.ScreenCast", st).connect_to_signal("PipeWireStreamAdded", lambda n: (node.append(int(n)), loop.quit()))
s.Start(); GLib.timeout_add(4000, loop.quit); loop.run()
cmd = sys.argv[1]
if cmd == "shot":
    subprocess.run(["timeout", "8", "gst-launch-1.0", "-q", "pipewiresrc", f"path={node[0]}", "num-buffers=1", "!", "videoconvert", "!", "pngenc", "!", "filesink", f"location={sys.argv[2]}"])
elif cmd == "click":   # any number of x y pairs, like a hand: move, settle, press, release
    time.sleep(0.5); xy = list(map(float, sys.argv[2:]))
    for x, y in zip(xy[::2], xy[1::2]):
        for d in (12, 5, 0):
            s.NotifyPointerMotionAbsolute(st, x - d, y - d); time.sleep(0.15)
        s.NotifyPointerButton(dbus.Int32(0x110), True); time.sleep(0.12)
        s.NotifyPointerButton(dbus.Int32(0x110), False); time.sleep(0.6)
s.Stop()
