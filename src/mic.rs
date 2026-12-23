//! Bounded, foreground capture. Discard audio between listening turns.
//! Never replay buffered speech after an action, timeout or interruption.
use crate::{
    cancelled, mantle,
    speech::{Engine, FRAME, MAX_SECONDS, RATE},
};
use anyhow::{bail, ensure, Result};
use std::{
    collections::VecDeque,
    io::Read,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{sync_channel, Receiver, RecvTimeoutError},
        Arc,
    },
    thread,
    time::{Duration, Instant},
};

// Vowel confirmation can follow an unvoiced onset by over 240 ms.
const PREROLL: usize = 10;
const FRESH: Duration = Duration::from_millis(400);
const END: usize = 13;
const MAX: usize = MAX_SECONDS as usize * RATE as usize / FRAME;

#[derive(PartialEq, Debug)]
enum State {
    Idle,
    Start,
    Audio,
    End,
    Overlong,
    Clipped,
}

#[derive(Default)]
struct Gate {
    prose: bool,
    frames: usize,
    quiet: usize,
    candidate: bool,
    floor: f32,
    trailing_zeros: usize,
}

impl Gate {
    fn tick(&mut self, samples: &[f32; FRAME]) -> State {
        // AC power and lag-one correlation. Constant offsets have no energy,
        // broadband hiss has little correlation, and vowels have both.
        let mean = samples.iter().sum::<f32>() / FRAME as f32;
        let mut power = 0.;
        let mut correlation = 0.;
        let mut previous = 0.;
        let mut clipped = 0;
        for &sample in samples {
            let x = sample - mean;
            power += x * x;
            correlation += x * previous;
            previous = x;
            clipped += usize::from(sample.abs() >= 0.999);
        }
        if clipped > FRAME / 8 {
            return State::Clipped;
        }
        let rms = (power / FRAME as f32).sqrt();
        if self.frames == 0 {
            // Learn noise only outside speech. Cap adaptation so one loud
            // transient cannot blind the next turn. Never gate individual
            // samples once speech starts (fricatives can resemble noise).
            let voiced = correlation > 0.3 * power;
            let loud = voiced && rms > (self.floor * 2.5).clamp(0.0015, 0.012);
            if !loud {
                self.floor += 0.125 * (rms.min(0.012) - self.floor);
            }
            let sustained = self.candidate && loud;
            self.candidate = loud;
            if !sustained {
                return State::Idle;
            }
        }
        self.frames += 1;
        self.trailing_zeros = if power == 0. && mean == 0. {
            self.trailing_zeros + FRAME
        } else {
            0
        };
        let quiet = rms < (self.floor * 1.5).clamp(0.001, 0.012);
        self.quiet = if quiet { self.quiet + 1 } else { 0 };
        if self.frames >= if self.prose { 2 * MAX } else { MAX } {
            State::Overlong
        } else if self.frames == 1 {
            State::Start
        } else if self.quiet >= if self.prose { 20 } else { END } {
            State::End
        } else {
            State::Audio
        }
    }
}

fn primed(start: &mut Option<Instant>, captured: Instant) -> bool {
    captured.duration_since(*start.get_or_insert(captured)) >= FRESH
}

type Frame = (Instant, [f32; FRAME]);

// Stop on a partial read or full queue. Dropping frames could erase a
// negation or join speech from different turns into one valid request.
fn pump(mut stdout: impl Read, enabled: &AtomicBool, send: std::sync::mpsc::SyncSender<Frame>) {
    let mut bytes = [0; FRAME * 2];
    loop {
        let started = Instant::now();
        if stdout.read_exact(&mut bytes).is_err() {
            break;
        }
        if !enabled.load(Ordering::Acquire) {
            continue;
        }
        let frame = std::array::from_fn(|i| {
            i16::from_le_bytes([bytes[i * 2], bytes[i * 2 + 1]]) as f32 / 32768.
        });
        if send.try_send((started, frame)).is_err() {
            break;
        }
    }
}

pub struct Capture {
    _recorder: mantle::Managed,
    recv: Receiver<Frame>,
    accepting: Arc<AtomicBool>,
    failed: Arc<AtomicBool>,
    synchronized: bool,
}

impl Capture {
    pub fn open() -> Result<Self> {
        let accepting = Arc::new(AtomicBool::new(false));
        let enabled = accepting.clone();
        let mut recorder = mantle::record()?;
        let stdout = recorder.0.stdout.take().unwrap();
        let (send, recv) = sync_channel(12);
        let failed = Arc::new(AtomicBool::new(false));
        let failure = failed.clone();
        thread::spawn(move || {
            pump(stdout, &enabled, send);
            failure.store(true, Ordering::Release);
        });
        Ok(Self {
            _recorder: recorder,
            recv,
            accepting,
            failed,
            synchronized: false,
        })
    }

    pub fn listen(&mut self, engine: &Engine, deadline: Instant) -> Result<Option<String>> {
        self.listen_until(engine, deadline, || false)
    }
    pub fn listen_until(
        &mut self,
        engine: &Engine,
        deadline: Instant,
        interrupt: impl Fn() -> bool,
    ) -> Result<Option<String>> {
        // Native inference can stall longer than a frame. Keep checking
        // timestamps, gating and draining the recorder independently. A
        // bounded FIFO absorbs a pre-roll burst plus 12 live frames.
        let (tx, rx) = sync_channel::<[f32; FRAME]>(PREROLL + 12);
        let abort = AtomicBool::new(false);
        let result = thread::scope(|scope| -> Result<_> {
            let stop = &abort;
            let worker = scope.spawn(move || {
                let stream = engine.stream();
                let mut replay = (!engine.prose()).then(Vec::new);
                for frame in rx {
                    if stop.load(Ordering::Acquire) || cancelled() || Instant::now() >= deadline {
                        break;
                    }
                    // Allocate only after onset. Discard the entire replay
                    // on overflow, never decode a truncated prefix.
                    if let Some(audio) = &mut replay {
                        const LIMIT: usize = 3 * RATE as usize;
                        if audio.is_empty() {
                            audio.reserve_exact(LIMIT);
                        }
                        if audio.len() + FRAME <= LIMIT {
                            audio.extend_from_slice(&frame);
                        } else {
                            replay = None;
                        }
                    }
                    engine.feed(&stream, &frame);
                }
                (stream, replay)
            });
            let turn = self.collect(deadline, &tx, engine.prose(), interrupt);
            self.accepting.store(false, Ordering::Release);
            if !matches!(turn, Ok(Some(_))) {
                abort.store(true, Ordering::Release);
            }
            drop(tx);
            let stream = worker
                .join()
                .map_err(|_| anyhow::anyhow!("speech worker failed"))?;
            // A cancellation can close the worker just before try_send.
            if cancelled() || Instant::now() >= deadline {
                return Ok((stream, None));
            }
            Ok((stream, turn?))
        })?;
        let ((stream, replay), Some((end, zeros))) = result else {
            return Ok(None);
        };
        if cancelled() || Instant::now() >= deadline {
            return Ok(None);
        }
        ensure!(
            end.elapsed() < FRESH,
            "speech decoder fell behind; no action taken"
        );
        let text = engine.finish_live(stream, zeros, replay.as_deref(), deadline);
        if cancelled() || Instant::now() >= deadline {
            return Ok(None);
        }
        ensure!(
            !self.failed.load(Ordering::Acquire),
            "microphone disconnected or overran; no action taken"
        );
        Ok(Some(text?))
    }

    fn collect(
        &mut self,
        deadline: Instant,
        tx: &std::sync::mpsc::SyncSender<[f32; FRAME]>,
        prose: bool,
        interrupt: impl Fn() -> bool,
    ) -> Result<Option<(Instant, usize)>> {
        let send = |frame| {
            tx.try_send(frame)
                .map_err(|_| anyhow::anyhow!("speech worker overran or stopped; no action taken"))
        };
        // Never accept a read straddling a turn boundary.
        let resume = Instant::now();
        self.accepting.store(true, Ordering::Release);
        let mut pre = VecDeque::with_capacity(PREROLL + 1);
        let mut gate = Gate {
            prose,
            ..Default::default()
        };
        let mut last = Instant::now();
        let mut ready = false;
        let mut startup = None;
        while !cancelled() && Instant::now() < deadline && !interrupt() {
            let (captured, samples) = match self.recv.recv_timeout(Duration::from_millis(80)) {
                Ok(pair) => pair,
                Err(RecvTimeoutError::Timeout) if last.elapsed() < Duration::from_secs(4) => {
                    continue
                }
                Err(_) => bail!("microphone stalled, disconnected or overran; check km doctor"),
            };
            ensure!(
                !self.failed.load(Ordering::Acquire),
                "microphone disconnected or overran; no action taken"
            );
            if captured < resume {
                continue;
            }
            if !ready && captured.elapsed() >= FRESH {
                startup = None;
                continue;
            }
            last = Instant::now();
            ensure!(
                captured.elapsed() < FRESH,
                "stale microphone data; closing session"
            );
            // A new Pulse stream can deliver a short burst and then stall.
            // Require a full freshness window of on-time frames before
            // inviting speech. Do not prime again between live turns.
            if !self.synchronized {
                if !primed(&mut startup, captured) {
                    continue;
                }
                self.synchronized = true;
            }
            if !ready {
                if prose {
                    eprintln!("Listening · dictation controls enabled · Ctrl+C to stop");
                } else {
                    eprintln!("Listening · say “computer” then a command, or “stop listening”");
                }
                ready = true;
            }
            match gate.tick(&samples) {
                State::Idle => {
                    // Include the first candidate frame in addition to pre-roll.
                    if pre.len() > PREROLL {
                        pre.pop_front();
                    }
                    pre.push_back(samples);
                }
                State::Start => {
                    for frame in pre.drain(..) {
                        send(frame)?;
                    }
                    send(samples)?;
                }
                State::Audio => send(samples)?,
                State::End => {
                    send(samples)?;
                    return Ok(Some((captured, gate.trailing_zeros)));
                }
                State::Clipped => bail!("microphone clipping; reduce input level"),
                State::Overlong => bail!("too much continuous sound; no action taken"),
            }
        }
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn startup_burst_does_not_signal_readiness() {
        let t = Instant::now();
        let mut start = None;
        for _ in 0..12 {
            assert!(!primed(&mut start, t));
        }
        assert!(!primed(&mut start, t + Duration::from_millis(399)));
        assert!(primed(&mut start, t + FRESH));
    }

    fn tone(level: f32) -> [f32; FRAME] {
        std::array::from_fn(|i| level * (i as f32 * 0.08).sin())
    }

    #[test]
    fn prose_retains_mid_sentence_pauses() {
        let mut gate = Gate {
            prose: true,
            ..Default::default()
        };
        gate.tick(&tone(0.2));
        assert_eq!(gate.tick(&tone(0.2)), State::Start);
        for _ in 0..17 {
            assert_eq!(gate.tick(&[0.; FRAME]), State::Audio);
        }
        assert_eq!(gate.tick(&tone(0.1)), State::Audio);
        for _ in 0..19 {
            assert_eq!(gate.tick(&[0.001; FRAME]), State::Audio);
        }
        assert_eq!(gate.tick(&[0.001; FRAME]), State::End);
    }

    #[test]
    fn ignores_silence_and_keeps_short_pauses() {
        let mut gate = Gate::default();
        let quiet = [0.001; FRAME];
        assert_eq!(gate.tick(&quiet), State::Idle);
        assert_eq!(gate.tick(&tone(0.2)), State::Idle);
        assert_eq!(gate.tick(&tone(0.2)), State::Start);
        for _ in 1..END {
            assert_eq!(gate.tick(&quiet), State::Audio);
        }
        assert_eq!(gate.tick(&tone(0.1)), State::Audio);
        for _ in 1..END {
            assert_eq!(gate.tick(&quiet), State::Audio);
        }
        assert_eq!(gate.tick(&quiet), State::End);
    }

    #[test]
    fn isolated_noise_never_starts_recognition() {
        let mut gate = Gate::default();
        for _ in 0..MAX {
            assert_eq!(gate.tick(&tone(0.8)), State::Idle);
            assert_eq!(gate.tick(&[0.; FRAME]), State::Idle);
        }
    }

    #[test]
    fn never_execute_truncated_speech() {
        let mut gate = Gate::default();
        for _ in 0..MAX {
            gate.tick(&tone(0.1));
        }
        assert_eq!(gate.tick(&tone(0.1)), State::Overlong);
    }

    #[test]
    fn only_digital_silence_counts_toward_the_flush() {
        let mut gate = Gate::default();
        gate.tick(&tone(0.1));
        assert_eq!(gate.tick(&tone(0.1)), State::Start);
        for _ in 0..8 {
            assert_eq!(gate.tick(&[0.; FRAME]), State::Audio);
        }
        assert_eq!(gate.trailing_zeros, 8 * FRAME);
        let mut quiet = [0.; FRAME];
        quiet[FRAME - 1] = 1. / 32768.;
        assert_eq!(gate.tick(&quiet), State::Audio);
        assert_eq!(gate.trailing_zeros, 0);
    }

    #[test]
    fn detects_quiet_voiced_onset_across_frame_boundaries() {
        for offset in [0, 1, FRAME / 2, FRAME - 1] {
            let mut gate = Gate::default();
            let mut first = tone(0.003);
            first[..offset].fill(0.);
            let states = [first, tone(0.003), tone(0.003)].map(|x| gate.tick(&x));
            assert!(states.contains(&State::Start));
            for _ in 1..END {
                assert_eq!(gate.tick(&[0.; FRAME]), State::Audio);
            }
            assert_eq!(gate.tick(&[0.; FRAME]), State::End);
        }
    }

    #[test]
    fn tracks_hiss_with_dc_offset_without_losing_speech() {
        let mut gate = Gate::default();
        let mut seed = 1_u32;
        let mut noise = || {
            std::array::from_fn(|_| {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                0.04 + (seed as i32 as f32 / i32::MAX as f32) * 0.014
            })
        };
        for _ in 0..100 {
            assert_eq!(gate.tick(&noise()), State::Idle);
        }
        let voice = tone(0.06);
        for state in [State::Idle, State::Start, State::Audio] {
            let hiss = noise();
            assert_eq!(
                gate.tick(&std::array::from_fn(|i| voice[i] + hiss[i])),
                state
            );
        }
        for _ in 1..END {
            assert_eq!(gate.tick(&noise()), State::Audio);
        }
        assert_eq!(gate.tick(&noise()), State::End);
        assert_eq!(Gate::default().tick(&[1.; FRAME]), State::Clipped);
    }

    #[test]
    fn partial_disconnect_and_overrun_do_not_splice_pcm() {
        let enabled = AtomicBool::new(true);
        for length in [FRAME * 2 + 1, FRAME * 6] {
            let (tx, rx) = sync_channel(1);
            let mut input = &[0_u8; FRAME * 6][..length];
            pump(&mut input, &enabled, tx);
            assert_eq!(rx.into_iter().count(), 1);
            assert_eq!(input.len(), length.saturating_sub(FRAME * 4));
        }
        let (tx, rx) = sync_channel(1);
        pump(&[0_u8; FRAME * 2][..], &AtomicBool::new(false), tx);
        assert_eq!(rx.into_iter().count(), 0);
    }

    #[test]
    fn quiet_demo_with_hiss_and_offset_retains_one_turn() {
        let bytes = include_bytes!("../assets/demo-stop.wav");
        let samples = hound::WavReader::new(&bytes[..])
            .unwrap()
            .samples::<i16>()
            .map(|x| x.unwrap() as f32 / 32768.)
            .collect::<Vec<_>>();
        for (level, noise) in [(0.025, 0.), (0.5, 0.012)] {
            let mut gate = Gate::default();
            let mut seed = 7_u32;
            let mut transitions = Vec::new();
            let input = std::iter::repeat_n(0., RATE as usize + 321)
                .chain(samples.iter().map(|s| s * level))
                .chain(std::iter::repeat_n(0., RATE as usize))
                .collect::<Vec<_>>();
            for chunk in input.chunks_exact(FRAME) {
                let frame = std::array::from_fn(|i| {
                    seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                    chunk[i] + 0.023 + noise * (seed as i32 as f32 / i32::MAX as f32)
                });
                match gate.tick(&frame) {
                    State::Idle | State::Audio => (),
                    State::End => {
                        transitions.push(State::End);
                        gate = Gate::default();
                    }
                    state => transitions.push(state),
                }
            }
            assert_eq!(transitions, [State::Start, State::End]);
        }
    }
}
