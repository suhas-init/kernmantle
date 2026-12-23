"""Synthetic speech on a private Pulse server, Xvfb and disposable Mousepad."""
import os
from pathlib import Path
import runpy
import subprocess as sp
import time
from queue import Queue
from threading import Thread

import gi
gi.require_version("Atspi", "2.0")
from gi.repository import Atspi

assert os.environ["KM_UI_ISOLATED"] == "1" and __debug__
helpers = runpy.run_path("tests/desktop-ui.py")
km = helpers["KM"]
Atspi.init()


def document(obj):
    if obj.get_role() == Atspi.Role.TEXT:
        return obj
    if obj.get_role_name() not in ("menu bar", "tool bar", "menu", "status bar"):
        for i in range(obj.get_child_count()):
            view = document(obj.get_child_at_index(i))
            if view:
                return view


def smoke(pid):
    desktop = Atspi.get_desktop(0)
    app = next(a for a in (desktop.get_child_at_index(i)
                           for i in range(desktop.get_child_count()))
               if a.get_process_id() == pid)
    view = document(app)
    read = lambda: Atspi.Text.get_text(view, 0, -1)
    assert read() == ""
    with sp.Popen([km, "dictate", "--apply", "--app", "mousepad", "--once"],
                  stdout=sp.PIPE, stderr=sp.STDOUT, text=True) as child:
        lines = Queue()

        def collect():
            for line in child.stdout:
                lines.put(line.strip())
            lines.put(None)

        Thread(target=collect, daemon=True).start()

        def until(prefix):
            while True:
                line = lines.get(timeout=25)
                assert line is not None, "worker exited"
                print(line, flush=True)
                if line.startswith(prefix):
                    return

        def say(phrase):
            until("Listening")
            path = Path(os.environ["HOME"]) / "sample.wav"
            sp.run(["ffmpeg", "-loglevel", "error", "-y", "-f", "lavfi",
                    "-i", "flite=text=" + phrase + ":voice=slt",
                    "-af", "aresample=16000,adelay=300", path], check=True)
            sp.run(["paplay", "-d", "test_input", "--latency-msec=40", path], check=True)
            return time.monotonic()

        try:
            sent = say("today i completed the first version of my linux project")
            until("Verified")
            print("Synthetic readback", read(), round(1000*(time.monotonic()-sent)), "ms")
            assert child.wait(timeout=6) == 0
        finally:
            if child.poll() is None:
                child.kill()


with helpers["pulse"](), sp.Popen(["xfwm4", "--compositor=off", "--sm-client-disable"]) as wm:
    try:
        time.sleep(2)
        with sp.Popen(["/usr/bin/mousepad", "--disable-server"]) as editor:
            try:
                time.sleep(2)
                smoke(editor.pid)
            finally:
                editor.kill()
    finally:
        wm.terminate()
