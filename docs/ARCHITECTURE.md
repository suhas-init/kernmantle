# Architecture

Kernmantle is a foreground, single-user Linux application. The Rust binary
owns capture, recognition, policy and execution. The optional GTK3 interface
starts a worker on demand. A separate, opt-in Firefox extension connects to a
native messaging instance of the same executable.

```text
 microphone ──► capture ──► local recognizer ──► final transcript
                                                    │
 typed preview ─────────────────────────────────────┤
                                                    ▼
                                            KERN policy
                                         ╱       │       ╲
                                    reject    preview    permit
                                                           │
                                                     MANTLE execution
                                                    ╱      │       ╲
                                                desktop  browser  editor
```

## Capture and recognition

The [microphone controller](../src/mic.rs) reads mono 16 kHz PCM from a
local PulseAudio-compatible service in 40 ms frames. A per-user socket
prevents competing Kernmantle listeners. Capture and decoding run separately
so the controller can check freshness even when the native decoder is busy.
Queued audio older than 400 ms aborts capture. An adaptive energy gate
retains up to 400 ms of pre-roll. A 520 ms quiet interval ends commands,
extended to 800 ms for prose. A long pause can split an utterance.

The [speech adapter](../src/speech.rs) verifies five model files before
opening a CPU-only sherpa-onnx session. The recognition profile changes
with the mode. Vocabulary hints affect recognition only. A bounded second
pass can recover a stop request from a short utterance. It cannot promote
a rejected command to a desktop action. Only final results reach policy.
[Speech experiments](SPEECH.md) describe the test sets and limitations.

## Authorization and execution

1. [KERN](../src/kern.rs) checks activation, cancellation, session grants
   and the [typed intent](../src/intent/mod.rs). The spoken prefix prevents
   some accidental activations but offers no speaker authentication.
2. [MANTLE](../src/mantle.rs) consumes permits, checks prerequisites before
   executing a plan and rechecks relevant targets at dispatch. Plans have
   at most two steps. An error can leave earlier effects in place.
3. Drivers use fixed programs and arguments, native protocols or verified
   accessibility objects. Inventory labels, desktop file commands, page
   text and dictated prose have no launch authority. Status and feedback
   return to the terminal or GUI. Speech output is optional and local.

## Desktop boundaries

- [X11](DESKTOP.md) uses XRes process identity and EWMH state checks.
  Unknown or ambiguous windows fail closed. Native Wayland window management
  and direct writing are unsupported.
- [Dictation](DICTATION.md) requires independent writing consent. Mousepad
  edits require one focused, verified document with matching contents and
  caret. Only session-created text is eligible for corrections. Preview
  keeps its draft in memory.
- [Firefox](BROWSER_APPS.md) uses native messaging, an extension ID allowlist
  and a local peer check. The temporary extension requests access to a
  particular page via the toolbar. Searches and closures require review.
- [Cross-app transfer](CROSS_APP.md) adds a GTK review, revalidates the
  source selection and hands literal text to the verified editor. It avoids
  simulating global keystrokes or using the system clipboard.
- [GTK](UI.md) persists a small set of preferences. Live grants expire.
  Closing the window requests worker shutdown. Dispatched effects may finish.

## Build trust

[Setup](../scripts/setup) downloads checksum-pinned model and native
archives. Cargo uses the checked-in lockfile. [build.rs](../build.rs)
validates and links the native libraries locally. Packaged builds include
the model so runtime recognition works without a connection. See the
[dependency inventory](THIRD_PARTY.md) and [verification guide](INTEGRATION.md).
