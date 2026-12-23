//! X11 only. Use server-side XRes ownership rather than trusting window
//! titles, WM_CLASS, or client-supplied _NET_WM_PID.
use super::{bus, State};
use crate::{
    cancelled,
    kern::{Binding, WindowOp, WindowPermit},
};
use anyhow::{ensure, Context, Result};
use std::{
    env, fs, net::Shutdown, os::unix::net::UnixStream, path::Path, sync::mpsc, thread,
    time::Duration,
};
use x11rb::{
    connection::Connection,
    protocol::{
        res::{ClientIdMask, ClientIdSpec, ConnectionExt as _},
        xproto::*,
    },
    rust_connection::{DefaultStream, RustConnection},
};
use WindowOp::*;

#[derive(Debug)]
struct Unsupported;
impl std::fmt::Display for Unsupported {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "unsupported: use a local X11 session with EWMH and XRes 1.2"
        )
    }
}
impl std::error::Error for Unsupported {}

struct Display {
    c: RustConnection,
    root: Window,
}
fn with_display<T>(op: impl FnOnce(Display) -> Result<T>) -> Result<T> {
    let display = env::var("DISPLAY").map_err(|_| Unsupported)?;
    let local = display.strip_prefix(':').context(Unsupported)?;
    let (id, screen) = local.split_once('.').unwrap_or((local, "0"));
    let n = id.parse::<u16>()?;
    let screen = screen.parse::<usize>()?;
    let raw = bus::bounded(300, async {
        Ok(
            async_io::Async::<UnixStream>::connect(format!("/tmp/.X11-unix/X{n}"))
                .await?
                .into_inner()?,
        )
    })?;
    let abort = raw.try_clone()?;
    let (stream, (family, addr)) = DefaultStream::from_unix_stream(raw)?;
    let (name, data) = x11rb_protocol::xauth::get_auth(family, &addr, n)?.unwrap_or_default();
    let (done, rx) = mpsc::channel::<()>();
    // Shut down even a stuck handshake or reply without leaking a worker.
    thread::scope(|s| {
        s.spawn(move || {
            for _ in 0..100 {
                if rx.recv_timeout(Duration::from_millis(20))
                    != Err(mpsc::RecvTimeoutError::Timeout)
                {
                    return;
                }
                if cancelled() {
                    break;
                }
            }
            let _ = abort.shutdown(Shutdown::Both);
        });
        let _guard = done;
        let c = RustConnection::connect_to_stream_with_auth_info(stream, screen, name, data)?;
        let root = c.setup().roots.get(screen).context("unknown screen")?.root;
        op(Display { c, root })
    })
}

impl Display {
    fn atom(&self, name: &str) -> Result<u32> {
        let a = self.c.intern_atom(true, name.as_bytes())?.reply()?.atom;
        ensure!(a != 0, Unsupported);
        Ok(a)
    }
    fn property(&self, w: Window, key: &str, ty: AtomEnum) -> Result<Vec<u32>> {
        let r = self
            .c
            .get_property(false, w, self.atom(key)?, ty, 0, 512)?
            .reply()?;
        ensure!(r.bytes_after == 0, "window property limit");
        if r.type_ == 0 {
            return Ok(vec![]);
        }
        let values = r.value32().context("invalid window property")?.collect();
        Ok(values)
    }
    fn supported(&self) -> Result<()> {
        let list = self.property(self.root, "_NET_SUPPORTED", AtomEnum::ATOM)?;
        for name in [
            "_NET_CLIENT_LIST",
            "_NET_ACTIVE_WINDOW",
            "_NET_WM_STATE",
            "_NET_WM_STATE_MAXIMIZED_HORZ",
            "_NET_WM_STATE_MAXIMIZED_VERT",
            "_NET_WM_STATE_HIDDEN",
        ] {
            ensure!(list.contains(&self.atom(name)?), Unsupported);
        }
        let v = self.c.res_query_version(1, 2)?.reply()?;
        ensure!((v.server_major, v.server_minor) >= (1, 2), Unsupported);
        Ok(())
    }
    fn target(&self, exe: &Path) -> Result<(Window, u32)> {
        let mut target = None;
        for w in self.property(self.root, "_NET_CLIENT_LIST", AtomEnum::WINDOW)? {
            let reply = self
                .c
                .res_query_client_ids(&[ClientIdSpec {
                    client: w,
                    mask: ClientIdMask::LOCAL_CLIENT_PID,
                }])?
                .reply()?;
            let Some(&pid) = reply.ids.first().and_then(|id| id.value.first()) else {
                continue;
            };
            if !fs::read_link(format!("/proc/{pid}/exe")).is_ok_and(|p| p == exe) {
                continue;
            }
            ensure!(target.is_none(), "ambiguous application windows");
            ensure!(
                self.property(w, "_NET_WM_WINDOW_TYPE", AtomEnum::ATOM)?
                    == [self.atom("_NET_WM_WINDOW_TYPE_NORMAL")?],
                "unsupported dialog"
            );
            target = Some((w, pid));
        }
        target.context("no approved application window")
    }
    fn state(&self, w: Window) -> Result<(bool, bool, bool, bool)> {
        // XFWM 4.20 can pad the single active XID with a zero word.
        let ids = self.property(self.root, "_NET_ACTIVE_WINDOW", AtomEnum::WINDOW)?;
        let active = ids == [w] || ids == [w, 0];
        let flags = self.property(w, "_NET_WM_STATE", AtomEnum::ATOM)?;
        let has = |key| -> Result<bool> { Ok(flags.contains(&self.atom(key)?)) };
        Ok((
            active,
            has("_NET_WM_STATE_HIDDEN")?,
            has("_NET_WM_STATE_MAXIMIZED_HORZ")?,
            has("_NET_WM_STATE_MAXIMIZED_VERT")?,
        ))
    }
    fn apply(&self, permit: WindowPermit) -> Result<String> {
        self.supported()?;
        let (op, path, expected) = permit.consume();
        let canonical = fs::canonicalize(path)?;
        let exe = canonical.as_path();
        let mut attempts = 0;
        let target = loop {
            ensure!(!cancelled(), "cancelled");
            match self.target(exe) {
                Err(e)
                    if e.to_string() == "no approved application window"
                        && op != List
                        && attempts < 18 =>
                {
                    attempts += 1;
                    thread::sleep(Duration::from_millis(75));
                }
                result => break result?,
            }
        };
        let valid = || -> Result<bool> {
            Ok(match expected {
                None => true,
                Some(Binding::Existing(id)) => id == target,
                Some(Binding::Active(id)) => id == target && self.state(id.0)?.0,
                Some(Binding::Switch { from, to }) => {
                    to == target
                        && self.state(from.0)?.0
                        && self
                            .c
                            .res_query_client_ids(&[ClientIdSpec {
                                client: from.0,
                                mask: ClientIdMask::LOCAL_CLIENT_PID,
                            }])?
                            .reply()?
                            .ids
                            .first()
                            .and_then(|i| i.value.first())
                            == Some(&from.1)
                }
            })
        };
        ensure!(valid()?, "window context expired");
        let w = target.0;
        let (active, hidden, h, v) = self.state(w)?;
        if op == List {
            return Ok(format!(
                "Approved window · active={active} minimized={hidden} maximized={}",
                h && v
            ));
        }
        if op == Maximize {
            let allowed = self.property(w, "_NET_WM_ALLOWED_ACTIONS", AtomEnum::ATOM)?;
            ensure!(
                allowed.contains(&self.atom("_NET_WM_ACTION_MAXIMIZE_HORZ")?)
                    && allowed.contains(&self.atom("_NET_WM_ACTION_MAXIMIZE_VERT")?),
                "unsupported: window does not allow maximizing"
            );
            let hints = self.property(w, "WM_NORMAL_HINTS", AtomEnum::WM_SIZE_HINTS)?;
            if hints.len() >= 9 && hints[0] & 48 == 48 && hints[5..7] == hints[7..9] {
                anyhow::bail!("unsupported: window has a fixed size");
            }
        }
        let (key, data) = match op {
            Focus => ("_NET_ACTIVE_WINDOW", [2, 0, 0, 0, 0]),
            Minimize => ("WM_CHANGE_STATE", [3, 0, 0, 0, 0]),
            Maximize | Restore => (
                "_NET_WM_STATE",
                [
                    (op == Maximize) as u32,
                    self.atom("_NET_WM_STATE_MAXIMIZED_HORZ")?,
                    self.atom("_NET_WM_STATE_MAXIMIZED_VERT")?,
                    2,
                    0,
                ],
            ),
            List => unreachable!(),
        };
        let event = ClientMessageEvent::new(32, w, self.atom(key)?, data);
        ensure!(
            self.target(exe)? == target && valid()? && !cancelled(),
            "cancelled or stale window"
        );
        self.c
            .send_event(
                false,
                self.root,
                EventMask::SUBSTRUCTURE_NOTIFY | EventMask::SUBSTRUCTURE_REDIRECT,
                event,
            )?
            .check()?;
        for _ in 0..20 {
            ensure!(!cancelled(), "cancelled");
            let (active, hidden, h, v) = self.state(w)?;
            if match op {
                Focus => active && !hidden,
                Minimize => hidden,
                Maximize => h && v,
                Restore => !h && !v,
                List => false,
            } {
                ensure!(self.target(exe)? == target, "window changed");
                return Ok(format!("Verified {op:?} on approved window."));
            }
            thread::sleep(Duration::from_millis(30));
        }
        anyhow::bail!("{op:?} sent but not verified ({:?})", self.state(w)?)
    }
}
pub(super) fn probe() -> (State, bool, State) {
    with_display(|d| {
        let xwayland = d.c.query_extension(b"XWAYLAND")?.reply()?.present;
        Ok((
            State::Available,
            xwayland,
            if d.supported().is_ok() {
                State::Available
            } else {
                State::Unsupported
            },
        ))
    })
    .unwrap_or((State::Unavailable, false, State::Unsupported))
}
pub(super) fn x11_only() -> Result<()> {
    ensure!(
        env::var_os("WAYLAND_DISPLAY").is_none()
            && !matches!(
                super::socket("WAYLAND_DISPLAY", "wayland-0"),
                State::Available
            )
            && env::var("XDG_SESSION_TYPE").map_or(true, |s| s == "x11"),
        Unsupported
    );
    Ok(())
}
pub fn executable(app: crate::kern::App) -> Result<&'static str> {
    use crate::kern::App;
    let path = crate::mantle::app_path(app).context("application not installed or ambiguous")?;
    ensure!(
        !matches!(app, App::Office | App::Writer | App::Calc | App::Impress),
        "shared Office process cannot verify this window"
    );
    Ok(match app {
        App::Firefox if path.ends_with("-esr") => "/usr/lib/firefox-esr/firefox-esr",
        App::Chromium => "/usr/lib/chromium/chromium",
        App::Chrome => "/opt/google/chrome/chrome",
        App::Code => "/usr/share/code/code",
        _ => path,
    })
}

pub fn preflight(app: crate::kern::App) -> Result<()> {
    x11_only()?;
    executable(app)?;
    with_display(|d| {
        ensure!(
            !d.c.query_extension(b"XWAYLAND")?.reply()?.present,
            Unsupported
        );
        d.supported()
    })
}

pub fn execute(permit: WindowPermit) -> Result<String> {
    x11_only()?;
    with_display(|d| {
        ensure!(
            !d.c.query_extension(b"XWAYLAND")?.reply()?.present,
            Unsupported
        );
        d.apply(permit)
    })
    .map_err(|e| {
        if e.is::<Unsupported>() {
            e
        } else {
            anyhow::anyhow!("X11 operation failed: {e}")
        }
    })
}
pub(super) fn focused_editor() -> Result<(Window, u32)> {
    focused(crate::kern::App::Mousepad)
}

pub fn focused(app: crate::kern::App) -> Result<(Window, u32)> {
    identity(app, true)
}
pub fn identity(app: crate::kern::App, require_focus: bool) -> Result<(Window, u32)> {
    let path = fs::canonicalize(executable(app)?)?;
    x11_only()?;
    with_display(|d| {
        ensure!(
            !d.c.query_extension(b"XWAYLAND")?.reply()?.present,
            Unsupported
        );
        d.supported()?;
        let id = d.target(&path)?;
        if !require_focus {
            return Ok(id);
        }
        let (active, hidden, ..) = d.state(id.0)?;
        // GTK may use a focus proxy child. Verify its server-side owner too.
        let focus = d.c.get_input_focus()?.reply()?.focus;
        let proxy = focus > 1
            && d.c.query_tree(focus)?.reply()?.parent == id.0
            && d.c
                .res_query_client_ids(&[ClientIdSpec {
                    client: focus,
                    mask: ClientIdMask::LOCAL_CLIENT_PID,
                }])?
                .reply()?
                .ids
                .first()
                .and_then(|i| i.value.first())
                == Some(&id.1);
        ensure!(
            active && !hidden && (focus == id.0 || proxy),
            "focus the approved window"
        );
        Ok(id)
    })
}

// A passive X11 subscription catches even a switch away and back between
// two speech turns. No global input listener or recurring server queries.
pub struct FocusWatch(Display, std::cell::Cell<bool>);
impl FocusWatch {
    pub fn new(window: Window) -> Result<Self> {
        with_display(|d| {
            d.c.change_window_attributes(
                window,
                &ChangeWindowAttributesAux::new().event_mask(EventMask::FOCUS_CHANGE),
            )?
            .check()?;
            ensure!(d.state(window)?.0, "window lost focus");
            Ok(Self(d, std::cell::Cell::new(false)))
        })
    }
    pub fn lost(&self) -> bool {
        if !matches!(self.0.c.poll_for_event(), Ok(None)) {
            self.1.set(true);
        }
        self.1.get()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{kern::window, mantle::Managed};
    use std::process::Command;
    #[test]
    #[ignore = "scripts/desktop-test only: isolated Xvfb and XFWM"]
    fn isolated_windows() {
        assert_eq!(env::var("KM_PRIVATE_TEST").as_deref(), Ok("xvfb"));
        let _wm = Managed(
            Command::new("xfwm4")
                .args(["--compositor=off", "--sm-client-disable"])
                .spawn()
                .unwrap(),
        );
        for _ in 0..60 {
            if with_display(|d| d.supported()).is_ok() {
                break;
            }
            thread::sleep(Duration::from_millis(100));
        }
        let app = Managed(
            Command::new("/usr/bin/mousepad")
                .arg("--disable-server")
                .spawn()
                .unwrap(),
        );
        let exe = fs::read_link(format!("/proc/{}/exe", app.0.id())).unwrap();
        for _ in 0..60 {
            if with_display(|d| d.target(&exe)).is_ok() {
                break;
            }
            thread::sleep(Duration::from_millis(100));
        }
        for op in ["maximize", "restore", "minimize", "focus"] {
            let p = window(&[
                op.into(),
                "--app".into(),
                "mousepad".into(),
                "--apps".into(),
                "--apply".into(),
            ])
            .unwrap();
            println!(
                "{}",
                with_display(|d| {
                    ensure!(d.target(&exe)?.1 == app.0.id(), "wrong test target");
                    d.apply(p)
                })
                .unwrap()
            );
        }
    }
}
