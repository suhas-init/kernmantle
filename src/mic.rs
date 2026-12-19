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

const PREROLL: usize = 6;
const END: usize = 13;
const MAX: usize = MAX_SECONDS as usize * RATE as usize / FRAME;

#[derive(PartialEq, Debug)]
enum State {
    Idle,
    Start,
    Audio,
    End,
    Overlong,
}

#[derive(Default)]
struct Gate {
    frames: usize,
    quiet: usize,
    candidate: bool,
}

impl Gate {
    fn tick(&mut self, samples: &[f32; FRAME]) -> State {
        // -44 dBFS. A simple energy gate, not speaker identification.
        let loud = samples.iter().map(|v| v * v).sum::<f32>() > FRAME as f32 * 0.006 * 0.006;
        if self.frames == 0 {
            let sustained = self.candidate && loud;
            self.candidate = loud;
            if !sustained {
                return State::Idle;
            }
        }
        self.frames += 1;
        self.quiet = if loud { 0 } else { self.quiet + 1 };
        if self.frames >= MAX {
            State::Overlong
        } else if self.frames == 1 {
            State::Start
        } else if self.quiet >= END {
            State::End
        } else {
            State::Audio
        }
    }
}

type Frame = (Instant, [f32; FRAME]);

pub struct Capture {
    _recorder: mantle::Managed,
    recv: Receiver<Frame>,
    accepting: Arc<AtomicBool>,
}

impl Capture {
    pub fn open() -> Result<Self> {
        let accepting = Arc::new(AtomicBool::new(false));
        let enabled = accepting.clone();
        let mut recorder = mantle::record()?;
        let mut stdout = recorder.0.stdout.take().unwrap();
        let (send, recv) = sync_channel(12);
        thread::spawn(move || {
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
        });
        Ok(Self {
            _recorder: recorder,
            recv,
            accepting,
        })
    }

    pub fn listen(&mut self, engine: &Engine, deadline: Instant) -> Result<Option<String>> {
        // Never carry audio from an earlier action into a new request, including
        // a frame whose read straddles the turn boundary.
        let resume = Instant::now();
        self.accepting.store(true, Ordering::Release);
        let mut pre = VecDeque::with_capacity(PREROLL + 1);
        let mut gate = Gate::default();
        let stream = engine.stream();
        let mut last = Instant::now();
        let mut ready = false;
        while !cancelled() && Instant::now() < deadline {
            let (captured, samples) = match self.recv.recv_timeout(Duration::from_millis(20)) {
                Ok(pair) => pair,
                Err(RecvTimeoutError::Timeout) if last.elapsed() < Duration::from_secs(4) => {
                    continue
                }
                Err(_) => bail!("microphone stalled, disconnected or overran; check km doctor"),
            };
            if captured < resume || (!ready && captured.elapsed() >= Duration::from_millis(400)) {
                continue;
            }
            last = Instant::now();
            ensure!(
                captured.elapsed() < Duration::from_millis(400),
                "stale microphone data; closing session"
            );
            if !ready {
                eprintln!("Listening · say “computer” then a command, or “stop listening”");
                ready = true;
            }
            match gate.tick(&samples) {
                State::Idle => {
                    if pre.len() > PREROLL {
                        pre.pop_front();
                    }
                    pre.push_back(samples);
                }
                State::Start => {
                    for frame in pre.drain(..) {
                        engine.feed(&stream, &frame);
                    }
                    engine.feed(&stream, &samples);
                }
                State::Audio => engine.feed(&stream, &samples),
                State::End => {
                    self.accepting.store(false, Ordering::Release);
                    let text = engine.finish(stream)?;
                    if cancelled() || Instant::now() >= deadline {
                        return Ok(None);
                    }
                    return Ok(Some(text));
                }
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
    fn ignores_silence_and_keeps_short_pauses() {
        let mut gate = Gate::default();
        let quiet = [0.001; FRAME];
        assert_eq!(gate.tick(&quiet), State::Idle);
        assert_eq!(gate.tick(&[0.2; FRAME]), State::Idle);
        assert_eq!(gate.tick(&[0.2; FRAME]), State::Start);
        for _ in 1..END {
            assert_eq!(gate.tick(&quiet), State::Audio);
        }
        assert_eq!(gate.tick(&[0.1; FRAME]), State::Audio);
        for _ in 1..END {
            assert_eq!(gate.tick(&quiet), State::Audio);
        }
        assert_eq!(gate.tick(&quiet), State::End);
    }

    #[test]
    fn isolated_noise_never_starts_recognition() {
        let mut gate = Gate::default();
        for _ in 0..MAX {
            assert_eq!(gate.tick(&[0.8; FRAME]), State::Idle);
            assert_eq!(gate.tick(&[0.; FRAME]), State::Idle);
        }
    }

    #[test]
    fn never_execute_truncated_speech() {
        let mut gate = Gate::default();
        for _ in 0..MAX {
            gate.tick(&[0.1; FRAME]);
        }
        assert_eq!(gate.tick(&[0.1; FRAME]), State::Overlong);
    }
}
