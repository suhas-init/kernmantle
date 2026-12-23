//! Only built-in system paths can confer launch authority. Never read Exec.
use anyhow::{bail, Result};

macro_rules! applications {
    ($($id:ident, $name:literal, [$($alias:literal),*], $paths:expr, $args:expr;)+) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum App { $($id,)+ }
        pub const APPS: [App; [$(App::$id,)+].len()] = [$(App::$id,)+];
        impl App {
            pub fn from_name(name: &str) -> Option<Self> {
                match name {
                    $($name $(| $alias)* => Some(Self::$id),)+
                    _ => None,
                }
            }
            pub fn label(self) -> &'static str {
                match self { $(Self::$id => concat!("open ",$name),)+ }
            }
            fn paths(self) -> &'static [&'static str] {
                match self { $(Self::$id => &$paths,)+ }
            }
            pub fn args(self) -> &'static [&'static str] {
                match self { $(Self::$id => &$args,)+ }
            }
        }
    }
}

applications! {
    Chromium, "chromium", ["chromium browser"], ["/usr/bin/chromium", "/usr/bin/chromium-browser"], [];
    Files, "files", ["gnome files", "nautilus"], ["/usr/bin/nautilus"], [];
    Dolphin, "dolphin", [], ["/usr/bin/dolphin"], [];
    Thunar, "thunar", [], ["/usr/bin/thunar"], [];
    Code, "visual studio code", ["vs code", "v s code"], ["/usr/bin/code"], [];
    Codium, "vscodium", ["vs codium"], ["/usr/bin/codium"], [];
    Office, "libreoffice", ["libre office"], ["/usr/bin/libreoffice"], [];
    Vlc, "vlc", ["v l c", "vlc media player"], ["/usr/bin/vlc"], [];
    Settings, "settings", [], ["/usr/bin/gnome-control-center", "/usr/bin/systemsettings", "/usr/bin/xfce4-settings-manager"], [];
    Calendar, "calendar", [], ["/usr/bin/gnome-calendar", "/usr/bin/korganizer"], [];
    Monitor, "system monitor", [], ["/usr/bin/gnome-system-monitor", "/usr/bin/plasma-systemmonitor", "/usr/bin/xfce4-taskmanager"], [];
    Mate, "mate calculator", [], ["/usr/bin/mate-calc"], [];
    Firefox, "firefox", ["fire fox", "browser", "web browser"], ["/usr/bin/firefox-esr", "/usr/bin/firefox"], [];
    Calculator, "calculator", [], ["/usr/bin/gnome-calculator", "/usr/bin/kcalc", "/usr/bin/galculator", "/usr/bin/mate-calc"], [];
    GnomeCalculator, "gnome calculator", [], ["/usr/bin/gnome-calculator"], [];
    Kcalc, "kcalc", ["k calc"], ["/usr/bin/kcalc"], [];
    Galculator, "galculator", [], ["/usr/bin/galculator"], [];
    GnomeTerminal, "gnome terminal", [], ["/usr/bin/gnome-terminal"], [];
    Konsole, "konsole", [], ["/usr/bin/konsole"], [];
    Xterm, "xterm", ["x term"], ["/usr/bin/xterm"], [];
    XfceTerminal, "xfce terminal", [], ["/usr/bin/xfce4-terminal"], [];
    Terminal, "terminal", ["console"], ["/usr/bin/gnome-terminal", "/usr/bin/xfce4-terminal", "/usr/bin/konsole", "/usr/bin/xterm"], [];
    FileManager, "file manager", [], ["/usr/bin/nautilus", "/usr/bin/thunar", "/usr/bin/dolphin"], [];
    Editor, "text editor", ["editor", "notepad"], ["/usr/bin/gnome-text-editor", "/usr/bin/gedit", "/usr/bin/mousepad", "/usr/bin/kate"], [];
    Chrome, "google chrome", ["chrome"], ["/usr/bin/google-chrome-stable", "/usr/bin/google-chrome"], [];
    Brave, "brave", ["brave browser"], ["/usr/bin/brave-browser", "/usr/bin/brave"], [];
    Writer, "libreoffice writer", ["writer", "libre office writer"], ["/usr/bin/libreoffice"], ["--writer"];
    Calc, "libreoffice calc", ["libre office calc", "calc"], ["/usr/bin/libreoffice"], ["--calc"];
    Impress, "libreoffice impress", ["impress", "libre office impress"], ["/usr/bin/libreoffice"], ["--impress"];
    Mousepad, "mousepad", ["mouse pad"], ["/usr/bin/mousepad"], [];
    GnomeEditor, "gnome text editor", [], ["/usr/bin/gnome-text-editor"], [];
    Kate, "kate", [], ["/usr/bin/kate"], [];
    Gedit, "gedit", ["g edit"], ["/usr/bin/gedit"], [];
    Spotify, "spotify", [], ["/usr/bin/spotify"], [];
    Thunderbird, "thunderbird", ["thunderbird mail"], ["/usr/bin/thunderbird"], [];
    Obs, "obs studio", ["obs", "o b s studio"], ["/usr/bin/obs"], [];
    Gimp, "gimp", [], ["/usr/bin/gimp"], [];
    Inkscape, "inkscape", [], ["/usr/bin/inkscape"], [];
    Blender, "blender", [], ["/usr/bin/blender"], [];
    Discord, "discord", [], ["/usr/bin/discord"], [];
    Telegram, "telegram", ["telegram desktop"], ["/usr/bin/telegram-desktop"], [];
}

pub fn resolve_app(app: App, installed: impl Fn(&str) -> bool) -> Option<&'static str> {
    let mut found = app.paths().iter().copied().filter(|p| installed(p));
    let first = found.next()?;
    if matches!(
        app,
        App::Editor
            | App::FileManager
            | App::Settings
            | App::Calendar
            | App::Monitor
            | App::Calculator
            | App::Terminal
    ) && found.next().is_some()
    {
        return None;
    }
    Some(first)
}

pub fn new_window(app: App) -> Result<&'static [&'static str]> {
    match app {
        App::Firefox | App::Chromium | App::Brave | App::Chrome => {
            Ok(&["--new-window", "about:blank"])
        }
        App::Code | App::Codium | App::Gedit | App::Files => Ok(&["--new-window"]),
        _ => bail!("new window unsupported for this application"),
    }
}
