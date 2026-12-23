#![forbid(unsafe_code)]
mod context;
mod desktop;
mod dictation;
mod intent;
mod kern;
mod mantle;
mod mic;
mod speech;
mod transfer;
mod ui;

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
    STOP.load(Ordering::SeqCst) || ui::holding()
}

const HELP: &str = "Kernmantle · offline English voice control for Linux

  km preview COMMAND                       Parse only, no desktop actions
  km gui                                   Open the optional desktop interface
  km demo                                  Preview three built-in speech clips
  km doctor [--desktop | --json]           Full checks or desktop capabilities
  km apps [--json]                         Launch targets and untrusted desktop inventory
  km window list --app calculator          Check calculator or mousepad on X11
  km window OP --app mousepad --apps --apply    focus, maximize, minimize, restore
  km inspect --app calculator              Inspect running MATE Calculator
  km calculate --apps --apply --confirm-two-plus-two    Enter 2+2 on a blank display
  km status KEY                            battery memory disk cpu uptime volume network
  km wav FILE [--show-text]                Preview one mono PCM16 16 kHz WAV
  km dictate [--preview | --apply --app mousepad] [--once] [--plain] [--show-text]
  km notes [--speak] [--show-text]         Local, in-memory note
  km listen --apply --write [--apps] [--web] [--speak]   Mousepad, optional Firefox transfer and readback
  km listen [--once] [--show-text]         Preview microphone commands
  km listen --apply [--apps] [--web [--search]] [--speak]     Enable live actions (also accepts --once)
  km transfer --apply --web [--write] COMMAND    Review a Firefox excerpt in GTK
  km browser --apply --web OP              Firefox new/next/previous/back/forward/reload/zoom-in/zoom-out/zoom-reset
  km browser --apply --web numbers|hide|links|headings|select N    Requires toolbar grant
  km commands                              List supported phrases

Live actions require the spoken prefix “computer”. Stop with “stop listening”
or Ctrl+C. No automatic startup. Sessions expire after five minutes (30s with
--once). --apps permits launching installed apps, which may use the network.";

const COMMANDS: &str = "Begin with “computer”, e.g. “computer open calculator and volume down”.
Use one or two different types of action, or “open Firefox and calculator”.

  Clock     what time is it · what is the date
  Sound     volume up · volume down · mute · unmute
  Media     play music · resume music · pause music · next track · previous track
  Apps      open calculator · open Firefox · open files · open terminal · open text editor
            open Chromium · open Dolphin · open Thunar · open MATE calculator
            open calendar · open settings · open VLC · see km apps for installed targets
  Status    battery · memory · disk · cpu · uptime · volume · network
  Apps      list available applications · focus mousepad · open calculator and maximize it
  Firefox   visit GitHub · previous tab · switch to the second tab · scroll down two pages
            --web permits Firefox control. --search also requires toolbar confirmation.
  Desktop   show open applications · switch back · show available menus · list the buttons
  Transfer  take this paragraph into my notes · copy the selected text to Mousepad
  Notes     start a new note · read my last sentence · finish my note · continue my note
  Writing   start dictation · type hello world · pause/resume/stop dictation · undo that
  Page      show numbers · open number five · show available links · show page headings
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
        speech::verify(&dir)
            .map(|_| "checksums match".into())
            .map_err(|_| anyhow::anyhow!("missing or invalid model, check scripts/setup")),
    );
    check(
        "recorder",
        mantle::binary("parec")
            .map(|_| "installed".to_string())
            .context("install pulseaudio-utils"),
    );
    check("default source", mantle::source().map(|_| "ready".into()));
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
    desktop::doctor(false);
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

fn respond(text: &str, mode: Mode, speak: bool, show: bool, gui: bool) -> Result<bool> {
    respond_in(text, mode, speak, show, gui, None, None)
}
fn respond_in(
    text: &str,
    mode: Mode,
    speak: bool,
    show: bool,
    gui: bool,
    mut recent: Option<&mut context::Recent>,
    grant: Option<&kern::TextGrant>,
) -> Result<bool> {
    ensure!(!text.is_empty(), "no speech recognized");
    if show {
        println!("Heard: {text}");
    }
    let decision = match recent.as_mut() {
        Some(r) => r.decide(text, mode)?,
        None => kern::decide(text, mode)?,
    };
    match decision {
        Decision::Stop => {
            if matches!(mode, Mode::Web { .. }) {
                desktop::browser::dismiss();
            }
            if gui {
                ui::event("Paused", "Stopped listening.")
            }
            println!("Stopped listening.");
            return Ok(true);
        }
        Decision::Preview(actions) => {
            let names = actions
                .into_iter()
                .map(Action::description)
                .collect::<Vec<_>>();
            if gui {
                ui::event("Preview", &names.join(" → "));
            }
            println!("Preview · {}", names.join(" → "));
        }
        Decision::Execute(permits) => {
            if gui {
                ui::event(
                    "Executing",
                    &permits
                        .iter()
                        .map(|p| p.action().description())
                        .collect::<Vec<_>>()
                        .join(" → "),
                );
            }
            if permits
                .iter()
                .any(|p| matches!(p.action(),Action::Browser(op) if op.confirmation()))
            {
                let prompt = "Click the Kernmantle button in Firefox to review and confirm.";
                if gui {
                    ui::event("Executing", prompt);
                } else {
                    eprintln!("{prompt}");
                }
            }
            let single = match permits.as_slice() {
                [only] => Some(only.action()),
                _ => None,
            };
            if matches!(single, Some(Action::Transfer(_))) && grant.is_some() {
                println!(
                    "{}",
                    transfer::run(permits.into_iter().next().unwrap(), grant)?
                );
                return Ok(false);
            }
            let result = mantle::plan(permits);
            let replies = result.completed;
            for reply in &replies {
                println!("{reply}");
            }
            if gui && !replies.is_empty() {
                ui::event("Result", &replies.join(" "));
            }
            if let Some(err) = result.failure {
                return Err(err.context(format!(
                    "completed {} of {} steps; stopped without rollback",
                    replies.len(),
                    result.total
                )));
            }
            if let (Some(r), Some(a)) = (recent, single) {
                r.remember(a);
            }
            if speak {
                if gui {
                    ui::event("Speaking", "Speaking the result");
                }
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
        respond(&text, Mode::Preview, false, false, false)?;
    }
    Ok(())
}

fn listen(args: &[String]) -> Result<()> {
    let result = session(args);
    if cancelled() && args.iter().any(|s| s == "--web") {
        desktop::browser::dismiss();
    }
    result
}

fn session(args: &[String]) -> Result<()> {
    let has = |s: &str| args.iter().any(|a| a == s);
    for a in args {
        ensure!(
            matches!(
                a.as_str(),
                "--apply"
                    | "--apps"
                    | "--once"
                    | "--speak"
                    | "--show-text"
                    | "--ui"
                    | "--web"
                    | "--search"
            ),
            "unknown listen flag; see km help"
        );
    }
    ensure!(!has("--search") || has("--web"), "--search requires --web");
    ensure!(!has("--web") || has("--apply"), "--web requires --apply");
    let mode = if has("--web") {
        Mode::Web {
            apps: has("--apps"),
            search: has("--search"),
        }
    } else if has("--apply") {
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
    let gui = has("--ui");
    ensure!(
        !gui || (once && !has("--show-text")),
        "UI requires a single private turn"
    );
    let _session = ui::claim()?;
    if gui {
        ui::watch_parent();
        ui::event("Processing", "Loading the offline model…");
    }
    ctrlc::set_handler(|| STOP.store(true, Ordering::SeqCst))?;
    let engine = Engine::with_browser(has("--web"))?;
    let deadline = Instant::now() + Duration::from_secs(if once { 30 } else { 300 });
    eprintln!(
        "{} · Ctrl+C to stop",
        match mode {
            Mode::Web { .. } => "LIVE · browser and desktop actions",
            Mode::Live { apps: true } => "LIVE · sound, media and app launches",
            Mode::Live { apps: false } => "LIVE · sound and media",
            Mode::Preview => "PREVIEW · no desktop actions",
        }
    );
    let mut recent = context::Recent::default();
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
        if gui {
            ui::event("Processing", "Checking the command…");
        }
        match respond_in(
            &text,
            mode,
            speak,
            has("--show-text"),
            gui,
            has("--apps").then_some(&mut recent),
            None,
        ) {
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
        "preview" if rest.len() == 1 => {
            respond(&rest[0], Mode::Preview, false, false, false)?;
        }
        "commands" if rest.is_empty() => println!("{COMMANDS}"),
        path if path.ends_with("/org.kernmantle.browser.json") && rest.len() == 1 => {
            desktop::browser::native(path, &rest[0])?
        }
        "transfer" => transfer::cli(rest)?,
        "browser" => {
            let p = kern::browser_cli(rest)?;
            ctrlc::set_handler(|| STOP.store(true, Ordering::SeqCst))?;
            let outcome = mantle::plan(vec![p]);
            if cancelled() {
                desktop::browser::dismiss();
            }
            if let Some(e) = outcome.failure {
                return Err(e);
            }
            println!("{}", outcome.completed.join(" "));
        }
        "window" => {
            let permit = kern::window(rest)?;
            ctrlc::set_handler(|| STOP.store(true, Ordering::SeqCst))?;
            println!("{}", desktop::windows::execute(permit)?);
        }
        "inspect" | "calculate" => {
            let permit = kern::calculator(command, rest)?;
            ctrlc::set_handler(|| STOP.store(true, Ordering::SeqCst))?;
            desktop::calculator::execute(permit)?;
        }
        "gui" if rest.is_empty() => ui::open()?,
        "doctor" if rest == ["--ui"] => desktop::report(true, Some(ui::checks())),
        "doctor" if rest.is_empty() => doctor()?,
        "doctor" if rest == ["--desktop"] || rest == ["--json"] => {
            desktop::doctor(rest == ["--json"])
        }
        "apps" if rest.is_empty() || rest == ["--json"] => desktop::apps::list(!rest.is_empty()),
        "status" if rest.len() == 1 => println!("{}", mantle::status(&rest[0])?),
        "demo" if rest.is_empty() => demo()?,
        "notes" => dictation::run(rest, true, true)?,
        "dictate" if rest.iter().any(|a| a == "--ui") => {
            if let Err(err) = dictation::run(rest, true, false) {
                if format!("{err:#}").contains("Mousepad") || format!("{err:#}").contains("editor")
                {
                    ui::event("Error","Check Mousepad before retrying. Use one focused, editable tab with the caret at the end. Preview works without X11.");
                } else {
                    ui::failure(&err);
                }
                bail!("dictation session failed")
            }
        }
        "dictate" => dictation::run(rest, true, false)?,
        "listen" if rest.iter().any(|a| a == "--write") => {
            let result = dictation::run(rest, false, false);
            if cancelled() && rest.iter().any(|a| a == "--web") {
                desktop::browser::dismiss();
            }
            result?;
        }
        "listen" if rest.iter().any(|s| s == "--ui") => {
            if let Err(err) = listen(rest) {
                ui::failure(&err);
                bail!("desktop session failed")
            }
        }
        "listen" => listen(rest)?,
        "wav" if rest.len() == 1 || (rest.len() == 2 && rest[1] == "--show-text") => {
            let file = BufReader::new(File::open(&rest[0])?);
            let text = Engine::load()?.wav(file)?;
            respond(&text, Mode::Preview, false, rest.len() == 2, false)?;
        }
        _ => bail!("invalid arguments; see km help"),
    }
    Ok(())
}
