//! KERN. Only this module can mint a single-use desktop permit.
//! Website and query fields have bounded validated types. No dictated executable.
use crate::desktop::browser::Op;
use crate::desktop::system::Query;
use anyhow::{bail, ensure, Result};

pub use crate::desktop::app_registry::App;
use crate::desktop::navigation::{Id, Request};
use crate::intent;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sound {
    Mute,
    Unmute,
    Louder,
    Quieter,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Media {
    Play,
    Pause,
    Next,
    Previous,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Browser(Op),
    Transfer(crate::desktop::browser::Page),
    Inspect(crate::desktop::controls::View),
    Navigate(Request),
    Open(App),
    NewWindow(App),
    Window(WindowOp, App),
    Apps,
    Volume(Sound),
    Player(Media),
    Status(Query),
    Time,
    Date,
}

impl Action {
    pub fn description(self) -> String {
        match self {
            Self::Window(_, app) | Self::NewWindow(app) => format!(
                "{} · {}",
                self.label(),
                app.label().trim_start_matches("open ")
            ),
            Self::Browser(op) => op.describe(),
            _ => self.label().into(),
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Navigate(Request::List) => "show open applications",
            Self::Navigate(Request::Back) => "switch back",
            Self::Navigate(Request::Next) => "switch to next supported window",
            Self::Inspect(_) => "inspect the focused GTK application",
            Self::Transfer(_) => "review a Firefox excerpt for Mousepad",
            Self::Browser(op) => op.label(),
            Self::Open(a) => a.label(),
            Self::NewWindow(_) => "open a new window",
            Self::Window(op, _) => match op {
                WindowOp::Focus => "focus",
                WindowOp::Minimize => "minimize",
                WindowOp::Maximize => "maximize",
                WindowOp::Restore => "restore",
                WindowOp::List => "list windows",
            },
            Self::Apps => "list available applications",
            Self::Volume(Sound::Mute) => "mute",
            Self::Volume(Sound::Unmute) => "unmute",
            Self::Volume(Sound::Louder) => "increase volume",
            Self::Volume(Sound::Quieter) => "decrease volume",
            Self::Player(Media::Play) => "play music",
            Self::Player(Media::Pause) => "pause music",
            Self::Player(Media::Next) => "next track",
            Self::Player(Media::Previous) => "previous track",
            Self::Status(q) => q.key(),
            Self::Time => "what time is it",
            Self::Date => "what is the date",
        }
    }
}

pub(crate) fn parse_clause(text: &str) -> Result<Action> {
    use Action::*;
    Ok(match text {
        "mute" | "mute sound" | "mute the sound" | "mute audio" => Volume(Sound::Mute),
        "unmute" | "unmute sound" | "unmute audio" | "un mute" => Volume(Sound::Unmute),
        "increase volume" | "volume up" | "turn up the volume" => Volume(Sound::Louder),
        "decrease volume" | "volume down" | "turn down the volume" => Volume(Sound::Quieter),
        "play music" | "resume music" | "resume playback" => Player(Media::Play),
        "pause music" | "pause playback" => Player(Media::Pause),
        "next track" | "next song" => Player(Media::Next),
        "previous track" | "previous song" => Player(Media::Previous),
        "what time is it" | "tell me the time" => Time,
        "what is the date" | "what day is it" => Date,
        "what is my battery percentage" | "is my laptop charging" => Status(Query::Battery),
        "how much memory is available" => Status(Query::Memory),
        "how much disk space is available" => Status(Query::Disk),
        "what is my cpu usage" => Status(Query::Cpu),
        "what is my system uptime" => Status(Query::Uptime),
        "what is the current volume" | "is my audio muted" => Status(Query::Audio),
        "is the internet connected" => Status(Query::Network),
        key if Query::ALL.iter().any(|q| q.key() == key) => Status(query(key)?),
        _ => bail!("unknown command; try 'computer what time is it'"),
    })
}

#[derive(Clone, Copy)]
pub enum Mode {
    Preview,
    Live { apps: bool },
    Web { apps: bool, search: bool },
}

#[derive(Debug)]
pub enum Decision {
    Stop,
    Preview(Vec<Action>),
    Execute(Vec<Permit>),
}

#[derive(Debug)]
pub struct Permit(Action, Option<Binding>);
#[derive(Debug, Clone, Copy)]
pub enum Binding {
    Active(Id),
    Existing(Id),
    Switch { from: Id, to: Id },
}
impl Permit {
    pub fn switch(self, target: crate::desktop::navigation::Entry, from: Id) -> Result<Self> {
        ensure!(
            matches!(self.0, Action::Navigate(Request::Next | Request::Back)),
            "switch permission required"
        );
        Ok(Self(
            Action::Window(WindowOp::Focus, target.app),
            Some(Binding::Switch {
                from,
                to: target.id,
            }),
        ))
    }
    pub fn pin_focus(mut self, app: App, id: Id) -> Result<Self> {
        ensure!(
            self.0 == Action::Window(WindowOp::Focus, app),
            "focus permission required"
        );
        self.1 = Some(Binding::Existing(id));
        Ok(self)
    }
    pub fn for_window(mut self, app: App, id: (u32, u32)) -> Result<Self> {
        ensure!(
            matches!(self.0, Action::Window(_,a) if a==app),
            "wrong context"
        );
        self.1 = Some(Binding::Active(id));
        Ok(self)
    }
}

impl Permit {
    pub fn action(&self) -> Action {
        self.0
    }
    pub fn consume(self) -> Action {
        self.0
    }
}

fn query(key: &str) -> Result<Query> {
    Query::ALL
        .into_iter()
        .find(|q| q.key() == key)
        .ok_or_else(|| anyhow::anyhow!("unknown status query"))
}

pub fn status(key: &str) -> Result<Permit> {
    Ok(Permit(Action::Status(query(key)?), None))
}

pub fn decide(text: &str, mode: Mode) -> Result<Decision> {
    let normalized = intent::normalize(text)?;
    let prefixed = normalized.strip_prefix("computer ");
    let body = intent::polite(prefixed.unwrap_or(&normalized));
    if matches!(body, "stop listening" | "stop reading" | "cancel" | "stop") {
        return Ok(Decision::Stop);
    }
    if !matches!(mode, Mode::Preview) {
        ensure!(prefixed.is_some(), "say 'computer' before the command");
    }
    let actions = intent::plan(body)?;
    match mode {
        Mode::Preview => Ok(Decision::Preview(actions)),
        Mode::Live { apps } | Mode::Web { apps, .. } => {
            for action in &actions {
                if matches!(action, Action::Transfer(_)) {
                    ensure!(
                        matches!(mode, Mode::Web { .. }),
                        "Firefox transfer requires --web"
                    );
                }
                if let Action::Browser(op) = action {
                    ensure!(
                        matches!(mode, Mode::Web { .. }),
                        "browser control disabled; opt in with --web"
                    );
                    ensure!(
                        apps || op.external_app().is_none(),
                        "app launches disabled; opt in with --apps"
                    );
                    ensure!(
                        !matches!(op, Op::Search(_))
                            || matches!(mode, Mode::Web { search: true, .. }),
                        "web search disabled; opt in with --search and confirm in Firefox"
                    );
                }
            }
            ensure!(
                apps || !actions.iter().any(|a| matches!(
                    a,
                    Action::Open(_)
                        | Action::NewWindow(_)
                        | Action::Window(..)
                        | Action::Navigate(_)
                        | Action::Inspect(_)
                )),
                "app launches disabled; opt in with --apps"
            );
            Ok(Decision::Execute(
                actions
                    .into_iter()
                    .map(|action| Permit(action, None))
                    .collect(),
            ))
        }
    }
}

// Typed terminal controls. No arbitrary transcript or query execution.
pub fn browser_cli(args: &[String]) -> Result<Permit> {
    ensure!(
        args.len() >= 3 && args[0] == "--apply" && args[1] == "--web",
        "expected browser --apply --web OP"
    );
    let page = || crate::desktop::browser::Page::cli(&args[2], &args[3..]).map(Op::Page);
    let op = match args[2].as_str() {
        _ if args.len() != 3 => page()?,
        "new" => Op::NewTab,
        "next" => Op::Next,
        "previous" => Op::Previous,
        "back" => Op::Back,
        "forward" => Op::Forward,
        "reload" => Op::Reload,
        "zoom-in" => Op::ZoomIn,
        "zoom-out" => Op::ZoomOut,
        "zoom-reset" => Op::ZoomReset,
        "down" => Op::Scroll(1),
        "up" => Op::Scroll(-1),
        _ => page()?,
    };
    Ok(Permit(Action::Browser(op), None))
}

// Semantic actions are never issued from a transcript. Each click is a
// separate, non-cloneable capability for one transition in the fixed plan.
pub struct Click(&'static str, &'static str, &'static str);
impl Click {
    pub fn consume(self) -> (&'static str, &'static str, &'static str) {
        (self.0, self.1, self.2)
    }
}
pub struct CalculatorPermit(Vec<Click>);
impl CalculatorPermit {
    pub fn consume(self) -> Vec<Click> {
        self.0
    }
}
pub fn calculator(command: &str, args: &[String]) -> Result<CalculatorPermit> {
    match command {
        "inspect" if args == ["--app", "calculator"] => Ok(CalculatorPermit(vec![])),
        "calculate" if args == ["--apps", "--apply", "--confirm-two-plus-two"] => {
            Ok(CalculatorPermit(vec![
                Click("2", "", "2"),
                Click("add", "2", "2+"),
                Click("2", "2+", "2+2"),
                Click("result", "2+2", "4"),
            ]))
        }
        _ => {
            bail!("use inspect --app calculator or calculate --apps --apply --confirm-two-plus-two")
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindowOp {
    List,
    Focus,
    Maximize,
    Restore,
    Minimize,
}
pub struct WindowPermit(WindowOp, &'static str, Option<Binding>);
impl Permit {
    pub fn into_window(self) -> Result<WindowPermit> {
        let Action::Window(op, app) = self.0 else {
            bail!("window permission required")
        };
        let path = crate::desktop::windows::executable(app)?;
        Ok(WindowPermit(op, path, self.1))
    }
}
impl WindowPermit {
    pub fn consume(self) -> (WindowOp, &'static str, Option<Binding>) {
        (self.0, self.1, self.2)
    }
}
pub fn window(args: &[String]) -> Result<WindowPermit> {
    use WindowOp::*;
    ensure!(
        args.len() >= 3 && args[1] == "--app",
        "expected --app calculator or --app mousepad"
    );
    let path = match args[2].as_str() {
        "calculator" => "/usr/bin/mate-calc",
        "mousepad" => "/usr/bin/mousepad",
        _ => bail!("unsupported application"),
    };
    if args.len() == 3 && args[0] == "list" {
        return Ok(WindowPermit(List, path, None));
    }
    ensure!(
        args[3..] == ["--apps", "--apply"],
        "window actions require --apps --apply"
    );
    let op = match args[0].as_str() {
        "focus" => Focus,
        "maximize" => Maximize,
        "restore" => Restore,
        "minimize" => Minimize,
        _ => bail!("unsupported window action"),
    };
    Ok(WindowPermit(op, path, None))
}

// Text never becomes an Action or an executable argument.
pub struct TextGrant(());
pub struct TextPermit<'a>(&'a str, &'a str);
pub fn text_grant(app: &str, apply: bool) -> Result<TextGrant> {
    ensure!(
        apply && app == "mousepad",
        "writing requires --apply and explicit Mousepad permission"
    );
    Ok(TextGrant(()))
}
impl TextGrant {
    pub fn edit<'a>(&self, old: &'a str, new: &'a str) -> Result<TextPermit<'a>> {
        ensure!(!crate::cancelled(), "cancelled");
        ensure!(
            new.len() <= 8192 && !new.chars().any(|c| c.is_control() && c != '\n'),
            "invalid or oversized dictation"
        );
        Ok(TextPermit(old, new))
    }
}
impl<'a> TextPermit<'a> {
    pub fn consume(self) -> (&'a str, &'a str) {
        (self.0, self.1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const LIVE: Mode = Mode::Live { apps: false };
    #[test]
    fn files_aliases_cannot_switch_applications() {
        for text in [
            "computer open gnome files",
            "computer open files",
            "computer open nautilus",
        ] {
            assert!(decide(text, LIVE).is_err());
            let Decision::Execute(p) = decide(text, Mode::Live { apps: true }).unwrap() else {
                panic!()
            };
            assert_eq!(p.len(), 1);
            assert_eq!(p[0].action(), Action::Open(App::Files));
        }
    }

    #[test]
    fn only_fixed_pair_is_permitted() {
        let pair = "computer open firefox and calculator";
        assert!(decide(pair, LIVE).is_err());
        let mode = Mode::Live { apps: true };
        assert!(matches!(decide(pair,mode),Ok(Decision::Execute(p)) if p.len()==2));
        for invalid in [
            "open firefox and calculator",
            "computer open firefox and terminal",
            "computer open foo",
            "computer open firefox and calculator and mute",
            "computer open firefox and open calculator",
        ] {
            assert!(decide(invalid, mode).is_err());
        }
        for a in crate::mantle::APPS {
            assert!(
                matches!(decide(Action::Open(a).label(),Mode::Preview),Ok(Decision::Preview(p)) if p==[Action::Open(a)])
            );
        }
    }

    #[test]
    fn refuse_whole_unsafe_plans() {
        for text in [
            "",
            "mute",
            "computer",
            "computer mute; reboot",
            "computer $(id)",
            "computer do not mute",
            "computer mute and delete file",
            "computer open terminal and run id",
            "computer open firefox https://example.org",
            "computer mute and unmute",
            "computer mute and stop",
            "computer mute and pause music and what time is it",
            "computer mute\n",
            "computer müte",
            "computer open calculator and open files",
            "computer computer mute",
        ] {
            assert!(decide(text, Mode::Live { apps: true }).is_err(), "{text:?}");
        }
        assert!(decide("computer pause music and open terminal", LIVE).is_err());
    }

    #[test]
    fn preview_never_mints_permits() {
        for text in [
            "mute",
            "computer open terminal",
            "computer volume up and pause music",
        ] {
            assert!(matches!(
                decide(text, Mode::Preview),
                Ok(Decision::Preview(_))
            ));
        }
    }

    #[test]
    fn stop_without_activation() {
        for text in [
            "stop",
            "STOP listening",
            "cancel",
            "computer stop listening",
        ] {
            assert!(matches!(decide(text, LIVE), Ok(Decision::Stop)));
        }
    }

    #[test]
    fn preserves_order_and_fixed_targets() {
        let Decision::Execute(p) = decide(
            "COMPUTER  open Fire Fox and mute",
            Mode::Live { apps: true },
        )
        .unwrap() else {
            panic!()
        };
        assert_eq!(
            p.into_iter().map(Permit::consume).collect::<Vec<_>>(),
            [Action::Open(App::Firefox), Action::Volume(Sound::Mute)]
        );
    }

    #[test]
    fn canonical_commands_round_trip() {
        use Action::*;
        for action in [
            Open(App::Calculator),
            Open(App::Terminal),
            Open(App::Editor),
            Open(App::Firefox),
            Open(App::Files),
            Volume(Sound::Mute),
            Volume(Sound::Unmute),
            Volume(Sound::Louder),
            Volume(Sound::Quieter),
            Player(Media::Play),
            Player(Media::Pause),
            Player(Media::Next),
            Player(Media::Previous),
            Status(Query::Memory),
            Time,
            Date,
        ] {
            let Decision::Preview(plan) = decide(action.label(), Mode::Preview).unwrap() else {
                panic!()
            };
            assert_eq!(plan, [action]);
        }
    }
}
