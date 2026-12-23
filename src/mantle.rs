//! Linux adapters. All external arguments originate in enums or validated local
//! device state. A transcript is never passed to a command interpreter.
use crate::{
    cancelled,
    kern::{Action, App, Media, Permit, Sound},
};
use anyhow::{bail, ensure, Context, Result};
use std::{
    env, fs,
    io::{Read, Write},
    os::unix::fs::{MetadataExt, PermissionsExt},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, Instant},
};

pub fn binary(name: &str) -> Option<PathBuf> {
    env::split_paths(&env::var_os("PATH")?)
        .filter(|p| p.is_absolute())
        .map(|p| p.join(name))
        .find(|p| fs::metadata(p).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0))
}

// Audio must connect to one local Unix socket, even if the Pulse client has
// network defaults. PipeWire's Pulse compatibility service uses the same path.
fn server() -> Result<String> {
    if let Ok(s) = env::var("PULSE_SERVER") {
        ensure!(
            s.starts_with("unix:/") && !s.contains(char::is_whitespace),
            "only a local unix:/ Pulse socket is supported"
        );
        return Ok(s);
    }
    let dir = env::var("XDG_RUNTIME_DIR")
        .context("no XDG_RUNTIME_DIR; run in a Linux desktop session")?;
    ensure!(
        dir.starts_with('/') && !dir.contains(char::is_whitespace),
        "invalid XDG_RUNTIME_DIR"
    );
    Ok(format!("unix:{dir}/pulse/native"))
}

fn helper(name: &str) -> Result<Command> {
    let mut command =
        Command::new(binary(name).with_context(|| format!("{name} missing; run km doctor"))?);
    command
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .env("LC_ALL", "C");
    if matches!(name, "pactl" | "parec" | "espeak-ng") {
        command.env("PULSE_SERVER", server()?);
    }
    Ok(command)
}

pub struct Managed(pub Child);
impl Drop for Managed {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn run(name: &str, args: &[&str]) -> Result<String> {
    run_input(name, args, None)
}

fn run_input(name: &str, args: &[&str], input: Option<&str>) -> Result<String> {
    let mut cmd = helper(name)?;
    if input.is_some() {
        cmd.stdin(Stdio::piped());
    }
    let limit = if name == "espeak-ng" { 10 } else { 3 };
    ensure!(!cancelled(), "cancelled");
    let mut child = Managed(
        cmd.args(args)
            .stdout(Stdio::piped())
            .spawn()
            .with_context(|| format!("cannot start {name}"))?,
    );
    if let Some(text) = input {
        child
            .0
            .stdin
            .take()
            .context("missing speech input")?
            .write_all(text.as_bytes())?;
    }
    // A helper descendant could keep the write end open after exit.
    rustix::fs::fcntl_setfl(
        child.0.stdout.as_ref().unwrap(),
        rustix::fs::OFlags::NONBLOCK,
    )?;
    let started = Instant::now();
    loop {
        ensure!(!cancelled(), "cancelled");
        if let Some(status) = child.0.try_wait()? {
            ensure!(
                status.success(),
                "{name} failed; check your audio session or active media player with km doctor"
            );
            let mut output = String::new();
            child
                .0
                .stdout
                .take()
                .unwrap()
                .take(8192)
                .read_to_string(&mut output)?;
            ensure!(output.len() < 8192, "unexpected output from {name}");
            return Ok(output.trim().into());
        }
        ensure!(
            started.elapsed() < Duration::from_secs(limit),
            "{name} timed out"
        );
        thread::sleep(Duration::from_millis(10));
    }
}

pub fn source() -> Result<String> {
    let name = run("pactl", &["get-default-source"])?;
    validate_name(&name)?;
    ensure!(
        !name.ends_with(".monitor"),
        "select a microphone instead of a playback monitor"
    );
    ensure!(
        run("pactl", &["get-source-mute", &name])? == "Mute: no",
        "default microphone is muted"
    );
    Ok(name)
}

pub fn record() -> Result<Managed> {
    let device = source()?;
    let child = helper("parec")?
        .args([
            "--raw",
            "--rate=16000",
            "--channels=1",
            "--format=s16le",
            "--latency-msec=40",
            "--process-time-msec=20",
            "--client-name=Kernmantle",
            "--device",
            &device,
        ])
        .stdout(Stdio::piped())
        .spawn()
        .context("unable to start microphone")?;
    Ok(Managed(child))
}

fn validate_name(s: &str) -> Result<()> {
    ensure!(
        !s.is_empty()
            && !s.starts_with('-')
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"_.-".contains(&b)),
        "unexpected device or player name"
    );
    Ok(())
}

fn sink() -> Result<String> {
    let name = run("pactl", &["get-default-sink"])?;
    validate_name(&name)?;
    Ok(name)
}

fn levels(output: &str) -> Result<Vec<u32>> {
    let values = output
        .split_whitespace()
        .filter_map(|s| s.strip_suffix('%'))
        .map(str::parse::<u32>)
        .collect::<Result<Vec<_>, _>>()?;
    ensure!(
        !values.is_empty() && values.len() <= 32,
        "unrecognized sink volume"
    );
    Ok(values)
}

fn next_levels(current: &[u32], up: bool) -> Result<Vec<u32>> {
    ensure!(
        current.iter().all(|&p| p <= 100),
        "output above 100%; lower it manually first"
    );
    Ok(current
        .iter()
        .map(|&p| {
            if up {
                (p + 5).min(100)
            } else {
                p.saturating_sub(5)
            }
        })
        .collect())
}

pub fn output_status() -> Result<String> {
    let name = sink()?;
    let v = levels(&run("pactl", &["get-sink-volume", &name])?)?;
    let m = run("pactl", &["get-sink-mute", &name])?;
    ensure!(
        matches!(m.as_str(), "Mute: yes" | "Mute: no"),
        "invalid mute state"
    );
    Ok(format!("{v:?}% · {m}"))
}

fn sound(change: Sound) -> Result<String> {
    let target = sink()?;
    match change {
        Sound::Mute | Sound::Unmute => {
            let mute = change == Sound::Mute;
            run(
                "pactl",
                &["set-sink-mute", &target, if mute { "1" } else { "0" }],
            )?;
            let result = run("pactl", &["get-sink-mute", &target])?;
            ensure!(
                result == if mute { "Mute: yes" } else { "Mute: no" },
                "mute state unverified"
            );
            Ok(if mute { "Muted." } else { "Unmuted." }.into())
        }
        Sound::Louder | Sound::Quieter => {
            let read = || levels(&run("pactl", &["get-sink-volume", &target])?);
            let wanted = next_levels(&read()?, change == Sound::Louder)?;
            let values: Vec<_> = wanted.iter().map(|p| format!("{p}%")).collect();
            let mut args = vec!["set-sink-volume", target.as_str()];
            args.extend(values.iter().map(String::as_str));
            run("pactl", &args)?;
            ensure!(read()? == wanted, "volume changed but verification failed");
            Ok(format!("Volume {} percent.", wanted.iter().max().unwrap()))
        }
    }
}

fn single_player() -> Result<String> {
    let players = run("playerctl", &["--list-all"])?;
    ensure!(
        players.lines().count() == 1,
        "expected exactly one media player"
    );
    validate_name(&players)?;
    Ok(players)
}
fn player(action: Media) -> Result<String> {
    let players = single_player()?;
    let verb = match action {
        Media::Play => "play",
        Media::Pause => "pause",
        Media::Next => "next",
        Media::Previous => "previous",
    };
    run("playerctl", &["--player", &players, verb])?;
    if matches!(action, Media::Play | Media::Pause) {
        let expected = if action == Media::Play {
            "Playing"
        } else {
            "Paused"
        };
        for _ in 0..3 {
            if run("playerctl", &["--player", &players, "status"])? == expected {
                return Ok(format!("{expected}."));
            }
            thread::sleep(Duration::from_millis(80));
        }
        bail!("player state unverified");
    }
    Ok(format!("Sent {verb} to the player."))
}

pub use crate::desktop::app_registry::APPS;
use crate::desktop::app_registry::{new_window, resolve_app};

pub fn app_path(app: App) -> Option<&'static str> {
    resolve_app(app, |p| {
        fs::metadata(Path::new(p)).is_ok_and(|m| {
            m.is_file()
                && m.permissions().mode() & 0o111 != 0
                && m.mode() & 0o022 == 0
                && fs::metadata("/usr/bin").is_ok_and(|root| root.uid() == m.uid())
        })
    })
}

// Launching many persistent GUI processes must not grow an unbounded
// number of child waiters in a listening session.
static RUNNING: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
const MAX_CHILDREN: usize = 8;
fn launch(app: App, args: &[&str]) -> Result<String> {
    ensure!(crate::desktop::graphical(), "no desktop session");
    let path = app_path(app).context("approved application not installed or ambiguous")?;
    ensure!(!cancelled(), "cancelled");
    ensure!(
        RUNNING.load(std::sync::atomic::Ordering::Relaxed) < MAX_CHILDREN,
        "launch limit reached"
    );
    let expected = fs::metadata(path).context("application disappeared before launch")?;
    ensure!(
        expected.mode() & 0o022 == 0 && expected.uid() == fs::metadata("/usr/bin")?.uid(),
        "unsafe application permissions"
    );
    let mut child = Command::new(path)
        .args(args)
        .env("PATH", "/usr/bin:/bin")
        .current_dir("/")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    thread::sleep(Duration::from_millis(100));
    let mut verified = false;
    if let Some(status) = child.try_wait()? {
        ensure!(status.success(), "application exited with {status}");
    } else {
        // Wrappers may exec another program or hand off to a running
        // instance. Only claim process identity on a direct inode match.
        verified = fs::metadata(format!("/proc/{}/exe", child.id()))
            .is_ok_and(|actual| actual.dev() == expected.dev() && actual.ino() == expected.ino());
        RUNNING.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        thread::spawn(move || {
            let _ = child.wait();
            RUNNING.fetch_sub(1, std::sync::atomic::Ordering::Relaxed);
        });
    }
    let name = Action::Open(app).label().trim_start_matches("open ");
    Ok(if verified {
        format!("Started {name}. Process verified.")
    } else {
        format!("Launch requested for {name}. Window not verified.")
    })
}

pub fn speak(reply: &str) -> Result<()> {
    ensure!(reply.len() <= 4096, "speech feedback too long");
    run_input("espeak-ng", &["-s", "165", "--stdin"], Some(reply))?;
    Ok(())
}

/// Preflight only performs reads. Re-resolve the live device or application
/// at dispatch because a desktop may change after the check.
fn preflight(action: Action) -> Result<()> {
    match action {
        Action::Transfer(_) => crate::desktop::browser::preflight()?,
        Action::Browser(op) => {
            if let Some(a) = op.external_app() {
                return preflight(Action::Open(a));
            }
            crate::desktop::browser::preflight()?;
        }
        Action::Navigate(_) | Action::Apps | Action::Inspect(_) => {}
        Action::Window(_, a) => crate::desktop::windows::preflight(a)?,
        Action::Open(a) | Action::NewWindow(a) => {
            if matches!(action, Action::NewWindow(_)) {
                new_window(a)?;
            }
            ensure!(
                app_path(a).is_some(),
                "approved application not installed or ambiguous"
            );
            ensure!(crate::desktop::graphical(), "no desktop session");
        }
        Action::Player(_) => {
            single_player()?;
        }
        Action::Volume(Sound::Louder | Sound::Quieter) => {
            let v = levels(&run("pactl", &["get-sink-volume", &sink()?])?)?;
            next_levels(&v, true)?;
        }
        Action::Volume(_) => {
            output_status()?;
        }
        Action::Status(q) => {
            q.read()?;
        }
        Action::Time | Action::Date => {}
    }
    Ok(())
}

#[derive(Debug)]
pub struct Outcome {
    pub completed: Vec<String>,
    pub total: usize,
    pub failure: Option<anyhow::Error>,
}

pub fn status(key: &str) -> Result<String> {
    execute(crate::kern::status(key)?)
}

pub fn plan(permits: Vec<Permit>) -> Outcome {
    use crate::desktop::browser;
    let starting = matches!(permits.as_slice(), [a,b] if a.action()==Action::Open(App::Firefox) && matches!(b.action(),Action::Browser(_)));
    if !starting {
        return process(permits, preflight, execute, cancelled);
    }
    // The two permissions were issued together. If already connected,
    // verify and surface that window instead of creating a second target.
    let attached = browser::connected();
    process(
        permits,
        |action| match action {
            Action::Browser(_) if !attached => browser::installed(),
            _ => preflight(action),
        },
        |permit| match permit.action() {
            Action::Open(App::Firefox) if attached => {
                permit.consume();
                browser::focus()
            }
            Action::Browser(_) => {
                browser::wait_ready()?;
                execute(permit)
            }
            _ => execute(permit),
        },
        cancelled,
    )
}

fn process(
    permits: Vec<Permit>,
    check: impl Fn(Action) -> Result<()>,
    mut dispatch: impl FnMut(Permit) -> Result<String>,
    stop: impl Fn() -> bool,
) -> Outcome {
    let total = permits.len();
    let mut completed = Vec::new();
    let failure = (|| -> Result<()> {
        if total > 1 {
            let launches = permits
                .iter()
                .filter(|p| matches!(p.action(), Action::Open(_) | Action::NewWindow(_)))
                .count();
            ensure!(
                RUNNING.load(std::sync::atomic::Ordering::Relaxed) + launches <= MAX_CHILDREN,
                "launch limit reached"
            );
            for p in &permits {
                ensure!(!stop(), "cancelled");
                check(p.action())
                    .with_context(|| format!("preflight failed for {}", p.action().label()))?;
            }
        }
        for permit in permits {
            ensure!(!stop(), "cancelled");
            completed.push(dispatch(permit)?);
        }
        Ok(())
    })()
    .err();
    Outcome {
        completed,
        total,
        failure,
    }
}

fn execute(permit: Permit) -> Result<String> {
    ensure!(!cancelled(), "cancelled");
    if matches!(permit.action(), Action::Window(..)) {
        return crate::desktop::windows::execute(permit.into_window()?);
    }
    if matches!(permit.action(), Action::Transfer(_)) {
        return crate::transfer::run(permit, None);
    }
    match permit.consume() {
        Action::Transfer(_) => unreachable!(),
        Action::Status(q) => Ok(q.read()?.to_string()),
        Action::Time => Ok(chrono::Local::now().format("It is %H:%M.").to_string()),
        Action::Date => Ok(chrono::Local::now()
            .format("Today is %A, %B %-d.")
            .to_string()),
        Action::Browser(op) => {
            if let crate::desktop::browser::Op::Visit(a, url) = op {
                if a != App::Firefox {
                    launch(a, &["--new-tab", url.get()])?;
                    return Ok("Website launch requested. Tab not verified.".into());
                }
            }
            crate::desktop::browser::execute(op)
        }
        Action::Window(..) => unreachable!(),
        Action::Navigate(crate::desktop::navigation::Request::List) => {
            crate::desktop::navigation::list()
        }
        Action::Navigate(_) => bail!("switching requires an active application context"),
        Action::Inspect(view) => crate::desktop::controls::inspect(view),
        Action::Apps => Ok(crate::desktop::apps::available()),
        Action::Open(app) => launch(app, app.args()),
        Action::NewWindow(app) => launch(app, new_window(app)?),
        Action::Volume(change) => sound(change),
        Action::Player(change) => player(change),
    }
}

pub fn edit(
    target: &mut crate::desktop::text::Editor,
    permit: crate::kern::TextPermit<'_>,
) -> Result<()> {
    target.apply(permit)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn permits() -> Vec<Permit> {
        let crate::kern::Decision::Execute(p) = crate::kern::decide(
            "computer what time is it and what is the date",
            crate::kern::Mode::Live { apps: false },
        )
        .unwrap() else {
            panic!()
        };
        p
    }
    #[test]
    fn no_files_fallback_or_ambiguous_file_manager() {
        let only_thunar = |p: &str| p == "/usr/bin/thunar";
        assert_eq!(resolve_app(App::Files, only_thunar), None);
        assert_eq!(resolve_app(App::Files, |_| true), Some("/usr/bin/nautilus"));
        assert_eq!(
            resolve_app(App::FileManager, only_thunar),
            Some("/usr/bin/thunar")
        );
        assert_eq!(resolve_app(App::FileManager, |_| true), None);
        assert_eq!(resolve_app(App::Editor, |_| true), None);
        assert_eq!(resolve_app(App::Calculator, |_| true), None);
        assert_eq!(
            resolve_app(App::Editor, |p| p.ends_with("/kate")),
            Some("/usr/bin/kate")
        );
    }

    #[test]
    fn preflight_before_dispatch() {
        let result = process(
            permits(),
            |a| {
                ensure!(a != Action::Date, "missing capability");
                Ok(())
            },
            |_| panic!("dispatched"),
            || false,
        );
        assert!(result.failure.is_some() && result.completed.is_empty());
    }
    #[test]
    fn stop_and_report_partial() {
        let result = process(
            permits(),
            preflight,
            |p| {
                ensure!(p.action() != Action::Date, "unavailable");
                execute(p)
            },
            || false,
        );
        assert_eq!(result.completed.len(), 1);
        assert!(result.failure.is_some());
        let stopped = std::cell::Cell::new(false);
        let result = process(
            permits(),
            preflight,
            |p| {
                stopped.set(true);
                execute(p)
            },
            || stopped.get(),
        );
        assert_eq!(result.completed.len(), 1);
        assert_eq!(result.failure.unwrap().to_string(), "cancelled");
        let mut called = 0;
        let result = process(
            permits(),
            preflight,
            |_| {
                called += 1;
                bail!("failed")
            },
            || false,
        );
        assert!(result.failure.is_some());
        assert_eq!(called, 1);
    }
    #[test]
    fn volume_is_bounded() {
        let s = "Volume: front-left: 65536 / 100% / 0.0 dB, front-right: 1310 / 2% / -1 dB";
        let v = levels(s).unwrap();
        assert_eq!(next_levels(&v, true).unwrap(), [100, 7]);
        assert_eq!(next_levels(&v, false).unwrap(), [95, 0]);
        assert!(next_levels(&[105], true).is_err());
        assert!(levels("balance 0").is_err());
    }

    #[test]
    fn reject_external_options() {
        for s in ["--help", "", "one\ntwo", "$SHELL", "bad;id", "a,b", "*"] {
            assert!(validate_name(s).is_err());
        }
        assert!(validate_name("alsa_output.pci-1.analog-stereo").is_ok());
    }
}
