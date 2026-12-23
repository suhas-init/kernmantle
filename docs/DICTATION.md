# Offline dictation on Debian

## Start writing

Use the [source prerequisites](INSTALL.md) and `./scripts/setup` for the pinned
English Zipformer model. Install `pulseaudio-utils` with a local PulseAudio or
PipeWire Pulse service. Direct writing needs `mousepad`, `at-spi2-core`,
a working GTK accessibility bridge, and a local X11 window manager with EWMH
and XRes 1.2. The optional GUI needs `python3-gi` and `gir1.2-gtk-3.0`.
If the accessibility bus is inactive, enable desktop accessibility and
restart Mousepad with `GTK_MODULES=atk-bridge`.

1. Open one Mousepad window with one document. Clear any selection and
   place the caret at the end. Use a blank document for the first trial.
2. Run `km dictate --apply --app mousepad` and click inside that document
   within five seconds. In `km gui`, expand **Dictation**, allow writing in
   Mousepad, choose **Start dictation** and make the same focus handoff.
3. Wait for **Listening**. Say “dear team comma new paragraph” and wait
   for the next listening cue. Say “thank you for your support full stop”.
4. Say “computer, replace support with help”, then “computer, scratch that”.
   Say “computer, stop dictation” to end the session. Review and save manually.

The two prose segments produce

```text
Dear team,

Thank you for your support.
```

Use **Stop** or Escape in the GTK window, or Ctrl+C in the terminal, for
immediate cancellation. Escape is local to GTK. The phrases “stop listening”,
“cancel” and “stop” also end listening. Speech recognition can miss controls.
A short pause after “computer” helps. A request already delivered to the
editor may finish. Stopping leaves prior writes in place.

## Preview and permissions

- `km dictate` and `km dictate --preview` keep an in-memory draft. Add
  `--show-text` to print it after each edit. Use `--once` for a single turn.
  Without explicit output, the CLI prints status only.
- On Wayland, XWayland or unsupported editors, use GTK preview. Select the
  draft and copy it yourself. **Clear preview** clears the displayed text.
  Stop first to discard the worker's editing history. A new turn replaces the
  display. The application never automatically changes the clipboard.
- `km listen --apply --write` enables spoken entry and one-shot writing
  in Mousepad. It also enables the normal live sound and media controls.
  Add `--apps` for app launches and window control. Writing has its own
  grant. Neither `--apps` nor `--web` grants it. Browser commands retain
  their separate `km listen --apply --web` interface.
- In command mode, say “computer, start dictation”, “start typing”,
  “start dictating” or “write the following”, always with the prefix.
  “Computer, type apples and oranges” and “computer, write hello world”
  append literal text and leave the listener in command mode.

With `km listen --apply --apps --write`, try “computer, open Mousepad and
start dictation”, “computer, open my text editor and type hello world” or
“computer, focus Mousepad and write meeting notes”. These pairs specifically
target Mousepad. A missing grant prevents the first action. A failed second
step leaves the first in place. In separate turns try “computer, open
Mousepad”, “computer, maximize it”, “computer, start dictating there”.
An unambiguous verified window reference lasts up to 45 seconds and expires
on focus loss. Every window action needs a fresh permit. Normal app and
Firefox workflows remain available through the [existing planner](BROWSER_APPS.md).

## Speaking and editing

In continuous mode, speak without a prefix. Only exact session and editing
controls can act. Even “computer open terminal” becomes prose. Start a
segment with “literal” to escape controls and formatting, including
“literal computer stop dictation”. Use `--plain` to disable spoken
formatting for the whole session. Plain mode still recognizes controls.

| Say | Effect |
| --- | --- |
| comma, period, full stop, question mark, exclamation mark, colon, semicolon | Attach punctuation |
| new line, new paragraph | Insert one or two line breaks |
| open quote, close quote, open parentheses, close parentheses | Insert paired symbols individually |
| apostrophe, hyphen, dash | Join words or add a spaced dash |
| capitalize next word, uppercase next word, lowercase next word | Set the case of one word |
| number zero through number twelve | Convert an explicitly requested small number |

Use “computer” before each control below.

| Control | Scope |
| --- | --- |
| pause dictation, resume dictation | Voice pause listens for controls. GTK Pause releases the microphone. |
| stop dictation, finish dictation, cancel dictation | End the listener |
| scratch that, undo that, redo that | Reverse or reapply a verified edit |
| correct that | Speak replacement prose for the last insertion. Continue in dictation mode. |
| delete the last word, delete the last sentence, capitalize the last word | Current dictated range only |
| replace first with second | One unambiguous English phrase in the current range |
| insert a new paragraph | Append two line breaks |
| select the last word, select the last sentence, select the last paragraph | Internal voice selection, without changing the system selection |
| uppercase selection, lowercase selection, replace selected text with hello | Edit the voice selection |
| move to the end | Clear the voice selection. The native caret must already be at the end. |

## Verification and limits

The driver accepts only the Debian Mousepad GTK3 document view. It matches
XRes process ownership to a unique AT-SPI owner, checks the focused window,
document object, role, editable states, caret and selection, and verifies the
session suffix plus a digest of the original prefix. It uses EditableText
and checks Unicode readback after each change. A window focus event pauses
continuous dictation and discards the interrupted segment. Refocus the same
document and explicitly resume. A changed document, caret or control can end
the session. Start over after inspecting the editor. A replacement may
require separate delete and insert calls. AT-SPI has no atomic compare and
swap. Avoid concurrent edits and inspect any failed operation before retrying.

Only append-at-end editing is supported. There is no arbitrary cursor
navigation, native selection editing, pre-existing text deletion or large
replacement confirmation. Large changes are refused. Limits are 12,000
document characters, 8,192 draft bytes, 2,048 bytes per segment, 512
characters removed per edit and 12 undo entries. One-shot editing context
expires after 45 seconds. Sessions end after five minutes or 30 seconds with
`--once`. Prose segments require about 800 ms of silence and must end before
24 seconds. Wait for each listening cue. Audio between turns is discarded.

The command and prose profiles use one verified recognizer at a time.
Switching profiles can take several seconds. Prose uses only session-control
hints. No partial transcript reaches the editor. Speech and draft history
stay local in memory. Terminal output with `--show-text`, user copies,
editor recovery files and desktop accessibility services can expose text.
Use a trusted desktop. Kernmantle never submits, saves or sends the document.

## Isolated validation and integration

Install `xvfb xauth dbus-daemon xfwm4 pulseaudio ffmpeg gir1.2-atspi-2.0`
and the GUI and editor dependencies above. The tests use FFmpeg Flite,
a temporary home, a private session bus, a private Pulse server and a
disposable unsaved document. Run from the source tree after setup.

```sh
cargo build --locked
scripts/dictation-test target/debug/km
KM_TEST_GTK=1 scripts/dictation-test target/debug/km
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
bin=$(cargo test --locked --bin km --no-run --message-format=json | python3 -c 'import json,sys; print(next(m["executable"] for m in map(json.loads,sys.stdin) if m.get("executable") and m["target"]["name"]=="km"))')
scripts/dictation-test target/debug/km "$bin"
```

The first test checks synthetic speech, independent editor readback, spoken
replacement, undo and stop. It prints the recognized synthetic sample and
elapsed time from playback completion through readback. The GTK variant
checks focus loss, resume and cleanup. The Rust variant checks Unicode,
stale content, permissions and contextual workflows. Timing and word errors
vary. A synthetic voice is not a microphone accuracy benchmark.

Integrate after `feature/browser-app-intelligence` at
`4fc4d0c2d2c166f92b85ef5b1a0d6b2280141d51`. Keep the shared AT-SPI
helpers with both drivers. Review the listener, window permits and GTK
pipe together. Repeat the isolated checks and try real speech on the target
Debian desktop before promoting a beta.
