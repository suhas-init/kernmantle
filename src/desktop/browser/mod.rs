//! Local Firefox bridge. Only typed, bounded messages leave KERN.
mod host;
mod page;
pub use page::Page;
mod sites;

use super::app_registry::App;
use anyhow::{ensure, Result};
use serde_json::{json, Value};

pub use host::{dismiss, native};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Text([u8; 120]);

impl Text {
    fn new(s: &str) -> Result<Self> {
        ensure!(
            !s.is_empty() && s.len() <= 120 && s.is_ascii(),
            "expected 1 to 120 ASCII characters"
        );
        let mut bytes = [0; 120];
        bytes[..s.len()].copy_from_slice(s.as_bytes());
        Ok(Self(bytes))
    }
    pub fn terms(s: &str) -> Result<Self> {
        ensure!(
            s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b" -'".contains(&b))
                && s.bytes().any(|b| b.is_ascii_alphanumeric()),
            "use plain words only"
        );
        Self::new(s)
    }
    pub fn get(&self) -> &str {
        std::str::from_utf8(&self.0).unwrap().trim_end_matches('\0')
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    Page(Page),
    Visit(App, Text),
    Search(Text),
    Find(Text),
    NewTab,
    Next,
    Previous,
    Tab(u8),
    Back,
    Forward,
    Reload,
    Scroll(i8),
    Top,
    Bottom,
    ZoomIn,
    ZoomOut,
    ZoomReset,
    Close,
}

pub fn site(name: &str, browser: App) -> Result<Option<Op>> {
    Ok(sites::lookup(name)?.map(|url| Op::Visit(browser, url)))
}

impl Op {
    pub fn label(self) -> &'static str {
        use Op::*;
        match self {
            Page(p) => p.label(),
            Visit(..) => "open approved website",
            Search(_) => "confirm web search",
            Find(_) => "find on page",
            NewTab => "open a new tab",
            Next => "next tab",
            Previous => "previous tab",
            Tab(_) => "switch tab",
            Back => "go back",
            Forward => "go forward",
            Reload => "reload",
            Scroll(n) if n < 0 => "scroll up",
            Scroll(_) => "scroll down",
            Top => "go to top",
            Bottom => "go to bottom",
            ZoomIn => "zoom in",
            ZoomOut => "zoom out",
            ZoomReset => "reset zoom",
            Close => "confirm closing current tab",
        }
    }

    pub fn describe(self) -> String {
        match self {
            Self::Page(Page::Follow(t) | Page::Locate(t) | Page::Section(t)) => {
                format!("{} · {}", self.label(), t.get())
            }
            Self::Page(Page::Select(n)) => format!("open number {n}"),
            Self::Visit(a, url) => format!("{} · {}", a.label(), url.get()),
            Self::Tab(n) => format!("switch to tab {n}"),
            Self::Scroll(n) if n.abs() > 1 => format!("{} · {} pages", self.label(), n.abs() - 1),
            _ => self.label().into(),
        }
    }

    pub fn external_app(self) -> Option<App> {
        match self {
            Self::Visit(app, _) if app != App::Firefox => Some(app),
            _ => None,
        }
    }
    pub fn confirmation(self) -> bool {
        matches!(self, Self::Search(_) | Self::Close)
    }

    fn message(self) -> Value {
        use Op::*;
        let (op, arg) = match self {
            Page(p) => return p.message(),
            Visit(_, url) => ("visit", json!(url.get())),
            Search(query) => ("search", json!(query.get())),
            Find(terms) => ("find", json!(terms.get())),
            Tab(n) => ("tab", json!(n)),
            Scroll(n) => ("scroll", json!(n)),
            _ => (
                match self {
                    NewTab => "new",
                    Next => "next",
                    Previous => "previous",
                    Back => "back",
                    Forward => "forward",
                    Reload => "reload",
                    Top => "top",
                    Bottom => "bottom",
                    ZoomIn => "zoomIn",
                    ZoomOut => "zoomOut",
                    ZoomReset => "zoomReset",
                    Close => "close",
                    _ => unreachable!(),
                },
                Value::Null,
            ),
        };
        json!({"op":op,"arg":arg})
    }
}

pub fn preflight() -> Result<()> {
    host::request(json!({"op":"probe","arg":null}), false).map(drop)
}

pub fn connected() -> bool {
    host::connect().is_ok()
}
pub fn installed() -> Result<()> {
    host::installed()
}

pub fn wait_ready() -> Result<()> {
    let end = std::time::Instant::now() + std::time::Duration::from_secs(4);
    loop {
        ensure!(!crate::cancelled(), "cancelled");
        if connected() {
            return Ok(());
        }
        ensure!(std::time::Instant::now() < end, "Firefox bridge not ready");
        std::thread::sleep(std::time::Duration::from_millis(80));
    }
}

pub fn focus() -> Result<String> {
    host::request(json!({"op":"focus","arg":null}), false)?;
    Ok("Verified Firefox focus.".into())
}

pub fn execute(op: Op) -> Result<String> {
    ensure!(op.external_app().is_none(), "expected Firefox");
    let result = host::request(op.message(), op.confirmation())?;
    if matches!(op, Op::Page(_)) {
        return page::feedback(&result);
    }
    Ok(match op {
        Op::Visit(..) | Op::Search(_) => "Firefox opened a tab. Page load not verified.".into(),
        Op::Back | Op::Forward | Op::Reload => {
            format!("Firefox accepted {}. Check the page.", op.label())
        }
        Op::Close => "Firefox tab closed.".into(),
        _ => format!("Firefox verified · {}", op.label()),
    })
}

// Require a positive eligibility result from the new bridge. Older versions
// only return human feedback, which must never be copied into a document.
#[derive(PartialEq)]
pub struct Extract {
    source: String,
    pub text: String,
}
pub fn extract(page: Page, previous: Option<&Extract>) -> Result<Extract> {
    use anyhow::Context;
    ensure!(
        matches!(page, Page::Title | Page::Paragraph | Page::Selection),
        "invalid transfer source"
    );
    let mut message = page.message();
    message["transfer"] = json!(if previous.is_some() {
        "verify"
    } else {
        "begin"
    });
    if let Some(old) = previous {
        message["source"] = json!(old.source);
    }
    let value = host::request(message, false)?;
    let source = value["source"]
        .as_str()
        .context("update the Firefox extension for transfer")?;
    ensure!(
        !source.is_empty() && source.len() <= 160,
        "invalid source reference"
    );
    page::feedback(&value)?;
    let text = value["detail"].as_str().context("missing excerpt")?;
    ensure!(
        !text.trim().is_empty()
            && text.chars().count() <= if page == Page::Title { 100 } else { 220 },
        "invalid excerpt"
    );
    Ok(Extract {
        source: source.to_owned(),
        text: text.to_owned(),
    })
}
