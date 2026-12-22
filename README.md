# <img src="assets/kernmantle.svg" width="44" alt=""> Kernmantle

**Offline voice commands for Debian.** Ask for the time, control volume, pause a
player or open an approved application. The English speech recognizer runs on
your CPU. There is no account, model server, screen capture or background service.

**0.1.0 alpha · Debian 13 amd64.** This is a supervised developer preview.
Only use live mode where accidental audio commands are acceptable.

## Desktop preview

Follow the [Debian build and installation guide](docs/INSTALL.md) for the
desktop package. Launch **Kernmantle** from the application menu or run
`km gui`. Start in preview mode and try **“Computer, what time is it?”**

Voice cancellation can miss “stop listening”. Keep **Stop** or **Esc** handy
in the window, or use **Ctrl+C** in the CLI. Physical microphone and GNOME
Wayland testing are still pending. See the [interface guide](docs/UI.md)
and [integration results](docs/INTEGRATION.md).

## Try the CLI demo

With the CLI development package in the current directory, check the file against
the supplied checksum. You can try it without root or a permanent installation.

```sh
sha256sum -c kernmantle_0.1.0~alpha1_amd64.deb.sha256
dpkg-deb -x kernmantle_0.1.0~alpha1_amd64.deb ./km-preview
./km-preview/usr/bin/km demo
```

The demo decodes three embedded synthetic WAV clips with the real recognizer.
It checks the words, previews the commands and exits. No microphone or
desktop session is needed. If you choose to install the unsigned local build,
inspect it first. The checksum detects corruption, not publisher identity.

```sh
sudo apt install ./kernmantle_0.1.0~alpha1_amd64.deb
km doctor
km listen --once --show-text
```

Wait for **Listening**. Say **“Computer, what time is it?”** and pause.
The default is a preview. The optional `--show-text` prints the transcript
to your terminal, which can retain scrollback.

## Go live

Run as your normal desktop user. Use the default microphone in a quiet room
with PipeWire's PulseAudio compatibility service or a local PulseAudio server.
Try the clock first. Add permissions as needed.

```sh
km listen --apply --once --speak
km listen --apply --apps --speak
```

The second command starts a five-minute session. Wait for **Listening** before
each utterance. Between turns, capture stays open and audio is discarded.
With `--speak`, capture closes for replies. Speak the prefix and command together. A pause of around
520 ms can end the request. **Ctrl+C** interrupts the session. **“Stop
listening”** ends it when the microphone is active and the phrase is recognized.

| Try saying | What happens with `--apply` |
| --- | --- |
| Computer, what time is it? | Report the local time |
| Computer, what day is it? | Report the date |
| Computer, volume up | Raise each output channel by five percentage points, capped at 100% |
| Computer, mute | Mute the default output and verify the result |
| Computer, pause music | Pause a single active MPRIS player |
| Computer, open files | Launch an approved file manager with `--apps` |
| Computer, open calculator and volume down | Request a launch, then lower volume with `--apps` |

`km commands` lists supported phrases. `km wav FILE.wav [--show-text]` previews
one 16 kHz mono signed PCM16 utterance up to 12 seconds. Playback cannot
authorize actions. The word “computer” is a command prefix, **not speaker
authentication**. Nearby people and recordings can issue commands. Preview
mode is the safest way to check recognition. Never use this build as an
emergency stop or for unattended control.

## Build from source

Use Rust 1.85+ and Cargo on Debian 13 amd64. The native recognizer distribution
targets x86_64 GNU/Linux. Python 3 is only used in packaging and live testing.

```sh
sudo apt install cargo rustc build-essential curl ca-certificates bzip2 pkg-config pulseaudio-utils playerctl espeak-ng
./scripts/setup
cargo build --release --locked
./target/release/km demo
./target/release/km doctor
./target/release/km listen --once
```

Setup fetches two pinned archives from GitHub (about 320 MiB combined),
checks SHA-256 and extracts just the required files. Cargo obtains locked crates.
For offline rebuilds retain `.cache/`, `models/` and Cargo's cache.
The runtime never fetches missing files. The model directory can be specified
with `KM_MODEL_DIR`. Model file hashes must match the bundled English model.

### Verify and package

```sh
cargo test --release --locked
./scripts/package
```

The local `.deb` and checksum appear under `dist/`. The optional
`./scripts/smoke` needs Python 3 and the PulseAudio server binaries on an
isolated test system. It creates a private virtual microphone and output.
It does not need access to your physical devices. Avoid replacing a working
PipeWire setup just to install a test server.

## Troubleshooting

- **No audio** — Check `pactl info` and `pactl get-default-source` in the same
  desktop session. Select a microphone instead of a monitor and unmute it.
- **Wrong words** — Try `km listen --once --show-text` and speak the complete
  short phrase. English recognition varies with voice, noise and timing.
- **No player** — `playerctl --list-all` must report exactly one MPRIS player.
- **No speech output** — Check `espeak-ng` and the output volume. Muting
  your speakers also silences spoken replies.
- **Missing app** — `km doctor` shows the supported binaries it found. A launch
  request does not establish that a window appeared.

Read the [architecture](docs/ARCHITECTURE.md), [test evidence](docs/VALIDATION.md)
and [dependency notes](docs/THIRD_PARTY.md). Kernmantle source is licensed
under [Apache-2.0](LICENSE).
