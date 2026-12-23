//! Deliberately small HTTPS subset. No credentials, ports, query, fragments,
//! encoded delimiters, special schemes or user-controlled command options.
use super::Text;
use anyhow::{ensure, Context, Result};
use std::{env, io::Read, os::unix::fs::OpenOptionsExt, path::PathBuf};

const SITES: &[(&str, &str)] = &[
    ("github", "https://github.com/"),
    ("git hub", "https://github.com/"),
    ("gitlab", "https://gitlab.com/"),
    ("git lab", "https://gitlab.com/"),
    ("youtube", "https://www.youtube.com/"),
    ("you tube", "https://www.youtube.com/"),
    ("wikipedia", "https://www.wikipedia.org/"),
    ("stack overflow", "https://stackoverflow.com/"),
    ("reddit", "https://www.reddit.com/"),
    ("gmail", "https://mail.google.com/"),
    ("google", "https://www.google.com/"),
    ("duckduckgo", "https://duckduckgo.com/"),
    ("duck duck go", "https://duckduckgo.com/"),
    ("debian documentation", "https://www.debian.org/doc/"),
    ("rust documentation", "https://doc.rust-lang.org/"),
    ("crates io", "https://crates.io/"),
];

fn validate(url: &str) -> Result<Text> {
    let rest = url
        .strip_prefix("https://")
        .context("expected HTTPS site")?;
    let (host, path) = rest.split_once('/').unwrap_or((rest, ""));
    ensure!(
        host.contains('.')
            && host.split('.').all(|s| !s.is_empty()
                && s.len() <= 63
                && !s.starts_with('-')
                && !s.ends_with('-')
                && s.bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-'))
            && host
                .rsplit('.')
                .next()
                .is_some_and(|s| s.len() > 1 && s.bytes().all(|b| b.is_ascii_lowercase())),
        "invalid website host"
    );
    ensure!(
        path.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"/._~-".contains(&b))
            && !path.split('/').any(|s| matches!(s, "." | "..")),
        "invalid website path"
    );
    Text::new(url)
}

pub(super) fn lookup(name: &str) -> Result<Option<Text>> {
    if let Some((_, url)) = SITES.iter().find(|(alias, _)| *alias == name) {
        return validate(url).map(Some);
    }
    // A distinct namespace keeps a configuration entry from shadowing an
    // application, a modifier or a built-in command.
    let Some(alias) = name.strip_prefix("site ") else {
        return Ok(None);
    };
    ensure!(
        alias
            .split(' ')
            .all(|w| !w.is_empty() && w.bytes().all(|b| b.is_ascii_lowercase())),
        "invalid site name"
    );
    let root = env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| env::var_os("HOME").map(|p| PathBuf::from(p).join(".config")))
        .context("no user configuration directory")?;
    ensure!(root.is_absolute(), "invalid configuration directory");
    let file = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags((rustix::fs::OFlags::NOFOLLOW | rustix::fs::OFlags::NONBLOCK).bits() as i32)
        .open(root.join("kernmantle/sites.json"))
        .context("missing approved site list")?;
    ensure!(file.metadata()?.is_file(), "expected site list file");
    let mut buf = Vec::new();
    file.take(16385).read_to_end(&mut buf)?;
    ensure!(buf.len() <= 16384, "site list too large");
    let map: std::collections::BTreeMap<String, String> = serde_json::from_slice(&buf)?;
    validate(map.get(alias).context("unknown approved site")?).map(Some)
}

#[test]
fn strict_https() {
    for (_, url) in SITES {
        validate(url).unwrap();
    }
    for url in [
        "file:///etc/passwd",
        "javascript:alert(1)",
        "data:,x",
        "http://example.org",
        "https://user@example.org",
        "https://example.org\\evil",
        "https://foo..org",
        "https://foo.org/%0a",
        "https://foo.org/?x",
        "https://foo.org/../a",
        "https://127.0.0.1",
        "https://a.org:21",
    ] {
        assert!(validate(url).is_err(), "{url}");
    }
}
