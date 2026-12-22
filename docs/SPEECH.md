# Speech engineering · Phase 3A

Use the existing Rust 1.85+ build, `./scripts/setup` and Debian amd64 CPU
runtime. No dependency, packaging, CLI or KERN changes. Keep the five
SHA-256 checks and the release pins in setup. See [third-party notes](THIRD_PARTY.md)
for provenance. The local model README declares Apache-2.0.

## Changes

Keep sherpa-onnx 1.13.4 and the streaming English 2023-06-26 Zipformer2
(int8 encoder and joiner, float decoder). This preserves the existing
memory footprint and streaming interface. Earlier smaller and CTC candidates
had prefix or latency problems (see ARCHITECTURE.md). No other model was
benchmarked here. Input stays 16 kHz mono PCM16 divided by 32768, with
80-bin features. Pulse handles device resampling. WAVs at other rates fail.
Avoid automatic gain that also boosts noise.

The [upstream decoder](https://github.com/k2-fsa/sherpa-onnx/blob/v1.13.4/sherpa-onnx/csrc/online-transducer-modified-beam-search-decoder.cc)
prunes candidates before contextual scoring. With four paths many hypotheses
lost the prefix or inserted endings like “opened files”. Eight paths and
score 4 give the existing BPE context graph more complete command phrases.
Keep COMPUTER separate, include negations and conjunctions and allow
out-of-vocabulary output. Only final text goes to unchanged KERN. The Rust
result has no calibrated confidence. Do not infer one from word matches.

The encoder consumes 32 feature frames with 13 additional context frames.
A 480 ms synthetic flush trial lost “and” from “computer mute and”. Biasing
entire prefixed requests also produced “computer open files” from a negation
in that trial. Reject those configurations despite up to 30/48 exact.
Retain the 750 ms flush, 520 ms real pause and a fresh stream per turn.

The 40 ms gate measures AC energy and lag-one correlation for two-frame
onset. A bounded idle noise estimate sets start and release thresholds.
Pre-roll includes six preceding frames plus the first candidate. No speech
frames are filtered out mid-turn. Severe clipping, stale input, overrun and
disconnect abort capture. Restart listening after a failure. Trying to
recover by joining fragments could drop a negation.

## Reproduce from the repository root

Run on an otherwise idle machine. FFmpeg with Flite and Python 3 are
development tools. The last two checks require a regular user with
PulseAudio server, modules and utilities, plus ps for timing.

```sh
cargo build --release --locked
export KM_MODEL_DIR="$PWD/models/en-20230626"
cargo test --release --locked --bin km -- --ignored --nocapture
./target/release/km demo
scripts/speech-bench dev
scripts/speech-bench negative
scripts/speech-bench held
scripts/smoke
scripts/speech-mic
```

Compare with the benchmark-only revision bd8bf11 on e4b6d08. The harness
streams locally synthesized PCM in 640-sample blocks without the microphone
gate. It scores reference and decoded text with KERN in live mode with apps
enabled, consuming permits as labels only. Wrong decisions and false actions
fail the run. Use --verbose for synthetic transcripts. WER is total word
edit distance over reference words. RTF is warmed decode wall time divided
by input duration including padding. Nearest-rank latencies include refusals.
Flush measures last input to final result without playback or endpoint wait.

Development repeats 12 requests across AWB, Kal, RMS and SLT with 240 ms
leading and 600 ms trailing padding. Negatives use 16 bare phrases per voice
including negation, missing or repeated activation and incomplete or extra
clauses. Held-out audio uses 17 different requests per condition (Kal16
with 113 ms delay, AWB at 1.08× with 37 ms delay, SLT at 15% gain with
309 ms delay). Voices overlap. Holdout is by utterance and rendering, not
speaker. No human recordings, accent scores or independence assumptions.

## Results on Debian 13 amd64, Rust 1.85.1

One pass per corpus. Exact matches and correct decisions coincided.
A refusal means KERN rejected the text. No desktop execution during scoring.

| Metric | e4b6d08 | Phase 3A |
| --- | ---: | ---: |
| Development correct | 15/48 | 26/48 |
| Development WER | 54.5% | 38.6% |
| Development prefix / cancellation | 22/44 · 3/4 | 26/44 · 3/4 |
| Development refusals | 33/48 | 22/48 |
| Held-out correct including stops | 8/51 | 15/51 |
| Held-out actions excluding stops | 6/45 | 12/45 |
| Held-out WER | 65.5% | 48.2% |
| Held-out prefix / cancellation | 19/45 · 2/6 | 29/45 · 3/6 |
| Held-out refusals | 43/51 | 36/51 |
| Wrong decisions across positives | 0/99 | 0/99 |
| Negative permits | 0/64 | 0/64 |
| Negative WER | 54.7% | 46.1% |
| Held-out decode p50 / p95 (ms) | 668 / 1479 | 424 / 1266 |
| Held-out flush p50 / p95 (ms) | 219 / 577 | 121 / 390 |
| Held-out RTF / process CPU seconds including load | 0.399 / 46.93 | 0.262 / 31.36 |
| Development RTF / process CPU seconds including load | 0.267 / 40.83 | 0.310 / 49.67 |

Timing varied greatly with VM load. Some corpus runs overlapped other
jobs. Do not attribute timing differences to a decoder speedup. The live
path now credits contiguous digital zero frames already decoded toward
the 750 ms flush, saving up to 520 ms of synthetic input. Even a one-LSB
sample resets this credit. The corpus path always supplies full padding.

Two alternating fresh-process demos per build (OS caches uncontrolled)
loaded in 4922/4560 ms before and 6106/6898 ms after. Peak demo RSS was
157808/157652 versus 157832/158588 KiB. These are process starts, not
disk-cold measurements. The same engine handles warm turns. No evidence of
a startup or memory win. Native model initialization remains expensive.

On the private Pulse server one complete timed run per version gave:

| Observation | Baseline | Phase 3A |
| --- | ---: | ---: |
| Nominal speech end to transcript, mute / stop (ms) | 1252 / 862 | 788 / 786 |
| Mute response to next prompt (ms) | 96 | 40 |
| Idle km + recorder, five seconds (% one core) | 1.18 | 2.38 |
| km peak RSS at idle (KiB) | 154740 | 153360 |

Nominal end uses paplay launch plus time to last PCM magnitude above 200.
Includes startup/buffering and waiting for paplay to return. The baseline
ran under heavier contention. No claim of a stable improvement. Both builds
also aborted on stale audio in separate trials. One Phase 3A smoke run
muted correctly but misheard the stop clip and timed out. In a separate
PCM simulation both mute and stop decoded correctly at all 16 offsets
spaced 40 samples apart within a frame. The simulation excludes transport
and scheduling. The intermittent live failure remains unexplained. In three subsequent
unmodified smoke runs, the first aborted on a disconnect or overrun after
mute and the last two passed. Overall, 2/4 unmodified smoke runs passed on
the final build, plus the successful timed run above. Keep the 400 ms
stale cutoff and bounded channel. Do not replay old audio on slow hosts.

## Integration and limits

Merge only the speech changes through normal review. No caller adaptation
is required. The integration owner should update the gate and decoder
description in ARCHITECTURE.md and keep preview as default. Never infer
authorization from a context score or execute partials. Use Ctrl+C if voice
cancellation fails. A long pause can still split a clause. Recorded or
background speech can trigger actions and zero observed negative permits
cannot establish a safe rate in the field.

The 80% goal was missed. The 8 kHz Kal voice lost every development request.
Held-out Kal16 scored 1/17, sped-up AWB and quiet SLT each 7/17. Synthetic
voice and condition are confounded. Test consenting speakers, especially
Indian English, noisy devices, unmute versus mute, and real PipeWire before
broader use. English BPE hints cannot provide multilingual recognition.
Keep personal vocabulary separate from KERN policy and validate negations
on independent audio before accepting any new bias.
