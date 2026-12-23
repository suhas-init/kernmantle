//! Read only the in-memory draft. No page, document or clipboard fallback.
use super::{history::History, Session, State};
use crate::{
    cancelled,
    desktop::windows,
    kern::{self, App, Decision},
    mantle, ui,
};
use anyhow::{ensure, Context, Result};

#[derive(Clone, Copy)]
pub enum Scope {
    Segment,
    Sentence,
    Paragraph,
    Repeat,
    SentenceThenFirefox,
}
impl Scope {
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "read what i just wrote" | "read the last segment" => Self::Segment,
            "read my last sentence" | "read the last sentence" => Self::Sentence,
            "read my last paragraph" | "read the last paragraph" => Self::Paragraph,
            "repeat that" => Self::Repeat,
            "read my last sentence and return to firefox" => Self::SentenceThenFirefox,
            _ => return None,
        })
    }
}
fn excerpt(h: &History, scope: Scope) -> Result<&str> {
    let text = h.current.text.as_str();
    let value = match scope {
        Scope::Sentence | Scope::SentenceThenFirefox => {
            &text[super::history::last(text, "sentence")?]
        }
        Scope::Paragraph => &text[super::history::last(text, "paragraph")?],
        Scope::Segment => h.segment().context("no recent inserted segment")?,
        Scope::Repeat => anyhow::bail!("no previous reading"),
    }
    .trim();
    ensure!(
        !value.is_empty() && value.chars().count() <= 320,
        "read a shorter passage"
    );
    Ok(value)
}
impl Session {
    pub(super) fn read(&mut self, scope: Scope) -> Result<()> {
        ensure!(self.speak, "enable note readback with --speak");
        let scope = if matches!(scope, Scope::Repeat) {
            self.repeat.context("nothing to repeat")?
        } else {
            scope
        };
        let switch = if matches!(scope, Scope::SentenceThenFirefox) {
            ensure!(
                self.commands && self.state == State::Command,
                "finish the note first"
            );
            let Decision::Execute(mut permits) =
                kern::decide("computer return to firefox", self.mode)?
            else {
                anyhow::bail!("window permission required")
            };
            let id = windows::identity(App::Firefox, false)?;
            Some(permits.remove(0).pin_focus(App::Firefox, id)?)
        } else {
            None
        };
        let text = excerpt(&self.history, scope)?;
        if let (Some(g), Some(editor)) = (&self.grant, &mut self.editor) {
            let value = &self.history.current.text;
            mantle::edit(editor, g.edit(value, value)?)?;
        }
        ensure!(!cancelled(), "cancelled");
        if self.gui {
            ui::event("Speaking", "Reading session text. Press Stop to interrupt.");
        }
        eprintln!("Reading session text · microphone off · Ctrl+C to stop");
        mantle::speak(text)?;
        self.repeat = Some(if switch.is_some() {
            Scope::Sentence
        } else {
            scope
        });
        if let Some(permit) = switch {
            let result = mantle::plan(vec![permit]);
            if let Some(e) = result.failure {
                return Err(e.context("read completed; Firefox focus failed"));
            }
            self.clear_draft();
            eprintln!("Reading complete · Firefox focus verified");
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn read_only_the_draft() -> Result<()> {
        let mut h = History::default();
        assert!(excerpt(&h, Scope::Segment).is_err());
        for text in [
            "one full stop new paragraph two full stop",
            "three full stop",
        ] {
            let next = h.append(text, false)?;
            h.record(next, None);
        }
        assert_eq!(excerpt(&h, Scope::Segment)?, "Three.");
        assert_eq!(excerpt(&h, Scope::Sentence)?, "Three.");
        assert_eq!(excerpt(&h, Scope::Paragraph)?, "Two. Three.");
        Ok(())
    }
}
