# Linux desktop integration

## Authority and scope

KERN parses complete English clauses, enforces the live `computer` prefix and
issues single-use permits. MANTLE checks **both** steps of a pair before
dispatch, checks cancellation between steps, and reports completed replies,
total and first error. A failed step may already have changed the desktop.
There is no rollback. Device and service state can change after preflight.
Helper calls have a three-second timeout each. A step may need several calls.

Preview remains the default. Live launches require `listen --apply --apps`.
See [application and browser workflows](BROWSER_APPS.md) for supported
pairs and [cross-application commands](CROSS_APP.md) for context and
switching. An application name or window title alone supplies no authority.

* `km apps [--json]` rebuilds a sorted inventory on demand. It follows
  [desktop entry IDs and precedence](https://specifications.freedesktop.org/desktop-entry-spec/latest/),
  including nested IDs, local names, Hidden tombstones and NoDisplay.
  XDG roots precede extra Flatpak and Snap exports. Up to 32 system roots,
  three subdirectory levels, 4096 entries and 64 KiB per file. Overflow
  discards the inventory. This is a metadata subset, not a menu implementation.
  Duplicate names remain distinct by ID. No entry, Exec, alias from disk or
  visible name grants launch authority. Only exact built-in phrases resolve
  to fixed executable priorities in the [application registry](../src/desktop/app_registry.rs). No dictated arguments.
  Installed targets are separate from the inventory. Lookups use filesystem
  metadata on demand. Direct launches report process verification when the executable inode matches. Wrappers report dispatch only. Neither proves window readiness.
* `km status KEY` accepts battery, memory, disk, cpu, uptime, volume or network.
  Uses system batteries in sysfs, MemAvailable, root statvfs, a 60 ms procfs
  sample, uptime, local pactl and non-loopback operational state. Link up
  does not establish internet access. No external connectivity probe.
* `km doctor` retains model and microphone checks. `doctor --desktop` and
  `doctor --json` report desktop evidence alone and work headless.
  Socket availability, current service owners, installed targets and desktop
  hints have distinct meanings. Inactive portals are not started. Advertised
  sensitive interfaces still need permission. No capture request is made.

## Session support

| Session | Available with prerequisites | Restrictions |
| --- | --- | --- |
| Headless | Inventory, local counters, diagnostics, offline demo | No display launch or window commands |
| GNOME, Plasma, Cinnamon, XFCE, wlroots | Local display, approved launches, audio, MPRIS and AT-SPI as exposed | Session hints alone prove no capability. Physical desktops and Wayland were not tested |
| Local X11 with EWMH and XRes 1.2 | Single approved normal window, active state, focus, minimize, maximize, unmaximize | Refuses detected Wayland/XWayland, remote displays, multiple windows and unknown owners |

On X11 try `km window list --app mousepad` and
`km window maximize --app mousepad --apps --apply`. Other verbs are
`restore` (unmaximize), `minimize` and `focus` (also request activation
after minimization). See [supported applications](BROWSER_APPS.md#applications).
The driver uses server-side XRes PID, /proc executable,
EWMH type and state, never titles or client-provided PID. It rechecks
identity and reads back state. Requests are advisory. The driver does not close windows or inject keystrokes.

## Calculator

Run one /usr/bin/mate-calc in basic mode with accessibility active.

```sh
km inspect --app calculator
# Only on a blank display, explicitly authorize the four fixed buttons
km calculate --apps --apply --confirm-two-plus-two
```

These are CLI-only. The inspection permit authorizes zero clicks. The
calculation permit supplies transitions for 2, add, 2, result. The
[AT-SPI2 driver](https://gnome.pages.gitlab.gnome.org/at-spi2-core/)
filters registry roots by unique D-Bus owner, bus PID and executable.
Only the selected app is traversed. It checks frame, panel and button
roles, visibility, enabled state, click action, unique paths and expected
display before dispatch. Only the length of the initial expression is
queried. Subsequent comparisons read at most three expected characters
from the calculator edit bar. No document, clipboard or window text is
printed. Unsupported layouts, dialogs, ambiguous or replaced controls
and disabled buttons fail closed. No generic accessibility browser.

Limits are 64 apps, depth 12, 128 objects per traversal, 64 KiB accepted
message bodies after transport, 500 ms method timeout and six seconds
overall. Cancellation cannot retract an already sent action. Use a trusted
local account, session bus, system binaries and helper PATH. D-Bus and
X11 provide no atomic check-and-act transaction. Avoid concurrent input.

## Build and validation

Use [Debian 13 amd64 and Rust 1.85+](INSTALL.md). The linker groups
the pinned native archives after Rust linker inputs for debug and release.

Optional Debian test/runtime packages include dbus-daemon, at-spi2-core,
xvfb, xauth, python3-gi, gir1.2-gtk-3.0, mate-calc, mousepad, xfwm4,
pulseaudio, pulseaudio-utils and ffmpeg with Flite.

```sh
./scripts/setup
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked --release
./target/release/km demo
./target/release/km doctor --json
./target/release/km apps --json
cargo test --locked --release --bin km measure_local_resolution -- --nocapture
./scripts/desktop-bench
KM_MODEL_DIR="$PWD/models/en-20230626" cargo test --locked --release --bin km synthetic_commands_and_distractors -- --ignored --nocapture
./scripts/smoke
# Pass the exact unit-test executable emitted for this build
bin=$(cargo test --locked --release --bin km --no-run --message-format=json | python3 -c 'import json,sys; print(next(m["executable"] for m in map(json.loads,sys.stdin) if m.get("executable") and m["target"]["name"]=="km"))')
./scripts/desktop-test "$bin"
```

Use the isolation script for GUI tests. Do not run all ignored tests
against a personal session. It creates a temporary home, Xvfb and D-Bus,
runs a GTK fixture and conditionally runs native checks if installed.
The test harness pins the spawned executable and checks its PID. The
production calculator path is fixed. See the [verification guide](INTEGRATION.md)
for the other fixtures.

## Historical performance

Phase 3B warm release measurements on four CPU quota cores, 11-process medians
including startup, were 7.81 ms for 53 desktop entries, 4.04 ms for headless
doctor JSON, 2.82–3.62 ms for non-audio system queries except CPU at
65.90 ms. In-process means over 10,000 iterations were 0.28 µs for parsing
and 0.814 µs for Firefox path lookup. Peak demo RSS was 158676 KiB versus
157648 KiB on the base revision, a single-run comparison, not an idle
measurement. No background daemon or persistent cache.
