//! Parse complete clauses. Authorization remains in KERN.
mod browser;
use crate::kern::{self, Action, App, WindowOp};
use anyhow::{bail, ensure, Context, Result};

pub fn normalize(raw: &str) -> Result<String> {
    ensure!(
        raw.len() <= 160 && !raw.is_empty(),
        "expected a short English command"
    );
    let text = raw.replace('’', "'").to_ascii_lowercase();
    let text = text.replace("crates.io", "crates io");
    let text = text.trim_matches(' ');
    let text = text.strip_suffix(['?', '!', '.']).unwrap_or(text);
    ensure!(
        text.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b" ,'-".contains(&b)),
        "expected a short English command"
    );
    let words = text
        .split(' ')
        .filter(|w| !w.is_empty())
        .map(|w| w.strip_suffix(',').unwrap_or(w))
        .collect::<Vec<_>>();
    ensure!(
        words.iter().all(|w| !w.is_empty() && !w.contains(',')),
        "unclear punctuation"
    );
    let s = words.join(" ");
    ensure!(
        !s.split(' ').any(|w| matches!(
            w,
            "not"
                | "no"
                | "never"
                | "if"
                | "unless"
                | "except"
                | "instead"
                | "without"
                | "but"
                | "or"
                | "dont"
                | "when"
                | "until"
        ) || w.ends_with("n't")),
        "negated, conditional or ambiguous request"
    );
    Ok(s)
}

pub fn polite(mut s: &str) -> &str {
    for start in [
        "please ",
        "could you ",
        "would you ",
        "can you ",
        "will you ",
        "i'd like you to ",
        "i would like you to ",
        "please ",
    ] {
        if let Some(rest) = s.strip_prefix(start) {
            s = rest;
        }
    }
    if s.starts_with("search ") || s.starts_with("find ") {
        return s;
    }
    for end in [" please", " for me"] {
        if let Some(rest) = s.strip_suffix(end) {
            s = rest;
        }
    }
    s
}
fn article(s: &str) -> &str {
    ["my ", "the ", "a ", "an "]
        .iter()
        .find_map(|p| s.strip_prefix(p))
        .unwrap_or(s)
}
fn clause(text: &str, previous: Option<Action>) -> Result<Action> {
    let s = polite(text);
    if let Some(op) = browser::parse(s)? {
        return Ok(Action::Browser(op));
    }

    if matches!(
        s,
        "list applications"
            | "list apps"
            | "list available applications"
            | "show my apps"
            | "what apps are available"
    ) {
        return Ok(Action::Apps);
    }
    for (verb, op) in [
        ("switch to ", WindowOp::Focus),
        ("focus ", WindowOp::Focus),
        ("maximize ", WindowOp::Maximize),
        ("maximise ", WindowOp::Maximize),
        ("minimize ", WindowOp::Minimize),
        ("minimise ", WindowOp::Minimize),
        ("restore ", WindowOp::Restore),
    ] {
        if let Some(name) = s.strip_prefix(verb) {
            let app = if name == "it" {
                let Some(Action::Open(a)) = previous else {
                    bail!("name the application to control")
                };
                a
            } else {
                App::from_name(article(name)).context("name one supported application")?
            };
            return Ok(Action::Window(op, app));
        }
    }
    for verb in ["open ", "launch ", "start ", "bring up ", "run "] {
        if let Some(name) = s.strip_prefix(verb) {
            let name = article(name);
            if let Some(app) = App::from_name(name) {
                return Ok(Action::Open(app));
            }
            if let Some(app) = name
                .strip_prefix("new ")
                .and_then(|s| s.strip_suffix(" window"))
                .and_then(App::from_name)
            {
                crate::desktop::app_registry::new_window(app)?;
                return Ok(Action::NewWindow(app));
            }
            bail!("unknown command; name one supported application")
        }
    }
    let volume = s
        .strip_suffix(" a little")
        .or_else(|| s.strip_suffix(" a bit"))
        .unwrap_or(s);
    for (direction, sound) in [("up", kern::Sound::Louder), ("down", kern::Sound::Quieter)] {
        if volume == format!("turn the volume {direction}")
            || volume == format!("turn volume {direction}")
            || volume == format!("turn {direction} the volume")
            || volume == format!("volume {direction}")
        {
            return Ok(Action::Volume(sound));
        }
    }
    kern::parse_clause(match s {
        "what's the time" | "what is the time" => "what time is it",
        "what's the date" => "what is the date",
        "raise the volume" => "increase volume",
        "lower the volume" => "decrease volume",
        "pause the music" => "pause music",
        "play the music" => "play music",
        _ => s,
    })
}

pub fn plan(body: &str) -> Result<Vec<Action>> {
    use crate::desktop::navigation::Request;
    match body {
        "switch back" | "go back to the previous application" => {
            return Ok(vec![Action::Navigate(Request::Back)])
        }
        "switch to the next supported window" | "switch to the next window" => {
            return Ok(vec![Action::Navigate(Request::Next)])
        }
        "show open applications" | "show open apps" => {
            return Ok(vec![Action::Navigate(Request::List)])
        }
        "return to firefox" | "return to fire fox" => {
            return Ok(vec![Action::Window(WindowOp::Focus, App::Firefox)])
        }
        "return to my notes" | "return to mousepad" => {
            return Ok(vec![Action::Window(WindowOp::Focus, App::Mousepad)])
        }
        _ => {}
    }
    if let Some(view) = crate::desktop::controls::View::parse(body) {
        return Ok(vec![Action::Inspect(view)]);
    }
    if let Some(source) = crate::transfer::source(body) {
        return Ok(vec![Action::Transfer(source)]);
    }
    if body == "open firefox and calculator" {
        return Ok(vec![
            Action::Open(App::Firefox),
            Action::Open(App::Calculator),
        ]);
    }
    let mut parts = body.split(" and ");
    let a = clause(parts.next().unwrap(), None)?;
    let Some(next) = parts.next() else {
        return Ok(vec![a]);
    };
    ensure!(parts.next().is_none(), "at most two actions per request");
    let b = clause(next.strip_prefix("then ").unwrap_or(next), Some(a))?;
    ensure!(
        std::mem::discriminant(&a) != std::mem::discriminant(&b),
        "give one command of each kind at a time"
    );
    ensure!(
        !matches!(a, Action::Browser(_)),
        "use browser commands separately"
    );
    if let Action::Browser(op) = b {
        ensure!(
            matches!(
                a,
                Action::Open(App::Firefox) | Action::Window(WindowOp::Focus, App::Firefox)
            ) && matches!(
                op,
                crate::desktop::browser::Op::Visit(App::Firefox, _)
                    | crate::desktop::browser::Op::NewTab
                    | crate::desktop::browser::Op::Page(crate::desktop::browser::Page::Links)
            ),
            "use a single browser request or open Firefox first"
        );
    }
    if let Action::Window(_, target) = b {
        ensure!(
            matches!(a,Action::Open(app) if app==target),
            "window must match the application opened first"
        );
    }
    Ok(vec![a, b])
}

#[cfg(test)]
mod tests {
    use super::*;
    use kern::{decide, Decision, Mode};
    #[test]
    fn natural_requests() {
        for (s, a) in [
            (
                "Computer, could you open Firefox for me?",
                Action::Open(App::Firefox),
            ),
            ("Computer, launch my browser.", Action::Open(App::Firefox)),
            (
                "Computer, bring up the calculator.",
                Action::Open(App::Calculator),
            ),
            (
                "Computer can you turn the volume down a little?",
                Action::Volume(kern::Sound::Quieter),
            ),
            (
                "Computer please open Visual Studio Code",
                Action::Open(App::Code),
            ),
            (
                "Computer switch to my text editor",
                Action::Window(WindowOp::Focus, App::Editor),
            ),
            ("Computer open notepad", Action::Open(App::Editor)),
            (
                "Computer I'd like you to open a new Firefox window",
                Action::NewWindow(App::Firefox),
            ),
        ] {
            assert!(
                matches!(decide(s,Mode::Preview),Ok(Decision::Preview(p)) if p==[a]),
                "{s}"
            );
        }
    }
    #[test]
    fn whole_plan() {
        for s in [
            "computer don't open firefox",
            "computer if ready open calculator",
            "computer please open terminal and run id",
            "computer focus it",
            "computer open firefox or chrome",
            "computer open firefox and maximize terminal",
            "computer open firefox silently",
            "could you open firefox",
        ] {
            assert!(decide(s, Mode::Live { apps: true }).is_err(), "{s}");
        }
        let pair = "computer open the calculator and maximize it";
        assert!(decide(pair, Mode::Live { apps: false }).is_err());
        assert!(
            matches!(decide(pair,Mode::Live{apps:true}), Ok(Decision::Execute(p)) if p.len()==2)
        );
    }
}
