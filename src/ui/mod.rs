//! Optional GTK shell. The only command input remains the microphone.
use crate::{mantle, speech, STOP};
use anyhow::{ensure, Context, Result};
use std::{
    env, fs,
    io::Read,
    os::{
        linux::net::SocketAddrExt,
        unix::{
            fs::MetadataExt,
            net::{SocketAddr, UnixDatagram},
            process::CommandExt,
        },
    },
    process::Command,
    sync::atomic::{AtomicBool, Ordering},
};

pub fn open() -> Result<()> {
    let exe = env::current_exe()?;
    let prefix = exe
        .parent()
        .and_then(|dir| dir.parent())
        .context("missing installation directory")?;
    let script = if prefix.ends_with("target") {
        prefix.join("../src/ui/kernmantle.py")
    } else {
        prefix.join("share/kernmantle/kernmantle.py")
    };
    ensure!(
        script.is_file(),
        "GUI unavailable. Install the desktop package or use km help."
    );
    Err(Command::new("/usr/bin/python3")
        .arg("-I")
        .arg(script)
        .arg(exe)
        .exec())
    .context("cannot start desktop interface")
}

// Kernel lifetime lock, shared by the CLI and all graphical instances.
// No stale lock file, server thread or network listener.
pub fn claim() -> Result<UnixDatagram> {
    let uid = fs::metadata("/proc/self")?.uid();
    let addr = SocketAddr::from_abstract_name(format!("kernmantle-listen-{uid}"))?;
    UnixDatagram::bind_addr(&addr).context("another listening session is active")
}

pub fn watch_parent() {
    // A private pipe owned by GTK. Neither bytes nor EOF can authorize a command.
    std::thread::spawn(|| {
        let _ = std::io::stdin().read_exact(&mut [0]);
        STOP.store(true, Ordering::SeqCst);
    });
}

pub fn checks() -> serde_json::Value {
    let model = speech::verify(&speech::model_dir()).is_ok();
    let microphone = if mantle::binary("parec").is_none() || mantle::binary("pactl").is_none() {
        "missing"
    } else if mantle::source().is_ok() {
        "available"
    } else {
        "unavailable"
    };
    serde_json::json!({"model":model,"microphone":microphone,"speech":mantle::binary("espeak-ng").is_some(),"media":mantle::binary("playerctl").is_some()})
}

pub fn event(state: &str, message: &str) {
    println!("{}", serde_json::json!({"state":state,"message":message}));
}

// Keep arbitrary native error details, environment paths and transcripts
// out of the UI. Permissions still come exclusively from KERN.
pub fn failure(err: &anyhow::Error) {
    let reason = format!("{err:#}");
    let (state, detail) = if reason.contains("app launches disabled") {
        (
            "Permission required",
            "App and window controls are off. Enable them for one live command in Settings.",
        )
    } else if reason.contains("Firefox") && !reason.contains("web search disabled") {
        ("Unsupported","Check the Firefox extension, toolbar permission and single non-private window. Verify the tab before retrying.")
    } else if reason.contains("browser control disabled") || reason.contains("web search disabled")
    {
        (
            "Permission required",
            "Enable browser control and, for a search, web search in Settings.",
        )
    } else if reason.contains("X11") {
        ("Unsupported","Window control requires a local X11 desktop, a supported window manager and one verified application window.")
    } else if reason.contains("before the command") {
        ("Error", "Say “computer” before the command.")
    } else if reason.contains("no desktop session") {
        (
            "Unsupported",
            "No supported local display for app launches.",
        )
    } else if reason.contains("application exited") || reason.contains("application disappeared") {
        ("Error", "The app could not start. Check its installation.")
    } else if reason.contains("not installed") {
        (
            "Unsupported",
            "App missing or ambiguous. Name an installed app. Files requires Nautilus.",
        )
    } else if reason.contains("another listening") {
        ("Error", "Another session is listening. Stop it first.")
    } else if reason.contains("timed out") {
        (
            "Error",
            "Timed out. Check the microphone or desktop service and try again.",
        )
    } else if reason.contains("unverified") || reason.contains("verification failed") {
        (
            "Error",
            "The action may have run, but verification failed. Check before retrying.",
        )
    } else if reason.contains("speech output failed") {
        ("Error", "Action completed. Spoken feedback failed.")
    } else if reason.contains("player") {
        (
            "Unsupported",
            "Check playerctl and use exactly one active media player.",
        )
    } else if reason.contains("pactl")
        || reason.contains("microphone")
        || reason.contains("recorder")
    {
        (
            "Error",
            "Check the local audio service and microphone, then refresh diagnostics.",
        )
    } else if reason.contains("cancelled") {
        (
            "Paused",
            "Cancelled. Already dispatched actions may finish.",
        )
    } else if reason.contains("unknown command")
        || reason.contains("English command")
        || reason.contains("speech recognized")
    {
        (
            "Error",
            "Command not recognized. Try “computer what time is it”.",
        )
    } else {
        (
            "Error",
            "Request failed. Check Commands and refresh diagnostics.",
        )
    };
    let prefix = if reason.contains("completed 1 of 2") {
        "One of two steps completed. "
    } else {
        ""
    };
    event(state, &format!("{prefix}{detail}"));
}

// The private GTK pipe can suspend capture or request a fresh focus
// check. It never carries text, target names or desktop commands.
static HOLD: AtomicBool = AtomicBool::new(false);
static RESUME: AtomicBool = AtomicBool::new(false);
pub fn holding() -> bool {
    HOLD.load(Ordering::Acquire)
}
pub fn resume_requested() -> bool {
    RESUME.swap(false, Ordering::AcqRel)
}
pub fn release() {
    HOLD.store(false, Ordering::Release)
}
pub fn watch_dictation() {
    std::thread::spawn(|| {
        let mut key = [0u8];
        while std::io::stdin().read_exact(&mut key).is_ok() {
            match key[0] {
                b'p' => HOLD.store(true, Ordering::Release),
                b'r' => {
                    HOLD.store(true, Ordering::Release);
                    RESUME.store(true, Ordering::Release);
                }
                _ => break,
            }
        }
        STOP.store(true, Ordering::SeqCst);
    });
}
