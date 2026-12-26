//! User settings, stored as a small TOML file.

use std::{
    fs, io,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};

use crate::{layout::ShellStyle, theme::Theme};

const FILE_NAME: &str = "settings.toml";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub version: u32,
    pub style: ShellStyle,
    pub theme: Theme,
    pub language: Language,
    pub trigger: Trigger,
    pub modules: Modules,
    pub limits: Limits,
    pub clipboard: Clipboard,
    pub awake: Awake,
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

/// Rules for keeping the computer awake. Whether it is on now is never stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Awake {
    /// Let the display turn off while the computer keeps running.
    pub display_off: bool,
    /// Stop when the battery falls below this percentage. 0 means never.
    pub stop_below: u32,
}

impl Default for Awake {
    fn default() -> Self {
        Self { display_off: false, stop_below: 20 }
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
            modules: Modules::default(),
            limits: Limits::default(),
            clipboard: Clipboard::default(),
            awake: Awake::default(),
        }
    }
}

impl Settings {
    /// Reads the settings from `folder`. A missing file gives the defaults.
    ///
    /// A damaged file is kept as `settings.toml.bak`, so nothing the user wrote is lost.
    pub fn load(folder: &Path) -> io::Result<Self> {
        let path = folder.join(FILE_NAME);
        let text = match fs::read_to_string(&path) {
            Ok(text) => text,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(error) => return Err(error),
        };
        match toml::from_str(&text) {
            Ok(settings) => Ok(settings),
            Err(_) => {
                fs::rename(&path, path.with_extension("toml.bak"))?;
                Ok(Self::default())
            }
        }
    }

    /// Writes to a temporary file first, so a crash cannot leave half a file.
    pub fn save(&self, folder: &Path) -> io::Result<()> {
        fs::create_dir_all(folder)?;
        let text = toml::to_string(self).map_err(io::Error::other)?;
        let temporary = folder.join("settings.toml.tmp");
        fs::write(&temporary, text)?;
        fs::rename(temporary, folder.join(FILE_NAME))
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
            modules: Modules { system: false, clipboard: true, awake: false, ..Default::default() },
            limits: Limits {
                gemini: false,
                gauge: Gauge::Rings,
                codex_program: "/opt/codex".into(),
                ..Default::default()
            },
            clipboard: Clipboard { keep_days: 7, excluded_apps: vec!["com.example.app".into()] },
            awake: Awake { display_off: true, stop_below: 0 },
            ..Default::default()
        };
        settings.save(&folder).unwrap();
        assert_eq!(Settings::load(&folder).unwrap(), settings);
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn missing_fields_use_defaults() {
        let folder = folder("partial");
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join(FILE_NAME), "theme = \"ink\"\n").unwrap();
        let settings = Settings::load(&folder).unwrap();
        assert_eq!((settings.theme, settings.version), (Theme::Ink, 1));
        assert!(settings.modules.awake);
        assert_eq!(settings.awake, Awake { display_off: false, stop_below: 20 });
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn damaged_file_is_kept() {
        let folder = folder("damaged");
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join(FILE_NAME), "theme = [").unwrap();
        assert_eq!(Settings::load(&folder).unwrap(), Settings::default());
        assert!(folder.join("settings.toml.bak").exists());
        fs::remove_dir_all(folder).unwrap();
    }
}
