//! Local AT-SPI identities shared by the two application-specific drivers.
use super::bus;
use crate::cancelled;
use anyhow::{ensure, Context, Result};
use std::{fs, path::Path};
use zbus::{zvariant::OwnedObjectPath, Connection};
pub(super) const ROOT: &str = "/org/a11y/atspi/accessible/root";
pub(super) const ACCESS: &str = "org.a11y.atspi.Accessible";
pub(super) type Child = (String, OwnedObjectPath);

pub(super) struct Target<'a> {
    pub(super) bus: &'a Connection,
    pub(super) name: String,
    pub(super) pid: u32,
}
macro_rules! call {
    ($t:expr,$path:expr,$iface:expr,$method:literal,$args:expr,$ty:ty) => {{
        ensure!(!cancelled(), "cancelled");
        let msg = $t
            .bus
            .call_method(Some($t.name.as_str()), $path, Some($iface), $method, $args)
            .await
            .map_err(|_| {
                anyhow::anyhow!(concat!(
                    "AT-SPI ",
                    $method,
                    " failed (stale object, denied or timeout)"
                ))
            })?;
        bus::checked(msg)?
            .body()
            .deserialize::<$ty>()
            .context("invalid AT-SPI reply")?
    }};
}
pub(super) async fn find<'a>(c: &'a Connection, executable: &Path) -> Result<Target<'a>> {
    let registry = Target {
        bus: c,
        name: bus::owner(c, "org.a11y.atspi.Registry")
            .await
            .context("AT-SPI registry inactive")?,
        pid: 0,
    };
    let apps = call!(registry, ROOT, ACCESS, "GetChildren", &(), Vec<Child>);
    ensure!(apps.len() <= 64, "too many accessible applications");
    let mut found = None;
    for (name, path) in apps {
        ensure!(
            name.starts_with(':') && path.as_str() == ROOT,
            "unexpected accessibility identity"
        );
        let pid: u32 = c
            .call_method(
                Some("org.freedesktop.DBus"),
                "/org/freedesktop/DBus",
                Some("org.freedesktop.DBus"),
                "GetConnectionUnixProcessID",
                &name,
            )
            .await
            .context("stale accessibility owner")?
            .body()
            .deserialize()?;
        if fs::read_link(format!("/proc/{pid}/exe")).is_ok_and(|p| p == executable) {
            ensure!(found.is_none(), "ambiguous accessible instances");
            found = Some(Target { bus: c, name, pid });
        }
    }
    found.context("no matching accessible application")
}

impl Target<'_> {
    pub(super) async fn role(&self, p: &str) -> Result<u32> {
        Ok(call!(self, p, ACCESS, "GetRole", &(), u32))
    }
    pub(super) async fn states(&self, p: &str) -> Result<u32> {
        let states = call!(self, p, ACCESS, "GetState", &(), Vec<u32>);
        states.first().copied().context("missing states")
    }
}
pub(super) use call;
