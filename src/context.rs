//! Short-lived, verified references. A reference can only narrow a new permit.
use crate::{
    cancelled,
    desktop::windows,
    kern::{self, Action, App, Decision, Mode},
};
use anyhow::{ensure, Context, Result};
use std::{
    thread,
    time::{Duration, Instant},
};

#[derive(Default)]
pub struct Recent(Option<Window>, crate::desktop::navigation::History);
struct Window {
    app: App,
    id: (u32, u32),
    watch: windows::FocusWatch,
    when: Instant,
}
impl Recent {
    fn take(&mut self) -> Result<Window> {
        let w = self.0.take().context("name the application first")?;
        ensure!(
            w.when.elapsed() < Duration::from_secs(45)
                && !w.watch.lost()
                && windows::focused(w.app)? == w.id,
            "context expired; name the application"
        );
        Ok(w)
    }
    pub fn editor(&mut self) -> Result<(u32, u32)> {
        let w = self.take()?;
        ensure!(
            matches!(w.app, App::Mousepad | App::Editor)
                && windows::focused(App::Mousepad)? == w.id,
            "only Mousepad accepts dictation"
        );
        Ok(w.id)
    }
    pub fn decide(&mut self, text: &str, mode: Mode) -> Result<Decision> {
        if matches!(
            text,
            "computer focus it"
                | "computer maximize it"
                | "computer minimize it"
                | "computer restore it"
        ) {
            let w = self.take()?;
            let name = w.app.label().trim_start_matches("open ");
            let explicit = format!("{} {}", text.trim_end_matches(" it"), name);
            let Decision::Execute(mut permits) = kern::decide(&explicit, mode)? else {
                anyhow::bail!("live window permission required")
            };
            let permit = permits
                .pop()
                .context("missing permission")?
                .for_window(w.app, w.id)?;
            return Ok(Decision::Execute(vec![permit]));
        }
        self.0 = None;
        let mut decision = kern::decide(text, mode)?;
        if let Decision::Execute(actions) = &mut decision {
            if let [only] = actions.as_slice() {
                use crate::desktop::navigation::Request;
                match only.action() {
                    Action::Navigate(r @ (Request::Back | Request::Next)) => {
                        let (dest, from) = self.1.target(r)?;
                        let bound = actions.remove(0).switch(dest, from)?;
                        actions.push(bound);
                    }
                    Action::Open(_) | Action::Window(..) => self.1.observe(),
                    _ => {}
                }
            }
        }
        Ok(decision)
    }
    pub fn remember(&mut self, action: Action) {
        let (Action::Open(app) | Action::Window(_, app)) = action else {
            return;
        };
        if windows::preflight(app).is_err() {
            return;
        }
        for _ in 0..12 {
            if cancelled() {
                break;
            }
            if let Ok(id) = windows::focused(app) {
                if let Ok(watch) = windows::FocusWatch::new(id.0) {
                    self.0 = Some(Window {
                        app,
                        id,
                        watch,
                        when: Instant::now(),
                    });
                }
                break;
            }
            if !matches!(action, Action::Open(_)) {
                break;
            }
            thread::sleep(Duration::from_millis(80));
        }
    }
}
