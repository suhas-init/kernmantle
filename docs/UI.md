# Kernmantle desktop

From source, run `cargo build --release --locked` and `target/release/km gui`.
Installed desktop builds also appear as Kernmantle in the applications menu.

1. Check the model and default microphone indicators. No recording starts
   during these checks. Source availability does not guarantee capture.
2. Choose **Listen in preview**. Wait for **Listening**, then say “Computer,
   what time is it?” Preview displays the recognized command without acting.
3. To allow one live turn, open **Settings**, select **Apply the next command**
   and return with **Back**. App launches require a separate selection.
   Choose **Listen live once**. Anyone in earshot could trigger an action.
4. Use **Stop**, Escape or close the window. A dispatched action may finish.
   “Stop listening” can be missed during capture. Use the controls above if
   listening continues. After each turn preview returns.

The optional GTK3 shell uses the distribution's PyGObject bindings. This
avoids GTK4 development dependencies and keeps the Rust CLI standalone.
GIO consumes events asynchronously. A single Rust worker loads the model
on demand, listens for up to 30 seconds and closes capture before execution
and optional speech. A per-UID Linux abstract socket excludes other km
listeners. The parent pipe cancels on disconnect. Stop sends SIGTERM with
a 1.2-second worker exit fallback. No session survives by design.

See [dictation](DICTATION.md) for starting a draft or granting Mousepad writing
access and [Firefox setup](BROWSER_APPS.md#firefox-setup) for browser permissions.

Settings use $XDG_CONFIG_HOME/kernmantle/config.toml or
~/.config/kernmantle/config.toml. Version 1 contains only spoken_feedback
(default false) and show_guide (default true). Save replaces a private 0600
file atomically. Invalid data falls back to defaults. Restore defaults also
clears one-turn permissions. CLI flags are independent. No audio, command
history, model paths or permission grants are stored.

## Isolated checks

Install Xvfb, xauth, dbus-daemon, at-spi2-core, gir1.2-atspi-2.0, pulseaudio
and the desktop runtime packages in INSTALL.md. Run as a normal user.

```sh
scripts/desktop-ui-test
scripts/desktop-package-test dist/kernmantle_0.2.0~beta.1+desktop1_amd64.deb
```

The harness starts private Xvfb, D-Bus and virtual audio. It launches the
real GUI command, then exercises GTK controls directly with synthetic clips.
It checks safe defaults, malformed config, missing input and model, preview,
live mute, app denial, exclusive listening, stop, close and descriptor count.
It reports timings and Linux process memory. No personal desktop is used.
