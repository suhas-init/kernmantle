"""Real GTK controls, private PulseAudio and packaged CLI. Use scripts/desktop-ui-test."""
import importlib.util
import os
from pathlib import Path
import signal
import subprocess as sp
import sys
import time
from contextlib import contextmanager

assert sys.flags.optimize == 0
ROOT = Path(__file__).resolve().parents[1]
KM = Path(sys.argv[1]).resolve() if len(sys.argv) > 1 else ROOT / "target/release/km"
script = (ROOT / "src/ui/kernmantle.py" if KM.parent.parent.name == "target"
          else KM.parent.parent / "share/kernmantle/kernmantle.py")
spec = importlib.util.spec_from_file_location("assistant", script)
ui = importlib.util.module_from_spec(spec)
spec.loader.exec_module(ui)


def wait(check, timeout=30):
    end = time.monotonic() + timeout
    context = ui.GLib.MainContext.default()
    while not check():
        if time.monotonic() > end:
            raise TimeoutError("GTK condition did not become true")
        context.iteration(False)
        time.sleep(0.002)


def run(*args):
    return sp.check_output(args, text=True, timeout=10).strip()


def inputs():
    return [line for line in run("pactl", "list", "short", "source-outputs").splitlines()
            if "module-remap-source.c" not in line]


@contextmanager
def pulse():
    folder = Path(os.environ["XDG_RUNTIME_DIR"])
    socket = folder / "native"
    os.environ.update(PULSE_RUNTIME_PATH=str(folder), PULSE_SERVER=f"unix:{socket}",
                      PULSE_STATE_PATH=str(folder), PULSE_COOKIE=str(folder / "cookie"))
    args = ["pulseaudio", "-n", "--daemonize=no", "--use-pid-file=no",
            "--exit-idle-time=-1", "--disable-shm=true",
            "--load=module-native-protocol-unix",
            "--load=module-null-sink sink_name=test_input rate=16000 channels=1",
            "--load=module-null-sink sink_name=test_output rate=16000 channels=1",
            "--load=module-remap-source master=test_input.monitor source_name=test_mic"]
    if "KM_TEST_MODULES" in os.environ:
        args.append("--dl-search-path=" + os.environ["KM_TEST_MODULES"])
    with sp.Popen(args, stderr=sp.DEVNULL) as server:
        try:
            wait(socket.exists, 5)
            run("pactl", "set-default-source", "test_mic")
            run("pactl", "set-default-sink", "test_output")
            run("pactl", "set-sink-mute", "test_output", "0")
            yield
        finally:
            server.terminate()


def config():
    ui.save(False, False)
    file = ui.directory() / "config.toml"
    assert file.stat().st_mode & 0o777 == 0o600
    assert not ui.load()[0]["show_guide"]
    for raw in ("!", "version = 1\napply = true", "version = 2", "version = true",
                'version = 1\nspoken_feedback = "yes"', "x" * 4097):
        file.write_text(raw)
        data, error = ui.load()
        assert error and data == ui.DEFAULTS
    file.unlink()
    file.symlink_to("missing")
    assert ui.load()[1]
    ui.save(False, True)
    assert not file.is_symlink() and ui.load() == (ui.DEFAULTS, "")
    print("PASS config permissions, defaults, invalid data, symlink")


def window():
    w = ui.Assistant(KM)
    wait(lambda: w.child is None)
    print(w.state.get_text(), w.detail.get_text(), flush=True)
    return w


def missing():
    os.environ["PULSE_SERVER"] = "unix:/nonexistent/km-test"
    w = window()
    assert not w.listen.get_sensitive() and "Microphone unavailable" in w.detail.get_text()
    w.destroy()
    os.environ["KM_MODEL_DIR"] = "/nonexistent/private-marker"
    w = window()
    assert not w.listen.get_sensitive() and "model" in w.detail.get_text()
    assert "private-marker" not in w.detail.get_text()
    w.destroy()
    del os.environ["KM_MODEL_DIR"]
    print("PASS missing input and missing model")


def listening(w):
    w.listen.clicked()
    wait(lambda: w.state.get_text() == "Listening" or w.child is None)
    assert w.child and inputs(), (w.state.get_text(), w.detail.get_text())
    assert not w.listen.get_sensitive() and w.stop.get_sensitive()
    return int(w.child.get_identifier())


def turn(w, live):
    if live:
        w.settings.clicked()
        w.live.set_active(True)
        w.settings.clicked()
    listening(w)
    time.sleep(0.5)
    run("paplay", "-d", "test_input", "--latency-msec=40", ROOT / "assets/demo-mute.wav")
    wait(lambda: w.child is None)
    result = w.detail.get_text()
    print(result, flush=True)
    assert ("Muted." if live else "No actions applied.") in result
    assert run("pactl", "get-sink-mute", "test_output") == ("Mute: yes" if live else "Mute: no")
    assert not inputs() and not w.live.get_active() and "PREVIEW" in w.mode.get_text()



def launch():
    """Start the real menu command and inspect only this child on private AT-SPI."""
    ui.gi.require_version("Atspi", "2.0")
    from gi.repository import Atspi
    Atspi.init()
    desktop = Atspi.get_desktop(0)
    start = time.monotonic()
    with sp.Popen([KM, "gui"]) as gui:
        proc = Path(f"/proc/{gui.pid}")

        def ticks():
            fields = (proc / "stat").read_text().split()
            return int(fields[13]) + int(fields[14])

        def active():
            assert gui.poll() is None
            for index in range(desktop.get_child_count()):
                app = desktop.get_child_at_index(index)
                if app and app.get_process_id() == gui.pid:
                    return app.get_child_count() > 0
            return False

        def children():
            return [int(pid) for file in (proc / "task").glob("*/children")
                    for pid in file.read_text().split()]

        try:
            wait(active, 10)
            mapped = time.monotonic()
            wait(lambda: not children(), 15)
            ready = time.monotonic()
            time.sleep(0.5)
            cpu = ticks()
            time.sleep(2)
            usage = 100 * (ticks() - cpu) / (2 * os.sysconf("SC_CLK_TCK"))
            rollup = (proc / "smaps_rollup").read_text().splitlines()
            print("Native window / checks (ms)", round(1000*(mapped-start)),
                  round(1000*(ready-start)), "idle CPU %", usage,
                  [row for row in rollup if row.startswith(("Rss:", "Pss:"))], flush=True)
            assert not children() and not inputs()
            gui.send_signal(signal.SIGTERM)
            assert gui.wait(timeout=4) == 0
            assert not proc.exists() and not inputs()
            print("PASS real GUI launch, idle, exit")
        finally:
            if gui.poll() is None:
                gui.kill()


def denied(w):
    w.settings.clicked()
    w.live.set_active(True)
    w.settings.clicked()
    listening(w)
    time.sleep(0.5)
    run("paplay", "-d", "test_input", "--latency-msec=40", ROOT / "assets/demo-calculator.wav")
    wait(lambda: w.child is None)
    assert w.state.get_text() == "Permission required", w.detail.get_text()
    assert not w.live.get_active() and not inputs()
    print("PASS app permission refusal")


def spoken_turn(w):
    # A real sink input on the private server is stronger evidence than
    # a "Speaking" label alone. No microphone should overlap playback.
    run("pactl", "set-sink-volume", "test_output", "40%")
    w.settings.clicked()
    w.spoken.set_active(True)
    w.persist()
    w.live.set_active(True)
    w.settings.clicked()
    listening(w)
    time.sleep(0.5)
    run("paplay", "-d", "test_input", "--latency-msec=40", ROOT / "assets/demo-volume.wav")
    wait(lambda: w.state.get_text() == "Speaking" or w.child is None)
    assert w.child and not inputs(), w.detail.get_text()
    wait(lambda: bool(run("pactl", "list", "short", "sink-inputs")), 3)
    assert not inputs()
    wait(lambda: w.child is None)
    assert w.state.get_text() == "Ready" and "Volume 45 percent." in w.detail.get_text()
    assert "45%" in run("pactl", "get-sink-volume", "test_output")
    assert not inputs() and "PREVIEW" in w.mode.get_text()
    w.settings.clicked()
    w.reset()
    w.settings.clicked()
    print("PASS live volume, verified GUI result and local speech playback without capture")


def sessions():
    w = window()
    assert w.listen.get_sensitive() and not inputs()
    w.settings.clicked()
    w.live.set_active(True)
    w.apps.set_active(True)
    w.hints.set_active(False)
    w.persist()
    assert ui.load()[0] == dict(ui.DEFAULTS, show_guide=False)
    w.reset()
    assert ui.load()[0] == ui.DEFAULTS and not w.apps.get_active()
    w.settings.clicked()
    turn(w, False)
    if w.can_speak:
        spoken_turn(w)
    else:
        print("SKIP spoken turn (espeak-ng unavailable)")
    turn(w, True)
    denied(w)
    fds = lambda: len(list(Path("/proc/self/fd").iterdir()))
    before = fds()
    for method in ("Stop", "SIGINT", "Close"):
        close = method == "Close"
        pid = listening(w)
        other = sp.run([KM, "listen", "--once"], capture_output=True, timeout=3)
        assert other.returncode and b"another listening session" in other.stderr
        start = time.monotonic()
        if close:
            w.close()
        elif method == "SIGINT":
            os.kill(pid, signal.SIGINT)
        else:
            w.stop.clicked()
        wait(lambda: w.child is None, 4)
        assert not inputs() and not Path(f"/proc/{pid}").exists()
        print(method, round((time.monotonic()-start)*1000), "ms", flush=True)
        assert close or w.state.get_text() == "Paused"
    print("FD delta", fds()-before)
    assert fds() <= before+1
    print("PASS preview, live mute, single turn, concurrent denial, stop and close")


if __name__ == "__main__":
    assert os.environ.get("KM_UI_ISOLATED") == "1", "use scripts/desktop-ui-test"
    config()
    missing()
    with pulse():
        launch()
        sessions()
