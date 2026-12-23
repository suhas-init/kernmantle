# Browser and application control

Use the Debian 13 amd64 setup in [INTEGRATION.md](INTEGRATION.md) and
[SPEECH.md](SPEECH.md). Run the following from the checkout with the release
binary on PATH. The extension and host registration are optional.

```sh
km apps
km preview "Computer, could you open Firefox for me?"
km preview "Computer, switch to the second tab."
km listen --once
km listen --once --apply --apps
km listen --once --apply --web
km listen --once --apply --web --search
```

Preview has no desktop effects. For a live request say **Computer** first.
Say **stop listening**, **cancel** or **stop** during listening. Use Ctrl+C
or the GTK stop control during execution. A dispatched operation can finish.
The GTK settings in `km gui` grant permissions for one command. In the CLI
omit `--once` for a session lasting up to five minutes. Wait for the next
listening prompt before speaking again. Enable `--show-text` only for local
diagnostics in a private terminal.

## Applications

Use `--apply --apps` for launches and window changes. Try these phrases
after the activation word.

- “List available applications” reads the local approved list.
- “Launch my browser” selects Firefox. “Open Visual Studio Code”,
  “bring up the calculator” and “open LibreOffice Writer” select fixed
  system launchers.
- “Open notepad” requires exactly one of GNOME Text Editor, Gedit, Kate
  and Mousepad. If several are installed, say the specific name.
- “Switch to Firefox”, “focus Mousepad”, “minimize Kate”, “maximize
  Mousepad” and “restore Mousepad” require local X11, XRes 1.2, an EWMH
  window manager and one matching normal window. Restore clears maximization.
  Focus can surface a minimized window. Shared Office processes, mismatched
  wrappers, dialogs and native Wayland window management are unsupported.
- “Open a new Firefox window” uses an explicit app switch. Chromium,
  Chrome, Brave, VS Code, VSCodium, Gedit and Files also have new-window
  switches. A launch receipt identifies the process or handoff only.
  Check for the window before retrying.

`km apps --json` separates approved targets from XDG inventory. Desktop
entry names and Exec lines grant no authority. Only system launchers from
`src/desktop/app_registry.rs` and fixed arguments are eligible. A missing
system path, ambiguous alias or a Flatpak-only install may prevent launch.
Apps can contact their own services on startup.

## Firefox setup

Use a native Linux Firefox or Firefox ESR 128+ installation, Python 3 for
registration, and the same km executable for the host, CLI and GTK.

1. Run `scripts/browser-install "$PWD/target/release/km"`. This creates
   `~/.mozilla/native-messaging-hosts/org.kernmantle.browser.json` for
   `browser@kernmantle.local`. Review an existing conflicting manifest
   manually. The installer refuses to overwrite it.
2. In Firefox open `about:debugging#/runtime/this-firefox`, choose **Load
   Temporary Add-on** and select `browser/firefox/manifest.json`. Pin the
   Kernmantle button. This development install expires on restart. Persistent
   distribution requires a signed extension with the same ID. No signed XPI
   is provided here.
3. Enable it in one profile only and keep one normal non-private browser
   window. Check with `km browser --apply --web new` to open a blank tab.
   An **!** badge means the host disconnected. Check registration, click
   the button to reconnect, or reload the extension after replacing km.
   Sandboxed Firefox packages may lack native-host access.
4. Remove the temporary extension and its registration file to uninstall.

Firefox owns the native host lifetime. The registry restricts its extension
ID. Local Linux peers must have the same UID and km executable inode.
The browser verifies the tab and window before committing a request and
checks the outcome where observable. No global keystrokes, accessibility
tree guesses or debugging port are needed. Firefox tab control can operate
without X11 focus. Wayland behavior has not been tested.

## Browser commands

Use `--apply --web`. In a running connected Firefox profile try the following.

| Intent | Say after “Computer” |
| --- | --- |
| Approved site in a fresh tab | Open GitHub · visit Wikipedia · open YouTube in Firefox |
| Tab selection | New tab · go to the previous tab · next tab · switch to the second tab |
| Navigation | Take me back · go forward · reload the page |
| Magnification | Zoom in · zoom out · reset zoom |
| Page movement | Scroll down a bit · scroll down two pages · page up · jump to the bottom · go to the top |
| Find | Find the word installation on this page |
| Search | Search the web for Rust programming tutorials |
| Close | Close this tab |

Tab numbers range from one to ten, scrolling from one to five pages.
For movement and find, click the extension button on the intended page
first. Firefox grants temporary activeTab access for bundled top-frame
code. Restricted pages, embedded frames and custom scroll containers can
refuse or fail. No page content is processed as commands. Reload, back and
forward report browser acceptance. Page loads and history movement are
not guaranteed.

For **search**, enable the additional `--search` grant and click the **?**
toolbar button within 20 seconds. Check the exact normalized words before
confirming. Only then does Firefox open a DuckDuckGo query. **Close** also
requires toolbar confirmation. Pinned and last visible tabs are refused.
Respond to Firefox's own unsaved-work dialogs yourself. Window closure and
history-based reopening are unsupported. Use Firefox's Reopen Closed Tab
manually. A target change, denial or timeout stops the request.

## Screen-aware navigation

Use a regular HTML page in the one connected Firefox window. Click the
Kernmantle toolbar button on that tab, dismiss the popup, then use
`km listen --apply --web`. Add `--speak` for local eSpeak NG feedback.
In GTK enable browser control for each live turn and optionally enable
spoken feedback. Try `km preview "Computer, open number five"` to check
the interpretation without accessing Firefox.

| Goal | Say after “Computer” |
| --- | --- |
| Inspect | What can I click? · Show available links · Show page headings · Show navigation options · What page am I on? |
| Number the viewport | Show numbers · Show clickable elements · Refresh numbers · Hide numbers |
| Choose a badge | Open number five · Click number twelve |
| Follow by name | Open the documentation · Follow the installation link |
| Move through text | Go to the downloads section · Scroll to system requirements · Next heading · Previous heading · Return to previous reading position |
| Read | Read this paragraph · Read the selected text · Read the headings · Read the page title |

For typed checks use `km browser --apply --web` followed by `links`,
`numbers`, `select 5`, `hide`, `follow installation`, `section downloads`
or `locate "system requirements"`. These operations use the same permits.

### What a number can do

Numbers identify at most 20 eligible controls in the current viewport.
Overcrowded targets may be omitted. The red and white badges expire after
30 seconds. Escape in the page, cancellation, scrolling, resizing, changing
tabs, navigation and DOM mutations clear them. Ask for fresh numbers after
a change. Frequently updating pages may invalidate them immediately.

Only an ordinary link pointing to an existing heading or landmark in the
same document can be followed. Selection scrolls to the destination without
invoking page click handlers. Buttons, external URLs, downloads and scripts
require manual interaction. Use the separate approved-site commands for
web navigation. Page labels and badges are untrusted visual information.

“Follow” considers visible links. Section and scroll commands can locate
rendered headings and landmarks below the fold. Matching uses normalized
words from text and accessible names. Ambiguous visible matches get
numbered choices. Give a more specific name for off-screen duplicates.
A scroll command moves to the matched element itself. A previous vertical
position can be restored once within a minute on the same page.

### Privacy and limits

The extension injects fixed top-frame code under activeTab. No additional
permissions, screenshots or continuous scanning are used. Inspection
visits up to 6,000 elements and 200 eligible entries, returning up to five
short labels. Frames, private windows and privileged pages are excluded.
The extension keeps document-local references only while badges are live.
Only bounded, single-line feedback crosses to km. It is displayed locally
and never enters the parser. Avoid redirecting output to persistent logs.

For reading, use a single fully visible plain-text paragraph or select a
portion of one. Inline markup, fields, editable areas, forms, long text,
numbers in paragraphs and common secret patterns are excluded. The filter
cannot recognize every private phrase. Only request reading on pages you
trust. Without spoken feedback the result is visual. Speech uses local
standard input with microphone capture stopped. Interrupt playback with
Ctrl+C or GTK Stop. “Stop reading” ends a listening turn. Voice interruption
during speech, reading continuation and find-next history are unsupported.

## Sites and privacy

Speech decoding and parsing stay local. Standard use records no transcript
or audio log. The extension requests only nativeMessaging and activeTab.
Firefox receives the local operation and its necessary argument. Websites
and searches use the browser's network, cookies and normal history settings.
No audio or desktop content is sent to a search service. Review configured
destinations as you would bookmarks.

Built-ins cover GitHub, GitLab, YouTube, Wikipedia, Stack Overflow, Reddit,
Gmail, Google, DuckDuckGo, Debian documentation, Rust documentation and
crates.io. To add “open site team wiki”, place this object in
`$XDG_CONFIG_HOME/kernmantle/sites.json` (default `~/.config/kernmantle/sites.json`).

```json
{"team wiki":"https://docs.example.org/team/"}
```

Use lowercase English alias words and HTTPS DNS names with simple paths.
Keep URLs within 120 ASCII bytes and the file within 16 KiB. Credentials,
IP literals, explicit ports, queries, fragments and arbitrary spoken URLs
are refused. “Open GitHub in Chromium” (also Chrome or Brave) requires
both `--apps` and `--web` and requests a browser launch with the approved
URL. Chromium-family tab state and other controls are unsupported.

## Workflows and integration

With the required grants try “open the calculator and maximize it”,
“open my text editor and focus it”, “open Firefox and go to GitHub” or
“switch to Firefox and open a new tab”. The latter two require both
`--apps` and `--web`. An attached Firefox window can be surfaced directly.
Cold launch needs the registration and an extension that loads at startup.
Readiness is bounded to four seconds for the bridge and about two seconds
for X11. A later failure leaves earlier effects in place and reports progress.

Agent 2 should extend `intent::plan` with typed actions, preserving
`kern::decide` as the activation and authorization boundary. Route single-use
permits through `mantle::plan`. Check every step before dispatch and
recheck actual targets at execution. Keep free text out of executable names,
arguments, general browser messages and UI logs.

For Agent B, keep browser parsing in `src/intent/browser.rs` and page
capabilities in `desktop::browser::Page`. Preserve the browser CLI allowlist,
web-only cancellation cleanup, and `mantle::speak` standard-input transport
when merging the shared files. Keep page replies out of dictation,
contextual history and follow-up commands. Reserve “read the selected text”
for the explicitly granted Firefox context.

Run `cargo test --locked --release` and `node tests/browser.js` for the
Rust suite and simulated extension guard cases. `scripts/browser-smoke`
uses the release binary, local models, Firefox ESR (or set `FIREFOX`),
FFmpeg with Flite, PulseAudio and its utilities. Run as a regular user
with no other bridge. It creates a disposable profile, loopback fixture,
test-only Marionette session and private virtual microphone. The isolated
test uses Firefox's system-access driver flag solely for clicking its
toolbar button in browser chrome. The installed extension and km never
enable that flag. Firefox versions with different toolbar IDs may require
a fixture update.

### Beta verification

The Phase 5A.2 Firefox ESR test refused access before the toolbar grant.
Synthetic “computer show numbers” through private PulseAudio and offline
speech recognition displayed five badges. Typed checks covered local
fragment navigation, changed links, Escape, duplicate labels, heading
jumps, previous position, paragraph and selection extraction, and
verification-code filtering. Local speech playback was not exercised.

In an isolated Firefox ESR 153.5.1 profile, synthetic “computer go back”
passed through live PulseAudio capture and the existing offline recognizer.
The fixture verified the previous page title. Typed controls also opened a
second tab, selected the previous tab and changed and reset zoom. Two
synthetic new-tab variants were misrecognized as “opened a new tab” and
“and new tab” and refused. Use preview to check recognition on your device.

The extension guard tests cover changed targets, private and multiple
windows, search encoding, confirmation, abort and replay with simulated
browser APIs. Actual external navigation, search, closure prompts,
Chromium, GTK interaction and app window behavior still need desktop
verification. The four-phrase release sample averaged 4.52 microseconds per
preview over 4,000 iterations. A separate offline WAV preview peaked at
160,712 KiB RSS including model loading on the test host.
