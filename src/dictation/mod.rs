//! A finalized turn has exactly one destination. Prose never falls back
//! to the command planner, including after pause or verification failure.
mod format;
mod history;
mod readback;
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
use history::{Edit, History};
use readback::Scope;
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
    NewNote,
    Continue,
    FinishNote,
    Read(Scope),
    There,
    Workflow(&'static str, Option<&'a str>),
    Edit(Edit<'a>),
    Text(&'a str, bool),
    Command,
    Ignore,
}
fn parse(state: State, raw: &str) -> Turn<'_> {
    let text = raw.trim();
    let prefixed = text
        .strip_prefix("computer ")
        .or_else(|| text.strip_prefix("computer, "));
    let body = prefixed.unwrap_or(text);
    if matches!(
        crate::intent::polite(body),
        "stop listening" | "cancel" | "stop" | "cancel dictation" | "stop reading"
    ) {
        return Turn::Stop;
    }
    if matches!(state, State::Stopped) || text.is_empty() {
        return Turn::Ignore;
    }
    if prefixed.is_some() && state != State::Paused {
        if let Some(scope) = Scope::parse(body) {
            if !matches!(scope, Scope::SentenceThenFirefox) || state == State::Command {
                return Turn::Read(scope);
            }
        }
        match body {
            "start a new note" | "start a note" => return Turn::NewNote,
            "continue my note" => return Turn::Continue,
            "finish note" | "finish my note" => return Turn::FinishNote,
            _ => {}
        }
        if let Some(edit) = history::parse(body) {
            return Turn::Edit(edit);
        }
    }
    if state == State::Command {
        if prefixed.is_some() {
            if matches!(body, "start dictating there" | "start dictation there") {
                return Turn::There;
            }
            // Split only after an approved application clause, exactly once.
            if let Some((first, tail)) = body.split_once(" and ") {
                let command = match first {
                    "open mousepad"
                    | "open mouse pad"
                    | "open my text editor"
                    | "open notepad"
                    | "open the text editor" => Some("computer open mousepad"),
                    "focus mousepad"
                    | "focus mouse pad"
                    | "switch to mousepad"
                    | "switch to mouse pad" => Some("computer focus mousepad"),
                    _ => None,
                };
                if let Some(command) = command {
                    let tail = tail.strip_prefix("then ").unwrap_or(tail);
                    if matches!(
                        tail,
                        "start dictation"
                            | "start dictating"
                            | "start typing"
                            | "write the following"
                            | "start a new note"
                            | "continue dictation"
                    ) {
                        return Turn::Workflow(command, None);
                    }
                    if let Some(words) = tail
                        .strip_prefix("type ")
                        .or_else(|| tail.strip_prefix("write "))
                    {
                        return Turn::Workflow(command, Some(words));
                    }
                }
            }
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
            "resume dictation" | "continue my note" => return Turn::Resume,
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
    history: History,
    plain: bool,
    show: bool,
    gui: bool,
    speak: bool,
    commands: bool,
    repeat: Option<Scope>,
    mode: Mode,
    recent: crate::context::Recent,
    last: Instant,
}
impl Session {
    fn clear_draft(&mut self) {
        self.editor = None;
        self.history = History::default();
        self.repeat = None;
    }
    fn bind(&mut self) -> Result<()> {
        if let Some(grant) = &self.grant {
            self.editor = Some(Editor::bind(grant)?);
        }
        self.history = History::default();
        self.repeat = None;
        self.last = Instant::now();
        Ok(())
    }

    fn commit(&mut self, draft: format::Draft, op: Option<Edit<'_>>) -> Result<()> {
        let next = &draft.text;
        let old = &self.history.current.text;
        let common = old
            .chars()
            .zip(next.chars())
            .take_while(|(a, b)| a == b)
            .count();
        ensure!(
            old.chars().count() - common <= 512,
            "edit too large; review in Mousepad"
        );
        ensure!(
            next.len() <= 8192 && !cancelled(),
            "cancelled or buffer full"
        );
        if let Some(grant) = &self.grant {
            let target = self.editor.as_mut().context("authorize Mousepad first")?;
            mantle::edit(target, grant.edit(old, next)?)?;
            eprintln!("Verified · Mousepad");
        } else {
            eprintln!("Preview · local buffer only");
        }
        self.history.record(draft, op);
        self.repeat = None;
        match op {
            Some(Edit::Correct) => eprintln!("Correction · dictate a replacement segment"),
            Some(Edit::Select(_)) => eprintln!("Voice selection · session text only"),
            _ => {}
        }
        self.last = Instant::now();
        if self.gui {
            ui::event("Buffer", &self.history.current.text);
            let message = match op {
                Some(Edit::Correct) => "Say the replacement segment.",
                Some(Edit::Select(_)) => "Voice selection active in dictated text.",
                _ if self.grant.is_some() => "Mousepad · verified by readback",
                _ => "Local preview · select text to copy",
            };
            ui::event("Dictating", message);
        }
        if self.show {
            println!("{}", self.history.current.text);
        }
        Ok(())
    }

    fn workflow(&mut self, request: &str, words: Option<&str>) -> Result<()> {
        ensure!(
            self.grant.is_some()
                && matches!(
                    self.mode,
                    Mode::Live { apps: true } | Mode::Web { apps: true, .. }
                ),
            "workflow requires --apply --apps --write"
        );
        ensure!(
            words.is_none_or(|s| !s.trim().is_empty()),
            "nothing to write"
        );
        crate::desktop::windows::preflight(kern::App::Mousepad)?;
        // The first step is a fixed command. Only its own permit can launch
        // or focus. No words from the payload enter the command planner.
        self.editor = None;
        self.recent = Default::default();
        crate::respond(request, self.mode, false, false, false)
            .context("step one failed; writing skipped")?;
        for _ in 0..20 {
            ensure!(!cancelled(), "cancelled after step one");
            if self.bind().is_ok() {
                break;
            }
            thread::sleep(Duration::from_millis(100));
        }
        ensure!(
            self.editor.is_some(),
            "completed 1 of 2 steps; no unique, focused Mousepad document"
        );
        if let Some(words) = words {
            let draft = self.history.append(words, true)?;
            self.commit(draft, None)
                .context("completed 1 of 2 steps; check Mousepad")?;
        } else {
            self.state = State::Dictating;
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
            self.clear_draft();
        }
        match parse(self.state, text) {
            Turn::Stop => {
                if matches!(self.mode, Mode::Web { .. }) {
                    crate::desktop::browser::dismiss();
                }
                self.state = State::Stopped
            }
            Turn::Read(scope) if self.speak => self.read(scope)?,
            Turn::Read(_) => {
                eprintln!("Reading disabled · use --speak for local note readback");
                if self.gui {
                    ui::event(
                        "Dictating",
                        "Reading disabled. Use km notes --speak for local readback.",
                    );
                }
            }
            Turn::FinishNote => {
                self.state = if self.commands {
                    State::Command
                } else {
                    State::Stopped
                };
                self.last = Instant::now();
            }
            Turn::NewNote => {
                if self.state == State::Command {
                    self.bind()?;
                } else if !self.history.current.text.is_empty() {
                    let draft = self.history.edit(Edit::Paragraph)?;
                    self.commit(draft, Some(Edit::Paragraph))?;
                }
                self.state = State::Dictating;
            }
            Turn::Continue => {
                ensure!(!self.history.current.text.is_empty(), "no recent note");
                if self.state == State::Command {
                    self.state = State::Paused;
                    self.turn("computer resume dictation")?;
                }
            }
            Turn::Pause => self.state = State::Paused,
            Turn::Resume => {
                if self.state == State::Paused {
                    if let Some(g) = &self.grant {
                        self.editor.as_mut().context("restart dictation")?.renew()?;
                        mantle::edit(
                            self.editor.as_mut().context("restart dictation")?,
                            g.edit(&self.history.current.text, &self.history.current.text)?,
                        )?;
                    }
                    self.state = State::Dictating;
                    if self.gui {
                        ui::event("Dictating", "Resumed · waiting for speech");
                    }
                }
            }
            Turn::There => {
                let id = self.recent.editor()?;
                self.bind()?;
                ensure!(
                    self.editor
                        .as_ref()
                        .is_some_and(|target| target.matches(id)),
                    "editor changed"
                );
                self.state = State::Dictating;
            }
            Turn::Workflow(request, words) => self.workflow(request, words)?,
            Turn::Start => {
                self.bind()?;
                self.state = State::Dictating;
            }
            Turn::Text(words, literal) => {
                if self.state == State::Command && self.editor.is_none() {
                    self.bind()?;
                }
                let draft = self.history.append(words, literal || self.plain)?;
                self.commit(draft, None)?;
            }
            Turn::Edit(edit) => {
                let draft = self.history.edit(edit)?;
                self.commit(draft, Some(edit))?;
                if matches!(edit, Edit::Correct) {
                    // The replacement is prose even after a one-shot write.
                    self.state = State::Dictating;
                }
            }
            Turn::Command => {
                self.clear_draft();
                if crate::respond_in(
                    text,
                    self.mode,
                    false,
                    false,
                    false,
                    Some(&mut self.recent),
                    self.grant.as_ref(),
                )? {
                    self.state = State::Stopped;
                }
            }
            Turn::Ignore => {}
        }
        Ok(())
    }
}

pub fn run(args: &[String], direct: bool, local: bool) -> Result<()> {
    let has = |flag: &str| args.iter().any(|a| a == flag);
    let mut app = None;
    let mut flags = args.iter();
    while let Some(flag) = flags.next() {
        match flag.as_str() {
            "--once" | "--show-text" | "--plain" => {}
            "--speak" if local || has("--apply") => {}
            "--apply" if !local => {}
            "--ui" if direct => {}
            "--preview" if direct => {}
            "--app" if direct && app.is_none() => {
                app = Some(flags.next().context("missing editor")?.as_str())
            }
            "--write" | "--apps" | "--web" if !direct => {}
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
    let gui = has("--ui");
    ensure!(!local || !gui, "use km gui for preview");
    if has("--speak") {
        ensure!(
            mantle::binary("espeak-ng").is_some(),
            "install espeak-ng for note readback"
        );
    }
    ensure!(!gui || !has("--show-text"), "use the private preview");
    let _session = ui::claim()?;
    if gui {
        ui::watch_dictation();
    }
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
        history: History::default(),
        recent: Default::default(),
        plain: has("--plain"),
        show: has("--show-text"),
        gui,
        commands: !direct,
        speak: has("--speak"),
        repeat: None,
        mode: if local {
            Mode::Preview
        } else if has("--web") {
            Mode::Web {
                apps: has("--apps"),
                search: false,
            }
        } else {
            Mode::Live {
                apps: has("--apps"),
            }
        },
        last: Instant::now(),
    };
    let deadline = Instant::now() + Duration::from_secs(if once { 30 } else { 300 });
    if local {
        eprintln!("Local note · no files · use --show-text to display buffer");
    } else if session.grant.is_some() {
        eprintln!("LIVE · writing authorized for one focused Mousepad document · Ctrl+C to stop");
    } else {
        eprintln!("PREVIEW · local only · use --show-text to display buffer");
    }
    if direct && session.grant.is_some() {
        if gui {
            ui::event("Focus Mousepad","Click the document within five seconds. Keep one tab and place the caret at the end.");
        }
        eprintln!("Focus Mousepad within 5 seconds · one tab, caret at end");
        while !cancelled() && session.last.elapsed() < Duration::from_secs(5) {
            if session.bind().is_ok() {
                break;
            }
            thread::sleep(Duration::from_millis(150));
        }
        if session.editor.is_none() {
            session.bind().context("cannot authorize Mousepad")?;
        }
    }
    if gui {
        ui::event(
            "Processing",
            if session.editor.is_some() {
                "Mousepad verified · loading offline speech…"
            } else {
                "Local preview · loading offline speech…"
            },
        );
    }
    let mut engine = Engine::writing(direct, has("--web"))?;
    let mut capture = None;
    while !cancelled() && Instant::now() < deadline && session.state != State::Stopped {
        let prose = session.state != State::Command;
        if prose != engine.prose() {
            drop(engine);
            engine = Engine::writing(prose, has("--web"))?;
        }
        eprintln!(
            "{}",
            match session.state {
                State::Paused => "Paused · listening only for resume or stop",
                State::Dictating => "Dictating · say “computer stop dictation” to finish",
                _ => "Command mode · say “computer start dictation”",
            }
        );
        if capture.is_none() {
            capture = Some(Capture::open()?);
        }
        if gui && session.state == State::Paused {
            ui::event("Paused", "Only resume and stop controls are active.");
        }
        let lost = || {
            session.state == State::Dictating
                && session.editor.as_ref().is_some_and(|target| target.lost())
        };
        let result = capture
            .as_mut()
            .unwrap()
            .listen_until(&engine, deadline, lost);
        if gui && ui::holding() {
            capture = None;
            session.state = State::Paused;
            ui::event(
                "Paused",
                "Microphone off. Resume to check the same document again.",
            );
            while !STOP.load(Ordering::SeqCst)
                && Instant::now() < deadline
                && !ui::resume_requested()
            {
                thread::sleep(Duration::from_millis(80));
            }
            ui::release();
            if cancelled() || Instant::now() >= deadline {
                break;
            }
            if let Some(target) = session.editor.as_mut() {
                ui::event(
                    "Focus Mousepad",
                    "Refocus the same document within five seconds.",
                );
                let until = deadline.min(Instant::now() + Duration::from_secs(5));
                while !cancelled() && Instant::now() < until && target.renew().is_err() {
                    thread::sleep(Duration::from_millis(150));
                }
            }
            session
                .turn("computer resume dictation")
                .context("Mousepad resume refused")?;
            continue;
        }
        if cancelled() {
            break;
        }
        if Instant::now() >= deadline {
            ensure!(!once, "listening timed out");
            break;
        }
        if lost() {
            session.state = State::Paused;
            eprintln!("Focus changed · discarded segment · refocus Mousepad and explicitly resume");
            continue;
        }
        let Some(text) = result? else {
            if once && !cancelled() {
                bail!("listening timed out")
            }
            break;
        };
        if session.speak && matches!(parse(session.state, &text), Turn::Read(_)) {
            // Tear down capture before synthesis and prime a fresh stream after it.
            capture = None;
        }
        session.turn(&text)?;
        if once {
            break;
        }
    }
    drop(capture);
    if gui {
        ui::event(
            "Stopped",
            "Dictation ended. Review your text before saving.",
        );
    }
    eprintln!("Stopped · microphone session ended");
    Ok(())
}

#[cfg(test)]
pub(crate) fn isolated_workflow() -> Result<()> {
    let mut s = Session {
        state: State::Command,
        grant: Some(kern::text_grant("mousepad", true)?),
        editor: None,
        history: History::default(),
        plain: false,
        show: false,
        gui: false,
        commands: false,
        speak: false,
        repeat: None,
        mode: Mode::Live { apps: false },
        last: Instant::now(),
        recent: Default::default(),
    };
    ensure!(
        s.turn("computer focus mousepad and type denied").is_err(),
        "missing app grant"
    );
    s.mode = Mode::Live { apps: true };
    use crate::desktop::controls::{inspect, View};
    ensure!(inspect(View::Menus)?.contains("File"), "no verified menu");
    ensure!(
        inspect(View::Focus)?.contains("editable document"),
        "unverified focus"
    );
    s.turn("computer focus mousepad and type apples and oranges")?;
    ensure!(
        s.history.current.text == "apples and oranges",
        "literal conjunction lost"
    );
    if mantle::binary("espeak-ng").is_some() {
        s.speak = true;
        s.turn("computer read what i just wrote")?;
        s.turn("computer repeat that")?;
        eprintln!("Verified session readback through local speech helper");
    }
    s.turn("computer undo that")?;
    s.turn("computer focus mousepad")?;
    s.turn("computer maximize it")?;
    s.turn("computer start dictating there")?;
    ensure!(s.state == State::Dictating, "dictation did not start");
    s.turn("computer open terminal")?;
    ensure!(
        s.history.current.text == "Computer open terminal",
        "literal speech dispatched"
    );
    s.turn("computer undo that")?;
    s.turn("computer stop dictation")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn continuous_editing() -> Result<()> {
        let mut session = Session {
            state: State::Dictating,
            grant: None,
            editor: None,
            history: History::default(),
            recent: Default::default(),
            plain: false,
            show: false,
            gui: false,
            commands: false,
            speak: false,
            repeat: None,
            mode: Mode::Preview,
            last: Instant::now(),
        };
        for (input, want) in [
            ("computer start a new note", ""),
            ("hello", "Hello"),
            ("comma how are you question mark", "Hello, how are you?"),
            ("computer pause dictation", "Hello, how are you?"),
            ("computer open terminal", "Hello, how are you?"),
            ("computer resume dictation", "Hello, how are you?"),
            ("my first project", "Hello, how are you? My first project"),
            (
                "computer replace first with second",
                "Hello, how are you? My second project",
            ),
            ("computer undo that", "Hello, how are you? My first project"),
            (
                "computer redo that",
                "Hello, how are you? My second project",
            ),
            (
                "computer select the last word",
                "Hello, how are you? My second project",
            ),
            (
                "computer uppercase selection",
                "Hello, how are you? My second PROJECT",
            ),
            ("computer delete the last sentence", "Hello, how are you?"),
            ("this is wrong", "Hello, how are you? This is wrong"),
            ("computer correct that", "Hello, how are you? This is wrong"),
            ("this is right", "Hello, how are you? This is right"),
            (
                "computer delete the last word",
                "Hello, how are you? This is",
            ),
            (
                "computer capitalize the last word",
                "Hello, how are you? This Is",
            ),
            (
                "computer insert a new paragraph",
                "Hello, how are you? This Is\n\n",
            ),
        ] {
            session.turn(input)?;
            assert_eq!(session.history.current.text, want);
        }
        session.turn(&"ordinary prose and not a command ".repeat(12))?;
        assert!(session.history.current.text.len() > 160);
        assert!(session.turn("computer replace prose with other").is_err());
        session.turn("computer finish dictation")?;
        assert!(session.state == State::Stopped);
        Ok(())
    }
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
        assert!(matches!(
            parse(
                State::Command,
                "computer open my text editor and type apples and oranges"
            ),
            Turn::Workflow("computer open mousepad", Some("apples and oranges"))
        ));
        assert!(matches!(
            parse(
                State::Dictating,
                "computer open mousepad and start dictation"
            ),
            Turn::Text(_, false)
        ));
        assert!(kern::text_grant("mousepad", false).is_err());
        assert!(kern::text_grant("terminal", true).is_err());
    }
}
