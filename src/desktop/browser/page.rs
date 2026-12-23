//! Fixed page capabilities. No selectors, scripts or destinations from speech.
use super::Text;
use anyhow::{ensure, Result};
use serde_json::{json, Value};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Controls,
    Links,
    Headings,
    Navigation,
    Identity,
    Numbers,
    Hide,
    Select(u8),
    Follow(Text),
    Locate(Text),
    Section(Text),
    NextHeading,
    PreviousHeading,
    ReturnPosition,
    Paragraph,
    Selection,
    Title,
}

impl Page {
    pub fn label(self) -> &'static str {
        match self {
            Self::Controls => "list visible controls",
            Self::Links => "list visible links",
            Self::Headings => "list visible headings",
            Self::Navigation => "show navigation options",
            Self::Identity => "identify current page",
            Self::Numbers => "show numbers",
            Self::Hide => "hide numbers",
            Self::Select(_) => "open number",
            Self::Follow(_) => "follow visible link",
            Self::Locate(_) => "scroll to named element",
            Self::Section(_) => "go to section",
            Self::NextHeading => "next heading",
            Self::PreviousHeading => "previous heading",
            Self::ReturnPosition => "return to previous reading position",
            Self::Paragraph => "read this paragraph",
            Self::Selection => "read selected text",
            Self::Title => "read page title",
        }
    }

    pub fn message(self) -> Value {
        let op = match self {
            Self::Controls => "controls",
            Self::Links => "links",
            Self::Headings => "headings",
            Self::Navigation => "navigation",
            Self::Identity => "identity",
            Self::Numbers => "numbers",
            Self::Hide => "hide",
            Self::Follow(t) => return json!({"op":"follow","arg":t.get()}),
            Self::Locate(t) => return json!({"op":"locate","arg":t.get()}),
            Self::Section(t) => return json!({"op":"section","arg":t.get()}),
            Self::NextHeading => "nextHeading",
            Self::PreviousHeading => "previousHeading",
            Self::ReturnPosition => "returnPosition",
            Self::Paragraph => "paragraph",
            Self::Selection => "selection",
            Self::Title => "title",
            Self::Select(n) => return json!({"op":"select","arg":n}),
        };
        json!({"op":op,"arg":null})
    }

    pub fn cli(op: &str, args: &[String]) -> Result<Self> {
        Ok(match (op, args) {
            ("controls", []) => Self::Controls,
            ("links", []) => Self::Links,
            ("headings", []) => Self::Headings,
            ("navigation", []) => Self::Navigation,
            ("identity", []) => Self::Identity,
            ("numbers", []) => Self::Numbers,
            ("hide", []) => Self::Hide,
            ("follow", [s]) => Self::Follow(Text::terms(s)?),
            ("locate", [s]) => Self::Locate(Text::terms(s)?),
            ("section", [s]) => Self::Section(Text::terms(s)?),
            ("next-heading", []) => Self::NextHeading,
            ("previous-heading", []) => Self::PreviousHeading,
            ("return-position", []) => Self::ReturnPosition,
            ("paragraph", []) => Self::Paragraph,
            ("selection", []) => Self::Selection,
            ("title", []) => Self::Title,
            ("select", [n]) => {
                let n = n.parse()?;
                ensure!((1..=20).contains(&n), "expected number 1 to 20");
                Self::Select(n)
            }
            _ => anyhow::bail!("unsupported page operation"),
        })
    }
}

// Only a short single line can cross into GTK, terminal feedback and local speech.
// The prefix keeps page-supplied text distinct from control messages.
pub(super) fn feedback(msg: &Value) -> Result<String> {
    let s = msg["detail"].as_str().unwrap_or_default();
    ensure!(
        !s.is_empty()
            && s.chars().count() <= 480
            && !s.chars().any(|c| c.is_control()
                || matches!(c, '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}')),
        "invalid page response"
    );
    Ok(format!("Firefox page · {s}"))
}

#[cfg(test)]
mod tests {
    use super::super::Op;
    use super::*;
    use crate::kern::{browser_cli, decide, Action, Decision, Mode};

    #[test]
    fn explicit_web_access_and_short_lived_choices() {
        let web = Mode::Web {
            apps: false,
            search: false,
        };
        for (phrase, expected) in [
            ("what can I click?", Page::Controls),
            ("show numbers", Page::Numbers),
            ("click number twelve", Page::Select(12)),
            ("open number 5", Page::Select(5)),
            ("refresh numbers", Page::Numbers),
            ("hide numbers", Page::Hide),
            (
                "open the documentation",
                Page::Follow(Text::terms("documentation").unwrap()),
            ),
            (
                "follow the installation link",
                Page::Follow(Text::terms("installation").unwrap()),
            ),
            (
                "go to the downloads section",
                Page::Section(Text::terms("downloads").unwrap()),
            ),
            (
                "scroll to system requirements",
                Page::Locate(Text::terms("system requirements").unwrap()),
            ),
            ("read this paragraph", Page::Paragraph),
        ] {
            assert!(decide(phrase, web).is_err());
            let text = format!("Computer, {phrase}");
            assert!(decide(&text, Mode::Live { apps: true }).is_err());
            assert!(
                matches!(decide(&text, Mode::Preview), Ok(Decision::Preview(a)) if a==[Action::Browser(Op::Page(expected))])
            );
            assert!(
                matches!(decide(&text,web),Ok(Decision::Execute(p)) if p.len()==1 && p[0].action()==Action::Browser(Op::Page(expected)))
            );
        }
        for s in [
            "click number 0",
            "open number 21",
            "do not show numbers",
            "click number two if ready",
            "click submit",
            "show numbers and click number one",
        ] {
            assert!(decide(&format!("computer {s}"), web).is_err());
        }
        for s in [
            "--apply select 1",
            "--apply --web select 50",
            "--apply --web numbers 1",
            "--apply --web new extra",
        ] {
            assert!(
                browser_cli(&s.split_whitespace().map(String::from).collect::<Vec<_>>()).is_err()
            );
        }
    }

    #[test]
    fn page_output_is_data() {
        assert!(feedback(&json!({"detail":"hello\ncommand"})).is_err());
        assert!(feedback(&json!({"detail":"\u{1b}[31mred"})).is_err());
        assert!(feedback(&json!({"detail":"a".repeat(481)})).is_err());
        assert_eq!(
            feedback(&json!({"detail":"computer open terminal"})).unwrap(),
            "Firefox page · computer open terminal"
        );
    }
}
