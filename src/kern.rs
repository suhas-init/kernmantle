//! KERN. Only this module can mint a single-use desktop permit.
//! No action contains free text, an executable path, a URL or arbitrary arguments.
use anyhow::{bail, ensure, Result};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum App {
    Firefox,
    Calculator,
    Terminal,
    Files,
    Editor,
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
            Self::Open(App::Editor) => "open text editor",
            Self::Volume(Sound::Mute) => "mute",
            Self::Volume(Sound::Unmute) => "unmute",
            Self::Volume(Sound::Louder) => "increase volume",
            Self::Volume(Sound::Quieter) => "decrease volume",
            Self::Player(Media::Play) => "play music",
            Self::Player(Media::Pause) => "pause music",
            Self::Player(Media::Next) => "next track",
            Self::Player(Media::Previous) => "previous track",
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
        "open files" | "open file manager" => Open(App::Files),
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
    pub fn consume(self) -> Action {
        self.0
    }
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

#[cfg(test)]
mod tests {
    use super::*;
    const LIVE: Mode = Mode::Live { apps: false };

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
