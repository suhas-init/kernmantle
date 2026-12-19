//! Bounded, foreground capture. Drop the recorder before responding.
//! Never replay buffered speech after an action, timeout or interruption.
use crate::{
    cancelled, mantle,
    speech::{Engine, FRAME, MAX_SECONDS, RATE},
};
use anyhow::{bail, ensure, Result};
use std::{
    collections::VecDeque,
    io::Read,
    sync::mpsc::{sync_channel, RecvTimeoutError},
    thread,
    time::{Duration, Instant},
};

const PREROLL: usize = 6;
const END: usize = 15;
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
}

impl Gate {
    fn tick(&mut self, samples: &[f32; FRAME]) -> State {
        // -44 dBFS. A simple energy gate, not speaker identification.
        let loud = samples.iter().map(|v| v * v).sum::<f32>() > FRAME as f32 * 0.006 * 0.006;
        if self.frames == 0 && !loud {
            return State::Idle;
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

pub fn listen(engine: &Engine, deadline: Instant) -> Result<Option<String>> {
    let mut recorder = mantle::record()?;
    let mut stdout = recorder.0.stdout.take().unwrap();
    let (send, recv) = sync_channel(12);
    thread::spawn(move || {
        let mut bytes = [0; FRAME * 2];
        while stdout.read_exact(&mut bytes).is_ok() {
            let frame = std::array::from_fn(|i| {
                i16::from_le_bytes([bytes[i * 2], bytes[i * 2 + 1]]) as f32 / 32768.
            });
            if send.try_send((Instant::now(), frame)).is_err() {
                break;
            }
        }
    });
    let mut pre = VecDeque::with_capacity(PREROLL);
    let mut gate = Gate::default();
    let stream = engine.stream();
    let mut last = Instant::now();
    let mut ready = false;
    while !cancelled() && Instant::now() < deadline {
        let (captured, samples) = match recv.recv_timeout(Duration::from_millis(50)) {
            Ok(pair) => pair,
            Err(RecvTimeoutError::Timeout) if last.elapsed() < Duration::from_secs(4) => continue,
            Err(_) => bail!("microphone stalled, disconnected or overran; check km doctor"),
        };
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
                if pre.len() == PREROLL {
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
                drop(recorder);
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

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ignores_silence_and_keeps_short_pauses() {
        let mut gate = Gate::default();
        let quiet = [0.001; FRAME];
        assert_eq!(gate.tick(&quiet), State::Idle);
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
    fn never_execute_truncated_speech() {
        let mut gate = Gate::default();
        for _ in 1..MAX {
            gate.tick(&[0.1; FRAME]);
        }
        assert_eq!(gate.tick(&[0.1; FRAME]), State::Overlong);
    }
}
