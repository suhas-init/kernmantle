//! Test-only bridge for scripts/speech-bench. No desktop adapter is called.
use super::*;
use crate::kern::{decide, Action, Decision, Mode};
use std::{io::Read, time::Instant};

fn plan(text: &str) -> String {
    match decide(text, Mode::Live { apps: true }) {
        Ok(Decision::Execute(p)) => p
            .into_iter()
            .map(|x| Action::label(x.consume()))
            .collect::<Vec<_>>()
            .join("+"),
        Ok(Decision::Stop) => "stop".into(),
        Err(_) => "-".into(),
        Ok(Decision::Preview(_)) => unreachable!(),
    }
}

#[test]
#[ignore = "synthetic PCM protocol used by scripts/speech-bench"]
fn measure() -> Result<()> {
    let start = Instant::now();
    let engine = Engine::load()?;
    if std::env::var_os("KM_BENCH_INPUT").is_none() {
        assert_eq!(
            engine.wav(&include_bytes!("../../assets/demo-stop.wav")[..])?,
            "stop listening"
        );
        return Ok(());
    }
    println!("LOAD {}", start.elapsed().as_millis());
    let mut input = io::stdin().lock();
    let mut count = 0;
    loop {
        let mut size = [0; 4];
        input.read_exact(&mut size)?;
        let size = u32::from_le_bytes(size);
        if size == 0 {
            break;
        }
        ensure!(size <= RATE * MAX_SECONDS, "clip too long");
        let mut label = [0; 160];
        input.read_exact(&mut label)?;
        let expected = plan(std::str::from_utf8(&label)?.trim());
        let mut bytes = vec![0; size as usize * 2];
        input.read_exact(&mut bytes)?;
        let samples: Vec<_> = bytes
            .chunks_exact(2)
            .map(|p| i16::from_le_bytes([p[0], p[1]]) as f32 / 32768.)
            .collect();
        let start = Instant::now();
        let stream = engine.stream();
        for frame in samples.chunks(FRAME) {
            engine.feed(&stream, frame);
        }
        let end = Instant::now();
        let text = engine.finish(stream)?;
        let flush = end.elapsed().as_micros();
        println!(
            "ROW\t{}\t{flush}\t{expected}\t{}\t{text}",
            start.elapsed().as_micros(),
            plan(&text)
        );
        count += 1;
    }
    for line in std::fs::read_to_string("/proc/self/status")?.lines() {
        if line.starts_with("VmHWM:") {
            println!("{line}");
        }
    }
    ensure!(count > 0, "use scripts/speech-bench");
    Ok(())
}
