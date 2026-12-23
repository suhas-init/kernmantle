use crate::{
    desktop::browser::{site, Op, Text},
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

pub(super) fn parse(s: &str) -> Result<Option<Op>> {
    use Op::*;
    let s = s
        .strip_prefix("in firefox ")
        .or_else(|| s.strip_prefix("in my browser "))
        .or_else(|| s.strip_suffix(" in firefox"))
        .unwrap_or(s);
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
