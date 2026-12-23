//! Only session-created text can be addressed. Keep a short ring of verified
//! drafts. A correction uses the prefix before the most recent insertion.
use super::format::{capital, Draft};
use anyhow::{ensure, Context, Result};
use std::{collections::VecDeque, ops::Range};

#[derive(Clone, Copy)]
pub enum Edit<'a> {
    Undo,
    Redo,
    Correct,
    DeleteWord,
    DeleteSentence,
    Capitalize,
    Paragraph,
    Replace(&'a str),
    Select(&'a str),
    Transform(&'a str),
    Substitute(&'a str),
    End,
}
pub fn parse(s: &str) -> Option<Edit<'_>> {
    use Edit::*;
    Some(match s {
        "undo that" | "scratch that" | "undo last dictated segment" => Undo,
        "redo that" => Redo,
        "correct that" => Correct,
        "delete the last word" | "delete last word" => DeleteWord,
        "delete the last sentence" | "delete last sentence" => DeleteSentence,
        "capitalize the last word" | "capitalize last word" => Capitalize,
        "insert a new paragraph" | "insert new paragraph" => Paragraph,
        "select the last sentence" | "select the last word" | "select the last paragraph" => {
            Select(s.rsplit(' ').next()?)
        }
        "move to the end" | "move to end" => End,
        "uppercase selection" | "lowercase selection" => Transform(s),
        _ if s.starts_with("replace selected text with ") => {
            Substitute(s.strip_prefix("replace selected text with ")?)
        }
        _ => Replace(s.strip_prefix("replace ")?),
    })
}
pub(super) fn last(text: &str, unit: &str) -> Result<Range<usize>> {
    let trimmed = text.trim_end();
    let end = trimmed.len();
    let piece = match unit {
        "word" => {
            let t = trimmed.trim_end_matches(|c: char| !c.is_alphanumeric());
            let word = t
                .rsplit(|c: char| !c.is_alphanumeric() && c != '\'' && c != '-')
                .next()
                .unwrap_or("");
            ensure!(!word.is_empty(), "no dictated word");
            return Ok(t.len() - word.len()..t.len());
        }
        "sentence" => trimmed
            .trim_end_matches(['.', '!', '?'])
            .rsplit(['.', '!', '?', '\n'])
            .next(),
        _ => trimmed.rsplit("\n\n").next(),
    }
    .context("no dictated text")?;
    let trailing = if unit == "sentence" {
        end - trimmed.trim_end_matches(['.', '!', '?']).len()
    } else {
        0
    };
    ensure!(!piece.trim().is_empty(), "no dictated text");
    Ok(end - trailing - piece.trim_start().len()..end)
}

fn unique(text: &str, needle: &str) -> Result<Range<usize>> {
    ensure!(
        !needle.is_empty() && needle.is_ascii(),
        "name a unique English phrase"
    );
    let lower = text.to_ascii_lowercase();
    let mut matches = lower.match_indices(needle).filter_map(|(start, _)| {
        let end = start + needle.len();
        (!text[..start].ends_with(char::is_alphanumeric)
            && !text[end..].starts_with(char::is_alphanumeric))
        .then_some(start..end)
    });
    let range = matches
        .next()
        .context("phrase not found in dictated text")?;
    ensure!(matches.next().is_none(), "ambiguous phrase");
    Ok(range)
}

#[derive(Default)]
pub struct History {
    pub current: Draft,
    undo: VecDeque<Draft>,
    redo: Vec<Draft>,
    selected: Option<Range<usize>>,
    correcting: bool,
    inserted: bool,
}

impl History {
    pub fn segment(&self) -> Option<&str> {
        if !self.inserted {
            return None;
        }
        self.current.text.strip_prefix(&self.undo.back()?.text)
    }
    pub fn append(&mut self, words: &str, literal: bool) -> Result<Draft> {
        let mut draft = if self.correcting {
            self.undo.back().context("no previous segment")?
        } else {
            &self.current
        }
        .clone();
        draft.append(words, literal);
        self.correcting = false;
        Ok(draft)
    }
    pub fn edit(&mut self, op: Edit<'_>) -> Result<Draft> {
        use Edit::*;
        let mut draft = self.current.clone();
        let text = &mut draft.text;
        self.correcting = false;
        match op {
            Undo => return self.undo.back().cloned().context("nothing to undo"),
            Redo => return self.redo.last().cloned().context("nothing to redo"),
            Correct => {
                ensure!(self.inserted, "dictate a segment before correcting");
                self.correcting = true;
            }
            DeleteWord | DeleteSentence => {
                let range = last(
                    text,
                    if matches!(op, DeleteWord) {
                        "word"
                    } else {
                        "sentence"
                    },
                )?;
                let start = text[..range.start].trim_end_matches(' ').len();
                text.replace_range(start..range.end, "");
            }
            Capitalize => {
                let range = last(text, "word")?;
                let word = capital(&text[range.clone()]);
                text.replace_range(range, &word);
            }
            Paragraph => draft.append("new paragraph", false),
            Replace(pair) => {
                let (from, to) = pair
                    .split_once(" with ")
                    .context("say replace phrase with replacement")?;
                ensure!(
                    !to.is_empty() && !to.contains(" with "),
                    "ambiguous correction"
                );
                let range = unique(text, from)?;
                text.replace_range(range, to);
            }
            // An internal selection avoids changing the X11 PRIMARY clipboard.
            Select(unit) => self.selected = Some(last(text, unit)?),
            End => self.selected = None,
            Transform(_) | Substitute(_) => {
                let range = self
                    .selected
                    .clone()
                    .context("select dictated text first")?;
                let value = &text[range.clone()];
                let replacement = match op {
                    Substitute(new) => new.to_string(),
                    Transform("uppercase selection") => value.to_uppercase(),
                    _ => value.to_lowercase(),
                };
                text.replace_range(range, &replacement);
            }
        }
        Ok(draft)
    }
    pub fn record(&mut self, next: Draft, op: Option<Edit<'_>>) {
        if next == self.current {
            return;
        }
        let old = std::mem::replace(&mut self.current, next);
        self.inserted = op.is_none();
        self.selected = None;
        match op {
            Some(Edit::Undo) => {
                self.undo.pop_back();
                self.redo.push(old);
            }
            other => {
                if matches!(other, Some(Edit::Redo)) {
                    self.redo.pop();
                } else {
                    self.redo.clear();
                }
                if self.undo.len() == 12 {
                    self.undo.pop_front();
                }
                self.undo.push_back(old);
            }
        }
    }
}
