//! Command line options, meant for development and testing.

use std::path::PathBuf;

use nimb_calendar::samples::State;
use nimb_clipboard::Board;
use nimb_core::{layout::ShellStyle, settings, theme::Theme};
use nimb_shell::BackdropKind;
use nimb_ui::{NoticeSource, PageKind, SETTINGS_PAGES, SettingsPage};
use nimb_update::handover;

pub const USAGE: &str = "nimbtray [--style island|hidden|wide] \
[--theme night-glass|day-glass|ink|paper] [--backdrop glass|blur|none] [--open] [--keep-open] [--settings PAGE] \
[--page home|limits|system|windows|timer|clipboard|shelf|notes|calendar|calculator|world|sound|load|speed] [--calculate TEXT] [--search] [--find TEXT] [--languages-from ADDRESS] [--models-from ADDRESS] [--test-speed] [--sample-calendar full|crowded|empty|ask|denied] [--notice SOURCE] [--show menu|wheel|emoji|search|preview|details|keys] [--clean SECONDS] [--demo] [--allow-multiple] \
[--shift POINTS] [--no-camera] [--data-dir FOLDER] [--private-clipboard NAME] [--update] [--version]";

pub const UPDATE: &str = "--update";

#[derive(Clone, Copy)]
pub enum Popup {
    Menu,
    Wheel,
    Emoji,
    Search,
    /// The first file that the search finds, shown in its window.
    Preview,
    /// What hangs below the island.
    Details,
    /// The keys of the presenter mode, with the text of `--find`.
    Keys,
}

#[derive(Default)]
pub struct Options {
    pub style: Option<ShellStyle>,
    pub theme: Option<Theme>,
    pub backdrop: Option<BackdropKind>,
    /// Open at launch, as if the island was pressed.
    pub open: bool,
    /// Open at launch, and no press closes the panel. For measurements beside the screen.
    pub keep_open: bool,
    /// Open the settings window at launch, on this page.
    pub settings_page: Option<SettingsPage>,
    /// The page that is in front at launch.
    pub page: PageKind,
    /// Typed into the calculator at launch.
    pub calculate: String,
    /// Measure the line after launch, as if the button had been pressed.
    pub test_speed: bool,
    /// Open the search at launch, as if its keys were pressed. For systems where NimbTray has no
    /// shortcuts yet.
    pub search: bool,
    /// What stands in the search window that `--show search` opens.
    pub find: String,
    /// Where the languages for translations come from, instead of the usual place. The checksums
    /// stay the same.
    pub languages_from: Option<String>,
    pub models_from: Option<String>,
    /// Show samples of these notifications after launch.
    pub notices: Vec<NoticeSource>,
    /// Open the menu of the icon, the wheel or the details of the island after launch, beside the
    /// screen.
    pub show: Option<Popup>,
    /// Begin the cleaning mode after launch, and end it after so many seconds in any case.
    pub clean: Option<u32>,
    /// Fill the panel with sample data.
    pub demo: bool,
    /// Invented calendars instead of those of the user.
    pub sample_calendar: Option<State>,
    pub allow_multiple: bool,
    /// Moves the panel sideways, so several copies can be compared without overlapping.
    pub shift: f64,
    /// Places the island as on a display without a camera, so that a laptop can test it.
    pub no_camera: bool,
    /// Settings.
    pub data_dir: Option<PathBuf>,
    /// Clipboard history, shelf and notes.
    pub content_dir: Option<PathBuf>,
    /// A clipboard that only this copy uses, so tests leave the real one alone.
    pub board: Board,
    /// Look for a new version at launch and install it, as if the button was pressed.
    pub update: bool,
    /// The version before this one has just started it and waits for a sign.
    pub after_update: bool,
}

impl Options {
    pub fn parse(args: impl Iterator<Item = String>) -> Result<Self, String> {
        let mut options = Self {
            data_dir: settings::default_folder(),
            content_dir: settings::default_content_folder(),
            ..Self::default()
        };
        let mut args = args;
        while let Some(arg) = args.next() {
            let mut value = || args.next().ok_or_else(|| format!("{arg} needs a value"));
            match arg.as_str() {
                "--style" => options.style = Some(value()?.parse()?),
                "--theme" => options.theme = Some(value()?.parse()?),
                "--backdrop" => options.backdrop = Some(parse_backdrop(&value()?)?),
                "--open" => options.open = true,
                "--keep-open" => options.keep_open = true,
                "--settings" => {
                    options.settings_page = Some(parse_settings_page(&value()?)?);
                }
                "--notice" => options.notices.push(parse_notice(&value()?)?),
                "--show" => {
                    options.show = Some(match value()?.as_str() {
                        "menu" => Popup::Menu,
                        "wheel" => Popup::Wheel,
                        "emoji" => Popup::Emoji,
                        "search" => Popup::Search,
                        "preview" => Popup::Preview,
                        "details" => Popup::Details,
                        "keys" => Popup::Keys,
                        other => {
                            return Err(format!(
                                "unknown value `{other}`, expected menu, wheel, emoji, search, \
                                 preview, details or keys"
                            ));
                        }
                    });
                }
                "--clean" => {
                    let seconds = value()?.parse();
                    options.clean =
                        Some(seconds.map_err(|error| format!("bad --clean value: {error}"))?);
                }
                "--demo" => options.demo = true,
                "--no-camera" => options.no_camera = true,
                "--allow-multiple" => options.allow_multiple = true,
                "--shift" => {
                    options.shift =
                        value()?.parse().map_err(|error| format!("bad --shift value: {error}"))?;
                }
                "--data-dir" => {
                    let folder = PathBuf::from(value()?);
                    options.data_dir = Some(folder.clone());
                    options.content_dir = Some(folder);
                }
                "--page" => options.page = parse_page(&value()?)?,
                "--sample-calendar" => {
                    options.sample_calendar = Some(parse_calendar(&value()?)?);
                }
                "--calculate" => options.calculate = value()?,
                "--test-speed" => options.test_speed = true,
                "--search" => options.search = true,
                "--find" => options.find = value()?,
                "--languages-from" => options.languages_from = Some(value()?),
                "--models-from" => options.models_from = Some(value()?),
                UPDATE => options.update = true,
                handover::ARGUMENT => options.after_update = true,
                "--private-clipboard" => options.board = Board::Private(value()?),
                _ => return Err(format!("unknown argument `{arg}`\nusage: {USAGE}")),
            }
        }
        Ok(options)
    }
}

fn parse_settings_page(value: &str) -> Result<SettingsPage, String> {
    let page = SETTINGS_PAGES.iter().find(|(name, _)| *name == value);
    page.map(|(_, page)| *page).ok_or_else(|| {
        let names = SETTINGS_PAGES.map(|(name, _)| name).join(", ");
        format!("unknown page `{value}`, expected one of {names}")
    })
}

fn parse_page(value: &str) -> Result<PageKind, String> {
    match value {
        "home" => Ok(PageKind::Home),
        "limits" => Ok(PageKind::Limits),
        "system" => Ok(PageKind::System),
        "windows" => Ok(PageKind::Windows),
        "timer" => Ok(PageKind::Timer),
        "clipboard" => Ok(PageKind::Clipboard),
        "shelf" => Ok(PageKind::Shelf),
        "notes" => Ok(PageKind::Notes),
        "world" => Ok(PageKind::World),
        "calendar" => Ok(PageKind::Calendar),
        "calculator" => Ok(PageKind::Calculator),
        "sound" => Ok(PageKind::Sound),
        "load" => Ok(PageKind::Load),
        "speed" => Ok(PageKind::Speed),
        other => Err(format!(
            "unknown page `{other}`, expected home, limits, system, windows, timer, clipboard, shelf, \
             notes, calendar, calculator, world, sound, load or speed"
        )),
    }
}

fn parse_calendar(value: &str) -> Result<State, String> {
    let state = State::ALL.iter().find(|(name, _)| *name == value);
    state.map(|(_, state)| *state).ok_or_else(|| {
        let names = State::ALL.map(|(name, _)| name).join(", ");
        format!("unknown calendar `{value}`, expected one of {names}")
    })
}

fn parse_notice(value: &str) -> Result<NoticeSource, String> {
    match value {
        "ai" => Ok(NoticeSource::AiFinished),
        "limit" => Ok(NoticeSource::LimitAlmostUsed),
        "reset" => Ok(NoticeSource::LimitReset),
        "timer" => Ok(NoticeSource::Timer),
        "event" => Ok(NoticeSource::Event),
        "awake" => Ok(NoticeSource::KeepAwakeEnded),
        "battery-low" => Ok(NoticeSource::BatteryLow),
        "battery-full" => Ok(NoticeSource::BatteryFull),
        "keys" => Ok(NoticeSource::Keys),
        "hot" => Ok(NoticeSource::ProcessorHot),
        "disk" => Ok(NoticeSource::DiskLow),
        "memory" => Ok(NoticeSource::MemoryLow),
        "relief" => Ok(NoticeSource::Relief),
        "awake-switched" => Ok(NoticeSource::AwakeSwitched),
        "timer-switched" => Ok(NoticeSource::TimerSwitched),
        "microphone" => Ok(NoticeSource::Microphone),
        "focus" => Ok(NoticeSource::Focus),
        "sound" => Ok(NoticeSource::Sound),
        "language" => Ok(NoticeSource::Language),
        "window" => Ok(NoticeSource::Window),
        "message" => Ok(NoticeSource::Message),
        "call" => Ok(NoticeSource::Alert),
        "preview" => Ok(NoticeSource::App),
        other => Err(format!(
            "unknown notification `{other}`, expected ai, limit, reset, timer, event, awake, \
             battery-low, battery-full, microphone, focus, sound, language, window, keys, message, call or preview"
        )),
    }
}

fn parse_backdrop(value: &str) -> Result<BackdropKind, String> {
    match value {
        "glass" => Ok(BackdropKind::Glass),
        "blur" => Ok(BackdropKind::Blur),
        "none" => Ok(BackdropKind::None),
        other => Err(format!("unknown backdrop `{other}`, expected glass, blur or none")),
    }
}
