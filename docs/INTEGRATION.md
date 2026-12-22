# Kernmantle 0.1 supervised beta candidate

Branch `integration/beta-0.1` starts at main `e4b6d0868ae5c4dfaac0e499714bd2d4deb6dc0b`.
Desktop `5ab38d663d3f5b071d2b2a0dc5f3276b04ff328c` merged first,
then speech `05211260e97cadadae1a20a679cd56690ebc1cd1`.
Checkpoint `9f2f2593ead55e1701dce217295b6c6ef5bdee31` built without merge conflicts.

The GTK3 shell starts the same Rust listener as the CLI. One per-user lock
guards capture. Each listener loads one verified Zipformer model. The
bounded microphone worker, eight-path decoder and stop-only retry come
from Phase 4A. Only final commands reach KERN. Live actions need the prefix,
app launches also need explicit permission, and both steps of a pair must
pass preflight. Capture closes before spoken replies. UI preferences store
no grants or speech. The CLI can display transcripts with explicit --show-text.

Recognition can omit “GNOME”. Files, GNOME Files and Nautilus now name
only /usr/bin/nautilus. “Open file manager” requires exactly one installed
approved manager. Use “open Thunar” or “open Dolphin” for those apps.
No approximate matching or new recognition bias.

## Reproduce on Debian 13 amd64

Use Rust 1.85.1, the prerequisites in [INSTALL.md](INSTALL.md) and
desktop-file-utils. Runtime requires pulseaudio-utils and local PulseAudio
or PipeWire Pulse. The optional GUI uses Python 3.11+, python3-gi and
gir1.2-gtk-3.0. Add espeak-ng for replies and playerctl for media.

```sh
./scripts/setup
cargo fetch --locked --target x86_64-unknown-linux-gnu
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo build --locked
cargo build --release --locked
cargo test --release --locked
target/release/km demo
./scripts/package
./scripts/package --gui
./scripts/desktop-package-test dist/kernmantle_0.1.0~alpha1_amd64.deb
./scripts/desktop-package-test dist/kernmantle_0.1.0~alpha1+desktop1_amd64.deb
```

The unsigned packages retain development version labels. Check the
adjacent checksum and review contents before installing one variant with
`sudo apt install ./dist/kernmantle_0.1.0~alpha1+desktop1_amd64.deb`.
Run `km doctor` and `km gui`. Use preview first.

Run [desktop](DESKTOP.md) and [GUI](UI.md) isolation scripts, smoke and
benchmarks sequentially. For ignored speech tests only, run
`KM_MODEL_DIR="$PWD/models/en-20230626" cargo test --locked --release --bin km speech:: -- --ignored --test-threads=1`.
Do not run the entire ignored suite on a personal desktop.

## Validation on Debian 13 amd64, four CPU quota cores

Code checkpoint `2f9650c` includes the Files resolution and GUI interruption fixes.
Formatting, strict Clippy, debug and release builds passed. Each profile
passed 34 default tests. The offline demo, doctor, desktop diagnostics and
inventory ran locally. Private PulseAudio smoke verified mute and stop
on three consecutive runs. Xvfb verified real MATE Calculator arithmetic,
GTK denial cases and XFWM window state with Mousepad. GUI checks covered
preview isolation, live mute, app denial, a verified 40% to 45% volume
change and eSpeak sink playback with no recorder. Stop, SIGINT and close
released capture in 388, 222 and 229 ms with zero net descriptor growth.
One GUI run reached an accessible window in 559 ms with 43784 KiB idle RSS.

All five ignored tests passed separately. Synthetic speech matched 26/48
development transcripts and rejected 16 distractors. The desktop split
produced 13/18 correct plans (12 exact transcripts), five refusals and
zero wrong actions. The GNOME omission reproduced and resolved to Files.
All eight unsupported requests were refused. Fresh audio produced 10/24
correct plans and no wrong actions. Only 2/4 stop requests matched there.
The offline split does not exercise live stop-only retry. The private X
server logged an XIO message at teardown after GUI checks passed.

Both unsigned packages passed checksum, dependency, permission and
extracted demo checks. Each contained one three-file ONNX model set and
the exact release executable. The GTK script matched source and the menu
entry passed desktop-file-validate. The extracted GUI repeated the private
audio checks including eSpeak and released capture with no descriptor
growth. No autostart or maintainer script was present.

## Limits

Use Stop, Escape or Ctrl+C if recognition misses cancellation. Slow hosts
can still trip freshness checks. Physical microphones, diverse speakers,
GNOME Wayland and real PipeWire need supervised validation. Global Wayland
window control remains unsupported. No human accuracy, release signing,
host installation or public distribution is claimed. Verify the extracted
packages as above and repeat live checks on target hardware before release.
