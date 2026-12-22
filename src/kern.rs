//! KERN. Only this module can mint a single-use desktop permit.
//! No action contains free text, an executable path, a URL or arbitrary arguments.
use crate::desktop::system::Query;
use anyhow::{bail, ensure, Result};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum App {
    Firefox,
    Calculator,
    Terminal,
    Files,
    Editor,
    Chromium,
    FileManager,
    Dolphin,
    Thunar,
    Code,
    Codium,
    Office,
    Vlc,
    Settings,
    Calendar,
    Monitor,
    Mate,
}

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
    Open(App),
    Volume(Sound),
    Player(Media),
    Status(Query),
    Time,
    Date,
}

impl Action {
    pub fn label(self) -> &'static str {
        match self {
            Self::Open(App::Firefox) => "open Firefox",
            Self::Open(App::Calculator) => "open calculator",
            Self::Open(App::Terminal) => "open terminal",
            Self::Open(App::Files) => "open files",
            Self::Open(App::Chromium) => "open chromium",
            Self::Open(App::FileManager) => "open file manager",
            Self::Open(App::Dolphin) => "open dolphin",
            Self::Open(App::Thunar) => "open thunar",
            Self::Open(App::Code) => "open visual studio code",
            Self::Open(App::Codium) => "open vscodium",
            Self::Open(App::Office) => "open libreoffice",
            Self::Open(App::Vlc) => "open vlc",
            Self::Open(App::Settings) => "open settings",
            Self::Open(App::Calendar) => "open calendar",
            Self::Open(App::Monitor) => "open system monitor",
            Self::Open(App::Mate) => "open mate calculator",
            Self::Open(App::Editor) => "open text editor",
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

fn parse_clause(text: &str) -> Result<Action> {
    use Action::*;
    Ok(match text {
        "open firefox" | "open fire fox" | "open browser" => Open(App::Firefox),
        "open calculator" | "open the calculator" => Open(App::Calculator),
        "open terminal" | "open the terminal" => Open(App::Terminal),
        "open chromium" => Open(App::Chromium),
        "open dolphin" => Open(App::Dolphin),
        "open thunar" => Open(App::Thunar),
        "open visual studio code" => Open(App::Code),
        "open vscodium" => Open(App::Codium),
        "open libreoffice" => Open(App::Office),
        "open vlc" => Open(App::Vlc),
        "open settings" => Open(App::Settings),
        "open calendar" => Open(App::Calendar),
        "open system monitor" => Open(App::Monitor),
        "open mate calculator" => Open(App::Mate),
        "open vs code" => Open(App::Code),
        // Speech can drop “GNOME”. Both forms must have identical authority.
        "open files" | "open gnome files" | "open nautilus" => Open(App::Files),
        "open file manager" => Open(App::FileManager),
        "open text editor" | "open the text editor" => Open(App::Editor),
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
}

#[derive(Debug)]
pub enum Decision {
    Stop,
    Preview(Vec<Action>),
    Execute(Vec<Permit>),
}

#[derive(Debug)]
pub struct Permit(Action);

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
    Ok(Permit(Action::Status(query(key)?)))
}

pub fn decide(text: &str, mode: Mode) -> Result<Decision> {
    ensure!(
        text.len() <= 160 && text.bytes().all(|b| b.is_ascii_alphabetic() || b == b' '),
        "expected a short English command"
    );
    let normalized = text
        .split_ascii_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_ascii_lowercase();
    let prefixed = normalized.strip_prefix("computer ");
    let body = prefixed.unwrap_or(&normalized);
    if matches!(body, "stop listening" | "cancel" | "stop") {
        return Ok(Decision::Stop);
    }
    if matches!(mode, Mode::Live { .. }) {
        ensure!(prefixed.is_some(), "say 'computer' before the command");
    }
    let actions = if body == "open firefox and calculator" {
        vec![Action::Open(App::Firefox), Action::Open(App::Calculator)]
    } else {
        let actions = body
            .split(" and ")
            .map(parse_clause)
            .collect::<Result<Vec<_>>>()?;
        ensure!(actions.len() <= 2, "at most two actions per request");
        if let [a, b] = actions.as_slice() {
            ensure!(
                std::mem::discriminant(a) != std::mem::discriminant(b),
                "give one command of each kind at a time"
            );
        }
        actions
    };
    match mode {
        Mode::Preview => Ok(Decision::Preview(actions)),
        Mode::Live { apps } => {
            ensure!(
                apps || !actions.iter().any(|a| matches!(a, Action::Open(_))),
                "app launches disabled; opt in with --apps"
            );
            Ok(Decision::Execute(actions.into_iter().map(Permit).collect()))
        }
    }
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
pub struct WindowPermit(WindowOp, &'static str);
impl WindowPermit {
    pub fn consume(self) -> (WindowOp, &'static str) {
        (self.0, self.1)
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
        return Ok(WindowPermit(List, path));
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
    Ok(WindowPermit(op, path))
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
