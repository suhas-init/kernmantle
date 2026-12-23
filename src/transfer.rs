//! One authorized Firefox excerpt, one explicit review, at most one append.
//! No parsing, speaking, logging, clipboard or keyboard path for page data.
use crate::{
    cancelled,
    desktop::{
        browser::{self, Page},
        text::Reservation,
    },
    kern::{self, Action, Decision, Mode, Permit, TextGrant},
    mantle,
};
use anyhow::{ensure, Context, Result};
use std::{
    io::Write,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

pub fn source(body: &str) -> Option<Page> {
    Some(match body {
        "take this paragraph into my notes"
        | "put this paragraph in my text editor"
        | "add this paragraph to my notes" => Page::Paragraph,
        "copy the selected text to mousepad"
        | "copy the selected text to mouse pad"
        | "add this to my notes"
        | "add the selected text to my notes" => Page::Selection,
        "add the page title to my notes" | "add this page title to my notes" => Page::Title,
        _ => return None,
    })
}

fn review(text: &str, write: bool, end: Instant) -> Result<bool> {
    let mut child = mantle::Managed(
        Command::new("/usr/bin/python3")
            .args([
                "-I",
                "-c",
                include_str!("ui/transfer.py"),
                if write { "write" } else { "preview" },
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?,
    );
    child
        .0
        .stdin
        .take()
        .context("missing review pipe")?
        .write_all(text.as_bytes())?;
    loop {
        ensure!(
            !cancelled() && Instant::now() < end,
            "review cancelled or expired"
        );
        if let Some(status) = child.0.try_wait()? {
            ensure!(
                matches!(status.code(), Some(0 | 2)),
                "GTK review unavailable"
            );
            return Ok(write && status.success());
        }
        thread::sleep(Duration::from_millis(60));
    }
}

pub fn run(permit: Permit, grant: Option<&TextGrant>) -> Result<String> {
    let Action::Transfer(page) = permit.consume() else {
        anyhow::bail!("transfer permission required")
    };
    ensure!(!cancelled(), "cancelled");
    let target = grant.and_then(|g| Reservation::reserve(g).ok().map(|r| (g, r)));
    let excerpt = browser::extract(page, None)
        .context("focus Firefox and grant access to one eligible excerpt")?;
    let end = Instant::now() + Duration::from_secs(35);
    if !review(&excerpt.text, target.is_some(), end)? {
        return Ok("Review closed. Nothing written.".into());
    }
    let (grant, slot) = target.context("preview only")?;
    eprintln!("Focus the authorized Mousepad document within eight seconds.");
    let until = end.min(Instant::now() + Duration::from_secs(8));
    while !slot.focused() {
        ensure!(
            !cancelled() && Instant::now() < until,
            "Mousepad handoff expired"
        );
        thread::sleep(Duration::from_millis(100));
    }
    let mut editor = slot.bind(grant)?;
    ensure!(
        browser::extract(page, Some(&excerpt))? == excerpt,
        "Firefox source changed"
    );
    ensure!(
        !cancelled() && Instant::now() < until,
        "cancelled or expired"
    );
    mantle::edit(&mut editor, grant.edit("", &excerpt.text)?)?;
    Ok("Verified literal insertion in Mousepad.".into())
}

pub fn cli(args: &[String]) -> Result<()> {
    let (text, flags) = args.split_last().context("specify a transfer request")?;
    ensure!(
        flags
            .iter()
            .all(|s| matches!(s.as_str(), "--apply" | "--web" | "--write")),
        "invalid transfer flag"
    );
    let has = |s: &str| flags.iter().any(|a| a == s);
    ensure!(
        has("--apply") && has("--web"),
        "transfer requires --apply --web"
    );
    let Decision::Execute(mut plan) = kern::decide(
        text,
        Mode::Web {
            apps: false,
            search: false,
        },
    )?
    else {
        anyhow::bail!("expected a transfer")
    };
    ensure!(
        plan.len() == 1 && matches!(plan[0].action(), Action::Transfer(_)),
        "expected a transfer"
    );
    let grant = has("--write")
        .then(|| kern::text_grant("mousepad", true))
        .transpose()?;
    ctrlc::set_handler(|| crate::STOP.store(true, std::sync::atomic::Ordering::SeqCst))?;
    eprintln!("Focus the granted Firefox page now.");
    thread::sleep(Duration::from_secs(3));
    println!("{}", run(plan.remove(0), grant.as_ref())?);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn distinct_permissions() {
        let req = "computer take this paragraph into my notes";
        assert!(kern::decide(req, Mode::Live { apps: true }).is_err());
        assert!(
            matches!(kern::decide(req,Mode::Preview),Ok(Decision::Preview(actions)) if actions==[Action::Transfer(Page::Paragraph)])
        );
        assert!(kern::decide("computer add this to my notes and mute", Mode::Preview).is_err());
        assert!(cli(&["--web".into(), req.into()]).is_err());
    }
}
