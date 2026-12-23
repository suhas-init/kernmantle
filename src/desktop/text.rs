//! Mousepad's GTK3 document view only. AT-SPI offsets count Unicode scalars.
//! No fallback to keyboard events or clipboard access.
use super::{
    accessible::{call, find, Child, Target, ACCESS, ROOT},
    bus, windows,
};
use crate::{
    cancelled,
    kern::{TextGrant, TextPermit},
};
use anyhow::{ensure, Context, Result};
use sha2::{Digest, Sha256};
use std::path::Path;
use zbus::zvariant::OwnedValue;

const TEXT: &str = "org.a11y.atspi.Text";
const EDIT: &str = "org.a11y.atspi.EditableText";
const PROPS: &str = "org.freedesktop.DBus.Properties";

#[derive(PartialEq)]
struct Identity {
    window: (u32, u32),
    owner: String,
    path: String,
}
pub struct Editor {
    id: Identity,
    watch: windows::FocusWatch,
    prefix: [u8; 32],
    start: i32,
}

// EDITABLE, ENABLED, FOCUSABLE, FOCUSED, MULTI_LINE, SENSITIVE, SHOWING,
// VISIBLE. Reject defunct, single-line, stale and read-only controls.
fn eligible(role: u32, states: &[u32], focus: bool) -> bool {
    const NEED: u32 =
        (1 << 7) | (1 << 8) | (1 << 11) | (1 << 17) | (1 << 24) | (1 << 25) | (1 << 30);
    const DENY: u32 = (1 << 6) | (1 << 26) | (1 << 27);
    let [lo, hi, ..] = states else { return false };
    role == 61
        && (!focus || lo & (1 << 12) != 0)
        && lo & NEED == NEED
        && lo & DENY == 0
        && hi & (1 << 11) == 0
}

async fn document(t: &Target<'_>) -> Result<String> {
    ensure!(t.role(ROOT).await? == 75, "invalid application");
    let mut path = ROOT.to_owned();
    // Frame > filler > notebook > sole page > scroll pane > text.
    for role in [23, 20, 38, 37, 49, 61] {
        let children = call!(t, path.as_str(), ACCESS, "GetChildren", &(), Vec<Child>);
        ensure!(
            children.len() <= 16 && (!matches!(role, 23 | 37) || children.len() == 1),
            "use one Mousepad window and one tab"
        );
        let mut next = None;
        for (owner, child) in children {
            ensure!(owner == t.name, "foreign control");
            if t.role(child.as_str()).await? == role {
                ensure!(next.is_none(), "ambiguous editor");
                next = Some(child.to_string());
            }
        }
        path = next.context("unsupported Mousepad layout")?;
    }
    Ok(path)
}

async fn number(t: &Target<'_>, p: &str, key: &str) -> Result<i32> {
    Ok(call!(t, p, PROPS, "Get", &(TEXT, key), OwnedValue).try_into()?)
}

async fn snapshot(
    t: &Target<'_>,
    bound: Option<&Identity>,
    focus: bool,
) -> Result<(Identity, String)> {
    let path = document(t).await?;
    ensure!(
        bound.is_none_or(|id| id.path == path && id.owner == t.name),
        "document control changed"
    );
    let p = path.as_str();
    let count = number(t, p, "CharacterCount").await?;
    ensure!((0..=12000).contains(&count), "document too large");
    let states = call!(t, p, ACCESS, "GetState", &(), Vec<u32>);
    ensure!(
        eligible(t.role(p).await?, &states, focus),
        "focus the editable Mousepad document"
    );
    let value = call!(t, p, TEXT, "GetText", &(0i32, count), String);
    ensure!(
        value.chars().count() == count as usize,
        "incomplete document read"
    );
    ensure!(
        number(t, p, "CaretOffset").await? == count
            && call!(t, p, TEXT, "GetNSelections", &(), i32) == 0,
        "clear selection and move to document end"
    );
    let window = windows::identity(crate::kern::App::Mousepad, focus)?;
    ensure!(t.pid == window.1, "editor identity mismatch");
    Ok((
        Identity {
            window,
            owner: t.name.clone(),
            path,
        },
        value,
    ))
}

// A reservation cannot write. Bind again with full focus checks after handoff.
pub struct Reservation(Identity, [u8; 32]);
impl Reservation {
    pub fn reserve(_grant: &TextGrant) -> Result<Self> {
        windows::identity(crate::kern::App::Mousepad, false)?;
        bus::bounded(1500, async {
            let a = bus::a11y(&bus::session().await?).await?;
            let t = find(&a, Path::new("/usr/bin/mousepad")).await?;
            let (id, doc) = snapshot(&t, None, false).await?;
            Ok(Self(id, Sha256::digest(doc.as_bytes()).into()))
        })
    }
    pub fn focused(&self) -> bool {
        windows::focused_editor().is_ok_and(|id| id == self.0.window)
    }
    pub fn bind(self, g: &TextGrant) -> Result<Editor> {
        let editor = Editor::bind(g)?;
        ensure!(
            editor.id == self.0 && editor.prefix == self.1,
            "Mousepad document changed"
        );
        Ok(editor)
    }
}

impl Editor {
    pub fn bind(_grant: &TextGrant) -> Result<Self> {
        windows::focused_editor()?;
        bus::bounded(1500, async {
            let a = bus::a11y(&bus::session().await?).await?;
            let t = find(&a, Path::new("/usr/bin/mousepad")).await?;
            let (id, doc) = snapshot(&t, None, true).await?;
            Ok(Self {
                watch: windows::FocusWatch::new(id.window.0)?,
                id,
                prefix: Sha256::digest(doc.as_bytes()).into(),
                start: doc.chars().count() as i32,
            })
        })
    }

    pub fn lost(&self) -> bool {
        self.watch.lost()
    }
    pub fn renew(&mut self) -> Result<()> {
        ensure!(
            windows::focused_editor()? == self.id.window,
            "refocus the same Mousepad window"
        );
        self.watch = windows::FocusWatch::new(self.id.window.0)?;
        Ok(())
    }
    pub fn matches(&self, window: (u32, u32)) -> bool {
        self.id.window == window
    }

    async fn verify(&self, t: &Target<'_>, expected: &str) -> Result<()> {
        let (id, doc) = snapshot(t, Some(&self.id), true).await?;
        ensure!(!self.lost() && self.id == id, "editor or tab changed");
        let prefix = doc
            .strip_suffix(expected)
            .context("dictated range changed")?;
        ensure!(
            Sha256::digest(prefix.as_bytes())[..] == self.prefix,
            "document changed"
        );
        Ok(())
    }

    pub fn apply(&mut self, permit: TextPermit<'_>) -> Result<()> {
        let (old, new) = permit.consume();
        ensure!(
            self.start + new.chars().count() as i32 <= 12000,
            "document too large"
        );
        ensure!(
            windows::focused_editor()? == self.id.window,
            "focus changed"
        );
        bus::bounded(2400, async {
            let a = bus::a11y(&bus::session().await?).await?;
            let t = find(&a, Path::new("/usr/bin/mousepad")).await?;
            ensure!(
                t.name == self.id.owner && t.pid == self.id.window.1,
                "editor restarted"
            );
            let p = self.id.path.as_str();
            let common = old
                .chars()
                .zip(new.chars())
                .take_while(|(a, b)| a == b)
                .count();
            let offset = self.start + common as i32;
            let split = new.char_indices().nth(common).map_or(new.len(), |(i, _)| i);
            let (same, insert) = new.split_at(split);
            self.verify(&t, old).await?;
            if old != same {
                let end = self.start + old.chars().count() as i32;
                ensure!(
                    call!(t, p, EDIT, "DeleteText", &(offset, end), bool),
                    "deletion refused"
                );
                self.verify(&t, same).await.context("deletion unverified")?;
            }
            if !insert.is_empty() {
                ensure!(
                    call!(
                        t,
                        p,
                        EDIT,
                        "InsertText",
                        &(offset, insert, insert.len() as i32),
                        bool
                    ),
                    "insertion refused"
                );
                self.verify(&t, new).await.context("insertion unverified")?;
            }
            Ok(())
        })
        .context("edit stopped; inspect Mousepad before retrying")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reject_sensitive() {
        let ok = 0x43023980;
        assert!(eligible(61, &[ok, 0], true));
        for role in [40, 60, 79] {
            assert!(!eligible(role, &[ok, 0], true));
        }
        for bit in [7, 8, 12, 17, 24, 25, 30] {
            assert!(!eligible(61, &[ok & !(1 << bit), 0], true));
        }
        assert!(!eligible(61, &[ok, 1 << 11], true));
    }

    #[test]
    #[ignore = "private Xvfb with disposable blank Mousepad only"]
    fn isolated_text() -> Result<()> {
        ensure!(
            std::env::var("KM_PRIVATE_TEST").as_deref() == Ok("xvfb"),
            "private desktop required"
        );
        let g = crate::kern::text_grant("mousepad", true)?;
        let mut editor = Editor::bind(&g)?;
        ensure!(editor.start == 0, "blank document required");
        let mut stale = Editor::bind(&g)?;
        for (old, new) in [
            ("", "héllo 🌍"),
            ("héllo 🌍", "héllo Debian"),
            ("héllo Debian", "héllo 🌍"),
        ] {
            crate::mantle::edit(&mut editor, g.edit(old, new)?)?;
        }
        assert!(crate::mantle::edit(&mut editor, g.edit("different", "")?).is_err());
        assert!(crate::mantle::edit(&mut stale, g.edit("", "stale")?).is_err());
        crate::mantle::edit(&mut editor, g.edit("héllo 🌍", "")?)?;
        crate::dictation::isolated_workflow()?;
        // The other session appended and then undid only its own range.
        crate::mantle::edit(&mut editor, g.edit("", "")?)?;
        if std::env::var("KM_SWITCH_TEST").as_deref() == Ok("True") {
            let mut recent = crate::context::Recent::default();
            for (text, app) in [
                ("computer focus thunar", crate::kern::App::Thunar),
                ("computer switch back", crate::kern::App::Mousepad),
                (
                    "computer switch to the next supported window",
                    crate::kern::App::Thunar,
                ),
                ("computer return to my notes", crate::kern::App::Mousepad),
            ] {
                crate::respond_in(
                    text,
                    crate::kern::Mode::Live { apps: true },
                    false,
                    false,
                    false,
                    Some(&mut recent),
                    None,
                )?;
                windows::focused(app)?;
            }
            assert!(editor.lost());
        }
        Ok(())
    }
}
