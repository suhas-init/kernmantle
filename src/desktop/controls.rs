//! On-demand GTK inspection. Read names only on buttons and top-level
//! menus and return only known UI vocabulary. No Text or Value requests.
use super::{
    accessible::{call, find, Child, Target, ACCESS, ROOT},
    bus, windows,
};
use crate::{cancelled, kern::App};
use anyhow::{ensure, Context, Result};
use std::{collections::VecDeque, path::Path};
use zbus::zvariant::OwnedValue;

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum View {
    Application,
    Focus,
    Controls,
    Buttons,
    Menus,
}
impl View {
    pub fn parse(body: &str) -> Option<Self> {
        Some(match body {
            "which application am i using" | "what application am i using" => Self::Application,
            "what is currently focused" | "what's currently focused" => Self::Focus,
            "what can i do here" | "show available controls" => Self::Controls,
            "list the buttons" | "list buttons" => Self::Buttons,
            "show available menus" | "list menus" => Self::Menus,
            _ => return None,
        })
    }
}
const APPS: [App; 4] = [App::Mousepad, App::Thunar, App::Mate, App::Gedit];
const LABELS: &[&str] = &[
    "File",
    "Edit",
    "Search",
    "View",
    "Document",
    "Help",
    "Go",
    "Bookmarks",
    "Tools",
    "Window",
    "Mode",
    "New",
    "Open",
    "Open...",
    "Find",
    "Find and Replace...",
    "Go to...",
    "Fullscreen",
    "Undo",
    "Redo",
    "Save",
    "Save As...",
    "Reload",
    "Back",
    "Forward",
    "Up",
    "Home",
    "Zoom In",
    "Zoom Out",
    "Preferences",
    "Clear",
    "Add",
    "Subtract",
    "Multiply",
    "Divide",
    "Result",
];

async fn label(t: &Target<'_>, p: &str) -> Result<Option<&'static str>> {
    let raw = call!(
        t,
        p,
        "org.freedesktop.DBus.Properties",
        "Get",
        &(ACCESS, "Name"),
        OwnedValue
    );
    let name = String::try_from(raw)?;
    Ok(LABELS.iter().copied().find(|s| *s == name))
}

async fn scan(t: &Target<'_>, view: View, app: App) -> Result<String> {
    ensure!(t.role(ROOT).await? == 75, "unsupported application");
    let mut out = Vec::new();
    let mut queue = VecDeque::from([(ROOT.to_owned(), 0, 0)]);
    let mut queued = 1;
    while let Some((path, parent, depth)) = queue.pop_front() {
        let p = path.as_str();
        let role = t.role(p).await?;
        if role != 75 {
            let state = t.states(p).await?;
            let has = |bit: u32| state & (1u32 << bit) != 0;
            if has(6) || has(27) || !has(25) || !has(30) {
                continue;
            }
            let kind = match role {
                33 | 35 if parent == 34 => Some("menu"),
                43 | 62 => Some("button"),
                _ => None,
            };
            if view == View::Focus && has(12) {
                if role == 61 && app == App::Mousepad && has(17) && has(7) {
                    return Ok("focused editable document".into());
                }
                if let Some(kind) = kind {
                    return Ok(format!(
                        "focused {kind} · {}",
                        label(t, p).await?.unwrap_or("unnamed")
                    ));
                }
            }
            if let Some(kind) = kind {
                if matches!(
                    (view, kind),
                    (View::Buttons, "button") | (View::Menus, "menu") | (View::Controls, _)
                ) {
                    if let Some(name) = label(t, p).await? {
                        let status = if has(8) && has(24) { "" } else { " (disabled)" };
                        out.push(format!("{} {kind} {name}{status}", out.len() + 1));
                        if out.len() == 10 {
                            break;
                        }
                    }
                }
            }
        }
        // Never descend into menus, entries, file lists, labels or text.
        if depth >= 8 || !matches!(role, 75 | 23 | 20 | 34 | 39 | 63 | 38 | 37 | 49 | 53) {
            continue;
        }
        let children = call!(t, p, ACCESS, "GetChildren", &(), Vec<Child>);
        ensure!(
            role != 75 || children.len() == 1,
            "use one application window"
        );
        queued += children.len();
        ensure!(queued <= 100, "control tree exceeds inspection limit");
        for (owner, path) in children {
            ensure!(owner == t.name, "foreign accessible control");
            queue.push_back((path.to_string(), role, depth + 1));
        }
    }
    if out.is_empty() {
        Ok("No supported visible controls for this request.".into())
    } else {
        Ok(out.join(" · "))
    }
}

pub fn inspect(view: View) -> Result<String> {
    windows::x11_only()?;
    let (app, id) = APPS
        .into_iter()
        .find_map(|app| windows::focused(app).ok().map(|id| (app, id)))
        .context("focus one supported GTK application")?;
    let watch = windows::FocusWatch::new(id.0)?;
    let name = app.label().trim_start_matches("open ");
    if view == View::Application {
        return Ok(format!("Focused application · {name}"));
    }
    let result = bus::bounded(1800, async {
        let c = bus::a11y(&bus::session().await?).await?;
        let t = find(&c, Path::new(windows::executable(app)?)).await?;
        ensure!(t.pid == id.1, "application changed");
        scan(&t, view, app).await
    })?;
    ensure!(
        windows::focused(app)? == id && !watch.lost(),
        "focus changed during inspection"
    );
    Ok(format!("{name} · {result}"))
}

#[cfg(test)]
mod tests {
    #[test]
    fn inspection_grant() {
        use crate::kern::{decide, Action, Decision, Mode};
        for text in [
            "computer list the buttons",
            "computer which application am i using",
            "computer what can i do here",
            "computer show available menus",
            "computer what is currently focused",
        ] {
            assert!(decide(
                text,
                Mode::Web {
                    apps: false,
                    search: false
                }
            )
            .is_err());
            assert!(
                matches!(decide(text,Mode::Preview),Ok(Decision::Preview(a)) if matches!(a.as_slice(),[Action::Inspect(_)]))
            );
        }
    }
}
