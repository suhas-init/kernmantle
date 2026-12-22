"""Harmless GTK3 calculator, used only by the isolated Rust test."""
import gi
import sys
gi.require_version("Gtk", "3.0")
gi.require_version("Atk", "1.0")
from gi.repository import Atk, Gtk

window = Gtk.Window()
box = Gtk.Box()
window.add(box)
display = Gtk.TextView()
display.get_accessible().set_role(Atk.Role.EDIT_BAR)
box.add(display)
panel = Gtk.Grid()
panel.get_accessible().set_role(Atk.Role.PANEL)
box.add(panel)
buffer = display.get_buffer()


def pressed(button):
    text = buffer.get_text(*buffer.get_bounds(), False)
    label = button.get_label()
    if label == "result":
        text = "4" if text == "2+2" else "error"
    else:
        text += "+" if label == "add" else label
    buffer.set_text(text)
    if sys.argv[1] == "stale" and text == "2":
        button.destroy()
        replacement = Gtk.Button(label="2")
        panel.attach(replacement, 0, 0, 1, 1)
        replacement.show()


for index, key in enumerate(["2", "add", "result"]):
    control = Gtk.Button(label=key)
    control.connect("clicked", pressed)
    panel.attach(control, index, 0, 1, 1)
    if sys.argv[1] == "disabled" and index == 1:
        control.set_sensitive(False)
if sys.argv[1] == "ambiguous":
    panel.attach(Gtk.Button(label="2"), 3, 0, 1, 1)
if sys.argv[1] == "password":
    entry = Gtk.Entry()
    entry.set_visibility(False)
    box.add(entry)
window.show_all()
Gtk.main()
