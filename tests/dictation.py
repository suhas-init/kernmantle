"""Synthetic speech on a private Pulse server, Xvfb and disposable Mousepad."""
import os
from pathlib import Path
import runpy
import subprocess as sp
import sys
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
    helpers["run"](km, "window", "focus", "--app", "mousepad", "--apps", "--apply")
    desktop = Atspi.get_desktop(0)
    app = next(a for a in (desktop.get_child_at_index(i)
                           for i in range(desktop.get_child_count()))
               if a.get_process_id() == pid)
    view = document(app)
    read = lambda: Atspi.Text.get_text(view, 0, -1)
    assert read() == ""
    with sp.Popen([km, "dictate", "--apply", "--app", "mousepad"],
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
                    "-i", "flite=text='" + phrase.replace("computer ", "computer, ") + "':voice=slt",
                    "-af", "aresample=16000,adelay=300", path], check=True)
            sp.run(["paplay", "-d", "test_input", "--latency-msec=40", path], check=True)
            return time.monotonic()

        try:
            sent = say("today i completed the first version of my linux project")
            until("Verified")
            print("Synthetic readback", read(), round(1000*(time.monotonic()-sent)), "ms")
            sample = read()
            assert "first" in sample
            for phrase, expected in [
                    ("computer replace first with second", sample.replace("first", "second")),
                    ("computer scratch that", sample)]:
                say(phrase)
                until("Verified")
                print("Synthetic edit", read(), flush=True)
                assert read() == expected
            say("computer stop dictation")
            try:
                assert child.wait(timeout=6) == 0 and read() == sample
            except sp.TimeoutExpired:
                print("Unexpected synthetic readback", read())
                raise
            print("PASS synthetic dictation, correction, undo and stop")
        finally:
            if child.poll() is None:
                child.kill()


def gtk_controls():
    wait = helpers["wait"]
    w = helpers["window"]()

    def state(value):
        wait(lambda: w.state.get_text() == value or w.child is None)
        assert w.child, w.detail.get_text()

    def window(op):
        helpers["run"](km, "window", op, "--app", "mousepad", "--apps", "--apply")

    try:
        w.write.set_active(True)
        w.begin.clicked()
        state("Focus Mousepad")
        window("focus")
        state("Listening")
        window("minimize")
        state("Paused")
        w.pause.clicked()
        state("Focus Mousepad")
        window("focus")
        state("Listening")
        w.pause.clicked()
        state("Paused")
        assert not helpers["inputs"]()
        w.stop.clicked()
        wait(lambda: w.child is None, 5)
        assert not helpers["inputs"]() and not w.write.get_active()
        print("PASS GTK handoff, focus loss, explicit resume, pause and worker cleanup")
    finally:
        w.close()


with helpers["pulse"](), sp.Popen(["xfwm4", "--compositor=off", "--sm-client-disable"]) as wm:
    try:
        time.sleep(2)
        with sp.Popen(["/usr/bin/mousepad", "--disable-server"]) as editor:
            try:
                time.sleep(2)
                if len(sys.argv) == 3:
                    files = None
                    if Path("/usr/bin/thunar").is_file():
                        files = sp.Popen(["/usr/bin/thunar", os.environ["HOME"]])
                    try:
                        if files:
                            time.sleep(1)
                        helpers["run"](km, "window", "focus", "--app", "mousepad", "--apps", "--apply")
                        sp.run([sys.argv[2], "isolated_text", "--ignored", "--nocapture"],
                               env=dict(os.environ, KM_PRIVATE_TEST="xvfb", KM_SWITCH_TEST=str(bool(files))),
                               check=True, timeout=30)
                    finally:
                        if files:
                            files.terminate()
                            files.wait(timeout=4)
                elif os.environ.get("KM_TEST_GTK"):
                    gtk_controls()
                else:
                    smoke(editor.pid)
            finally:
                editor.kill()
    finally:
        wm.terminate()
