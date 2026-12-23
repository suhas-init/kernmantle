//! A finalized turn has exactly one destination. Prose never falls back
//! to the command planner, including after pause or verification failure.
use crate::{
    cancelled,
    desktop::text::Editor,
    kern::{self, Mode, TextGrant},
    mantle,
    mic::Capture,
    speech::Engine,
    ui, STOP,
};
use anyhow::{bail, ensure, Context, Result};
use std::{
    sync::atomic::Ordering,
    thread,
    time::{Duration, Instant},
};

#[derive(PartialEq, Copy, Clone)]
enum State {
    Command,
    Dictating,
    Paused,
    Stopped,
}
enum Turn<'a> {
    Stop,
    Pause,
    Resume,
    Start,
    Text(&'a str, bool),
    Command,
    Ignore,
}
fn parse<'a>(state: State, raw: &'a str) -> Turn<'a> {
    let text = raw.trim();
    let prefixed = text
        .strip_prefix("computer ")
        .or_else(|| text.strip_prefix("computer, "));
    let body = prefixed.unwrap_or(text);
    if matches!(
        crate::intent::polite(body),
        "stop listening" | "cancel" | "stop" | "cancel dictation"
    ) {
        return Turn::Stop;
    }
    if matches!(state, State::Stopped) || text.is_empty() {
        return Turn::Ignore;
    }
    if state == State::Command {
        if prefixed.is_some() {
            if matches!(
                body,
                "start dictation" | "start dictating" | "write the following" | "start typing"
            ) {
                return Turn::Start;
            }
            if let Some(literal) = body
                .strip_prefix("type ")
                .or_else(|| body.strip_prefix("write "))
            {
                return Turn::Text(literal, true);
            }
        }
        return Turn::Command;
    }
    if prefixed.is_some() {
        match body {
            "stop dictation" | "finish dictation" | "stop typing" => return Turn::Stop,
            "pause dictation" => return Turn::Pause,
            "resume dictation" => return Turn::Resume,
            _ => {}
        }
    }
    if state == State::Paused {
        return Turn::Ignore;
    }
    match text.strip_prefix("literal ") {
        Some(words) => Turn::Text(words, true),
        None => Turn::Text(text, false),
    }
}

struct Session {
    state: State,
    grant: Option<TextGrant>,
    editor: Option<Editor>,
    buffer: String,
    plain: bool,
    show: bool,
    mode: Mode,
    last: Instant,
}
impl Session {
    fn bind(&mut self) -> Result<()> {
        if let Some(grant) = &self.grant {
            self.editor = Some(Editor::bind(grant)?);
        }
        self.buffer.clear();
        self.last = Instant::now();
        Ok(())
    }

    fn commit(&mut self, next: String) -> Result<()> {
        ensure!(
            next.len() <= 8192 && !cancelled(),
            "cancelled or buffer full"
        );
        if let Some(grant) = &self.grant {
            let target = self.editor.as_mut().context("authorize Mousepad first")?;
            mantle::edit(target, grant.edit(&self.buffer, &next)?)?;
            eprintln!("Verified · Mousepad");
        } else {
            eprintln!("Preview · local buffer only");
        }
        self.buffer = next;
        self.last = Instant::now();
        if self.show {
            println!("{}", self.buffer);
        }
        Ok(())
    }

    fn turn(&mut self, text: &str) -> Result<()> {
        ensure!(
            text.len() <= 2048 && !text.chars().any(char::is_control),
            "invalid or oversized speech segment"
        );
        ensure!(!cancelled(), "cancelled");
        if self.state == State::Command && self.last.elapsed() > Duration::from_secs(45) {
            self.editor = None;
            self.buffer.clear();
        }
        match parse(self.state, text) {
            Turn::Stop => self.state = State::Stopped,
            Turn::Pause => self.state = State::Paused,
            Turn::Resume => {
                if self.state == State::Paused {
                    if let Some(g) = &self.grant {
                        mantle::edit(
                            self.editor.as_mut().context("restart dictation")?,
                            g.edit(&self.buffer, &self.buffer)?,
                        )?;
                    }
                    self.state = State::Dictating;
                }
            }
            Turn::Start => {
                self.bind()?;
                self.state = State::Dictating;
            }
            Turn::Text(words, literal) => {
                if self.state == State::Command && self.editor.is_none() {
                    self.bind()?;
                }
                let mut next = self.buffer.clone();
                if !next.is_empty() {
                    next.push(' ');
                }
                if !literal && !self.plain && self.buffer.is_empty() {
                    let mut chars = words.chars();
                    if let Some(first) = chars.next() {
                        next.extend(first.to_uppercase());
                    }
                    next.push_str(chars.as_str());
                } else {
                    next.push_str(words);
                }
                self.commit(next)?;
            }
            Turn::Command => {
                self.editor = None;
                self.buffer.clear();
                if crate::respond(text, self.mode, false, false, false)? {
                    self.state = State::Stopped;
                }
            }
            Turn::Ignore => {}
        }
        Ok(())
    }
}

pub fn run(args: &[String], direct: bool) -> Result<()> {
    let has = |flag: &str| args.iter().any(|a| a == flag);
    let mut app = None;
    let mut flags = args.iter();
    while let Some(flag) = flags.next() {
        match flag.as_str() {
            "--apply" | "--once" | "--show-text" | "--plain" => {}
            "--preview" if direct => {}
            "--app" if direct && app.is_none() => {
                app = Some(flags.next().context("missing editor")?.as_str())
            }
            "--write" | "--apps" if !direct => {}
            _ => bail!("unknown dictation flag; see km help"),
        }
    }
    let grant = if direct && !has("--apply") {
        ensure!(app.is_none(), "--app requires --apply");
        None
    } else {
        ensure!(!has("--preview"), "preview excludes --apply");
        Some(kern::text_grant(
            if direct {
                app.context("specify --app mousepad")?
            } else {
                "mousepad"
            },
            has("--apply"),
        )?)
    };
    let _session = ui::claim()?;
    ctrlc::set_handler(|| STOP.store(true, Ordering::SeqCst))?;
    let once = has("--once");
    let mut session = Session {
        state: if direct {
            State::Dictating
        } else {
            State::Command
        },
        grant,
        editor: None,
        buffer: String::new(),
        plain: has("--plain"),
        show: has("--show-text"),
        mode: Mode::Live {
            apps: has("--apps"),
        },
        last: Instant::now(),
    };
    let deadline = Instant::now() + Duration::from_secs(if once { 30 } else { 300 });
    if session.grant.is_some() {
        eprintln!("LIVE · writing authorized for one focused Mousepad document · Ctrl+C to stop");
    } else {
        eprintln!("PREVIEW · local only · use --show-text to display buffer");
    }
    if direct && session.grant.is_some() {
        eprintln!("Focus Mousepad within 5 seconds · one tab, caret at end");
        while !cancelled() && session.last.elapsed() < Duration::from_secs(5) {
            if session.bind().is_ok() {
                break;
            }
            thread::sleep(Duration::from_millis(150));
        }
        if session.editor.is_none() {
            session.bind()?;
        }
    }
    let mut engine = Engine::profile(false, direct)?;
    let mut capture = Capture::open()?;
    while !cancelled() && Instant::now() < deadline && session.state != State::Stopped {
        let prose = session.state != State::Command;
        if prose != engine.prose() {
            drop(engine);
            engine = Engine::profile(false, prose)?;
        }
        eprintln!(
            "{}",
            match session.state {
                State::Paused => "Paused · listening only for resume or stop",
                State::Dictating => "Dictating · say “computer stop dictation” to finish",
                _ => "Command mode · say “computer start dictation”",
            }
        );
        let Some(text) = capture.listen(&engine, deadline)? else {
            if once && !cancelled() {
                bail!("listening timed out")
            }
            break;
        };
        session.turn(&text)?;
        if once {
            break;
        }
    }
    eprintln!("Stopped · microphone session ended");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn prose_cannot_dispatch() {
        for s in [
            "computer open terminal",
            "open firefox and mute",
            "computer visit github",
            "computer type apples and oranges",
        ] {
            assert!(matches!(parse(State::Dictating,s),Turn::Text(t,false) if t==s));
            assert!(matches!(parse(State::Paused, s), Turn::Ignore));
        }
        assert!(matches!(
            parse(State::Command, "computer type apples and oranges"),
            Turn::Text("apples and oranges", true)
        ));
        assert!(matches!(
            parse(State::Dictating, "literal computer stop dictation"),
            Turn::Text("computer stop dictation", true)
        ));
        assert!(matches!(
            parse(State::Paused, "computer resume dictation"),
            Turn::Resume
        ));
        assert!(matches!(parse(State::Dictating, "cancel"), Turn::Stop));
        assert!(kern::text_grant("mousepad", false).is_err());
        assert!(kern::text_grant("terminal", true).is_err());
    }
}
