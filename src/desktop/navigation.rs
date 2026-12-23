//! Explicit session navigation. No window titles or continuous tracking.
use super::windows;
use crate::kern::App;
use anyhow::{ensure, Context, Result};
use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Request {
    List,
    Back,
    Next,
}
pub type Id = (u32, u32);
const SUPPORTED: [App; 7] = [
    App::Mousepad,
    App::Firefox,
    App::Thunar,
    App::Mate,
    App::Gedit,
    App::GnomeCalculator,
    App::Galculator,
];

#[derive(Clone, Copy)]
pub struct Entry {
    pub app: App,
    pub id: Id,
    when: Instant,
}
fn entries() -> Result<Vec<Entry>> {
    windows::x11_only()?;
    Ok(SUPPORTED
        .into_iter()
        .filter_map(|app| {
            windows::identity(app, false).ok().map(|id| Entry {
                app,
                id,
                when: Instant::now(),
            })
        })
        .collect())
}
pub fn list() -> Result<String> {
    let names = entries()?
        .into_iter()
        .map(|e| e.app.label().trim_start_matches("open "))
        .collect::<Vec<_>>();
    ensure!(!names.is_empty(), "no unique supported windows");
    Ok(format!("Supported windows · {}", names.join(", ")))
}

#[derive(Default)]
pub struct History(VecDeque<Entry>);
impl History {
    fn record(&mut self, e: Entry) {
        self.0
            .retain(|old| old.id != e.id && old.when.elapsed() < Duration::from_secs(90));
        self.0.push_front(e);
        self.0.truncate(5);
    }
    pub fn observe(&mut self) {
        for app in SUPPORTED {
            if let Ok(id) = windows::focused(app) {
                self.record(Entry {
                    app,
                    id,
                    when: Instant::now(),
                });
                break;
            }
        }
    }
    pub fn target(&mut self, request: Request) -> Result<(Entry, Id)> {
        let open = entries()?;
        let i = open
            .iter()
            .position(|e| windows::focused(e.app).is_ok_and(|id| id == e.id))
            .context("focus a supported window first")?;
        let active = open[i];
        self.record(active);
        ensure!(open.len() > 1, "no other unique supported window");
        let dest = if request == Request::Next {
            open[(i + 1) % open.len()]
        } else {
            let previous = self.0.get(1).context("no recent previous application")?;
            *open
                .iter()
                .find(|e| e.app == previous.app && e.id == previous.id)
                .context("previous window no longer available")?
        };
        Ok((dest, active.id))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn memory_expires_and_deduplicates() {
        let mut h = History::default();
        for id in [1, 2, 3, 4, 5, 6, 4] {
            h.record(Entry {
                app: App::Mousepad,
                id: (id, id),
                when: Instant::now(),
            });
        }
        assert_eq!(h.0.len(), 5);
        assert_eq!(h.0[1].id, (6, 6));
        h.0[1].when -= Duration::from_secs(91);
        h.record(h.0[0]);
        assert_eq!(h.0.len(), 4);
    }
}
