#![forbid(unsafe_code)]
mod kern;
mod mantle;
mod mic;
mod speech;

use anyhow::{bail, ensure, Context, Result};
use kern::{Action, Decision, Mode};
use speech::Engine;
use std::{
    env,
    fs::File,
    io::BufReader,
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

static STOP: AtomicBool = AtomicBool::new(false);
fn cancelled() -> bool {
    STOP.load(Ordering::SeqCst)
}

const HELP: &str = "Kernmantle · offline English voice control for Linux

  km demo                                  Preview three built-in speech clips
  km doctor                                Check local models, mic and desktop tools
  km wav FILE [--show-text]                Preview one mono PCM16 16 kHz WAV
  km listen [--once] [--show-text]         Preview microphone commands
  km listen --apply [--apps] [--speak]     Enable live actions (also accepts --once)
  km commands                              List supported phrases

Live actions require the spoken prefix “computer”. Stop with “stop listening”
or Ctrl+C. No automatic startup. Sessions expire after five minutes (30s with
--once). --apps permits launching installed apps, which may use the network.";

const COMMANDS: &str = "Begin with “computer”, e.g. “computer open calculator and volume down”.
Use one or two different types of action per utterance.

  Clock     what time is it · what is the date
  Sound     volume up · volume down · mute · unmute
  Media     play music · resume music · pause music · next track · previous track
  Apps      open calculator · open Firefox · open files · open terminal · open text editor
  Stop      stop listening · cancel · stop (no prefix required)

Apps require --apps. Wait for the next Listening prompt before speaking again.";

fn doctor() -> Result<()> {
    let mut missing = false;
    let mut check = |what: &str, result: Result<String>| match result {
        Ok(v) => println!("OK    {what}: {v}"),
        Err(e) => {
            missing = true;
            println!("FAIL  {what}: {e:#}");
        }
    };
    let dir = speech::model_dir();
    check(
        "English model",
        speech::verify(&dir).map(|_| format!("checksums match in {}", dir.display())),
    );
    check(
        "recorder",
        mantle::binary("parec")
            .map(|p| p.display().to_string())
            .context("install pulseaudio-utils"),
    );
    check("default source", mantle::source());
    match mantle::output_status() {
        Ok(status) => println!("OK    output: {status}"),
        Err(e) => println!("WARN  volume control: {e}"),
    }
    for name in ["playerctl", "espeak-ng"] {
        println!(
            "{:5} optional {name}",
            if mantle::binary(name).is_some() {
                "OK"
            } else {
                "MISS"
            }
        );
    }
    for app in mantle::APPS {
        println!(
            "      {app:?}: {}",
            mantle::app_path(app).unwrap_or("not found")
        );
    }
    ensure!(
        !missing,
        "microphone prerequisites incomplete; try km demo for offline playback"
    );
    Ok(())
}

fn respond(text: &str, mode: Mode, speak: bool, show: bool) -> Result<bool> {
    ensure!(!text.is_empty(), "no speech recognized");
    if show {
        println!("Heard: {text}");
    }
    match kern::decide(text, mode)? {
        Decision::Stop => {
            println!("Stopped listening.");
            return Ok(true);
        }
        Decision::Preview(actions) => {
            let names = actions.into_iter().map(Action::label).collect::<Vec<_>>();
            println!("Preview · {}", names.join(" → "));
        }
        Decision::Execute(permits) => {
            let mut replies = Vec::new();
            for permit in permits {
                let reply = mantle::execute(permit)?;
                println!("{reply}");
                replies.push(reply);
            }
            if speak {
                mantle::speak(&replies.join(" "))
                    .context("actions completed but speech output failed")?;
            }
        }
    }
    Ok(false)
}

fn demo() -> Result<()> {
    let start = Instant::now();
    let engine = Engine::load()?;
    println!(
        "Kernmantle · offline demo · no desktop actions\nModel ready in {} ms",
        start.elapsed().as_millis()
    );
    let fixtures: [(&[u8], &str); 3] = [
        (
            include_bytes!("../assets/demo-calculator.wav"),
            "computer open calculator",
        ),
        (
            include_bytes!("../assets/demo-volume.wav"),
            "computer volume up",
        ),
        (include_bytes!("../assets/demo-stop.wav"), "stop listening"),
    ];
    for (audio, expected) in fixtures {
        let now = Instant::now();
        let text = engine.wav(audio)?;
        ensure!(text == expected, "demo transcription mismatch: {text}");
        println!("Decoded “{text}” in {} ms", now.elapsed().as_millis());
        respond(&text, Mode::Preview, false, false)?;
    }
    Ok(())
}

fn listen(args: &[String]) -> Result<()> {
    let has = |s: &str| args.iter().any(|a| a == s);
    for a in args {
        ensure!(
            matches!(
                a.as_str(),
                "--apply" | "--apps" | "--once" | "--speak" | "--show-text"
            ),
            "unknown listen flag; see km help"
        );
    }
    let mode = if has("--apply") {
        Mode::Live {
            apps: has("--apps"),
        }
    } else {
        ensure!(
            !has("--apps") && !has("--speak"),
            "--apps and --speak require --apply"
        );
        Mode::Preview
    };
    if has("--speak") {
        ensure!(
            mantle::binary("espeak-ng").is_some(),
            "install espeak-ng for spoken replies"
        );
    }
    let once = has("--once");
    ctrlc::set_handler(|| STOP.store(true, Ordering::SeqCst))?;
    let engine = Engine::load()?;
    let deadline = Instant::now() + Duration::from_secs(if once { 30 } else { 300 });
    eprintln!(
        "{} · Ctrl+C to stop",
        match mode {
            Mode::Live { apps: true } => "LIVE · sound, media and app launches",
            Mode::Live { apps: false } => "LIVE · sound and media",
            Mode::Preview => "PREVIEW · no desktop actions",
        }
    );
    let mut capture = None;
    while !cancelled() && Instant::now() < deadline {
        if capture.is_none() {
            capture = Some(mic::Capture::open()?);
        }
        let Some(text) = capture.as_mut().unwrap().listen(&engine, deadline)? else {
            if once && !cancelled() {
                bail!("listening timed out");
            }
            break;
        };
        let speak = has("--speak");
        if speak || once {
            capture = None;
        }
        match respond(&text, mode, speak, has("--show-text")) {
            Ok(true) => break,
            Ok(false) => {}
            Err(err) if once => return Err(err),
            Err(err) => eprintln!("Command failed: {err:#}"),
        }
        if once || cancelled() || Instant::now() >= deadline {
            break;
        }
    }
    Ok(())
}

fn main() -> Result<()> {
    let args: Vec<_> = env::args().skip(1).collect();
    let Some((command, rest)) = args.split_first() else {
        println!("{HELP}");
        return Ok(());
    };
    match command.as_str() {
        "help" | "--help" | "-h" => println!("{HELP}"),
        "--version" => println!("km {}", env!("CARGO_PKG_VERSION")),
        "commands" if rest.is_empty() => println!("{COMMANDS}"),
        "doctor" if rest.is_empty() => doctor()?,
        "demo" if rest.is_empty() => demo()?,
        "listen" => listen(rest)?,
        "wav" if rest.len() == 1 || (rest.len() == 2 && rest[1] == "--show-text") => {
            let file = BufReader::new(File::open(&rest[0])?);
            let text = Engine::load()?.wav(file)?;
            respond(&text, Mode::Preview, false, rest.len() == 2)?;
        }
        _ => bail!("invalid arguments; see km help"),
    }
    Ok(())
}
