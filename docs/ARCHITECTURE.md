# Architecture decisions · 0.1

Kernmantle is a foreground, single-user Linux process. Its job is to translate a
small vocabulary of spoken English into bounded desktop actions with feedback.
This is the first implementation of the Linux Master Blueprint v2.0, sections
6–8 and 12. The PDF's budgets and planned features remain proposals.

```text
             private per-user Pulse socket
                         │
            parec → 40 ms PCM frames → energy gate
                         │
                  streaming Zipformer        demo / WAV
                         │                        │
                  final utterance         final utterance
                         │                        │
                     KERN policy ←──────── preview only
                         │
                stop / reject / preview / typed permits
                                                │
                                         Mantle adapters
                                ┌────────┬──────┴───────┬────────┐
                              clock    pactl        playerctl   app
                                └────────┴──────┬───────┴────────┘
                                    result / verification
                                           │
                                 terminal + optional speech
```

## 1. Capture and recognition

`mic.rs` runs a bounded foreground session. Recording starts only with
`km listen`. We check the default Pulse source, reject obvious playback
monitors and muted sources, and request little-endian mono 16 kHz PCM via
`parec`. PipeWire users need pipewire-pulse. The controller is display-server
independent. No direct evdev, compositor key injection or screen permissions.

One reader thread sends 640-sample frames to a queue of 12. Data over 400 ms
old in the queue ends the session. The gate keeps six previous frames (240 ms),
requires two consecutive frames above RMS 0.006 and finishes after 13 quiet frames (520 ms). Reaching
12 seconds of continuous input rejects the utterance. The energy gate is a
CPU optimization that can fail in loud rooms. A long pause can split an
utterance. No partial decoder hypotheses are actionable. On disconnect we
discard unfinished speech. For repeated commands the same recorder stays open.
The reader discards frames during dispatch. The next turn skips queued data
and reads begun before resuming, and uses fresh gate and decoder state.
Spoken replies and one-shot sessions still close capture before dispatch.
The command prefix and authorization rules apply independently on every turn.

`speech.rs` verifies the model, vocabulary and token checksums before loading
the native runtime. It uses a single CPU inference thread, modified beam
search, four active paths and a small command vocabulary bias. It pads the
end of the stream with synthetic silence to flush lookahead. The model lives
for one session. The default five-minute expiry bounds idle residency.
The prefix is decoded from audio. It does not keep audio away from the model.

We compared a smaller Zipformer, a NeMo CTC export and the 2023-06-26
Zipformer on the same synthetic command set. The smaller model often missed
the prefix. NeMo used more decode time in these trials. The chosen export
keeps int8 encoder and joiner weights and a floating-point decoder, around
69 MiB on disk. This choice is provisional pending human recordings. The
[upstream streaming API](https://docs.rs/sherpa-onnx/1.13.4/sherpa_onnx/online_asr/index.html)
and [model releases](https://github.com/k2-fsa/sherpa-onnx/releases/tag/asr-models)
define the interface. The official Vosk model server was inaccessible from
this environment. We did not benchmark Vosk.

## 2. Authority and failure handling

`kern.rs` owns the private `Permit(Action)` constructor. An enum is the entire
interface to execution. Parsing normalizes ASCII case and spaces, accepts only
full phrases and permits up to two different action kinds, in order. There is
no fallback to fuzzy execution, an LLM or shell. The entire plan must pass
policy before the first permit is issued. Permits are consumed once.

| Input | Allowed effects |
| --- | --- |
| Demo, WAV, ordinary listen | Preview or exit |
| Live with the prefix “computer” | Clock, date, output volume, single-player media controls |
| Live with prefix and `--apps` | Also launch a known executable with no dictated arguments |
| Stop, cancel, stop listening | End the listening session without a prefix |
| Unknown, unsupported or disallowed | Refuse the request |

An invalid second clause blocks both actions. A runtime failure stops later
steps but cannot roll back a completed step. Ctrl+C and SIGTERM request
cancellation during listening and between actions. Native inference, a launch
already dispatched and external applications may outlive a cancellation
request. Voice cancellation is available while listening, never a guaranteed
emergency interrupt.

The permit is a Rust API boundary within one process. It does not protect
against a compromised native library, local account or executable. The
runtime trusts system apps, the user's PATH, audio server and session bus.
Use a trusted unprivileged session. Anyone within earshot, including audio
played by the computer, could trigger an allowed command. Muting, unmuting
and launching a terminal or browser can be disruptive. Use preview first.

## 3. Desktop adapters and verification

`mantle.rs` resolves approved app paths in /usr/bin. It never takes a file,
URL, terminal command or desktop-entry argument from audio. Desktop launch
only reports dispatch and catches early process failures. Playback goes
through [MPRIS](https://specifications.freedesktop.org/mpris/latest/Player_Interface.html)
via playerctl. Multiple players are ambiguous and rejected. Play and pause
read back state, while next and previous only acknowledge dispatch.
[PulseAudio controls](https://manpages.debian.org/trixie/pulseaudio-utils/pactl.1.en.html)
pin the default output name, clamp each volume channel to 0–100% and read
back the result. Amplified outputs above 100% cannot be adjusted by this
preview. Mute is independent. The clock is read locally. Optional speech
uses eSpeak NG with fixed response strings and generated time or volume.
Helpers have bounded waits. Failure to verify is reported, never retried as
a second action.

## 4. Privacy and configuration

There is no account, telemetry, database, transcript file, online inference
or persistent configuration. Runtime authority comes from invocation flags
and resets on exit. See `km help`. `KM_MODEL_DIR` overrides the model location,
not the accepted hashes. Audio uses a Unix Pulse socket. There is no network
sandbox. Desktop services, launched apps and existing media players have
their own policies and may access the network. OS swap, crash dumps, system
logs and terminal scrollback are outside Kernmantle's control. Command labels
are printed for feedback. `--show-text` additionally discloses transcripts.

Download and inference are separate phases. Cargo's links override suppresses
the sys crate's implicit native download on the supported target. The setup
script verifies the native ASR-only archive and model archive. `build.rs`
links those local libraries, avoiding an embedded speech synthesis runtime.
Use the repository root for builds so Cargo reads .cargo/config.toml.

## 5. What the research changed

| Report | Design response |
| --- | --- |
| [Freefall #2392](https://github.com/walidboulanouar/freefall/issues/2392) and [#2417](https://github.com/walidboulanouar/freefall/issues/2417) | No global shortcut dependency, GUI drive mode or cursor control |
| [Jiwa #18](https://github.com/AryaBandhu/jiwa/issues/18) and [Line #2](https://github.com/PHANTOMTONYT/line/issues/2) | Doctor reports missing prerequisites. The package includes the model and needs no Python runtime |
| [Handy #2610](https://github.com/cjpais/Handy/issues/2610) | No webview, always-on UI or idle daemon |
| [Handy #2710](https://github.com/cjpais/Handy/issues/2710) | Delay dictation until the destination can be verified |
| [Jiwa #2](https://github.com/AryaBandhu/jiwa/issues/2) | Keep screen content out of the command channel and refuse free-form actions |

These reports motivated tests and design choices. They are not estimates of
defect frequency. Future AT-SPI operations require target identity, verified
postconditions and cancellation tests. General dictation, file operations,
cloud services, arbitrary shell commands, continuous background control,
automatic startup, undo and privileged Linux access are out of scope here.
