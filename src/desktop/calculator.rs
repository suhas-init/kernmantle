//! Narrow AT-SPI2 driver for MATE Calculator basic mode. Only addresses
//! unique bus names. No clipboard, generic text reader or input synthesis.
use super::bus;
use crate::{cancelled, kern::CalculatorPermit};
use anyhow::{bail, ensure, Context, Result};
use std::{
    collections::{BTreeMap, HashSet},
    fs,
    path::Path,
    time::Duration,
};
use zbus::{
    zvariant::{OwnedObjectPath, OwnedValue},
    Connection,
};

const ROOT: &str = "/org/a11y/atspi/accessible/root";
const ACCESS: &str = "org.a11y.atspi.Accessible";
const ACTION: &str = "org.a11y.atspi.Action";
const TEXT: &str = "org.a11y.atspi.Text";
const PROPS: &str = "org.freedesktop.DBus.Properties";
const BUTTON: u32 = 43;
const FRAME: u32 = 23;
const EDITBAR: u32 = 77;
const APPLICATION: u32 = 75;
const KEYS: [&str; 3] = ["2", "add", "result"];
type Child = (String, OwnedObjectPath);

struct Target<'a> {
    bus: &'a Connection,
    name: String,
    pid: u32,
}
#[derive(Debug, PartialEq)]
struct Layout {
    frame: String,
    display: String,
    buttons: BTreeMap<String, String>,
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
async fn find<'a>(c: &'a Connection, executable: &Path) -> Result<Target<'a>> {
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
            ensure!(found.is_none(), "ambiguous calculator instances");
            found = Some(Target { bus: c, name, pid });
        }
    }
    found.context("no accessible MATE Calculator")
}

fn ready(bits: u32) -> Result<()> {
    // AT-SPI StateType ENABLED, SENSITIVE, SHOWING, VISIBLE and not DEFUNCT.
    const REQUIRED: u32 = (1 << 8) | (1 << 24) | (1 << 25) | (1 << 30);
    ensure!(
        bits & REQUIRED == REQUIRED && bits & (1 << 6) == 0,
        "disabled, hidden or stale control"
    );
    Ok(())
}
impl Target<'_> {
    async fn role(&self, p: &str) -> Result<u32> {
        Ok(call!(self, p, ACCESS, "GetRole", &(), u32))
    }
    async fn states(&self, p: &str) -> Result<u32> {
        let states = call!(self, p, ACCESS, "GetState", &(), Vec<u32>);
        states.first().copied().context("missing states")
    }
    async fn key(&self, p: &str) -> Result<String> {
        ensure!(self.role(p).await? == BUTTON, "stale button");
        let v = call!(self, p, PROPS, "Get", &(ACCESS, "Name"), OwnedValue);
        let name = String::try_from(v)?;
        if KEYS.contains(&name.as_str()) {
            let actions = call!(
                self,
                p,
                ACTION,
                "GetActions",
                &(),
                Vec<(String, String, String)>
            );
            ensure!(
                actions.len() == 1 && call!(self, p, ACTION, "GetName", &0i32, String) == "click",
                "unexpected actions"
            );
        }
        Ok(name)
    }
    async fn layout(&self) -> Result<Layout> {
        let mut stack = vec![(ROOT.to_string(), 0, 0)];
        let mut seen = HashSet::new();
        let mut buttons = BTreeMap::new();
        let mut frame = None;
        let mut display = None;
        while let Some((path, depth, parent)) = stack.pop() {
            ensure!(
                depth <= 12 && seen.insert(path.clone()) && seen.len() <= 128,
                "invalid or oversized tree"
            );
            let p = path.as_str();
            let role = self.role(p).await?;
            match role {
                APPLICATION if depth == 0 => {}
                FRAME if parent == APPLICATION => {
                    ensure!(frame.replace(path.clone()).is_none(), "ambiguous windows");
                    ready(self.states(p).await?)?;
                }
                BUTTON if parent == 39 => {
                    let key = self.key(p).await?;
                    if KEYS.contains(&key.as_str()) {
                        ensure!(
                            buttons.insert(key, path.clone()).is_none(),
                            "ambiguous button"
                        );
                    }
                    continue;
                }
                EDITBAR if parent == 20 => {
                    ensure!(display.replace(path.clone()).is_none(), "ambiguous display");
                    ready(self.states(p).await?)?;
                    continue;
                }
                // Visible fillers, panels, scroll panes and viewports only. Do not
                // descend into menus, history, combo boxes, status text or documents.
                20 | 39 | 49 | 68 if depth >= 2 => {
                    if self.states(p).await? & (1 << 25) == 0 {
                        continue;
                    }
                }
                3 | 11 | 29 | 34 | 48 | 61 | 98 if depth >= 2 => continue,
                _ => bail!("sensitive or unsupported calculator context (role {role})"),
            }
            let children = call!(self, p, ACCESS, "GetChildren", &(), Vec<Child>);
            ensure!(
                children.len() + seen.len() + stack.len() <= 128,
                "object limit"
            );
            for (name, child) in children {
                ensure!(name == self.name, "foreign child");
                stack.push((child.to_string(), depth + 1, role));
            }
        }
        ensure!(
            buttons.len() == KEYS.len(),
            "missing basic calculator controls"
        );
        Ok(Layout {
            frame: frame.context("no frame")?,
            display: display.context("missing display")?,
            buttons,
        })
    }
    async fn verify(&self, l: &Layout, expected: &str) -> Result<bool> {
        let p = l.display.as_str();
        ensure!(self.role(p).await? == EDITBAR, "stale display");
        let count = i32::try_from(call!(
            self,
            p,
            PROPS,
            "Get",
            &(TEXT, "CharacterCount"),
            OwnedValue
        ))?;
        if count != expected.len() as i32 {
            return Ok(false);
        }
        // Never read a pre-existing expression. Compare only our short output.
        Ok(count == 0 || call!(self, p, TEXT, "GetText", &(0i32, count), String) == expected)
    }
    async fn describe(&self, l: &Layout) -> Result<Vec<String>> {
        let mut lines = vec![format!(
            "MATE Calculator · frame → basic panel ({} controls approved)",
            l.buttons.len()
        )];
        for (key, p) in &l.buttons {
            let bits = self.states(p).await?;
            let bounds = self
                .bus
                .call_method(
                    Some(self.name.as_str()),
                    p.as_str(),
                    Some("org.a11y.atspi.Component"),
                    "GetExtents",
                    &1u32,
                )
                .await
                .ok()
                .and_then(|m| bus::checked(m).ok())
                .and_then(|m| m.body().deserialize::<(i32, i32, i32, i32)>().ok());
            lines.push(format!(
                "button {key} · click · enabled={} focused={} selected={} window_bounds={bounds:?}",
                ready(bits).is_ok(),
                bits & (1 << 12) != 0,
                bits & (1 << 23) != 0
            ));
        }
        Ok(lines)
    }
}
async fn run(permit: CalculatorPermit, exe: &Path) -> Result<Vec<String>> {
    let c = bus::session().await.context("no local session bus")?;
    let a = bus::a11y(&c).await?;
    let t = find(&a, exe).await?;
    let layout = t.layout().await?;
    let clicks = permit.consume();
    if clicks.is_empty() {
        return t.describe(&layout).await;
    }
    for p in layout.buttons.values() {
        ready(t.states(p).await?)?;
    }
    for (i, click) in clicks.into_iter().enumerate() {
        let (name, before, after) = click.consume();
        let p = layout.buttons[name].as_str();
        let current = find(&a, exe).await?;
        ensure!(
            current.name == t.name && current.pid == t.pid && current.layout().await? == layout,
            "calculator target changed"
        );
        ensure!(
            t.verify(&layout, before).await?,
            "display not empty or changed"
        );
        ensure!(t.key(p).await? == name, "button identity changed");
        ready(t.states(p).await?)?;
        ensure!(
            call!(t, p, ACTION, "DoAction", &0i32, bool),
            "button refused"
        );
        for attempt in 0..15 {
            async_io::Timer::after(Duration::from_millis(20)).await;
            if t.verify(&layout, after).await? {
                break;
            }
            ensure!(attempt < 14, "step {} sent but unverified", i + 1);
        }
    }
    let last = find(&a, exe).await?;
    ensure!(
        last.name == t.name
            && last.pid == t.pid
            && last.layout().await? == layout
            && last.verify(&layout, "4").await?,
        "calculator changed before final verification"
    );
    Ok(vec!["Verified 2 + 2 = 4 in MATE Calculator.".into()])
}

pub fn execute(permit: CalculatorPermit) -> Result<()> {
    let exe = Path::new("/usr/bin/mate-calc");
    ensure!(exe.is_file(), "supported MATE Calculator is not installed");
    ensure!(!cancelled(), "cancelled");
    match bus::bounded(6000, run(permit, exe)) {
        Ok(lines) => {
            for line in lines {
                println!("{line}")
            }
            Ok(())
        }
        Err(e) => {
            bail!("{e} (check accessibility and basic mode; dispatched steps cannot be undone)")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{kern::calculator, mantle::Managed};
    use std::{process::Command, thread};
    #[test]
    fn deny_invalid_permissions() {
        for input in [
            &["--apply"][..],
            &["--apps", "--apply"],
            &["--apps", "--apply", "delete"],
            &["--confirm-two-plus-two"],
        ] {
            assert!(calculator(
                "calculate",
                &input.iter().map(|s| s.to_string()).collect::<Vec<_>>()
            )
            .is_err());
        }
        assert!(ready(0).is_err());
    }
    #[test]
    fn bounded_timeout() {
        assert!(bus::bounded::<()>(30, std::future::pending())
            .unwrap_err()
            .to_string()
            .contains("timed out"));
    }
    #[test]
    #[ignore = "scripts/desktop-test only: private D-Bus and Xvfb"]
    fn isolated_calculator() {
        assert_eq!(std::env::var("KM_PRIVATE_TEST").as_deref(), Ok("xvfb"));
        let native = std::env::var_os("KM_TEST_MATE").is_some();
        for case in if native {
            vec!["basic"]
        } else {
            vec!["basic", "disabled", "password", "ambiguous", "stale"]
        } {
            let child = Managed(
                if native {
                    Command::new("mate-calc").spawn()
                } else {
                    Command::new("/usr/bin/python3")
                        .args(["tests/desktop-fixture.py", case])
                        .spawn()
                }
                .unwrap(),
            );
            let exe = fs::read_link(format!("/proc/{}/exe", child.0.id())).unwrap();
            for _ in 0..50 {
                if bus::bounded(1000, async {
                    let b = bus::a11y(&bus::session().await?).await?;
                    ensure!(
                        find(&b, &exe).await?.pid == child.0.id(),
                        "missing test app"
                    );
                    Ok(())
                })
                .is_ok()
                {
                    break;
                }
                thread::sleep(Duration::from_millis(100));
            }
            let inspect = || calculator("inspect", &["--app".into(), "calculator".into()]).unwrap();
            let apply = || {
                calculator(
                    "calculate",
                    &[
                        "--apps".into(),
                        "--apply".into(),
                        "--confirm-two-plus-two".into(),
                    ],
                )
                .unwrap()
            };
            let test = |permit| {
                bus::bounded(6000, async {
                    let bus = bus::a11y(&bus::session().await?).await?;
                    ensure!(
                        find(&bus, &exe).await?.pid == child.0.id(),
                        "unexpected test app"
                    );
                    run(permit, &exe).await
                })
            };
            if case == "basic" {
                println!("{:?}", test(inspect()).unwrap());
                println!("{:?}", test(apply()).unwrap());
                assert!(test(apply()).unwrap_err().to_string().contains("display"));
            } else {
                let err = test(apply()).unwrap_err().to_string();
                let reason = match case {
                    "password" => "sensitive",
                    "ambiguous" => "ambiguous",
                    "stale" => "target changed",
                    _ => "disabled",
                };
                assert!(err.contains(reason), "{err}");
            }
        }
    }
}
