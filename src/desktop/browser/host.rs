//! Firefox owns the native host's lifetime. No TCP port or persistent socket file.
//! Dispatch requires a live km peer through preparation and explicit commit.
use anyhow::{bail, ensure, Context, Result};
use serde_json::{json, Value};
use std::{
    env, fs,
    io::{self, Read, Write},
    os::{
        linux::net::SocketAddrExt,
        unix::{
            fs::MetadataExt,
            net::{SocketAddr, UnixListener, UnixStream},
        },
    },
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

const ID: &str = "browser@kernmantle.local";
const MANIFEST: &str = "org.kernmantle.browser.json";
const POLL: Duration = Duration::from_millis(80);

fn address() -> Result<SocketAddr> {
    let uid = rustix::process::getuid().as_raw();
    Ok(SocketAddr::from_abstract_name(format!(
        "kernmantle-firefox-v1-{uid}"
    ))?)
}

fn verify(socket: &UnixStream) -> Result<()> {
    let peer = rustix::net::sockopt::socket_peercred(socket)?;
    ensure!(
        peer.uid == rustix::process::getuid(),
        "browser uid mismatch"
    );
    let exe = fs::metadata(format!("/proc/{}/exe", peer.pid.as_raw_nonzero()))?;
    let me = fs::metadata("/proc/self/exe")?;
    ensure!(
        (me.dev(), me.ino()) == (exe.dev(), exe.ino()),
        "restart the Firefox bridge with the current km binary"
    );
    socket.set_read_timeout(Some(POLL))?;
    socket.set_write_timeout(Some(Duration::from_secs(1)))?;
    Ok(())
}

pub(super) fn connect() -> Result<UnixStream> {
    let socket = UnixStream::connect_addr(&address()?)
        .context("Firefox bridge unavailable; enable the extension in one profile")?;
    verify(&socket)?;
    Ok(socket)
}

fn send(mut out: impl Write, msg: &Value) -> Result<()> {
    let data = serde_json::to_vec(msg)?;
    ensure!(data.len() <= 4096, "browser message too large");
    out.write_all(&(data.len() as u32).to_ne_bytes())?;
    out.write_all(&data)?;
    out.flush()?;
    Ok(())
}

fn read(mut input: impl Read) -> Result<Value> {
    let mut len = [0; 4];
    input.read_exact(&mut len)?;
    let size = u32::from_ne_bytes(len) as usize;
    ensure!((1..=4096).contains(&size), "invalid browser message size");
    let mut data = vec![0; size];
    input.read_exact(&mut data)?;
    Ok(serde_json::from_slice(&data)?)
}

// Wait only for the start of a packet. Never restart a partial frame.
fn receive(mut socket: &UnixStream, end: Instant) -> Result<Value> {
    let mut first = [0];
    while Instant::now() < end {
        ensure!(!crate::cancelled(), "cancelled");
        match socket.read_exact(&mut first) {
            Ok(()) => return read(first.as_slice().chain(socket)),
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                ) =>
            {
                continue
            }
            Err(e) => return Err(e.into()),
        }
    }
    bail!("Firefox bridge timed out")
}

fn checked(msg: &Value, state: &str) -> Result<()> {
    match msg["state"].as_str() {
        Some(s) if s == state => Ok(()),
        Some("ambiguous") => bail!("Firefox needs a single normal non-private window"),
        Some("denied") => bail!("Firefox confirmation declined or expired"),
        Some("changed") => bail!("Firefox target changed; command stopped"),
        Some("stale") => bail!("Firefox numbers expired or changed; say show numbers again"),
        Some("grant") => bail!("click the Kernmantle toolbar button on a normal page first"),
        _ => bail!("Firefox operation unsupported or unverified"),
    }
}

// Cancellation can only remove UI. Do not wait for a response after SIGINT.
pub fn dismiss() {
    if let Ok(socket) = connect() {
        let _ = send(socket, &json!("dismiss"));
    }
}

pub(super) fn request(cmd: Value, approval: bool) -> Result<Value> {
    let socket = connect()?;
    let end = Instant::now() + Duration::from_secs(if approval { 22 } else { 4 });
    send(&socket, &cmd)?;
    checked(&receive(&socket, end)?, "ready")?;
    ensure!(!crate::cancelled() && Instant::now() < end, "cancelled");
    send(&socket, &json!("commit"))?;
    let msg = receive(&socket, Instant::now() + Duration::from_secs(5))?;
    checked(&msg, "done")?;
    Ok(msg)
}

fn relay(client: UnixStream, id: u64, replies: &mpsc::Receiver<Value>) -> Result<()> {
    verify(&client)?;
    let Ok(op) = read(&client) else { return Ok(()) }; // preflight
    let post = |msg: &Value| send(io::stdout().lock(), msg);
    if op == "dismiss" {
        return post(&json!({"dismiss":true}));
    }
    post(&json!({"id":id,"prepare":op}))?;
    for stage in ["ready", "done"] {
        let limit = Instant::now() + Duration::from_secs(if stage == "ready" { 22 } else { 6 });
        loop {
            let msg = replies.recv_timeout(limit.saturating_duration_since(Instant::now()))?;
            if msg["id"] != id {
                continue;
            }
            send(&client, &msg)?;
            if msg["state"] != stage {
                return Ok(());
            }
            break;
        }
        if stage == "ready" {
            ensure!(read(&client)? == "commit", "client cancelled");
            post(&json!({"id":id,"commit":true}))?;
        }
    }
    Ok(())
}

fn manifest() -> Result<std::path::PathBuf> {
    let expected = std::path::PathBuf::from(env::var_os("HOME").context("missing HOME")?)
        .join(".mozilla/native-messaging-hosts")
        .join(MANIFEST);
    Ok(expected)
}

pub(super) fn installed() -> Result<()> {
    let data: Value = serde_json::from_slice(
        &fs::read(manifest()?).context("install the Firefox bridge before launching")?,
    )?;
    ensure!(
        data["path"] == env::current_exe()?.to_str().context("invalid km path")?
            && data["allowed_extensions"] == json!([ID]),
        "update the Firefox native host registration"
    );
    Ok(())
}

pub fn native(path: &str, extension: &str) -> Result<()> {
    let expected = manifest()?;
    ensure!(
        extension == ID && expected == std::path::Path::new(path),
        "unexpected native host identity"
    );
    let listener =
        UnixListener::bind_addr(&address()?).context("another Firefox bridge is active")?;
    let (tx, rx) = mpsc::sync_channel(4);
    thread::spawn(move || {
        let mut input = io::stdin().lock();
        while let Ok(value) = read(&mut input) {
            if tx.try_send(value).is_err() {
                break;
            }
        }
        std::process::exit(0)
    });
    for (idx, client) in listener.incoming().enumerate() {
        let id = idx as u64 + 1;
        if relay(client?, id, &rx).is_err() {
            send(io::stdout().lock(), &json!({"id":id,"abort":true}))?;
        }
    }
    Ok(())
}
