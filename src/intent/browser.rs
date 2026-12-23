use crate::{
    desktop::browser::{site, Op, Page, Text},
    kern::App,
};
use anyhow::{bail, ensure, Context, Result};

fn number(word: &str) -> Result<u8> {
    let n = match word {
        "one" | "first" => 1,
        "two" | "second" => 2,
        "three" | "third" => 3,
        "four" | "fourth" => 4,
        "five" | "fifth" => 5,
        "six" | "sixth" => 6,
        "seven" | "seventh" => 7,
        "eight" | "eighth" => 8,
        "nine" | "ninth" => 9,
        "ten" | "tenth" => 10,
        _ => word
            .parse::<u8>()
            .context("specify a tab from one to ten")?,
    };
    ensure!((1..=10).contains(&n), "expected one to ten");
    Ok(n)
}

fn selection(s: &str) -> Result<u8> {
    const WORDS: [&str; 20] = [
        "one",
        "two",
        "three",
        "four",
        "five",
        "six",
        "seven",
        "eight",
        "nine",
        "ten",
        "eleven",
        "twelve",
        "thirteen",
        "fourteen",
        "fifteen",
        "sixteen",
        "seventeen",
        "eighteen",
        "nineteen",
        "twenty",
    ];
    let n = WORDS
        .iter()
        .position(|w| *w == s)
        .map(|i| i as u8 + 1)
        .or_else(|| s.parse::<u8>().ok())
        .filter(|n| (1..=20).contains(n))
        .context("say a number from one to twenty")?;
    Ok(n)
}

fn named(s: &str) -> Result<Option<Page>> {
    if let Some(name) = s.strip_prefix("follow ") {
        let name = strip_the(name);
        return Ok(Some(Page::Follow(Text::terms(
            name.strip_suffix(" link").unwrap_or(name),
        )?)));
    }
    if let Some(name) = s
        .strip_prefix("open ")
        .and_then(|v| v.strip_suffix(" link"))
    {
        return Ok(Some(Page::Follow(Text::terms(strip_the(name))?)));
    }
    if let Some(name) = s
        .strip_prefix("go to ")
        .and_then(|v| v.strip_suffix(" section"))
    {
        return Ok(Some(Page::Section(Text::terms(strip_the(name))?)));
    }
    if let Some(name) = s.strip_prefix("scroll to ") {
        return Ok(Some(Page::Locate(Text::terms(strip_the(name))?)));
    }
    // Reserve bare open, application names and website aliases for existing intents.
    if let Some(name) = s.strip_prefix("open the ") {
        if App::from_name(name).is_none()
            && !name.starts_with("new ")
            && !name.starts_with("site ")
            && !name.contains(" in ")
            && site(name, App::Firefox)?.is_none()
        {
            return Ok(Some(Page::Follow(Text::terms(name)?)));
        }
    }
    Ok(None)
}

fn strip_the(name: &str) -> &str {
    name.strip_prefix("the ").unwrap_or(name)
}

fn page(s: &str) -> Result<Option<Page>> {
    Ok(Some(match s {
        "next heading" | "go to the next heading" => Page::NextHeading,
        "previous heading" | "go to the previous heading" => Page::PreviousHeading,
        "return to previous reading position" | "return to the previous reading position" => {
            Page::ReturnPosition
        }
        "read the selected text" | "read selected text" => Page::Selection,
        "read this paragraph" => Page::Paragraph,
        "read the page title" | "read page title" => Page::Title,
        "read the headings" | "read headings" => Page::Headings,
        "what can i click" | "show controls" => Page::Controls,
        "show links" | "show available links" => Page::Links,
        "show headings" | "show page headings" => Page::Headings,
        "show navigation options" => Page::Navigation,
        "what page am i on" | "show page title" | "what domain am i on" => Page::Identity,
        "show numbers" | "refresh numbers" | "show clickable elements" => Page::Numbers,
        "hide numbers" | "remove numbers" => Page::Hide,
        _ => {
            if let Some(n) = s
                .strip_prefix("open number ")
                .or_else(|| s.strip_prefix("click number "))
            {
                Page::Select(selection(n)?)
            } else {
                return Ok(None);
            }
        }
    }))
}

pub(super) fn parse(s: &str) -> Result<Option<Op>> {
    use Op::*;
    let explicit = s
        .strip_prefix("in firefox ")
        .or_else(|| s.strip_prefix("in my browser "))
        .or_else(|| s.strip_suffix(" in firefox"));
    let s = explicit.unwrap_or(s);
    if explicit.is_some()
        && [" in chrome", " in chromium", " in brave", " in firefox"]
            .iter()
            .any(|suffix| s.ends_with(suffix))
    {
        bail!("name just one browser")
    }
    if let Some(p) = page(s)? {
        return Ok(Some(Op::Page(p)));
    }
    let fixed = match s {
        "new tab" | "open new tab" | "open a new tab" | "create a new tab" => NewTab,
        "go back" | "take me back" | "back" | "go to the previous page" => Back,
        "go forward" | "take me forward" | "forward" => Forward,
        "reload" | "refresh" | "refresh the page" | "reload this page" | "reload the page" => {
            Reload
        }
        "scroll to the top" | "go to the top" | "jump to top" | "jump to the top" => Top,
        "scroll to the bottom" | "go to the bottom" | "jump to bottom" | "jump to the bottom" => {
            Bottom
        }
        "zoom in" => ZoomIn,
        "zoom out" => ZoomOut,
        "reset zoom" | "zoom reset" => ZoomReset,
        "close tab" | "close this tab" | "close the tab" | "close the current tab" => Close,
        "reopen closed tab" | "reopen the last tab" | "reopen the last closed tab" => {
            bail!("use Firefox Reopen Closed Tab manually")
        }
        _ => return variable(s),
    };
    Ok(Some(fixed))
}

fn variable(s: &str) -> Result<Option<Op>> {
    use Op::*;
    if let Some(q) = s
        .strip_prefix("search the web for ")
        .or_else(|| s.strip_prefix("search online for "))
    {
        return Ok(Some(Search(Text::terms(q)?)));
    }
    if let Some(q) = s.strip_prefix("find ") {
        let q = q.strip_prefix("the word ").unwrap_or(q);
        let q = q
            .strip_suffix(" on this page")
            .or_else(|| q.strip_suffix(" on the page"))
            .unwrap_or(q);
        return Ok(Some(Find(Text::terms(q)?)));
    }
    if let Some(p) = named(s)? {
        return Ok(Some(Op::Page(p)));
    }
    for (dir, sign) in [("down", 1), ("up", -1)] {
        if s == format!("page {dir}") {
            return Ok(Some(Scroll(sign * 2)));
        }
        if let Some(rest) = s.strip_prefix(&format!("scroll {dir}")) {
            let units = match rest {
                "" | " a bit" | " a little" => 1,
                " a page" | " one page" => 2,
                _ => {
                    let n = number(
                        rest.strip_prefix(' ')
                            .and_then(|s| s.strip_suffix(" pages"))
                            .context("scroll one to five pages")?,
                    )?;
                    ensure!(n <= 5, "scroll one to five pages");
                    n as i8 + 1
                }
            };
            return Ok(Some(Scroll(sign * units)));
        }
    }
    if let Some(name) = s
        .strip_prefix("open ")
        .and_then(|n| n.strip_suffix(" in a new tab"))
    {
        return site(name, App::Firefox);
    }
    let target = s
        .strip_prefix("switch to ")
        .or_else(|| s.strip_prefix("go to "))
        .unwrap_or(s);
    let target = target.strip_prefix("the ").unwrap_or(target);
    if let Some(n) = target
        .strip_suffix(" tab")
        .or_else(|| target.strip_prefix("tab number "))
        .or_else(|| target.strip_prefix("tab "))
    {
        return Ok(Some(match n {
            "next" => Next,
            "previous" | "prior" => Previous,
            _ => Tab(number(n)?),
        }));
    }
    for verb in ["open ", "go to ", "visit ", "navigate to ", "take me to "] {
        if let Some(name) = s.strip_prefix(verb) {
            let (name, app) = ["chromium", "chrome", "brave"]
                .into_iter()
                .find_map(|app| {
                    name.strip_suffix(&format!(" in {app}"))
                        .map(|n| (n, App::from_name(app).unwrap()))
                })
                .unwrap_or((name, App::Firefox));
            let name = name.strip_suffix(" in a new tab").unwrap_or(name);
            return site(name, app);
        }
    }
    if matches!(s, "switch tab" | "switch tabs" | "go to a tab" | "scroll") {
        bail!("specify a tab number or scroll direction")
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kern::{decide, Action, Decision, Mode};

    const WEB: Mode = Mode::Web {
        apps: false,
        search: false,
    };
    const ALL: Mode = Mode::Web {
        apps: true,
        search: true,
    };

    #[test]
    fn browser_phrases() {
        use Op::*;
        for (s, op) in [
            ("go to the previous tab", Previous),
            ("take me back", Back),
            ("scroll down a bit", Scroll(1)),
            ("scroll down two pages", Scroll(3)),
            ("switch to the second tab", Tab(2)),
            ("in firefox go to tab number 10", Tab(10)),
            (
                "open youtube in a new tab",
                site("youtube", App::Firefox).unwrap().unwrap(),
            ),
            (
                "find the word installation on this page",
                Find(Text::terms("installation").unwrap()),
            ),
            (
                "search the web for rust programming tutorials",
                Search(Text::terms("rust programming tutorials").unwrap()),
            ),
        ] {
            assert!(
                matches!(decide(&format!("Computer, {s}."),Mode::Preview),Ok(Decision::Preview(p)) if p==[Action::Browser(op)]),
                "{s}"
            );
        }
    }

    #[test]
    fn browser_permissions_and_ambiguity() {
        for s in [
            "go back",
            "computer don't go back",
            "computer go forward if ready",
            "computer open youtube in chrome in firefox",
            "computer in firefox open github in chrome",
            "computer open https://example.com",
            "computer visit javascript:foo",
            "computer open github silently",
            "computer scroll up six pages",
            "computer switch to tab zero",
            "computer switch to tab 11",
            "computer open github and close tab",
            "computer open firefox and search online for secrets",
            "computer switch to kate and open a new tab",
        ] {
            assert!(decide(s, ALL).is_err(), "{s}");
        }
        for s in [
            "computer open github",
            "computer take me back",
            "computer close tab",
        ] {
            assert!(decide(s, Mode::Live { apps: true }).is_err());
            assert!(matches!(decide(s, WEB), Ok(Decision::Execute(_))));
        }
        for s in [
            "computer search the web for rust",
            "computer open github in chromium",
            "computer open firefox and go to github",
            "computer switch to firefox and open a new tab",
        ] {
            assert!(decide(s, WEB).is_err());
            assert!(matches!(decide(s, ALL), Ok(Decision::Execute(_))));
        }
        assert!(Op::Close.confirmation());
        assert!(Op::Search(Text::terms("rust").unwrap()).confirmation());
        assert!(matches!(decide("cancel", ALL), Ok(Decision::Stop)));
    }

    #[test]
    fn preview_sample() {
        use std::{hint::black_box, time::Instant};
        let samples = [
            "computer could you open firefox for me",
            "computer switch to the second tab",
            "computer open firefox and go to github",
            "computer scroll down two pages",
        ];
        let start = Instant::now();
        for i in 0..4000 {
            black_box(decide(black_box(samples[i % 4]), Mode::Preview).unwrap());
        }
        eprintln!("mean preview time {:?}", start.elapsed() / 4000);
    }
}
