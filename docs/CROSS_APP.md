# Cross-application commands

This integration combines dictation `85c16362fc76d12e9b127b1744389570a8f4c80f`
with the Firefox semantic bridge `21af2df5b6f459b0fdf14aad2eacdbb884761670`
on `integration/intelligence-0.2`. The common base is
`4fc4d0c2d2c166f92b85ef5b1a0d6b2280141d51`. Use the host, extension and
GTK files from the same checkout. Reload the temporary extension after
updating. The older feedback-only protocol cannot authorize transfers.

## Try a transfer

Follow [Firefox setup](BROWSER_APPS.md#firefox-setup) and the
[Mousepad prerequisites](DICTATION.md). The review dialog requires
`python3-gi` and `gir1.2-gtk-3.0` even for the CLI. Use one normal,
non-private Firefox window. Open one Mousepad window with a single writable
document, no selection and the caret at the end. Try a blank document first.

1. On an ordinary HTML page click the Kernmantle toolbar button. Select text
   inside a short, fully visible paragraph consisting of one plain text node.
2. Run the following command and refocus Firefox within three seconds.

   ```sh
   km transfer --apply --web --write "computer copy the selected text to Mousepad"
   ```

3. Inspect the plain text in the GTK dialog. **Cancel** is the default.
   Choose **Append to Mousepad** to authorize exactly this excerpt.
4. Within eight seconds, focus the same Mousepad document, keeping its
   caret at the end. Switching with the desktop window switcher avoids
   moving the caret. Wait for verified insertion before editing or saving.

For voice use `km listen --apply --web --write`. Wait for **Listening**,
then say the prefix “computer” and one phrase from the table in command mode.
In continuous dictation the phrases remain prose.

| Phrase | Requested source |
| --- | --- |
| Copy the selected text to Mousepad · Add this to my notes | Explicit Firefox selection |
| Take this paragraph into my notes · Put this paragraph in my text editor | Sole eligible visible paragraph |
| Add the page title to my notes | Filtered page title |

`km preview "computer add this to my notes"` parses without reading the
desktop. Live extraction needs `--apply --web` and Firefox's active-tab
grant. Omit `--write` to review locally. A missing or ambiguous editor
also leaves only a local preview. Manual handoff needs no `--apps` grant.
No clipboard, keystroke, file save, form submission or page-supplied
instruction participates in insertion. The append is literal, without
added punctuation or separators. Dictated segments already belong to the
current note. “Add this” never guesses between speech and page text.

The extension distinguishes eligible data from error feedback. It checks
the active tab, document nonce and navigation generation before re-reading
the requested source. The worker compares both the reference and text,
then verifies the reserved Mousepad process, window, accessibility object,
document digest, selection, caret and focus before writing. The GTK review
expires after 25 seconds. The whole transfer has a 35-second budget after
extraction. Selection and paragraph limits are 220 characters, titles 100.
The browser filters sensitive patterns, editable fields, hidden content
and ambiguous paragraphs. Filtering cannot identify every secret. Review
the exact excerpt. The browser and editor have no shared atomic transaction.
Cancel before dispatch with Ctrl+C. Inspect the document after any uncertain
result. There is no automatic retry or rollback.

## Native context and switching

Run `km listen --apply --apps` and focus the target. Prefix each phrase with
“computer”. The window grant enables inspection, switching and launches.
Browser inspection still requires its separate web grant.

- “Which application am I using?” and “What is currently focused?” report
  verified application or supported focused control information.
- “What can I do here?”, “show available controls”, “list the buttons” and
  “show available menus” inspect the focused GTK application. Mousepad,
  Thunar, MATE Calculator and Gedit are eligible. Only Mousepad was checked
  for control enumeration in this environment. Names use a fixed English
  vocabulary. The walker stops at 100 objects, eight levels, ten results
  or a 1.8-second accessibility timeout. It never requests field values,
  document text or window titles. Native numbers index one response and
  cannot activate controls. Firefox overlays retain their own behavior.
- “Show open applications”, “switch to the next supported window”, “switch
  back”, “go back to the previous application”, “return to Firefox” and
  “return to my notes” use local X11 window ownership. The supported order
  is Mousepad, Firefox, Thunar, MATE Calculator, Gedit, GNOME Calculator,
  Galculator. Missing or ambiguous targets are skipped. Back uses up to
  five verified references observed during requests, expiring after 90
  seconds. It cannot reconstruct the desktop's prior history.

## Notes and readback

Use `km notes --speak --show-text` for an ephemeral local note on any
supported audio session, including Wayland. Omit `--show-text` for private
terminal output. Use `km listen --apply --write --speak` for Mousepad.
The switch `--speak` enables requested local readback with `espeak-ng`.
No app grant is needed for reading the current session's draft.

- “Computer, start a new note” begins dictation in the focused editor.
  In ongoing dictation it starts a paragraph. No file is created. “Computer,
  finish my note” returns to command mode in the writing listener and
  ends a standalone note. “Computer, continue my note” resumes the current
  in-memory note. Command-mode editing context lasts 45 seconds.
- “Read what I just wrote”, “read the last sentence”, “read my last
  paragraph” and “repeat that” use only session-created content, with a
  320-character limit. Existing editor and transferred text are excluded.
  Capture closes before playback and a fresh stream primes afterward.
  Speech goes to the local helper on stdin. Long speech can time out after
  ten seconds. “Stop reading” stops when listening. During playback use
  Ctrl+C. Simultaneous spoken interruption is unsupported.
- Add `--apps` for “open Mousepad and start a new note”, “switch to
  Mousepad and continue dictation” or, from command mode, “read my last
  sentence and return to Firefox”. The last pair requires a verified
  Firefox window before playback. The switch to Mousepad starts a fresh
  editing range. `--apply --apps --web` enables “open Firefox and show
  available links” when the current page already has the toolbar grant.

Sessions and drafts remain in memory. The explicit `--show-text` switch
can expose a draft in terminal scrollback. No interaction log or background
monitor is installed. Ordinary editor recovery, accessibility and desktop
services remain outside Kernmantle's privacy boundary.

## Isolated reproduction

Use Debian amd64, [source setup](INTEGRATION.md), Firefox ESR, Node,
Mousepad, GTK3, AT-SPI, `gir1.2-atspi-2.0`, XFWM4, Xvfb, xauth, dbus-daemon,
PulseAudio, pulseaudio-utils and FFmpeg with Flite. Install Thunar and
espeak-ng to include switching and playback checks.

```sh
./scripts/setup
cargo build --locked
node tests/browser.js
scripts/cross-app-test target/debug/km
cargo test --locked
bin=$(cargo test --locked --bin km --no-run --message-format=json | python3 -c 'import json,sys; print(next(m["executable"] for m in map(json.loads,sys.stdin) if m.get("executable") and m["target"]["name"]=="km"))')
scripts/dictation-test target/debug/km "$bin"
```

The cross-app script starts a temporary Firefox profile, local HTTP
fixture, private X server, D-Bus, audio service and disposable Mousepad.
Test-only Marionette obtains the toolbar grant and selects the phrase
“computer open terminal”. The test operates the review dialog through
AT-SPI, checks cancellation and stale selection, compares actual text in
Mousepad, then minimizes it and verifies Firefox focus. The product uses
neither a debugger port nor automatic confirmation. A working Firefox
process sandbox is required. Before release, validate physical speech,
other GTK builds, signed extension installation and representative focus
handoffs on a real Debian desktop.
