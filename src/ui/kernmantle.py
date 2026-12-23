"""On-demand native shell. Only the Rust process captures or interprets speech."""
import json
import os
from pathlib import Path
import signal
import stat
import sys
import tempfile
import tomllib

try:
    import gi
    gi.require_version("Gtk", "3.0")
    gi.require_version("Gdk", "3.0")
    from gi.repository import Gdk, GdkPixbuf, Gio, GLib, Gtk, Pango
except (ImportError, ValueError):
    sys.exit("Install python3-gi and gir1.2-gtk-3.0 for the desktop interface.")

DEFAULTS = {"version": 1, "spoken_feedback": False, "show_guide": True}


def config_path():
    base = Path(os.environ.get("XDG_CONFIG_HOME", ""))
    if not base.is_absolute():
        base = Path.home() / ".config"
    return base / "kernmantle"


def directory():
    folder = config_path()
    info = folder.lstat()
    if (not stat.S_ISDIR(info.st_mode) or info.st_uid != os.getuid()
            or info.st_mode & 0o022):
        raise PermissionError("Unsafe settings directory")
    return folder


def load():
    try:
        fd = os.open(directory() / "config.toml", os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK)
        with os.fdopen(fd, "rb") as stream:
            info = os.fstat(fd)
            if not stat.S_ISREG(info.st_mode) or info.st_uid != os.getuid() or info.st_mode & 0o077:
                raise ValueError
            data = stream.read(4097)
        if len(data) > 4096:
            raise ValueError
        values = tomllib.loads(data.decode())
        if (values.get("version") != 1 or
                any(k not in DEFAULTS or type(v) is not type(DEFAULTS[k])
                    for k, v in values.items())):
            raise ValueError
        return DEFAULTS | values, ""
    except FileNotFoundError:
        return DEFAULTS.copy(), ""
    except (OSError, ValueError, RuntimeError):
        return DEFAULTS.copy(), "Settings unreadable. Using safe defaults."


def save(spoken, guide):
    config_path().mkdir(mode=0o700, parents=True, exist_ok=True)
    folder = directory()
    text = (f"version = 1\nspoken_feedback = {str(bool(spoken)).lower()}\n"
            f"show_guide = {str(bool(guide)).lower()}\n")
    with tempfile.NamedTemporaryFile(dir=folder, delete=False) as tmp:
        try:
            tmp.write(text.encode())
            tmp.flush()
            os.fsync(tmp.fileno())
            os.replace(tmp.name, folder / "config.toml")
        finally:
            Path(tmp.name).unlink(missing_ok=True)


CSS = b"""
window, headerbar, .page { background: #111113; color: #f7f7fa; }
headerbar { padding: 8px 14px; border: none; box-shadow: none; }
label { color: #f7f7fa; font-size: 11pt; }
.word { font-size: 16pt; font-weight: 700; letter-spacing: -1px; }
.titletext { font-size: 25pt; font-weight: 700; }
.hint { color: #c1c1c9; font-size: 10pt; }
.mode { color: #ff6d65; font-weight: 700; }
button { background: #262629; color: white; border: 1px solid #424246;
         border-radius: 9px; box-shadow: none; text-shadow: none; padding: 8px 14px; }
button:hover { background: #39393d; }
button:disabled label { color: #97979f; }
button.primary { background: #f6f6f7; border-color: #f6f6f7; }
button.primary label { color: #141416; font-weight: 700; }
button.primary:hover { background: #dedee3; }
button.primary:disabled { background: #333337; border-color: #333337; }
button.primary:disabled label { color: #c1c1c9; }
button.stop { background: #ff3b30; border-color: #ff3b30; }
button.stop label { color: #100e0e; font-weight: 800; }
button.stop:hover { background: #ff6159; }
button.stop:disabled { background: #231819; border-color: #683531; }
button.stop:disabled label { color: #ed918c; }
button:focus, checkbutton:focus { outline: 2px solid #ff817a; outline-offset: 2px; }
checkbutton { padding: 5px; }
checkbutton:disabled label { color: #97979f; }
separator { background: #363639; }
"""


def label(text, style=None):
    item = Gtk.Label(label=text, xalign=0, wrap=True)
    item.set_line_wrap_mode(Pango.WrapMode.WORD_CHAR)
    item.set_max_width_chars(50)
    if style:
        item.get_style_context().add_class(style)
    return item


def button(name, callback, style=None):
    item = Gtk.Button(label=name)
    item.connect("clicked", callback)
    if style:
        item.get_style_context().add_class(style)
    return item


def column(spacing=12):
    return Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=spacing)


class Assistant(Gtk.Window):
    def __init__(self, km):
        super().__init__(title="Kernmantle")
        self.km = str(km)
        self.child = self.timer = None
        self.checking = self.stopping = self.closing = False
        self.available = self.can_speak = False
        self.prefs, notice = load()
        self.set_default_size(510, 570)
        self.set_position(Gtk.WindowPosition.CENTER)
        self.set_icon_name("kernmantle")
        css = Gtk.CssProvider()
        css.load_from_data(CSS)
        Gtk.StyleContext.add_provider_for_screen(
            self.get_screen(), css, Gtk.STYLE_PROVIDER_PRIORITY_APPLICATION)
        self.connect("delete-event", self.close_requested)
        self.connect("key-press-event", self.key)

        head = Gtk.HeaderBar(show_close_button=True)
        brand = Gtk.Box(spacing=8)
        base = Path(__file__).resolve()
        icon = (base.parents[2] / "assets/kernmantle.svg" if base.parent.name == "ui"
                else base.parents[1] / "icons/hicolor/scalable/apps/kernmantle.svg")
        try:
            pixbuf = GdkPixbuf.Pixbuf.new_from_file_at_scale(str(icon), 30, 30, True)
            brand.add(Gtk.Image.new_from_pixbuf(pixbuf))
            self.set_icon(pixbuf)
        except GLib.Error:
            pass  # The text title still works without an SVG loader.
        brand.add(label("Kernmantle", "word"))
        head.set_custom_title(brand)
        self.set_titlebar(head)
        self.settings = button("Settings", lambda *_: self.navigate("settings"))
        self.commands = button("Commands", lambda *_: self.navigate("commands"))
        head.pack_start(self.commands)
        head.pack_end(self.settings)

        shell = column(18)
        shell.get_style_context().add_class("page")
        shell.set_border_width(26)
        self.add(shell)
        scroll = Gtk.ScrolledWindow()
        scroll.set_policy(Gtk.PolicyType.NEVER, Gtk.PolicyType.AUTOMATIC)
        shell.pack_start(scroll, True, True, 0)
        self.pages = Gtk.Stack(homogeneous=False)
        scroll.add(self.pages)

        home = column(14)
        self.pages.add_named(home, "home")
        self.mode = label("", "mode")
        self.state = label("Checking setup…", "titletext")
        self.detail = label("Checking your local model and audio service.")
        self.guide = label("Wait for Listening, then say “Computer, what time is it?”", "hint")
        self.dictating = self.paused = False
        writing = Gtk.Expander(label="Dictation")
        panel = column(8)
        writing.add(panel)
        self.write = Gtk.CheckButton(label="Allow writing in Mousepad for this session (X11)")
        self.begin = button("Start dictation", self.dictate)
        self.pause = button("Pause", self.pause_dictation)
        row = Gtk.Box(spacing=8)
        row.add(self.begin)
        row.add(self.pause)
        self.draft = Gtk.TextView(editable=False, wrap_mode=Gtk.WrapMode.WORD_CHAR)
        self.draft.set_left_margin(8)
        self.draft.set_right_margin(8)
        preview = Gtk.ScrolledWindow()
        preview.set_policy(Gtk.PolicyType.NEVER, Gtk.PolicyType.AUTOMATIC)
        preview.set_min_content_height(90)
        preview.add(self.draft)
        for item in (label("Preview locally or allow Mousepad and click its document within five seconds. Say “computer, stop dictation” to finish.", "hint"),
                     self.write, row, preview, button("Clear preview", self.clear_preview)):
            panel.pack_start(item, False, False, 0)
        self.model = label("Offline recognition · Checking…")
        self.mic = label("Microphone · Checking…")
        self.desktop = label("", "hint")
        self.refresh = button("Refresh diagnostics", self.check)
        self.refresh.set_halign(Gtk.Align.START)
        for widget in (self.mode, self.state, self.detail, self.guide, writing,
                       Gtk.Separator(), self.model, self.mic, self.desktop, self.refresh):
            home.pack_start(widget, False, False, 0)

        settings = column(10)
        self.pages.add_named(settings, "settings")
        self.live = Gtk.CheckButton(label="Apply the next command")
        self.apps = Gtk.CheckButton(label="Allow approved apps and window controls")
        self.web = Gtk.CheckButton(label="Allow browser control and approved websites")
        self.search = Gtk.CheckButton(label="Allow web search after Firefox confirmation")
        self.web.connect("toggled", self.permission)
        self.search.connect("toggled", self.permission)
        self.live.connect("toggled", self.permission)
        self.apps.connect("toggled", self.permission)
        self.spoken = Gtk.CheckButton(label="Speak results of live commands")
        self.hints = Gtk.CheckButton(label="Show the example phrase")
        self.notice = label(notice, "hint")
        row = Gtk.Box(spacing=10)
        row.add(button("Save preferences", self.persist))
        row.add(button("Restore defaults", self.reset))
        for widget in (label("One command only", "mode"), self.live, self.apps, self.web, self.search,
                       label("Live mode allows sound and media controls. Apps and websites may use the network. Confirm search and tab closure in the Firefox toolbar. Permissions reset after one turn.", "hint"),
                       Gtk.Separator(), label("Preferences", "mode"), self.spoken,
                       self.hints, self.notice, row):
            settings.pack_start(widget, False, False, 0)

        commands = column()
        self.pages.add_named(commands, "commands")
        for heading, text in [
                ("Say “computer” first", "Try these examples in preview. Use one command or two different kinds joined by “and”."),
                ("Information", "What time is it?  ·  What is the date?\nBattery  ·  Memory  ·  Disk  ·  CPU  ·  Uptime  ·  Network  ·  Volume"),
                ("Audio and media", "Mute  ·  Unmute  ·  Volume up  ·  Volume down\nPlay music  ·  Pause music  ·  Next track"),
                ("Apps with permission", "Open calculator  ·  Open files  ·  Open Firefox\nOnly installed, approved targets can launch."),
                ("Firefox with permission", "Open GitHub  ·  Previous tab  ·  Show numbers\nClick the extension button for page access or confirmation."),
                ("Dictation", "Start dictation on Home. Say “comma”, “full stop” or “new paragraph”. Use “literal” to escape formatting. Try “computer, scratch that” or “computer, pause dictation”."),
                ("End a turn", "Say “stop listening” or press Escape.")]:
            commands.add(label(heading, "mode"))
            commands.add(label(text))

        actions = Gtk.Box(spacing=12, homogeneous=True)
        self.listen = button("Listen in preview", self.start, "primary")
        self.stop = button("Stop  ·  Esc", self.cancel, "stop")
        for item in (self.listen, self.stop):
            item.set_size_request(-1, 50)
            actions.add(item)
        shell.pack_end(label("Speech stays local. Apps and websites can use the network.", "hint"), False, False, 0)
        shell.pack_end(actions, False, False, 0)
        self.show_all()
        self.navigate("home")
        self.check()

    def navigate(self, page):
        if self.pages.get_visible_child_name() == page:
            page = "home"
        self.pages.set_visible_child_name(page)
        self.settings.set_label("Back" if page == "settings" else "Settings")
        self.commands.set_label("Back" if page == "commands" else "Commands")
        self.spoken.set_active(self.prefs["spoken_feedback"])
        self.hints.set_active(self.prefs["show_guide"])
        self.guide.set_visible(self.prefs["show_guide"])
        self.permission()

    def permission(self, *_):
        live = self.live.get_active()
        if not live:
            self.apps.set_active(False)
            self.web.set_active(False)
        self.web.set_sensitive(live)
        if not self.web.get_active():
            self.search.set_active(False)
        self.search.set_sensitive(live and self.web.get_active())
        self.apps.set_sensitive(live)
        if self.child is None:
            self.mode.set_text(("LIVE  /  ONE TURN" + ("  +  APPS" if self.apps.get_active() else "")
                                + ("  +  WEB" if self.web.get_active() else "")
                                + ("  +  SEARCH" if self.search.get_active() else ""))
                               if live else "PREVIEW  /  NO ACTIONS")
            self.listen.set_label("Listen live once" if live else "Listen in preview")
            if self.state.get_text() == "Ready" and self.detail.get_text().startswith(("Try a spoken", "Live mode")):
                self.intro(live)
        self.listen.set_sensitive(self.available and self.child is None
                                  and self.pages.get_visible_child_name() == "home")

    def intro(self, live):
        self.detail.set_text("Live mode can change audio and media for this turn."
                             if live else "Try a spoken command. Preview shows what would happen without applying changes.")

    def persist(self, *_):
        spoken, guide = self.spoken.get_active(), self.hints.get_active()
        try:
            save(spoken, guide)
        except (OSError, RuntimeError):
            self.notice.set_text("Could not save. Check your config directory permissions.")
            return
        self.prefs.update(spoken_feedback=spoken, show_guide=guide)
        self.notice.set_text("Saved. Live permissions are never saved.")

    def reset(self, *_):
        self.live.set_active(False)
        self.spoken.set_active(False)
        self.hints.set_active(True)
        self.persist()

    def controls(self):
        busy = self.child is not None
        for widget in (self.refresh, self.settings, self.commands):
            widget.set_sensitive(not busy)
        self.write.set_sensitive(not busy)
        self.begin.set_sensitive(self.available and not busy)
        self.pause.set_sensitive(self.dictating and busy and not self.stopping
                                 and self.state.get_text() in ("Listening", "Paused"))
        self.stop.set_sensitive(busy and not self.checking and not self.stopping)
        self.permission()

    def check(self, *_):
        if self.child is not None:
            return
        self.live.set_active(False)
        self.checking = True
        self.available = False
        self.state.set_text("Checking setup…")
        self.detail.set_text("Checking locally. The microphone is off.")
        self.spawn(["doctor", "--ui"])

    def diagnostics(self, report):
        checks = report["checks"]
        mic = checks["microphone"]
        self.model.set_text("Offline model · " + ("Verified" if checks["model"] else "Missing or invalid"))
        self.mic.set_text("Microphone · " + {
            "available": "Source available",
            "missing": "Install pulseaudio-utils",
            "unavailable": "Check default input, mute and audio service"}[mic])
        self.can_speak = checks["speech"]
        self.spoken.set_sensitive(self.can_speak)
        self.spoken.set_label("Speak results of live commands" if self.can_speak
                              else "Spoken replies require espeak-ng")
        wm = report["capabilities"]["window_management"]
        self.desktop.set_text(f'{report["session"]} · Window control (CLI) {wm.lower()}\n'
                              + ("Media requires one player." if checks["media"]
                                 else "Install playerctl for media commands."))
        self.available = checks["model"] and mic == "available"
        if not checks["model"]:
            self.state.set_text("Error")
            self.detail.set_text("Repair the model installation or run scripts/setup from source.")
        elif not self.available:
            self.state.set_text("Unsupported" if mic == "missing" else "Error")
            self.detail.set_text("Microphone unavailable. Check audio below, then refresh.")
        else:
            self.state.set_text("Ready")
            self.intro(False)

    def clear_preview(self, *_):
        self.draft.get_buffer().set_text("")

    def dictate(self, *_):
        if self.child or not self.available:
            return
        args = ["dictate", "--ui"]
        if self.write.get_active():
            args.extend(["--apply", "--app", "mousepad"])
        else:
            args.append("--preview")
        self.live.set_active(False)
        self.write.set_active(False)
        self.clear_preview()
        self.dictating = True
        self.paused = False
        self.pause.set_label("Pause")
        self.result = self.command = ""
        self.state.set_text("Processing")
        self.detail.set_text("Preparing offline dictation…")
        self.spawn(args)
        if self.child:
            self.mode.set_text("DICTATION  /  " + ("MOUSEPAD" if "--apply" in args else "LOCAL PREVIEW"))
            self.stop.grab_focus()
        else:
            self.dictating = False

    def pause_dictation(self, *_):
        if self.child and self.dictating and not self.stopping:
            self.pause.set_sensitive(False)
            try:
                self.child.get_stdin_pipe().write_all(b"r" if self.paused else b"p", None)
            except GLib.Error:
                self.cancel()

    def start(self, *_):
        if not self.listen.get_sensitive():
            return
        self.clear_preview()
        args = ["listen", "--once", "--ui"]
        if self.live.get_active():
            args.append("--apply")
            if self.apps.get_active():
                args.append("--apps")
            if self.web.get_active():
                args.append("--web")
                if self.search.get_active():
                    args.append("--search")
            if self.can_speak and self.prefs["spoken_feedback"]:
                args.append("--speak")
        self.state.set_text("Processing")
        self.detail.set_text("Starting one 30-second turn…")
        self.result = self.command = ""
        self.spawn(args)
        self.live.set_active(False)
        if self.child:
            self.stop.grab_focus()

    def spawn(self, args):
        flags = (Gio.SubprocessFlags.STDOUT_PIPE | Gio.SubprocessFlags.STDERR_MERGE
                 | Gio.SubprocessFlags.STDIN_PIPE)
        try:
            self.child = Gio.Subprocess.new([self.km, *args], flags)
        except GLib.Error:
            self.state.set_text("Error")
            self.detail.set_text("Could not start the local km executable.")
            self.checking = False
            self.controls()
            return
        self.controls()
        self.reader = Gio.DataInputStream.new(self.child.get_stdout_pipe())
        self.reader.read_line_async(GLib.PRIORITY_DEFAULT, None, self.line)

    def line(self, reader, task):
        try:
            raw, _ = reader.read_line_finish(task)
        except GLib.Error:
            self.child.force_exit()
            raw = None
        if not raw:
            self.child.wait_async(None, self.finished)
            return
        if not self.stopping:
            text = raw.decode("utf-8", errors="replace")
            if not self.checking and text.startswith("Listening ·"):
                if self.dictating:
                    self.state.set_text("Paused" if self.paused else "Listening")
                    if "loading offline" in self.detail.get_text():
                        self.detail.set_text("Speak naturally. Pause between segments.")
                    self.controls()
                else:
                    self.state.set_text("Listening")
                    self.detail.set_text("Say one command. Press Escape to stop immediately.")
            elif text.startswith("{"):
                try:
                    data = json.loads(text)
                    if self.checking:
                        self.diagnostics(data)
                    else:
                        self.event(data["state"], data["message"])
                except (KeyError, ValueError, TypeError):
                    self.state.set_text("Error")
                    self.detail.set_text("Unexpected response from the local service.")
        reader.read_line_async(GLib.PRIORITY_DEFAULT, None, self.line)

    def event(self, state, message):
        if self.dictating:
            if state == "Buffer":
                buf = self.draft.get_buffer()
                buf.set_text(message)
                self.draft.scroll_to_iter(buf.get_end_iter(), 0, False, 0, 0)
                return
            self.paused = state == "Paused"
            self.pause.set_label("Resume" if self.paused else "Pause")
            self.state.set_text(state)
            self.detail.set_text(message)
            self.controls()
            return
        if state == "Preview":
            self.state.set_text("Ready")
            self.detail.set_text(f"Preview · {message}\nNo actions applied.")
        elif state == "Result":
            self.result = message
            self.detail.set_text(self.command + "\n" + message)
        elif state == "Speaking":
            self.state.set_text(state)
        else:
            if state == "Executing":
                self.command = message
            self.state.set_text(state)
            self.detail.set_text("\n".join(filter(None, (self.result, message))))

    def finished(self, child, task):
        child.wait_finish(task)
        if self.timer:
            GLib.source_remove(self.timer)
            self.timer = None
        # A terminal SIGINT can stop the Rust worker independently of GTK.
        if self.stopping or (child.get_successful() and not self.checking
                             and self.state.get_text() in ("Listening", "Processing")):
            self.state.set_text("Paused")
            self.detail.set_text("Stopped. Already dispatched actions may finish.")
        elif not child.get_successful() or self.state.get_text() == "Checking setup…":
            if self.state.get_text() not in ("Error", "Unsupported", "Permission required"):
                self.state.set_text("Error")
                self.detail.set_text("Session ended unexpectedly. Refresh diagnostics.")
        elif not self.checking and self.state.get_text() in ("Executing", "Speaking"):
            self.state.set_text("Ready")
        self.child = self.reader = None
        self.dictating = self.paused = False
        self.pause.set_label("Pause")
        self.stopping = self.checking = False
        self.controls()
        if self.closing:
            self.destroy()

    def cancel(self, *_):
        if self.child and not self.stopping:
            self.stopping = True
            self.stop.set_sensitive(False)
            self.pause.set_sensitive(False)
            self.detail.set_text("Stopping…")
            self.child.send_signal(signal.SIGTERM)
            self.timer = GLib.timeout_add(1200, self.force_stop)

    def force_stop(self):
        self.timer = None
        if self.child:
            self.child.force_exit()
        return False

    def key(self, _, event):
        if event.keyval != Gdk.KEY_Escape:
            return False
        if self.child:
            self.cancel()
        else:
            self.live.set_active(False)
            self.navigate("home")
        return True

    def close_requested(self, *_):
        self.closing = True
        if self.child:
            self.cancel()
            return True
        self.destroy()
        return False


if __name__ == "__main__":
    GLib.set_application_name("Kernmantle")
    GLib.set_prgname("kernmantle")
    window = Assistant(sys.argv[1])
    window.connect("destroy", Gtk.main_quit)
    for sig in (signal.SIGINT, signal.SIGTERM):
        GLib.unix_signal_add(GLib.PRIORITY_DEFAULT, sig, window.close_requested)
    Gtk.main()
