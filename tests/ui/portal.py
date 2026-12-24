"""Runs a command on a bus whose desktop asks for less motion, and goes from light to dark and back
every second and a half."""
import subprocess, sys, threading

import gi
from gi.repository import Gio, GLib

NAMESPACE, PLACE, INTERFACE = "org.freedesktop.appearance", "/org/freedesktop/portal/desktop", "org.freedesktop.portal.Settings"
READ = '<arg type="s" direction="in"/><arg type="s" direction="in"/><arg type="v" direction="out"/>'
SETTINGS = f"""<node><interface name="{INTERFACE}"><method name="ReadOne">{READ}</method><method name="Read">{READ}</method>
<method name="ReadAll"><arg type="as" direction="in"/><arg type="a{{sa{{sv}}}}" direction="out"/></method>
<signal name="SettingChanged"><arg type="s"/><arg type="s"/><arg type="v"/></signal><property name="version" type="u" access="read"/></interface></node>"""
now = {"reduced-motion": 1, "color-scheme": 2}
loop = GLib.MainLoop()
code = 1


def answer(_connection, _sender, _path, _interface, method, asked, call):
    values = {k: GLib.Variant("u", v) for k, v in now.items()}
    if method == "ReadAll":
        call.return_value(GLib.Variant("(a{sa{sv}})", ({NAMESPACE: values},)))
        return
    space, key = asked.unpack()
    if space != NAMESPACE or key not in values:
        call.return_dbus_error("org.freedesktop.portal.Error.NotFound", "not here")
    else:
        # The older Read wraps the value twice.
        call.return_value(GLib.Variant("(v)", (values[key] if method == "ReadOne" else GLib.Variant("v", values[key]),)))


def change():
    now["color-scheme"] = 3 - now["color-scheme"]
    bus.emit_signal(None, PLACE, INTERFACE, "SettingChanged", GLib.Variant("(ssv)", (NAMESPACE, "color-scheme", GLib.Variant("u", now["color-scheme"]))))
    return True


def run(*_):
    global code
    code = subprocess.run(sys.argv[1:]).returncode
    loop.quit()


bus = Gio.bus_get_sync(Gio.BusType.SESSION)
bus.register_object(PLACE, Gio.DBusNodeInfo.new_for_xml(SETTINGS).interfaces[0], answer, lambda *_: GLib.Variant("u", 2), None)
Gio.bus_own_name_on_connection(bus, "org.freedesktop.portal.Desktop", Gio.BusNameOwnerFlags.NONE, lambda *_: threading.Thread(target=run).start(), None)
GLib.timeout_add(1500, change)
loop.run()
sys.exit(code)
