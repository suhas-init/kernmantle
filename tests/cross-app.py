"""Private Xvfb only. Exercise the real GTK review against a local page."""
from pathlib import Path
import os
import subprocess as sp
import time
import gi
gi.require_version("Atspi", "2.0")
from gi.repository import Atspi, GLib


def find(pid, role, name=None):
    def visit(obj, depth):
        if obj.get_role() == role and (name is None or obj.get_name() == name):
            return obj
        if depth and obj.get_role() not in (Atspi.Role.MENU_BAR, Atspi.Role.TOOL_BAR):
            for i in range(min(16, obj.get_child_count())):
                match = visit(obj.get_child_at_index(i), depth-1)
                if match:
                    return match

    root = Atspi.get_desktop(0)
    for i in range(root.get_child_count()):
        app = root.get_child_at_index(i)
        if app.get_process_id() == pid:
            return visit(app, 10)


def exercise(exe, env, fixture):
    assert os.environ["KM_CROSS_TEST"] == "xvfb" and __debug__
    Atspi.init()
    for scenario in ("cancel", "changed", "append"):
        attempt(exe, env, fixture, scenario)


def attempt(exe, env, fixture, scenario):
    text = "computer open terminal"
    assert fixture("""
       const p = document.querySelector("p");
       p.textContent = "computer open terminal";
       window.getSelection().setBaseAndExtent(p.firstChild,0,p.firstChild,p.firstChild.length);
       return window.getSelection().toString();
    """) == text
    view = find(int(env["KM_TEST_EDITOR"]), Atspi.Role.TEXT)
    assert view and not Atspi.Text.get_text(view, 0, -1)
    request = [exe, "transfer", "--apply", "--web", "--write",
               "computer copy the selected text to mousepad"]
    with sp.Popen(request, env=env, stdout=sp.PIPE, text=True) as child:
        try:
            end = time.monotonic()+16
            while time.monotonic() < end and child.poll() is None:
                GLib.MainContext.default().iteration(False)
                children = []
                root = Atspi.get_desktop(0)
                for i in range(root.get_child_count()):
                    pid = root.get_child_at_index(i).get_process_id()
                    try:
                        if f"PPid:\t{child.pid}\n" in Path(f"/proc/{pid}/status").read_text():
                            children.append(pid)
                    except FileNotFoundError:
                        continue
                if children:
                    button = find(int(children[0]), Atspi.Role.PUSH_BUTTON, "Append to Mousepad")
                    if button:
                        assert find(int(children[0]), Atspi.Role.LABEL, text)
                        if scenario == "cancel":
                            child.terminate()
                            child.communicate(timeout=5)
                            assert child.returncode != 0 and not Atspi.Text.get_text(view, 0, -1)
                            print("PASS cancellation during review", flush=True)
                            time.sleep(0.6)
                            return
                        if scenario == "changed":
                            fixture("window.getSelection().removeAllRanges()")
                        assert Atspi.Action.do_action(button, 0)
                        break
                time.sleep(0.08)
            else:
                raise RuntimeError("GTK confirmation unavailable")
            time.sleep(0.5)
            def window(op):
                sp.run([exe,"window",op,"--app","mousepad","--apps","--apply"], env=env, check=True)
            window("focus")
            output, _ = child.communicate(timeout=10)
            assert text not in output
            if scenario == "changed":
                assert child.returncode != 0 and not Atspi.Text.get_text(view, 0, -1)
                print("PASS changed selection rejected", flush=True)
            else:
                assert child.returncode == 0 and "Verified literal" in output
                assert Atspi.Text.get_text(view, 0, -1) == text
            window("minimize")
            time.sleep(0.5)
            assert fixture("return document.hasFocus()")
            if scenario == "append":
                print("PASS Firefox selection, GTK confirmation, literal Mousepad readback and Firefox focus")
        finally:
            if child.poll() is None:
                child.kill()
