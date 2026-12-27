//! User settings, stored as a small TOML file.

use std::{
    borrow::Cow,
    fs, io,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};

use crate::{
    files,
    layout::ShellStyle,
    notice::Notices,
    panel::{HomePart, PanelRules},
    shortcut::Shortcut,
    theme::Theme,
    wheel::Wheel,
};

const FILE_NAME: &str = "settings.toml";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub version: u32,
    pub style: ShellStyle,
    pub theme: Theme,
    pub language: Language,
    pub trigger: Trigger,
    /// Keys that open and close the panel in every application.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shortcut: Option<Shortcut>,
    /// The icon in the menu bar or in the notification area.
    pub tray: bool,
    pub panel: PanelRules,
    pub shortcuts: Shortcuts,
    pub island: Island,
    pub modules: Modules,
    pub limits: Limits,
    pub clipboard: Clipboard,
    pub awake: Awake,
    pub timer: TimerSettings,
    pub notices: Notices,
    pub wheel: Wheel,
    pub updates: Updates,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Language {
    #[default]
    System,
    English,
    Russian,
}

/// What opens the panel.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Trigger {
    Hover,
    #[default]
    Click,
}

/// Keys for single functions, in every application. The panel and the wheel keep theirs elsewhere,
/// see [`Settings::keys`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Shortcuts {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub awake: Option<Shortcut>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timer: Option<Shortcut>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub clipboard: Option<Shortcut>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<Shortcut>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub microphone: Option<Shortcut>,
}

/// What keys can do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyAction {
    Panel,
    Wheel,
    Awake,
    Timer,
    Clipboard,
    Note,
    Microphone,
}

impl KeyAction {
    pub const ALL: [Self; 7] = [
        Self::Panel,
        Self::Wheel,
        Self::Awake,
        Self::Timer,
        Self::Clipboard,
        Self::Note,
        Self::Microphone,
    ];
}

/// What the resting island shows beside the camera or in the capsule.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Island {
    pub work: Work,
    pub music: bool,
    /// Volume and brightness while somebody changes them.
    pub levels: bool,
    /// Only the island shows them, not the system as well.
    pub hide_system_levels: bool,
    /// The values while nothing is going on.
    pub left: Side,
    pub right: Side,
    pub spot: Spot,
}

/// Where the island is on a display without a camera. Otherwise it is always behind the camera.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Spot {
    Left,
    #[default]
    Centre,
    Right,
    /// Where the user has put it: its middle and its upper edge, in parts of [`Spot::WHOLE`] of
    /// the display, so it survives another resolution.
    Free {
        x: u16,
        y: u16,
    },
}

impl Spot {
    pub const WHOLE: u16 = 10_000;
}

/// What is shown while an AI tool works on a question.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Work {
    Nothing,
    /// How long it has been working.
    #[default]
    Time,
    /// How many tokens it has written.
    Tokens,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Side {
    Nothing,
    Time,
    Battery,
    Network,
    Processor,
    Memory,
}

impl Side {
    pub const ALL: [Self; 6] =
        [Self::Nothing, Self::Time, Self::Battery, Self::Network, Self::Processor, Self::Memory];
}

impl Default for Island {
    fn default() -> Self {
        Self {
            work: Work::Time,
            music: true,
            levels: true,
            hide_system_levels: true,
            left: Side::Time,
            right: Side::Battery,
            spot: Spot::Centre,
        }
    }
}

/// How a limit is drawn.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Gauge {
    #[default]
    Divisions,
    Line,
    Rings,
}

/// A module that is off is not started at all.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Modules {
    pub music: bool,
    pub controls: bool,
    pub system: bool,
    pub limits: bool,
    /// Off until the user turns it on, because copies can be private.
    pub clipboard: bool,
    pub shelf: bool,
    pub notes: bool,
    pub awake: bool,
    pub timer: bool,
    /// The menu around the pointer.
    pub wheel: bool,
}

impl Default for Modules {
    fn default() -> Self {
        Self {
            music: true,
            controls: true,
            system: true,
            limits: true,
            clipboard: false,
            shelf: true,
            notes: true,
            awake: true,
            timer: true,
            wheel: true,
        }
    }
}

/// Which AI plans to show. A service that is off is never asked.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Limits {
    pub claude: bool,
    pub chatgpt: bool,
    pub gemini: bool,
    /// Show the part that is used instead of the part that is left.
    pub show_used: bool,
    pub gauge: Gauge,
    /// Count what the tools used on this computer, from their own logs.
    pub usage: bool,
    /// Paths to the services' own programs. Empty means the usual places.
    pub claude_program: String,
    pub codex_program: String,
    pub antigravity_program: String,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            claude: true,
            chatgpt: true,
            gemini: true,
            show_used: false,
            gauge: Gauge::default(),
            usage: true,
            claude_program: String::new(),
            codex_program: String::new(),
            antigravity_program: String::new(),
        }
    }
}

/// Rules for the clipboard history.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Clipboard {
    /// Entries that are not pinned are forgotten after this many days.
    pub keep_days: u32,
    /// Applications whose copies are never stored: a bundle identifier on macOS, the name of the
    /// executable file on Windows.
    pub excluded_apps: Vec<String>,
}

impl Default for Clipboard {
    fn default() -> Self {
        Self { keep_days: 30, excluded_apps: Vec::new() }
    }
}

/// Rules for keeping the computer awake. Whether it is on now is kept outside of the settings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Awake {
    /// Let the display turn off while the computer keeps running.
    pub display_off: bool,
    /// Stay awake with the lid closed.
    pub lid_closed: bool,
    /// Stop when the battery falls below this percentage. 0 means never.
    pub stop_below: u32,
    /// For so many minutes when nobody has chosen a time. 0 means until it is turned off.
    pub turn_on_for: u32,
    /// By itself while an AI tool works on a question.
    pub while_ai_works: bool,
    /// By itself while there is another display than the one of the computer.
    pub with_second_display: bool,
    /// By itself while one of these applications is open: bundle identifiers of macOS.
    pub with_apps: Vec<String>,
    /// The cup on the island while it is on.
    pub on_island: bool,
}

impl Default for Awake {
    fn default() -> Self {
        Self {
            display_off: false,
            lid_closed: true,
            stop_below: 20,
            turn_on_for: 0,
            while_ai_works: false,
            with_second_display: false,
            with_apps: Vec::new(),
            on_island: true,
        }
    }
}

/// What the timer does.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum TimerMode {
    #[default]
    Timer,
    Pomodoro,
    Stopwatch,
}

/// Lengths are in minutes. What runs now is kept outside of the settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct TimerSettings {
    /// Play a sound at the end.
    pub sound: bool,
    /// What was used last. The next start does the same.
    pub mode: TimerMode,
    pub last_length: u32,
    pub focus: u32,
    pub short_break: u32,
    pub long_break: u32,
    /// Sessions of a pomodoro before the long break.
    pub sessions: u32,
}

impl Default for TimerSettings {
    fn default() -> Self {
        Self {
            sound: true,
            mode: TimerMode::default(),
            last_length: 15,
            focus: 25,
            short_break: 5,
            long_break: 15,
            sessions: 4,
        }
    }
}

/// Looking for new versions of NimbTray.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Updates {
    /// Ask GitHub once a day.
    pub check: bool,
    /// Install a new version without a press.
    pub install: bool,
}

impl Default for Updates {
    fn default() -> Self {
        Self { check: true, install: false }
    }
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            version: 1,
            style: ShellStyle::default(),
            theme: Theme::default(),
            language: Language::default(),
            trigger: Trigger::default(),
            shortcut: None,
            tray: true,
            panel: PanelRules::default(),
            shortcuts: Shortcuts::default(),
            island: Island::default(),
            modules: Modules::default(),
            limits: Limits::default(),
            clipboard: Clipboard::default(),
            awake: Awake::default(),
            timer: TimerSettings::default(),
            notices: Notices::default(),
            wheel: Wheel::default(),
            updates: Updates::default(),
        }
    }
}

impl Settings {
    /// Without a choice, a panel that was opened by a press stays until the next one.
    pub fn closes_on_leave(&self) -> bool {
        self.panel.close_on_leave.unwrap_or(self.trigger == Trigger::Hover)
    }

    pub fn keys(&self, action: KeyAction) -> Option<Shortcut> {
        match action {
            KeyAction::Panel => self.shortcut,
            KeyAction::Wheel => self.wheel.shortcut,
            KeyAction::Awake => self.shortcuts.awake,
            KeyAction::Timer => self.shortcuts.timer,
            KeyAction::Clipboard => self.shortcuts.clipboard,
            KeyAction::Note => self.shortcuts.note,
            KeyAction::Microphone => self.shortcuts.microphone,
        }
    }

    fn keys_mut(&mut self, action: KeyAction) -> &mut Option<Shortcut> {
        match action {
            KeyAction::Panel => &mut self.shortcut,
            KeyAction::Wheel => &mut self.wheel.shortcut,
            KeyAction::Awake => &mut self.shortcuts.awake,
            KeyAction::Timer => &mut self.shortcuts.timer,
            KeyAction::Clipboard => &mut self.shortcuts.clipboard,
            KeyAction::Note => &mut self.shortcuts.note,
            KeyAction::Microphone => &mut self.shortcuts.microphone,
        }
    }

    /// The same keys cannot do two things, so whatever had them before loses them.
    pub fn set_keys(&mut self, action: KeyAction, keys: Option<Shortcut>) {
        for other in KeyAction::ALL {
            if keys.is_some() && self.keys(other) == keys {
                *self.keys_mut(other) = None;
            }
        }
        *self.keys_mut(action) = keys;
    }

    /// Reads the settings from `folder`. A missing file gives the defaults.
    ///
    /// Values that this version does not know, such as a theme of a later one, are replaced by the
    /// defaults. Such a file and a damaged one are kept as `settings.toml.bak`, so nothing the user
    /// wrote is lost.
    pub fn load(folder: &Path) -> io::Result<Self> {
        let path = folder.join(FILE_NAME);
        let bytes = match fs::read(&path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(error) => return Err(error),
        };
        let text = String::from_utf8_lossy(&bytes);
        let is_whole = matches!(text, Cow::Borrowed(_));
        if let Some(settings) = toml::from_str(&text).ok().filter(|_| is_whole) {
            return Ok(Self::carried_over(settings));
        }
        fs::rename(&path, path.with_extension("toml.bak"))?;
        let settings = toml::from_str(&text).map(Self::salvage).unwrap_or_default();
        let settings = Self::carried_over(settings);
        // The next start needs them too. If this fails, the copy is still there.
        let _ = settings.save(folder);
        Ok(settings)
    }

    /// Keeping awake was a module that could be off, and that only took its line away. Now it can be
    /// started from everywhere, and the line has a switch of its own.
    fn carried_over(mut self) -> Self {
        if !self.modules.awake {
            self.modules.awake = true;
            self.panel.show(HomePart::Awake, false);
        }
        self
    }

    /// Takes over every value that fits.
    fn salvage(table: toml::Table) -> Self {
        let mut known = toml::Table::new();
        let fits = |table: &toml::Table| table.clone().try_into::<Self>().is_ok();
        for (name, value) in table {
            let toml::Value::Table(part) = value else {
                let one = toml::Table::from_iter([(name, value)]);
                if fits(&one) {
                    known.extend(one);
                }
                continue;
            };
            let part = part.into_iter().filter(|(field, value)| {
                let one = toml::Table::from_iter([(field.clone(), value.clone())]);
                fits(&toml::Table::from_iter([(name.clone(), one.into())]))
            });
            let part: toml::Table = part.collect();
            known.insert(name, part.into());
        }
        known.try_into().unwrap_or_default()
    }

    /// Writes to a temporary file first, so a crash cannot leave half a file.
    pub fn save(&self, folder: &Path) -> io::Result<()> {
        files::create_private_dir(folder)?;
        let text = toml::to_string(self).map_err(io::Error::other)?;
        files::write_atomic(&folder.join(FILE_NAME), text.as_bytes())
    }
}

/// Folder for settings, following the convention of each system.
pub fn default_folder() -> Option<PathBuf> {
    let from = |name: &str| std::env::var_os(name).filter(|v| !v.is_empty()).map(PathBuf::from);
    if cfg!(target_os = "macos") {
        Some(from("HOME")?.join("Library/Application Support/NimbTray"))
    } else if cfg!(windows) {
        Some(from("APPDATA")?.join("NimbTray"))
    } else {
        let base = from("XDG_CONFIG_HOME").or_else(|| Some(from("HOME")?.join(".config")))?;
        Some(base.join("nimbtray"))
    }
}

/// Folder for clipboard history, shelf and notes. On Windows it differs from the settings
/// folder, because these must not travel to other computers with a roaming profile.
pub fn default_content_folder() -> Option<PathBuf> {
    let from = |name: &str| std::env::var_os(name).filter(|v| !v.is_empty()).map(PathBuf::from);
    if cfg!(target_os = "macos") {
        default_folder()
    } else if cfg!(windows) {
        Some(from("LOCALAPPDATA")?.join("NimbTray"))
    } else {
        let base = from("XDG_DATA_HOME").or_else(|| Some(from("HOME")?.join(".local/share")))?;
        Some(base.join("nimbtray"))
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::{
        notice::{Animation, Place, Size},
        panel::{FirstPage, OnDisplay},
    };

    fn folder(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("nimb-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        folder
    }

    #[test]
    fn defaults_are_island_and_dark_glass() {
        let settings = Settings::load(&folder("missing")).unwrap();
        assert_eq!(settings.style, ShellStyle::Island);
        assert_eq!(settings.theme, Theme::NightGlass);
        assert!(!settings.modules.clipboard, "the history must be off until it is asked for");
    }

    #[test]
    fn saved_settings_come_back() {
        let folder = folder("round-trip");
        let settings = Settings {
            theme: Theme::Paper,
            style: ShellStyle::Wide,
            trigger: Trigger::Hover,
            shortcut: Some("alt+Space".parse().unwrap()),
            tray: false,
            island: Island {
                work: Work::Tokens,
                music: false,
                levels: false,
                hide_system_levels: false,
                left: Side::Nothing,
                right: Side::Network,
                spot: Spot::Free { x: 9_000, y: 2_500 },
            },
            modules: Modules {
                system: false,
                clipboard: true,
                timer: false,
                wheel: false,
                ..Default::default()
            },
            limits: Limits {
                gemini: false,
                gauge: Gauge::Rings,
                codex_program: "/opt/codex".into(),
                ..Default::default()
            },
            clipboard: Clipboard { keep_days: 7, excluded_apps: vec!["com.example.app".into()] },
            awake: Awake {
                display_off: true,
                lid_closed: false,
                stop_below: 0,
                turn_on_for: 90,
                while_ai_works: true,
                with_second_display: true,
                with_apps: vec!["com.example.app".into()],
                on_island: false,
            },
            panel: PanelRules {
                open_after: 5,
                display: OnDisplay::Pointer,
                first_page: FirstPage::Home,
                close_on_leave: Some(false),
                home: vec![HomePart::Timer],
                hidden: vec![HomePart::Music],
            },
            shortcuts: Shortcuts { note: Some("ctrl+N".parse().unwrap()), ..Default::default() },
            timer: TimerSettings {
                sound: false,
                mode: TimerMode::Pomodoro,
                last_length: 90,
                focus: 50,
                short_break: 10,
                long_break: 30,
                sessions: 2,
            },
            notices: Notices {
                size: Size::Minimal,
                place: Place::Middle,
                animation: Animation::Drop,
                stay: 0,
                timer: false,
                ..Default::default()
            },
            updates: Updates { check: false, install: true },
            ..Default::default()
        };
        settings.save(&folder).unwrap();
        assert_eq!(Settings::load(&folder).unwrap(), settings);
        #[cfg(unix)]
        for (path, expected) in [(folder.clone(), 0o700), (folder.join(FILE_NAME), 0o600)] {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(fs::metadata(path).unwrap().permissions().mode() & 0o777, expected);
        }
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_module_that_was_off_becomes_a_hidden_line() {
        let folder = folder("carried-over");
        fs::create_dir_all(&folder).unwrap();
        // The second one has a value nobody knows, so it is read piece by piece.
        for more in ["", "style = \"Sphere\"\n"] {
            let text = format!("version = 1\n{more}[modules]\nawake = false\n");
            fs::write(folder.join(FILE_NAME), text).unwrap();
            let settings = Settings::load(&folder).unwrap();
            assert!(settings.modules.awake && !settings.panel.shows(HomePart::Awake), "{more}");
            assert!(settings.panel.shows(HomePart::Timer));
        }
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_panel_closes_as_its_opening_suggests_until_the_user_decides() {
        let mut settings = Settings { trigger: Trigger::Hover, ..Default::default() };
        assert!(settings.closes_on_leave());
        settings.trigger = Trigger::Click;
        assert!(!settings.closes_on_leave());
        settings.panel.close_on_leave = Some(true);
        assert!(settings.closes_on_leave());
    }

    #[test]
    fn the_same_keys_do_one_thing() {
        let mut settings = Settings::default();
        let keys = |text: &str| Some(text.parse().unwrap());
        for (index, action) in KeyAction::ALL.into_iter().enumerate() {
            settings.set_keys(action, keys(&format!("ctrl+{index}")));
        }
        for (index, action) in KeyAction::ALL.into_iter().enumerate() {
            assert_eq!(settings.keys(action), keys(&format!("ctrl+{index}")), "{action:?}");
        }
        settings.set_keys(KeyAction::Note, keys("ctrl+0"));
        assert_eq!(settings.keys(KeyAction::Note), keys("ctrl+0"));
        assert_eq!(settings.keys(KeyAction::Panel), None, "the note has them now");
        settings.set_keys(KeyAction::Note, None);
        assert_eq!(settings.keys(KeyAction::Note), None);
        assert_eq!(settings.keys(KeyAction::Wheel), keys("ctrl+1"));
    }

    #[test]
    fn missing_fields_use_defaults() {
        let folder = folder("partial");
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join(FILE_NAME), "theme = \"ink\"\n").unwrap();
        let settings = Settings::load(&folder).unwrap();
        assert_eq!((settings.theme, settings.version), (Theme::Ink, 1));
        assert!(settings.modules.awake && settings.modules.timer);
        assert_eq!(settings.island, Island::default());
        assert_eq!(settings.notices, Notices::default());
        assert_eq!(settings.awake, Awake::default());
        assert!(!settings.awake.while_ai_works && !settings.awake.with_second_display);
        assert_eq!(settings.panel.order(), HomePart::ALL);
        assert_eq!(settings.timer, TimerSettings::default());
        assert!(settings.timer.sound);
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn values_of_a_later_version_cost_only_themselves() {
        let folder = folder("later");
        fs::create_dir_all(&folder).unwrap();
        let text = "theme = \"rainbow\"\nstyle = \"wide\"\nfuture = 1\n\
                    [island]\nmusic = false\nleft = \"weather\"\nspot = \"left\"\n\
                    [timer]\nfocus = -1\nsessions = 2\n[limits]\ngauge = \"rings\"\n";
        fs::write(folder.join(FILE_NAME), text).unwrap();
        let settings = Settings::load(&folder).unwrap();
        let expected = Settings {
            style: ShellStyle::Wide,
            island: Island { music: false, spot: Spot::Left, ..Default::default() },
            timer: TimerSettings { sessions: 2, ..Default::default() },
            limits: Limits { gauge: Gauge::Rings, ..Default::default() },
            ..Default::default()
        };
        assert_eq!(settings, expected);
        assert_eq!(fs::read_to_string(folder.join("settings.toml.bak")).unwrap(), text);
        assert_eq!(Settings::load(&folder).unwrap(), expected, "the next start knows them too");
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn damaged_file_is_kept() {
        let folder = folder("damaged");
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join(FILE_NAME), "theme = [").unwrap();
        assert_eq!(Settings::load(&folder).unwrap(), Settings::default());
        assert!(folder.join("settings.toml.bak").exists());
        // Not even text everywhere, but what can be read counts.
        let text = b"style = \"wide\"\nlanguage = \"\xff\"\n";
        fs::write(folder.join(FILE_NAME), text).unwrap();
        assert_eq!(Settings::load(&folder).unwrap().style, ShellStyle::Wide);
        assert_eq!(fs::read(folder.join("settings.toml.bak")).unwrap(), text);
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn notifications_come_back_in_their_size() {
        let mut notices = Notices::default();
        for size in [Size::Minimal, Size::Off, Size::Off] {
            notices.resize(size);
        }
        assert_eq!((notices.size, notices.last_size), (Size::Off, Size::Minimal));
    }
}
