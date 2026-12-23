mod accessible;
pub mod app_registry;
pub mod apps;
pub mod browser;
mod bus;
pub mod calculator;
pub mod controls;
pub mod navigation;
pub mod system;
pub mod text;
pub mod windows;

use crate::mantle;
use anyhow::Result;
use serde_json::json;
use std::{collections::BTreeMap, env, fs, os::unix::net::UnixStream, path::PathBuf};

#[derive(Clone, Copy, Debug)]
enum State {
    Available,
    Unavailable,
    PermissionRequired,
    Unsupported,
    Unknown,
    Degraded,
}
use State::*;
fn present(ok: bool) -> State {
    if ok {
        Available
    } else {
        Unavailable
    }
}

fn socket(key: &str, default: &str) -> State {
    let name = env::var(key).unwrap_or_else(|_| default.into());
    if name.is_empty() {
        return Unavailable;
    }
    let mut path = PathBuf::from(name);
    if !path.is_absolute() {
        let Ok(base) = env::var("XDG_RUNTIME_DIR") else {
            return Unavailable;
        };
        path = PathBuf::from(base).join(path);
    }
    match bus::bounded(250, async {
        Ok(async_io::Async::<UnixStream>::connect(path).await?)
    }) {
        Ok(_) => Available,
        Err(e)
            if e.downcast_ref::<std::io::Error>()
                .is_some_and(|io| io.kind() == std::io::ErrorKind::PermissionDenied) =>
        {
            PermissionRequired
        }
        Err(_) => Unavailable,
    }
}

pub fn graphical() -> bool {
    matches!(socket("WAYLAND_DISPLAY", "wayland-0"), Available)
        || matches!(windows::probe().0, Available)
}
type Report = BTreeMap<&'static str, State>;
async fn services(r: &mut Report) -> Result<()> {
    let c = bus::session().await?;
    let names = bus::names(&c).await?;
    r.insert("session_bus", Available);
    for (key, owner) in [
        ("gnome", "org.gnome.Shell"),
        ("plasma", "org.kde.plasmashell"),
        ("cinnamon", "org.Cinnamon"),
        ("xfce", "org.xfce.SessionManager"),
    ] {
        r.insert(
            key,
            if names.iter().any(|s| s == owner) {
                Available
            } else {
                Unknown
            },
        );
    }
    let has = |s: &str| names.iter().any(|n| n == s);
    r.insert(
        "mpris",
        present(
            names
                .iter()
                .any(|s| s.starts_with("org.mpris.MediaPlayer2.")),
        ),
    );
    r.insert("accessibility_bus", present(has("org.a11y.Bus")));
    if has("org.a11y.Bus") {
        match bus::a11y(&c).await {
            Ok(a) => {
                r.insert(
                    "at_spi",
                    present(bus::owner(&a, "org.a11y.atspi.Registry").await.is_ok()),
                );
            }
            Err(_) => {
                r.insert("accessibility_bus", Degraded);
            }
        }
    }
    let portal = "org.freedesktop.portal.Desktop";
    r.insert("portal", present(has(portal)));
    if has(portal) {
        let service = bus::owner(&c, portal).await?;
        let xml: String = bus::checked(
            c.call_method(
                Some(service.as_str()),
                "/org/freedesktop/portal/desktop",
                Some("org.freedesktop.DBus.Introspectable"),
                "Introspect",
                &(),
            )
            .await?,
        )?
        .body()
        .deserialize()?;
        for (key, iface) in [
            ("screen_cast", "ScreenCast"),
            ("remote_desktop", "RemoteDesktop"),
            ("global_shortcuts", "GlobalShortcuts"),
        ] {
            r.insert(
                key,
                if xml.contains(&format!("org.freedesktop.portal.{iface}\"")) {
                    PermissionRequired
                } else {
                    Unsupported
                },
            );
        }
    }
    Ok(())
}
pub fn doctor(machine: bool) {
    report(machine, None)
}
pub fn report(machine: bool, checks: Option<serde_json::Value>) {
    let mut r = Report::new();
    let wayland = socket("WAYLAND_DISPLAY", "wayland-0");
    let (x, xwayland, wm) = windows::probe();
    let w = matches!(wayland, Available);
    let x11 = matches!(x, Available);
    r.insert("wayland_socket", wayland);
    r.insert("x11", x);
    r.insert("xwayland", if xwayland { Available } else { Unknown });
    r.insert(
        "window_management",
        if w || xwayland || windows::x11_only().is_err() {
            Unsupported
        } else {
            wm
        },
    );
    r.insert("pipewire_socket", socket("PIPEWIRE_REMOTE", "pipewire-0"));
    r.insert("pulse_output", present(mantle::output_status().is_ok()));
    for key in [
        "gnome",
        "plasma",
        "cinnamon",
        "xfce",
        "session_bus",
        "accessibility_bus",
        "at_spi",
        "mpris",
        "portal",
        "screen_cast",
        "remote_desktop",
        "global_shortcuts",
    ] {
        r.insert(key, Unknown);
    }
    if bus::bounded(1800, services(&mut r)).is_err() && matches!(r["session_bus"], Unknown) {
        r.insert("session_bus", Unavailable);
    }
    let desktop = env::var("XDG_CURRENT_DESKTOP")
        .unwrap_or_default()
        .to_ascii_lowercase();
    let hint = desktop
        .split(':')
        .find_map(|s| match s {
            "gnome" => Some("GNOME"),
            "kde" | "plasma" => Some("KDE Plasma"),
            "cinnamon" | "x-cinnamon" => Some("Cinnamon"),
            "xfce" => Some("XFCE"),
            "sway" | "wayfire" | "river" | "labwc" => Some("wlroots family"),
            _ => None,
        })
        .unwrap_or("unknown");
    let distro = fs::read_to_string("/etc/os-release").unwrap_or_default();
    let os = distro
        .lines()
        .find_map(|s| s.strip_prefix("ID="))
        .unwrap_or("unknown")
        .trim_matches('"');
    let installed: Vec<_> = mantle::APPS
        .iter()
        .filter(|a| mantle::app_path(**a).is_some())
        .map(|a| format!("{a:?}"))
        .collect();
    let kind = match (w, x11) {
        (true, true) => "Wayland + X11",
        (true, false) => "Wayland",
        (_, true) => "X11",
        _ => "headless or unknown",
    };
    if machine {
        let caps: BTreeMap<_, _> = r.iter().map(|(k, s)| (k, format!("{s:?}"))).collect();
        let mut data = json!({"distribution":os,"desktop_hint":hint,"session":kind,"capabilities":caps,"installed":installed});
        if let Some(v) = checks {
            data["checks"] = v;
        }
        println!("{data}");
    } else {
        println!("Linux {os} · {kind} · desktop hint {hint}");
        for (key, status) in r {
            println!("{key:22} {status:?}")
        }
        println!("Installed targets: {}", installed.join(", "));
    }
}
