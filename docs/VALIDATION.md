# Early validation results

These measurements cover the initial alpha and subsequent optimization.
For the current build use the [verification guide](INTEGRATION.md).

Test host: Debian 13 x86_64 cloud VM, four CPU quota, Rust 1.85.1,
CPU-only release build. All speech input used here was synthesized locally.
These observations are development checks, not a human accuracy benchmark.

## Reproduce

```sh
./scripts/setup
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked --release
./target/release/km demo
./scripts/smoke
```

The private audio test requires PulseAudio server binaries and utilities,
a normal user account, and Python 3. It starts a separate server with no
physical hardware modules, connects a synthetic input to a virtual microphone,
and checks actual output mute state with pactl. It then issues “stop listening”
through the same path and requires a clean exit. A test that cannot recognize
the command fails. The clock, media and app checks below are separate manual
development checks.

## Observations

- Nine unit and four CLI tests passed. They include malformed requests,
  chain authorization, activation, bounded volume, capture limits, offline
  demo recognition, missing model, invalid flags and refusal of remote audio.
- The demo recognized all three fixed SLT clips. In a separate PulseAudio run,
  “computer volume up” changed a virtual sink from 40% to 45% and the
  inverse command restored 40%. One run at a different input level decoded
  “computer volume of” and the parser refused it.
- The private server test recognized “computer mute”, verified mute and
  exited on “stop listening”. A socket/connect trace of the test process tree
  showed no IPv4 or IPv6 sockets. A separate network syscall trace of the
  preview demo was empty. These checks cover those specific executions.
- A separate Xvfb and D-Bus session observed a Thunar process from “computer
  open files”. The time command responded and the unprefixed live version
  was refused. Play reached a test MPRIS service via playerctl and returned
  Playing. A synthetic pause was misrecognized and rejected. Real media
  applications, all app targets and all media controls remain unverified.
- An optional eSpeak NG reply produced a PulseAudio playback stream. Physical
  speaker quality, microphone input and GNOME Wayland behavior remain untested.

## Performance snapshot

One release demo run under GNU time used 150336 KiB peak RSS. Model
verification and startup took 5084 ms. Decoding whole WAVs after startup
took 342 ms (calculator), 286 ms (volume) and 403 ms (stop). These are
**file processing** times. Live operation includes device latency, a 600 ms
silence interval, finalization and action verification. The 500 ms target for
end of speech to action is not met by this gate. Opening a new capture stream
between turns sometimes added about two seconds on a virtual sink.

One warm, silent ten-second listen sample on a private Pulse server used
141988 KiB for km plus 2912 KiB for parec (summed RSS, shared pages may
overlap). The two processes consumed about 0.5% of a CPU core based on
/proc ticks. No audio-server or launched-app costs are included. A single
SIGINT sample during silence took about 92 ms to exit. This is not a timing
guarantee for voice cancellation or for busy inference.

## Release gates still open

Test actual microphones, background speech, multiple accents and an adversarial
negative corpus. Measure false actions separately from refusals. In exploratory
tests some synthetic voices regularly lost the activation prefix. Even a
small timing shift changed the transcript of a volume command. A failed
recognition can also map to the wrong allowed command. Do not loosen matching
to improve a demo. Benchmark end-of-speech to verified action, report p50 and
p95 per desktop, then evaluate a faster endpoint detector and model loading.
Validate a fresh Debian GNOME Wayland installation, real PipeWire, audio
device changes, player races and packaging before calling this a public beta.

## Phase 2 comparison with 30a0cc5

The figures above describe the original alpha. We profiled the same VM with
a fresh process and a warm file cache. Explicit Zipformer2 selection avoids
the extra encoder load observed during model detection. Checksums remain
mandatory. The final decoder flush now adds 750 ms of synthetic silence.
The live gate requires two loud frames and ends after 520 ms of quiet.

| Single paired observation | Original | Phase 2 |
| --- | ---: | ---: |
| Model ready | 5315 ms | 2518 ms |
| Demo elapsed | 6.34 s | 3.42 s |
| Demo peak RSS | 148848 KiB | 156180 KiB |
| Start of synthetic mute playback to verified mute | 2142 ms | 2063 ms |
| Mute response to next listening prompt | 2030 ms | 78 ms |

Timing used monotonic timestamps around paplay launch, km's result and its
next prompt on a private PulseAudio server. Playback includes the spoken
phrase, leading silence and device buffering. These are exploratory runs
during tuning, not percentiles. Peak RSS increased despite streaming WAV
input in fixed frames. The speech model remains the dominant cost.

Reproduce the optional synthetic regression with FFmpeg including Flite.
The test binary lives under deps, so pass the model directory explicitly.

```sh
KM_MODEL_DIR="$PWD/models/en-20230626" cargo test --release --locked --bin km speech::tests:: -- --ignored --test-threads=1 --nocapture
```

The test compares exact transcripts across 12 commands and four synthetic
voices, separately checking that no mismatch or distractor issues a desktop
permit. It uses the same clips for tuning and regression, not a held-out
human validation set. Keep the prefix and full-clause policy strict.

Exact matches increased from 13/48 to 15/48. Both rejected all 16 negative
clips. The private audio test also verified the same recorder served both
turns, and a separate SIGINT check exited successfully during silence.
