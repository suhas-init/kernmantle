"""Transient GTK review. Text arrives only on the worker's private pipe."""
import sys
import gi
gi.require_version("Gtk", "3.0")
from gi.repository import Gtk, GLib

write = sys.argv[1] == "write"
dialog = Gtk.Dialog(title="Kernmantle · Firefox excerpt", modal=True)
dialog.set_border_width(16)
box = dialog.get_content_area()
box.set_spacing(14)
heading = ("Append this Firefox excerpt to the single Mousepad document?\n"
           "After confirming, focus that document within eight seconds."
           if write else "Local preview only · Mousepad writing unavailable or off")
box.add(Gtk.Label(label=heading))
excerpt = Gtk.Label(label=sys.stdin.read(1024), selectable=True, wrap=True)
excerpt.set_max_width_chars(52)
box.add(excerpt)
dialog.add_button("Cancel" if write else "Close", Gtk.ResponseType.CANCEL)
if write:
    dialog.add_button("Append to Mousepad", Gtk.ResponseType.ACCEPT)
dialog.set_default_response(Gtk.ResponseType.CANCEL)
GLib.timeout_add_seconds(25, lambda: dialog.response(Gtk.ResponseType.CANCEL))
dialog.show_all()
answer = dialog.run()
dialog.destroy()
sys.exit(0 if write and answer == Gtk.ResponseType.ACCEPT else 2)
