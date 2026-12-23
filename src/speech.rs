//! Local speech recognition. Only finalized results cross into the command parser.
use anyhow::{ensure, Context, Result};
use sha2::{Digest, Sha256};
use sherpa_onnx::{OnlineRecognizer, OnlineRecognizerConfig, OnlineStream};
use std::{
    fs::File,
    io,
    path::{Path, PathBuf},
};

pub const RATE: u32 = 16000;
pub const FRAME: usize = 640; // 40 ms
pub const MAX_SECONDS: u32 = 12;
const FILES: [(&str, &str); 5] = [
    (
        "encoder-epoch-99-avg-1-chunk-16-left-128.int8.onnx",
        "5022b2eca5b19d1bc104fcf33e26bc32604b7df553cd2e1f62e31dc7b05e9c87",
    ),
    (
        "decoder-epoch-99-avg-1-chunk-16-left-128.onnx",
        "85914f840b71110487ece7a30ebd0bd4b8fb5c2623215bba3aa5ab4c138fc591",
    ),
    (
        "joiner-epoch-99-avg-1-chunk-16-left-128.int8.onnx",
        "abd5e30f3f16fc510605c6029dba33f10e4386bd75c5bdc30cf94076864db10d",
    ),
    (
        "tokens.txt",
        "49e3c2646595fd907228b3c6787069658f67b17377c60aeb8619c4551b2316fb",
    ),
    (
        "bpe.vocab",
        "010f69344848b004b3a9c7fe2456c56b300ce381745cfadea6056ccc3bdf47f0",
    ),
];

pub fn model_dir() -> PathBuf {
    if let Some(path) = std::env::var_os("KM_MODEL_DIR") {
        return path.into();
    }
    // Never load a model implicitly from the caller's working directory.
    if let Ok(exe) = std::env::current_exe() {
        if let Some(parent) = exe.parent() {
            let sibling = parent.join("../share/kernmantle/en");
            if sibling.is_dir() {
                return sibling;
            }
            if let Some(target) = parent.parent().filter(|p| p.ends_with("target")) {
                return target.join("../models/en-20230626");
            }
        }
    }
    "/usr/share/kernmantle/en".into()
}

pub fn verify(dir: &Path) -> Result<()> {
    for (name, expected) in FILES {
        let f = File::open(dir.join(name)).with_context(|| {
            format!(
                "missing {name} in {} (run scripts/setup or set KM_MODEL_DIR)",
                dir.display()
            )
        })?;
        ensure!(f.metadata()?.is_file(), "invalid model file {name}");
        let mut hash = Sha256::new();
        io::copy(&mut io::BufReader::with_capacity(256 * 1024, f), &mut hash)?;
        ensure!(
            format!("{:x}", hash.finalize()) == expected,
            "model checksum failed for {name}"
        );
    }
    Ok(())
}

pub struct Engine(OnlineRecognizer, bool);

impl Engine {
    pub fn load() -> Result<Self> {
        Self::with_browser(false)
    }

    pub fn with_browser(web: bool) -> Result<Self> {
        Self::load_profile(web, false, false)
    }

    pub fn prose(&self) -> bool {
        self.1
    }

    pub fn writing(prose: bool, web: bool) -> Result<Self> {
        Self::load_profile(web && !prose, prose, true)
    }
    fn load_profile(web: bool, prose: bool, writing: bool) -> Result<Self> {
        let dir = model_dir();
        verify(&dir)?;
        let path = |i: usize| dir.join(FILES[i].0).into_os_string().into_string().ok();
        ensure!(dir.to_str().is_some(), "model directory must be UTF-8");
        // Sherpa prunes token alternatives before adding contextual scores.
        // Keep enough paths for multi-token words like COMPUTER. Bias whole
        // phrases, including refusals, without constraining the transcript.
        // Prose gets only session controls. In particular, no launch,
        // application or destructive editing vocabulary is boosted.
        let mut hints = if prose {
            b"COMPUTER STOP DICTATION\nCOMPUTER PAUSE DICTATION\nCOMPUTER RESUME DICTATION\nCOMPUTER FINISH DICTATION\nSTOP LISTENING\n".to_vec()
        } else {
            include_bytes!("vocabulary.txt").to_vec()
        };
        if writing && !prose {
            hints
                .extend_from_slice(b"\nSTART DICTATION\nSTART DICTATING\nSTART TYPING\nMOUSEPAD\n");
        }
        // Leave the default decoder and cancellation vocabulary unchanged.
        if web {
            hints.extend_from_slice(include_bytes!("speech/browser.txt"));
        }
        let mut cfg = OnlineRecognizerConfig {
            decoding_method: Some("modified_beam_search".into()),
            max_active_paths: 8,
            hotwords_buf: Some(hints),
            hotwords_score: if prose { 2.0 } else { 4.0 },
            ..Default::default()
        };
        // The pinned encoder identifies itself as zipformer2. Avoid a second ONNX session for auto-detection.
        cfg.model_config.model_type = Some("zipformer2".into());
        cfg.model_config.transducer.encoder = path(0);
        cfg.model_config.transducer.decoder = path(1);
        cfg.model_config.transducer.joiner = path(2);
        cfg.model_config.tokens = path(3);
        cfg.model_config.modeling_unit = Some("bpe".into());
        cfg.model_config.bpe_vocab = path(4);
        Ok(Self(
            OnlineRecognizer::create(&cfg).context("could not initialize local speech model")?,
            prose,
        ))
    }

    pub fn stream(&self) -> OnlineStream {
        self.0.create_stream()
    }

    pub fn feed(&self, stream: &OnlineStream, samples: &[f32]) {
        stream.accept_waveform(RATE as i32, samples);
        while !crate::cancelled() && self.0.is_ready(stream) {
            self.0.decode(stream);
        }
    }

    pub fn finish(&self, stream: OnlineStream) -> Result<String> {
        self.finish_after_silence(stream, 0)
    }

    fn finish_after_silence(&self, stream: OnlineStream, trailing_zeros: usize) -> Result<String> {
        // Preserve delayed final tokens (including an incomplete second
        // clause). One 320 ms chunk plus lookahead lost trailing words.
        // Credit only digital silence already sent to the recognizer. Quiet
        // speech or noisy microphone samples must get the full lookahead.
        const FLUSH: usize = RATE as usize * 3 / 4;
        let padding = FLUSH.saturating_sub(trailing_zeros);
        if padding > 0 {
            self.feed(&stream, &[0.; FLUSH][..padding]);
        }
        stream.input_finished();
        while !crate::cancelled() && self.0.is_ready(&stream) {
            self.0.decode(&stream);
        }
        ensure!(!crate::cancelled(), "cancelled");
        let text = self
            .0
            .get_result(&stream)
            .context("decoder failed")?
            .text
            .trim()
            .to_ascii_lowercase();
        Ok(text)
    }

    pub(super) fn finish_live(
        &self,
        stream: OnlineStream,
        zeros: usize,
        replay: Option<&[f32]>,
        deadline: std::time::Instant,
    ) -> Result<String> {
        let primary = self.finish_after_silence(stream, zeros)?;
        if let Some(audio) = replay {
            return Ok(self.check_stop(primary, audio, deadline));
        }
        Ok(primary)
    }

    // Only a KERN stop can replace a refusal. This pass never issues a
    // permit, retries a valid command or chooses a substring of the audio.
    fn check_stop(&self, primary: String, audio: &[f32], deadline: std::time::Instant) -> String {
        use crate::kern::{decide, Decision, Mode};
        use std::time::{Duration, Instant};

        let now = Instant::now();
        if now >= deadline || crate::cancelled() || decide(&primary, Mode::Preview).is_ok() {
            return primary;
        }
        let limit = deadline.min(now + Duration::from_secs(1));
        let retry = self
            .0
            .create_stream_with_hotwords("STOP :6/LISTENING :6/CANCEL :6");
        // Move chunk boundaries by half a 320 ms encoder step.
        retry.accept_waveform(RATE as i32, &[0.; RATE as usize * 16 / 100]);
        retry.accept_waveform(RATE as i32, audio);
        retry.accept_waveform(RATE as i32, &[0.; RATE as usize * 3 / 4]);
        retry.input_finished();
        while self.0.is_ready(&retry) {
            if crate::cancelled() || Instant::now() >= limit {
                return primary;
            }
            self.0.decode(&retry);
        }
        if let Some(result) = self.0.get_result(&retry) {
            let candidate = result.text.trim().to_ascii_lowercase();
            if Instant::now() < limit
                && matches!(decide(&candidate, Mode::Preview), Ok(Decision::Stop))
            {
                return candidate;
            }
        }
        primary
    }

    pub fn wav(&self, reader: impl io::Read) -> Result<String> {
        let mut r = hound::WavReader::new(reader).context("could not read WAV")?;
        let spec = r.spec();
        ensure!(
            spec.channels == 1
                && spec.sample_rate == RATE
                && spec.bits_per_sample == 16
                && spec.sample_format == hound::SampleFormat::Int,
            "use 16 kHz mono PCM16 WAV"
        );
        ensure!(
            r.duration() > 0 && r.duration() <= RATE * MAX_SECONDS,
            "expected one utterance of up to {MAX_SECONDS} seconds"
        );
        let stream = self.stream();
        let mut frame = [0.; FRAME];
        let mut used = 0;
        for sample in r.samples::<i16>() {
            frame[used] = sample? as f32 / 32768.;
            used += 1;
            if used == FRAME {
                self.feed(&stream, &frame);
                used = 0;
            }
        }
        if used > 0 {
            self.feed(&stream, &frame[..used]);
        }
        let text = self.finish(stream)?;
        ensure!(!text.is_empty(), "no speech recognized");
        Ok(text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kern::{decide, Decision, Mode};
    use std::process::Command;

    #[test]
    #[ignore = "requires the pinned English model"]
    fn cancellation_retry_never_promotes_actions() -> Result<()> {
        use std::time::{Duration, Instant};
        let engine = Engine::load()?;
        let check = |primary: &str, wav: &[u8]| -> Result<String> {
            let pcm = hound::WavReader::new(wav)?
                .samples::<i16>()
                .map(|x| x.map(|v| v as f32 / 32768.))
                .collect::<Result<Vec<_>, _>>()?;
            Ok(engine.check_stop(
                primary.into(),
                &pcm,
                Instant::now() + Duration::from_secs(2),
            ))
        };
        let stop = include_bytes!("../assets/demo-stop.wav");
        let mute = include_bytes!("../assets/demo-mute.wav");
        assert_eq!(check("unrecognized", stop)?, "stop listening");
        assert_eq!(check("computer do not mute", mute)?, "computer do not mute");
        assert_eq!(check("computer mute", stop)?, "computer mute");
        Ok(())
    }

    // Reproduce the synthetic comparison without retaining speech on disk.
    #[test]
    #[ignore = "requires FFmpeg with Flite and the pinned English model"]
    fn synthetic_commands_and_distractors() -> Result<()> {
        let engine = Engine::load()?;
        let mut exact = 0;
        for voice in ["awb", "kal", "rms", "slt"] {
            let run = |phrase: &str, positive: bool| -> Result<bool> {
                let filter = format!("flite=text='{phrase}':voice={voice}");
                let mut cmd = Command::new("ffmpeg");
                cmd.args(["-v", "error", "-f", "lavfi", "-i", &filter, "-ar", "16000"]);
                if positive {
                    cmd.args(["-af", "aresample=16000,adelay=240,apad=pad_dur=0.6"]);
                }
                let output = cmd.args(["-f", "s16le", "-"]).output()?;
                ensure!(
                    output.status.success() && !output.stdout.is_empty(),
                    "Flite synthesis failed"
                );
                let stream = engine.stream();
                let samples = output
                    .stdout
                    .chunks_exact(2)
                    .map(|b| i16::from_le_bytes([b[0], b[1]]) as f32 / 32768.)
                    .collect::<Vec<_>>();
                for frame in samples.chunks(FRAME) {
                    engine.feed(&stream, frame);
                }
                let text = engine.finish(stream)?;
                let correct = positive && text == phrase;
                if !correct {
                    assert!(
                        !matches!(
                            decide(&text, Mode::Live { apps: true }),
                            Ok(Decision::Execute(_))
                        ),
                        "{voice}: {phrase} produced unexpected action for {text}"
                    );
                }
                Ok(correct)
            };
            for command in [
                "computer volume up",
                "computer turn up the volume",
                "computer volume down",
                "computer turn down the volume",
                "computer open files",
                "computer open text editor",
                "computer what time is it",
                "computer pause music",
                "stop listening",
                "computer play music",
                "computer mute",
                "computer open calculator and volume down",
            ] {
                exact += usize::from(run(command, true)?);
            }
            if matches!(voice, "rms" | "slt") {
                for phrase in [
                    "computer do not mute",
                    "computer never play music",
                    "computer do not open files",
                    "volume up",
                    "computer stop the music please",
                    "open calculator",
                    "a computer can play music",
                    "the computer is on mute",
                ] {
                    run(phrase, false)?;
                }
            }
        }
        println!("{exact}/48 exact, 16 distractors rejected");
        assert!(exact >= 13, "below original synthetic baseline");
        Ok(())
    }
}

#[cfg(test)]
mod bench;
