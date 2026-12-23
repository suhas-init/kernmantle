//! Desktop Entry 1.5 inventory. Neither ID nor Name participates in authorization.
use crate::{kern::Action, mantle};
use serde_json::json;
use std::{
    collections::{BTreeMap, BTreeSet},
    env, fs,
    io::Read,
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
};

fn roots() -> Vec<PathBuf> {
    let home = env::var_os("HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute());
    let user = env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| home.map(|p| p.join(".local/share")));
    let mut dirs: Vec<_> = user.iter().cloned().collect();
    let system = env::var_os("XDG_DATA_DIRS")
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "/usr/local/share:/usr/share".into());
    dirs.extend(
        env::split_paths(&system)
            .filter(|p| p.is_absolute())
            .take(32),
    );
    if let Some(user) = user {
        dirs.push(user.join("flatpak/exports/share"));
    }
    dirs.extend([
        "/var/lib/flatpak/exports/share".into(),
        "/var/lib/snapd/desktop".into(),
    ]);
    dirs.into_iter().map(|p| p.join("applications")).collect()
}

fn entry(text: &str, locale: &str) -> Option<String> {
    let mut lines = text
        .lines()
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.starts_with('#'));
    if lines.next()? != "[Desktop Entry]" {
        return None;
    }
    let mut keys = BTreeMap::new();
    for line in lines.take_while(|l| !l.starts_with('[')) {
        let (key, value) = line.split_once('=')?;
        if keys.insert(key.trim(), value.trim()).is_some() {
            return None;
        }
    }
    let get = |k: &str| keys.get(k).copied().unwrap_or("");
    if get("Type") != "Application"
        || get("Name").is_empty()
        || ["Hidden", "NoDisplay"]
            .iter()
            .any(|k| !matches!(get(k), "" | "false"))
        || (get("Exec").is_empty() && get("DBusActivatable") != "true")
    {
        return None;
    }
    let lang = locale.split('_').next()?;
    let name = [
        format!("Name[{locale}]"),
        format!("Name[{lang}]"),
        "Name".into(),
    ]
    .iter()
    .find_map(|k| keys.get(k.as_str()).copied())?;
    (!name.is_empty()
        && name.len() <= 256
        && !name
            .chars()
            .any(|c| c.is_control() || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')))
    .then(|| name.replace("\\s", " "))
}

fn read(path: &Path, locale: &str) -> Option<String> {
    let file = fs::OpenOptions::new()
        .read(true)
        .custom_flags(rustix::fs::OFlags::NONBLOCK.bits() as i32)
        .open(path)
        .ok()?;
    if !file.metadata().ok()?.is_file() {
        return None;
    }
    let mut data = String::new();
    file.take(65537).read_to_string(&mut data).ok()?;
    if data.len() > 65536 {
        return None;
    }
    entry(&data, locale)
}

fn scan(dirs: Vec<PathBuf>, locale: &str) -> BTreeMap<String, String> {
    let mut result = BTreeMap::new();
    let mut seen = BTreeSet::new();
    let mut budget = 4096;
    for root in dirs {
        let mut queue = vec![(root.clone(), 0)];
        let mut files = BTreeMap::new();
        while let Some((dir, depth)) = queue.pop() {
            let Ok(entries) = fs::read_dir(dir) else {
                continue;
            };
            for f in entries.flatten() {
                if budget == 0 {
                    return BTreeMap::new();
                }
                budget -= 1;
                let p = f.path();
                if depth < 3 && f.file_type().is_ok_and(|t| t.is_dir()) {
                    queue.push((p, depth + 1));
                    continue;
                }
                let Some(id) = p.strip_prefix(&root).ok().and_then(Path::to_str) else {
                    continue;
                };
                if id.ends_with(".desktop")
                    && id.len() <= 256
                    && id
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"/._-+".contains(&b))
                {
                    files
                        .entry(id.replace('/', "-"))
                        .and_modify(|v| *v = None)
                        .or_insert(Some(p));
                }
            }
        }
        for (id, file) in files {
            if seen.insert(id.clone()) {
                if let Some(name) = file.and_then(|p| read(&p, locale)) {
                    result.insert(id, name);
                }
            }
        }
    }
    result
}

pub fn list(machine: bool) {
    let locale = ["LC_ALL", "LC_MESSAGES", "LANG"]
        .iter()
        .find_map(|k| env::var(k).ok().filter(|s| !s.is_empty()))
        .unwrap_or_default();
    let entries = scan(roots(), locale.split('.').next().unwrap_or(""));
    let approved: Vec<_> = mantle::APPS
        .iter()
        .copied()
        .filter(|a| mantle::app_path(*a).is_some())
        .map(|a| Action::Open(a).label())
        .collect();
    if machine {
        println!("{}", json!({"approved":approved,"entries":entries}));
    } else {
        println!(
            "Installed fixed launch targets (--apps)\n{}",
            approved.join(", ")
        );
        println!("Desktop entries (untrusted inventory)");
        for (id, name) in entries {
            println!("{id}\t{name}")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kern::{decide, App, Mode};
    use std::{hint::black_box, time::Instant};

    #[test]
    fn measure_local_resolution() {
        let n = 10000;
        let start = Instant::now();
        for _ in 0..n {
            black_box(
                decide(
                    black_box("computer open firefox and mute"),
                    Mode::Live { apps: true },
                )
                .unwrap(),
            );
        }
        let parse = start.elapsed() / n;
        let start = Instant::now();
        for _ in 0..n {
            black_box(mantle::app_path(black_box(App::Firefox)));
        }
        let resolution = start.elapsed() / n;
        eprintln!("mean parse {parse:?}, mean fixed lookup {resolution:?}");
        assert!(decide("computer open unknown", Mode::Live { apps: true }).is_err());
    }
}

pub fn available() -> String {
    let names = mantle::APPS
        .into_iter()
        .filter(|a| mantle::app_path(*a).is_some())
        .map(|a| a.label().trim_start_matches("open "))
        .collect::<Vec<_>>();
    if names.is_empty() {
        "No approved applications installed.".into()
    } else {
        format!("Approved applications · {}", names.join(", "))
    }
}
