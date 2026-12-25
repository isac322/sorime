"""Like app.py, with two text fields of GTK. It uses text-input-v3, Qt uses text-input-v2."""

import json
import sys

import gi

gi.require_version("Gtk", "4.0")
from gi.repository import Gtk


def report(*_):
    buffers = [v.get_buffer() for v in views]
    texts = [b.get_text(b.get_start_iter(), b.get_end_iter(), False) for b in buffers]
    focus = next((i for i, v in enumerate(views) if v.has_focus() and window.is_active()), None)
    centers = [(window.get_width() // 2, window.get_height() * n // 4) for n in (1, 3)]
    print(json.dumps({"text": texts, "interim": ["", ""], "focus": focus, "centers": centers}), flush=True)


def activate(app):
    global window
    window = Gtk.ApplicationWindow(application=app, title=sys.argv[1])
    window.connect("notify::is-active", report)
    box = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, homogeneous=True)
    for view in views:
        view.connect("notify::has-focus", report)
        view.get_buffer().connect("changed", report)
        box.append(view)
    window.set_child(box)
    window.fullscreen()
    window.present()


views = [Gtk.TextView(vexpand=True) for _ in range(2)] if Gtk.init_check() else []
app = Gtk.Application(application_id=f"sorime.e2e.{sys.argv[1]}")
app.connect("activate", activate)
app.run([])
