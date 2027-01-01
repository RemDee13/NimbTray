//! User settings, stored as a small TOML file.

use std::{
    borrow::Cow,
    fs, io,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};

use crate::{
    bar::Bar,
    calc,
    calendar::Calendar,
    cleaning::Cleaning,
    files,
    language::Language,
    layout::ShellStyle,
    load, log,
    look::Look,
    menu::Menu,
    messages::Messages,
    mixer::Mixer,
    notice::Notices,
    panel::{HomePart, PanelRules},
    picker::Picker,
    presenting::Presenting,
    quick::QuickButtons,
    screen_text::ScreenText,
    search::Search,
    shortcut::Shortcut,
    speed,
    theme::Theme,
    tiling::{Keys, Layouts, Place},
    wheel::{Item, Wheel},
};

const FILE_NAME: &str = "settings.toml";
/// No file that was made here is nearly as long.
const LONGEST: u64 = 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub version: u32,
    pub style: ShellStyle,
    pub theme: Theme,
    pub look: Look,
    pub language: Language,
    pub trigger: Trigger,
    /// Keys that open and close the panel in every application.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shortcut: Option<Shortcut>,
    /// The icon in the menu bar or in the notification area.
    pub tray: bool,
    /// The readings beside that icon.
    pub bar: Bar,
    /// The menu under it.
    pub menu: Menu,
    pub panel: PanelRules,
    pub quick: QuickButtons,
    pub shortcuts: Shortcuts,
    pub island: Island,
    pub modules: Modules,
    pub sound: Sound,
    pub mixer: Mixer,
    pub music: Music,
    pub system: System,
    pub disks: Disks,
    pub load: load::Choices,
    pub speed: speed::Choices,
    pub limits: Limits,
    pub clipboard: Clipboard,
    pub screen_text: ScreenText,
    pub cleaning: Cleaning,
    pub presenting: Presenting,
    /// Places for the windows of other applications.
    pub layouts: Layouts,
    pub shelf: Shelf,
    pub notes: Notes,
    pub calculator: calc::Choices,
    pub awake: Awake,
    pub timer: TimerSettings,
    pub notices: Notices,
    pub messages: Messages,
    pub wheel: Wheel,
    pub picker: Picker,
    /// The window that finds things.
    pub search: Search,
    pub world: World,
    pub calendar: Calendar,
    pub updates: Updates,
    pub log: log::Choices,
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
    #[serde(skip_serializing_if = "Option::is_none")]
    pub screen_text: Option<Shortcut>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cleaning: Option<Shortcut>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub relief: Option<Shortcut>,
}

/// What keys can do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyAction {
    Panel,
    Wheel,
    /// The window for emoji.
    Picker,
    Awake,
    Timer,
    Clipboard,
    Note,
    Microphone,
    /// The text of a part of the screen.
    ScreenText,
    /// Keys and trackpad do nothing, and the displays are dark.
    Cleaning,
    /// Holds back what works in the background.
    Relief,
    /// Others see the keys and the clicks.
    Presenting,
    /// Points at something until it is pressed again.
    Laser,
    /// The search window.
    Search,
    /// Moves the window in front there.
    Window(Place),
}

impl KeyAction {
    /// All but the places for windows, see [`Settings::key_actions`].
    pub const ALL: [Self; 14] = [
        Self::Panel,
        Self::Search,
        Self::Wheel,
        Self::Picker,
        Self::Awake,
        Self::Timer,
        Self::Clipboard,
        Self::Note,
        Self::Microphone,
        Self::ScreenText,
        Self::Cleaning,
        Self::Relief,
        Self::Presenting,
        Self::Laser,
    ];

    /// For a command, see `--act`. Must stay the same, because users write it down.
    pub fn name(self) -> &'static str {
        match self {
            Self::Panel => "panel",
            Self::Search => "search",
            Self::Wheel => "wheel",
            Self::Picker => "emoji",
            Self::Awake => "awake",
            Self::Timer => "timer",
            Self::Clipboard => "clipboard",
            Self::Note => "note",
            Self::Microphone => "microphone",
            Self::ScreenText => "screen-text",
            Self::Cleaning => "cleaning",
            Self::Relief => "relief",
            Self::Presenting => "presenting",
            Self::Laser => "laser",
            // No command has it, because only the keys of a desktop know which place is meant.
            Self::Window(_) => "window",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|action| action.name() == name)
    }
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
    /// The battery for a moment when the computer gets power.
    pub charger: bool,
    /// What comes first when several things are going on.
    pub order: Order,
    /// What hangs below under the pointer.
    pub hover: Hover,
    /// The values while nothing is going on.
    pub left: Side,
    pub right: Side,
    /// Out of sight while nothing is going on.
    pub hide_idle: bool,
    /// And while an application is in full screen.
    pub hide_full_screen: bool,
    pub spot: Spot,
}

/// The details of the island under the pointer.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Hover {
    /// What goes on, and all limits of the AI tools.
    Work,
    /// The notifications, with the limits in one line above them.
    #[default]
    Messages,
}

/// What can take the place of the values.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Happening {
    Levels,
    Charger,
    Timer,
    /// The questions that AI tools work on.
    Work,
    /// Notifications that nobody has looked at.
    Messages,
    Music,
    Awake,
}

/// Every one of them once, the most important one first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "Vec<Happening>", into = "Vec<Happening>")]
pub struct Order([Happening; 7]);

impl Order {
    /// What somebody has just done with their hands is shown at once, and it is over soon.
    pub const USUAL: Self = {
        use Happening::{Awake, Charger, Levels, Messages, Music, Timer, Work};
        Self([Levels, Charger, Timer, Work, Messages, Music, Awake])
    };

    pub fn iter(&self) -> impl Iterator<Item = Happening> {
        self.0.into_iter()
    }

    /// Whether `one` comes before `other`.
    pub fn puts_first(&self, one: Happening, other: Happening) -> bool {
        self.iter().find(|happening| [one, other].contains(happening)) == Some(one)
    }

    /// The ones in between move up or down.
    pub fn move_line(&mut self, from: usize, to: usize) {
        if from.max(to) < self.0.len() {
            let range = from.min(to)..=from.max(to);
            if from < to {
                self.0[range].rotate_left(1);
            } else {
                self.0[range].rotate_right(1);
            }
        }
    }
}

impl Default for Order {
    fn default() -> Self {
        Self::USUAL
    }
}

impl From<Vec<Happening>> for Order {
    /// Also when the file repeats one or comes from a version that had fewer.
    fn from(wanted: Vec<Happening>) -> Self {
        let mut order = Vec::with_capacity(Self::USUAL.0.len());
        for one in wanted {
            if !order.contains(&one) {
                order.push(one);
            }
        }
        // One that the file does not know follows the same one as at first. At the end it would
        // be behind things that are less important.
        let mut before = None;
        for one in Self::USUAL.iter() {
            if !order.contains(&one) {
                let place = order.iter().position(|known| Some(*known) == before);
                order.insert(place.map_or(0, |place| place + 1), one);
            }
            before = Some(one);
        }
        order.try_into().map_or(Self::USUAL, Self)
    }
}

impl From<Order> for Vec<Happening> {
    fn from(order: Order) -> Self {
        order.0.to_vec()
    }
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
            charger: true,
            order: Order::default(),
            hover: Hover::default(),
            left: Side::Time,
            right: Side::Battery,
            hide_idle: false,
            hide_full_screen: true,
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
    /// The month, the events of the system and holidays.
    pub calendar: bool,
    pub calculator: bool,
    pub awake: bool,
    pub timer: bool,
    /// The menu around the pointer.
    pub wheel: bool,
    /// Copies the text of a picture.
    pub screen_text: bool,
    /// The time in other places.
    pub world: bool,
    /// The window that finds things on this computer and answers questions.
    pub search: bool,
    /// Moves the windows of other applications.
    pub layouts: bool,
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
            calendar: true,
            calculator: true,
            awake: true,
            timer: true,
            wheel: true,
            screen_text: true,
            world: true,
            search: true,
            layouts: true,
        }
    }
}

/// The levels in the panel, and what the volume keys do.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Sound {
    /// Percent for one press of a key. 0 means the sixteenth that the system uses.
    pub step: u32,
    pub volume: bool,
    pub microphone: bool,
    pub brightness: bool,
    /// The button for another device.
    pub outputs: bool,
}

impl Default for Sound {
    fn default() -> Self {
        Self { step: 0, volume: true, microphone: true, brightness: true, outputs: true }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Music {
    pub cover: bool,
    /// How far the track is.
    pub progress: bool,
    /// The buttons are also under the island.
    pub player: bool,
    /// Seconds that the buttons beside the pause skip. 0 means another track.
    pub skip: u32,
    /// The line leaves the panel when nothing has played for so many minutes. 0 means never.
    pub hide_after: u32,
    /// Players that are never shown: bundle identifiers on macOS, names of executable files on
    /// Windows.
    pub hidden_apps: Vec<String>,
}

impl Default for Music {
    fn default() -> Self {
        Self {
            cover: true,
            progress: true,
            player: true,
            skip: 0,
            hide_after: 5,
            hidden_apps: Vec::new(),
        }
    }
}

/// What is read from the computer, and what is worth a notification.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct System {
    pub processor: bool,
    pub memory: bool,
    pub disk: bool,
    pub network: bool,
    pub temperatures: bool,
    pub fahrenheit: bool,
    /// Seconds between two readings.
    pub refresh: u32,
    pub warn_hot: bool,
    /// Degrees in the chosen unit, so a number that was typed stays the same.
    pub hot: u32,
    pub warn_disk: bool,
    /// Gigabytes that are left.
    pub low_disk: u32,
    pub warn_memory: bool,
}

impl System {
    pub fn hot_celsius(&self) -> f32 {
        if self.fahrenheit { (self.hot as f32 - 32.0) / 1.8 } else { self.hot as f32 }
    }

    /// The limit stays where it is and gets another name.
    pub fn set_fahrenheit(&mut self, fahrenheit: bool) {
        if self.fahrenheit != fahrenheit {
            let hot = self.hot as f32;
            let hot = if fahrenheit { hot.mul_add(1.8, 32.0) } else { (hot - 32.0) / 1.8 };
            self.hot = hot.round() as u32;
            self.fahrenheit = fahrenheit;
        }
    }
}

impl Default for System {
    fn default() -> Self {
        Self {
            processor: true,
            memory: true,
            disk: true,
            network: true,
            temperatures: true,
            fahrenheit: false,
            refresh: 2,
            warn_hot: false,
            // Processors slow themselves down at about 100.
            hot: 95,
            warn_disk: true,
            low_disk: 25,
            warn_memory: false,
        }
    }
}

/// Which disks to show, and to warn about.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Disks {
    /// Those in the network.
    pub network: bool,
    /// By their names, because a disk can be plugged in anywhere.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub hidden: Vec<String>,
}

impl Default for Disks {
    fn default() -> Self {
        Self { network: true, hidden: Vec::new() }
    }
}

impl Disks {
    pub fn hides(&self, name: &str) -> bool {
        self.hidden.iter().any(|hidden| hidden == name)
    }

    pub fn allow(&mut self, name: &str, on: bool) {
        self.hidden.retain(|hidden| hidden != name);
        if !on {
            self.hidden.push(name.to_owned());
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
    /// Minutes until a reading is old, while somebody looks at it.
    pub refresh: u32,
    /// Tell about a limit when less than this percentage of it is left.
    pub warn_below: u32,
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
            refresh: 5,
            warn_below: 20,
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
    /// And the oldest ones when there are more than this.
    pub max_entries: u32,
    /// Keep copied pictures as well.
    pub pictures: bool,
    /// And copied files, which are only their places.
    pub files: bool,
    pub on_press: OnPress,
    /// Applications whose copies are never stored: a bundle identifier on macOS, the name of the
    /// executable file on Windows.
    pub excluded_apps: Vec<String>,
}

impl Default for Clipboard {
    fn default() -> Self {
        Self {
            keep_days: 30,
            max_entries: 500,
            pictures: true,
            files: true,
            on_press: OnPress::default(),
            excluded_apps: Vec::new(),
        }
    }
}

/// What a press on an entry of the history does.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum OnPress {
    #[default]
    Copy,
    /// Into the application in front.
    Paste,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Shelf {
    /// Items leave the shelf after this many days. 0 means never.
    pub keep_days: u32,
    /// An item leaves the shelf once it was dropped somewhere.
    pub remove_dragged: bool,
    /// Something that is dragged to the top edge opens the panel.
    pub open_on_drag: bool,
    pub ask_before_clearing: bool,
    /// A press on a link copies its address and does not open it.
    pub copy_links: bool,
}

impl Default for Shelf {
    fn default() -> Self {
        Self {
            keep_days: 0,
            remove_dragged: false,
            open_on_drag: true,
            ask_before_clearing: true,
            copy_links: false,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Notes {
    pub large_text: bool,
    /// Begin with the list and not with the last note.
    pub open_list: bool,
}

/// The time in other places. A place is written as the code of its country and its English name,
/// such as "PT Lisbon".
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct World {
    /// Where the user is. Empty means the zone of the computer.
    pub home: String,
    /// The place that was compared last.
    pub other: String,
    pub favourites: Vec<String>,
    /// Working hours: from the beginning of this hour to the beginning of the other one.
    pub work_from: u32,
    pub work_to: u32,
}

impl Default for World {
    fn default() -> Self {
        Self {
            home: String::new(),
            other: String::new(),
            favourites: Vec::new(),
            work_from: 9,
            work_to: 19,
        }
    }
}

impl World {
    /// Whether somebody is at work during this hour. Work at night goes over midnight.
    pub fn works_at(&self, hour: u32) -> bool {
        let (from, to) = (self.work_from, self.work_to);
        if from <= to { (from..to).contains(&hour) } else { hour >= from || hour < to }
    }

    /// Puts a place among the favourites, or takes it out.
    pub fn toggle_favourite(&mut self, place: &str) {
        let before = self.favourites.len();
        self.favourites.retain(|other| other != place);
        if self.favourites.len() == before {
            self.favourites.push(place.to_owned());
        }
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

/// Lengths of a countdown that take one press, in minutes and from short to long.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "Vec<u32>", into = "Vec<u32>")]
pub struct Quick([u32; Quick::MOST]);

impl Quick {
    pub const NONE: Self = Self([0; Self::MOST]);
    pub const MOST: usize = 6;
    pub const LONGEST: u32 = 180;

    pub fn minutes(&self) -> impl Iterator<Item = u32> + '_ {
        self.0.iter().copied().filter(|minutes| *minutes > 0)
    }

    pub fn is_full(&self) -> bool {
        self.minutes().count() == Self::MOST
    }

    /// Nothing happens if there is no room.
    pub fn add(&mut self, minutes: u32) {
        if !self.is_full() {
            *self = self.minutes().chain([minutes]).collect::<Vec<_>>().into();
        }
    }

    pub fn remove(&mut self, minutes: u32) {
        *self = self.minutes().filter(|known| *known != minutes).collect::<Vec<_>>().into();
    }
}

impl Default for Quick {
    fn default() -> Self {
        vec![5, 15, 25, 60].into()
    }
}

impl From<Vec<u32>> for Quick {
    fn from(mut minutes: Vec<u32>) -> Self {
        minutes.retain(|minutes| (1..=Self::LONGEST).contains(minutes));
        minutes.sort_unstable();
        minutes.dedup();
        let mut quick = [0; Self::MOST];
        for (place, minutes) in quick.iter_mut().zip(minutes) {
            *place = minutes;
        }
        Self(quick)
    }
}

impl From<Quick> for Vec<u32> {
    fn from(quick: Quick) -> Self {
        quick.minutes().collect()
    }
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
    /// The next part of a pomodoro begins by itself.
    pub goes_on: bool,
    pub quick: Quick,
    /// The notification at the end stays until somebody presses it.
    pub holds: bool,
    pub on_island: bool,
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
            goes_on: true,
            quick: Quick::default(),
            holds: true,
            on_island: true,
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
            look: Look::default(),
            language: Language::default(),
            trigger: Trigger::default(),
            shortcut: None,
            tray: true,
            bar: Bar::default(),
            menu: Menu::default(),
            panel: PanelRules::default(),
            quick: QuickButtons::default(),
            shortcuts: Shortcuts::default(),
            island: Island::default(),
            modules: Modules::default(),
            sound: Sound::default(),
            mixer: Mixer::default(),
            music: Music::default(),
            system: System::default(),
            disks: Disks::default(),
            load: load::Choices::default(),
            speed: speed::Choices::default(),
            limits: Limits::default(),
            clipboard: Clipboard::default(),
            screen_text: ScreenText::default(),
            cleaning: Cleaning::default(),
            presenting: Presenting::default(),
            layouts: Layouts::default(),
            shelf: Shelf::default(),
            notes: Notes::default(),
            calculator: calc::Choices::default(),
            awake: Awake::default(),
            timer: TimerSettings::default(),
            notices: Notices::default(),
            messages: Messages::default(),
            wheel: Wheel::default(),
            picker: Picker::default(),
            search: Search::default(),
            world: World::default(),
            calendar: Calendar::default(),
            updates: Updates::default(),
            log: log::Choices::default(),
        }
    }
}

impl Settings {
    /// Without a choice, a panel that was opened by a press stays until the next one.
    pub fn closes_on_leave(&self) -> bool {
        self.panel.close_on_leave.unwrap_or(self.trigger == Trigger::Hover)
    }

    /// Whether the notifications hang below the island while the pointer is on it. Where the pointer
    /// opens the panel, there is nothing below the island.
    pub fn lists_messages(&self) -> bool {
        self.messages.on
            && self.style == ShellStyle::Island
            && self.trigger == Trigger::Click
            && self.island.hover == Hover::Messages
    }

    /// The theme for now. `dark` is the appearance of the system.
    pub fn theme_now(&self, dark: bool) -> Theme {
        match (self.look.follow_system, dark) {
            (false, _) => self.theme,
            (true, true) => self.look.evening,
            (true, false) => self.look.day,
        }
    }

    /// Turns that on or off without a change of the colours, as far as possible.
    pub fn follow_system(&mut self, follow: bool, dark: bool) {
        if follow && !self.look.follow_system {
            let (theme, other) = (self.theme, self.theme.counterpart());
            (self.look.evening, self.look.day) =
                if theme.is_dark() { (theme, other) } else { (other, theme) };
        } else if !follow {
            self.theme = self.theme_now(dark);
        }
        self.look.follow_system = follow;
    }

    /// With the system there is one theme for the day and one for the evening.
    pub fn pick_theme(&mut self, theme: Theme) {
        match (self.look.follow_system, theme.is_dark()) {
            (false, _) => self.theme = theme,
            (true, true) => self.look.evening = theme,
            (true, false) => self.look.day = theme,
        }
    }

    pub fn has_theme(&self, theme: Theme) -> bool {
        if self.look.follow_system {
            [self.look.day, self.look.evening].contains(&theme)
        } else {
            self.theme == theme
        }
    }

    pub fn keys(&self, action: KeyAction) -> Option<Shortcut> {
        match action {
            KeyAction::Panel => self.shortcut,
            KeyAction::Wheel => self.wheel.shortcut,
            KeyAction::Picker => self.picker.shortcut,
            KeyAction::Awake => self.shortcuts.awake,
            KeyAction::Timer => self.shortcuts.timer,
            KeyAction::Clipboard => self.shortcuts.clipboard,
            KeyAction::Note => self.shortcuts.note,
            KeyAction::Microphone => self.shortcuts.microphone,
            KeyAction::ScreenText => self.shortcuts.screen_text,
            KeyAction::Cleaning => self.shortcuts.cleaning,
            KeyAction::Relief => self.shortcuts.relief,
            KeyAction::Presenting => self.presenting.shortcut,
            KeyAction::Laser => self.presenting.laser.shortcut,
            KeyAction::Search => self.search.shortcut,
            KeyAction::Window(place) => self.layouts.keys.get(place),
        }
    }

    fn put_keys(&mut self, action: KeyAction, keys: Option<Shortcut>) {
        let place = match action {
            KeyAction::Panel => &mut self.shortcut,
            KeyAction::Wheel => &mut self.wheel.shortcut,
            KeyAction::Picker => &mut self.picker.shortcut,
            KeyAction::Awake => &mut self.shortcuts.awake,
            KeyAction::Timer => &mut self.shortcuts.timer,
            KeyAction::Clipboard => &mut self.shortcuts.clipboard,
            KeyAction::Note => &mut self.shortcuts.note,
            KeyAction::Microphone => &mut self.shortcuts.microphone,
            KeyAction::ScreenText => &mut self.shortcuts.screen_text,
            KeyAction::Cleaning => &mut self.shortcuts.cleaning,
            KeyAction::Relief => &mut self.shortcuts.relief,
            KeyAction::Presenting => &mut self.presenting.shortcut,
            KeyAction::Laser => &mut self.presenting.laser.shortcut,
            KeyAction::Search => &mut self.search.shortcut,
            KeyAction::Window(place) => return self.layouts.keys.set(place, keys),
        };
        *place = keys;
    }

    /// Everything that can have keys.
    pub fn key_actions(&self) -> Vec<KeyAction> {
        let own = self.layouts.own.iter().map(|own| Place::Own(own.id));
        let places = Place::ready().chain(own).map(KeyAction::Window);
        KeyAction::ALL.into_iter().chain(places).collect()
    }

    /// The same keys cannot do two things, so whatever had them before loses them.
    pub fn set_keys(&mut self, action: KeyAction, keys: Option<Shortcut>) {
        for other in self.key_actions() {
            if keys.is_some() && self.keys(other) == keys {
                self.put_keys(other, None);
            }
        }
        self.put_keys(action, keys);
    }

    /// The ready keys for windows whose place has none yet, without those that do something else.
    fn missing_keys(&self, windows: bool) -> Vec<(Place, Shortcut)> {
        let used: Vec<_> =
            self.key_actions().into_iter().filter_map(|action| self.keys(action)).collect();
        let free = |(place, keys): &(Place, Shortcut)| {
            self.layouts.keys.get(*place).is_none() && !used.contains(keys)
        };
        Keys::ready(windows).filter(free).collect()
    }

    /// Whether the ready set would give keys to any place.
    pub fn lacks_ready_keys(&self, windows: bool) -> bool {
        !self.missing_keys(windows).is_empty()
    }

    /// Keys that the user has chosen stay as they are in both directions.
    pub fn use_ready_keys(&mut self, on: bool, windows: bool) {
        if on {
            for (place, keys) in self.missing_keys(windows) {
                self.layouts.keys.set(place, Some(keys));
            }
        } else {
            for (place, keys) in Keys::ready(windows) {
                if self.layouts.keys.get(place) == Some(keys) {
                    self.layouts.keys.set(place, None);
                }
            }
        }
    }

    /// Takes a place of the user away, with its keys and its buttons.
    pub fn remove_own_place(&mut self, id: u32) {
        let place = Place::Own(id);
        self.layouts.own.retain(|own| own.id != id);
        self.layouts.keys.set(place, None);
        self.wheel.forget(&Item::Window(place));
        self.quick.remove(&Item::Window(place));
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

    /// Only what the log needs, because it is there before everything else.
    pub fn log_choices(folder: &Path) -> log::Choices {
        #[derive(Default, Deserialize)]
        #[serde(default)]
        struct Part {
            log: log::Choices,
        }
        let text = fs::read_to_string(folder.join(FILE_NAME)).unwrap_or_default();
        toml::from_str::<Part>(&text).unwrap_or_default().log
    }

    /// Keeps a file that could not be read as `settings.toml.bak`, so that saving does not lose it.
    pub fn set_aside(folder: &Path) -> io::Result<()> {
        let path = folder.join(FILE_NAME);
        match fs::rename(&path, path.with_extension("toml.bak")) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        }
    }

    /// As after the installation. The quick texts stay, because the user has written them.
    pub fn reset(&mut self) {
        let phrases = std::mem::take(&mut self.wheel.phrases);
        *self = Self::default();
        self.wheel.phrases = phrases;
    }

    /// Everything for another computer or another day. The places of programs stay here: they name
    /// the user, and they are different on every computer.
    pub fn export(&self) -> io::Result<String> {
        let mut settings = self.clone();
        settings.take_programs(&Self::default());
        toml::to_string(&settings).map_err(io::Error::other)
    }

    /// Reads what [`Self::export`] has written. Programs run by themselves, so a file from
    /// somebody else must not name any. Those of `self` stay.
    pub fn import(&self, file: &Path) -> io::Result<Self> {
        let wrong = |reason: &str| io::Error::new(io::ErrorKind::InvalidData, reason);
        if fs::metadata(file)?.len() > LONGEST {
            return Err(wrong("the file is too long"));
        }
        let table: toml::Table =
            toml::from_str(&fs::read_to_string(file)?).map_err(|error| wrong(error.message()))?;
        // Other programs use the same format.
        if !table.get("version").is_some_and(toml::Value::is_integer)
            || !table.contains_key("theme")
        {
            return Err(wrong("these are not the settings of NimbTray"));
        }
        let mut settings = Self::carried_over(Self::salvage(table));
        settings.take_programs(self);
        Ok(settings)
    }

    fn take_programs(&mut self, from: &Self) {
        let (to, from) = (&mut self.limits, &from.limits);
        to.claude_program.clone_from(&from.claude_program);
        to.codex_program.clone_from(&from.codex_program);
        to.antigravity_program.clone_from(&from.antigravity_program);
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

    /// Takes over every value that fits, and from a list every part that does.
    fn salvage(table: toml::Table) -> Self {
        let mut known = toml::Table::new();
        let fits = |table: &toml::Table| table.clone().try_into::<Self>().is_ok();
        let fits_in = |name: &str, field: &str, value: toml::Value| {
            let one = toml::Table::from_iter([(field.to_owned(), value)]);
            fits(&toml::Table::from_iter([(name.to_owned(), one.into())]))
        };
        for (name, value) in table {
            let toml::Value::Table(part) = value else {
                let one = toml::Table::from_iter([(name, value)]);
                if fits(&one) {
                    known.extend(one);
                }
                continue;
            };
            let part = part.into_iter().filter_map(|(field, value)| {
                if fits_in(&name, &field, value.clone()) {
                    return Some((field, value));
                }
                let toml::Value::Array(mut items) = value else { return None };
                items.retain(|item| fits_in(&name, &field, vec![item.clone()].into()));
                let value = toml::Value::Array(items);
                fits_in(&name, &field, value.clone()).then_some((field, value))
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
        bar::{BarLook, BatteryText, DiskText, Plan, Reading},
        menu::MenuPart,
        mixer::{self, Change, Lost, Remember},
        notice::{Animation, Place, Size},
        panel::{FirstPage, OnDisplay},
    };

    fn folder(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("nimb-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        folder
    }

    #[test]
    fn a_disk_is_hidden_and_brought_back() {
        let mut disks = Disks::default();
        disks.allow("Backup", false);
        disks.allow("Backup", false);
        assert_eq!(disks.hidden, ["Backup"]);
        assert!(disks.hides("Backup") && !disks.hides("Data"));
        disks.allow("Backup", true);
        assert_eq!(disks, Disks::default());
    }

    #[test]
    fn defaults_are_island_and_dark_glass() {
        let settings = Settings::load(&folder("missing")).unwrap();
        assert_eq!(settings.style, ShellStyle::Island);
        assert_eq!(settings.theme, Theme::NightGlass);
        assert!(!settings.modules.clipboard, "the history must be off until it is asked for");
    }

    #[test]
    fn working_hours_may_go_over_midnight() {
        let hours = |work_from, work_to| {
            let world = World { work_from, work_to, ..Default::default() };
            (0..24).filter(|hour| world.works_at(*hour)).collect::<Vec<_>>()
        };
        assert_eq!(hours(9, 12), [9, 10, 11]);
        assert_eq!(hours(22, 2), [0, 1, 22, 23]);
        assert_eq!(hours(0, 24).len(), 24);
        assert!(hours(9, 9).is_empty());
    }

    #[test]
    fn a_favourite_place_goes_in_and_out() {
        let mut world = World::default();
        world.toggle_favourite("PT Lisbon");
        world.toggle_favourite("JP Tokyo");
        world.toggle_favourite("PT Lisbon");
        assert_eq!(world.favourites, ["JP Tokyo"]);
    }

    #[test]
    fn saved_settings_come_back() {
        let folder = folder("round-trip");
        let settings = Settings {
            theme: Theme::Paper,
            look: Look {
                follow_system: true,
                day: Theme::Paper,
                evening: Theme::Ink,
                accent: Some(crate::look::Colour([1, 171, 255])),
                size: 115,
                transparency: 0,
                motion: crate::look::Motion::None,
            },
            style: ShellStyle::Wide,
            trigger: Trigger::Hover,
            shortcut: Some("alt+Space".parse().unwrap()),
            tray: false,
            bar: Bar {
                on: true,
                look: BarLook::Lines,
                refresh: 7,
                order: vec![Reading::Awake, Reading::Battery],
                shown: vec![Reading::Battery, Reading::Limits],
                battery: BatteryText::Percent,
                disk: DiskText::Used,
                disk_name: "Backup".into(),
                plan: Plan::ChatGpt,
                busy: 85,
                busy_for: 3,
                battery_low: 45,
            },
            menu: Menu {
                rows: vec![MenuPart::Timer, MenuPart::Awake],
                hidden: vec![MenuPart::Wheel],
            },
            island: Island {
                work: Work::Tokens,
                music: false,
                levels: false,
                hide_system_levels: false,
                charger: false,
                order: vec![Happening::Awake, Happening::Music].into(),
                hover: Hover::Work,
                left: Side::Nothing,
                right: Side::Network,
                hide_idle: true,
                hide_full_screen: false,
                spot: Spot::Free { x: 9_000, y: 2_500 },
            },
            modules: Modules {
                system: false,
                clipboard: true,
                timer: false,
                wheel: false,
                world: false,
                ..Default::default()
            },
            sound: Sound {
                step: 3,
                volume: false,
                microphone: false,
                brightness: false,
                outputs: false,
            },
            mixer: Mixer {
                programs: false,
                limit: 330,
                remember: Remember::WhileOpen,
                in_calls: true,
                lost: Lost::Everywhere,
                microphone: false,
                hold_microphone: true,
                changed: vec![
                    Change { percent: 140, ..Change::new("com.example.player", "Player") },
                    Change {
                        muted: true,
                        output: Some(mixer::Place { id: "ears".into(), name: "Headphones".into() }),
                        in_calls: true,
                        ..Change::new("com.example.game", "Game")
                    },
                ],
            },
            music: Music {
                cover: false,
                progress: false,
                player: false,
                skip: 45,
                hide_after: 0,
                hidden_apps: vec!["com.example.player".into()],
            },
            system: System {
                processor: false,
                fahrenheit: true,
                refresh: 5,
                warn_hot: true,
                hot: 200,
                low_disk: 100,
                ..Default::default()
            },
            disks: Disks { network: false, hidden: vec!["Backup".into()] },
            speed: speed::Choices {
                seconds: 20,
                most: 300,
                always_asks: true,
                bytes: true,
                kept: 0,
                hidden: vec![speed::Task::Games],
            },
            load: load::Choices {
                relief: true,
                button: false,
                start: 70,
                slow: load::Limit::Share(50),
                notify: false,
                sign: false,
                spared: vec!["Music".into()],
                always: vec![load::Always { program: "cargo".into(), limit: load::Limit::Ease }],
            },
            limits: Limits {
                gemini: false,
                gauge: Gauge::Rings,
                codex_program: "/opt/codex".into(),
                ..Default::default()
            },
            screen_text: ScreenText {
                lines: crate::screen_text::Lines::One,
                language: Some("ru-RU".into()),
            },
            cleaning: Cleaning { dark: false, dark_again: 12, end_after: 0 },
            clipboard: Clipboard {
                keep_days: 7,
                max_entries: 1000,
                pictures: false,
                files: false,
                on_press: OnPress::Paste,
                excluded_apps: vec!["com.example.app".into()],
            },
            shelf: Shelf {
                keep_days: 7,
                remove_dragged: true,
                open_on_drag: false,
                ask_before_clearing: false,
                copy_links: true,
            },
            notes: Notes { large_text: true, open_list: true },
            calculator: calc::Choices {
                currencies: vec!["THB".into(), "USD".into()],
                history: false,
                decimals: 4,
            },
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
                left_out: vec!["Desk 1".into()],
                notices_at_pointer: false,
                spots: [("Desk 1".into(), Spot::Free { x: 100, y: 0 })].into(),
                first_page: FirstPage::Home,
                close_on_leave: Some(false),
                home: vec![HomePart::Timer],
                hidden: vec![HomePart::Music],
                pages: vec![crate::panel::Page::Notes],
            },
            quick: QuickButtons {
                items: vec![crate::wheel::Item::Timer.into()],
                shown: Some(vec![crate::wheel::Item::Timer]),
                in_row: 9,
                captions: false,
                shot: crate::quick::Shot::Window,
                shot_to_file: true,
                minutes: 40,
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
                goes_on: false,
                quick: vec![90, 3].into(),
                holds: false,
                on_island: false,
            },
            notices: Notices {
                size: Size::Minimal,
                place: Place::Middle,
                animation: Animation::Drop,
                stay: 0,
                timer: false,
                ai_after: 0,
                low_battery: 33,
                full_battery: 95,
                quiet_full_screen: false,
                quiet_focus: false,
                quiet_hours: true,
                quiet_from: crate::notice::Clock::new(22 * 60 + 30).unwrap(),
                quiet_to: crate::notice::Clock::new(7 * 60 + 5).unwrap(),
                ..Default::default()
            },
            messages: {
                let mut messages = Messages { keep: 0, volume: 35, ..Default::default() };
                messages.change("Mail", |rule| rule.urgent = true);
                messages.change("Чат, \"личный\"", |rule| rule.tune = Some("Pop".into()));
                messages
            },
            world: World {
                home: "TH Phuket".into(),
                other: "PT Lisbon".into(),
                favourites: vec!["JP Tokyo".into(), "BR São Paulo".into()],
                work_from: 22,
                work_to: 6,
            },
            updates: Updates { check: false, install: true },
            log: log::Choices { on: false, events: false },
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
    fn a_kept_file_brings_everything_but_the_programs() {
        let folder = folder("import");
        fs::create_dir_all(&folder).unwrap();
        let file = folder.join("kept.toml");
        let program = |path: &str| Limits { claude_program: path.into(), ..Default::default() };
        let mine = Settings { limits: program("/mine/claude"), ..Default::default() };
        let theirs =
            Settings { theme: Theme::Ink, limits: program("/theirs/claude"), ..Default::default() };
        let text = theirs.export().unwrap();
        assert!(!text.contains("theirs"), "the place of a program names its user");
        fs::write(&file, text).unwrap();
        let expected = Settings { theme: Theme::Ink, ..mine.clone() };
        assert_eq!(mine.import(&file).unwrap(), expected);
        // Even if somebody has written one into it.
        let text = "version = 1\ntheme = \"ink\"\n[limits]\nclaude_program = \"/x\"\n\
                    claude-program = \"/x\"\n[music]\ncover = \"sometimes\"\n";
        fs::write(&file, text).unwrap();
        assert_eq!(mine.import(&file).unwrap(), expected);
        let long = "#".repeat(LONGEST as usize + 1);
        for wrong in ["", "version =", "[package]\nversion = \"1\"\n", "version = 1\n", &long] {
            fs::write(&file, wrong).unwrap();
            assert!(mine.import(&file).is_err(), "{}", &wrong[..wrong.len().min(20)]);
        }
        fs::write(&file, b"version = 1\ntheme = \"\xff\"").unwrap();
        assert!(mine.import(&file).is_err());
        assert!(mine.import(&folder.join("missing")).is_err());
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_reset_keeps_what_the_user_has_written() {
        let mut settings = Settings { theme: Theme::Paper, tray: false, ..Default::default() };
        settings.wheel.phrases = vec!["On my way".into()];
        settings.wheel.four_fingers = !settings.wheel.four_fingers;
        settings.reset();
        assert_eq!(settings.wheel.phrases, ["On my way"]);
        settings.wheel.phrases = Settings::default().wheel.phrases;
        assert_eq!(settings, Settings::default());
    }

    #[test]
    fn the_theme_goes_with_the_system() {
        let mut settings = Settings { theme: Theme::Ink, ..Default::default() };
        settings.follow_system(true, true);
        assert_eq!(
            (settings.theme_now(true), settings.theme_now(false)),
            (Theme::Ink, Theme::Paper)
        );
        // Again, which changes nothing.
        settings.pick_theme(Theme::DayGlass);
        settings.follow_system(true, true);
        assert_eq!(settings.theme_now(false), Theme::DayGlass);
        let chosen = Theme::ALL.map(|theme| settings.has_theme(theme));
        assert_eq!(chosen, [false, true, true, false]);
        settings.follow_system(false, false);
        assert_eq!((settings.theme, settings.theme_now(true)), (Theme::DayGlass, Theme::DayGlass));
        settings.follow_system(true, false);
        assert_eq!(settings.theme_now(true), Theme::NightGlass);
    }

    #[test]
    fn what_goes_on_has_an_order_of_its_own() {
        use Happening::{Awake, Charger, Levels, Messages, Music, Timer, Work};

        let mut order = Order::from(vec![Work, Work, Timer, Work]);
        let list = |order: Order| Vec::from(order);
        assert_eq!(list(order), [Levels, Charger, Work, Messages, Music, Awake, Timer]);
        assert!(order.puts_first(Work, Timer) && !order.puts_first(Awake, Music));
        // As version 0.1.1 has written it, before there were notifications.
        let older = vec![Levels, Charger, Timer, Work, Music, Awake];
        assert_eq!(list(older.into()), list(Order::USUAL));
        order = vec![Work, Timer, Levels, Charger, Messages, Music, Awake].into();
        order.move_line(6, 1);
        assert_eq!(list(order), [Work, Awake, Timer, Levels, Charger, Messages, Music]);
        order.move_line(1, 3);
        let moved = [Work, Timer, Levels, Awake, Charger, Messages, Music];
        assert_eq!(list(order), moved);
        order.move_line(0, 7);
        assert_eq!(list(order), moved, "no such place");
        assert_eq!(list(Vec::new().into()), list(Order::default()));
        let all = vec![Awake, Messages, Music, Work, Timer, Charger, Levels];
        assert_eq!(list(all.clone().into()), all);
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
        let with_letters = || KeyAction::ALL.into_iter().zip('a'..='z');
        assert_eq!(with_letters().count(), KeyAction::ALL.len(), "a letter for each");
        for (action, letter) in with_letters() {
            settings.set_keys(action, keys(&format!("ctrl+{letter}")));
        }
        for (action, letter) in with_letters() {
            assert_eq!(settings.keys(action), keys(&format!("ctrl+{letter}")), "{action:?}");
        }
        settings.set_keys(KeyAction::Note, keys("ctrl+a"));
        assert_eq!(settings.keys(KeyAction::Note), keys("ctrl+a"));
        assert_eq!(settings.keys(KeyAction::Panel), None, "the note has them now");
        settings.set_keys(KeyAction::Note, None);
        assert_eq!(settings.keys(KeyAction::Note), None);
        assert_eq!(settings.keys(KeyAction::Search), keys("ctrl+b"));
    }

    #[test]
    fn places_for_windows_have_keys_like_everything_else() {
        use crate::tiling::Place;

        let mut settings = Settings::default();
        let keys = |text: &str| Some(text.parse().unwrap());
        assert!(settings.lacks_ready_keys(false));
        settings.set_keys(KeyAction::Presenting, keys("ctrl+alt+c"));
        settings.set_keys(KeyAction::Window(Place::Full), keys("ctrl+alt+f"));
        settings.use_ready_keys(true, false);
        let of = |settings: &Settings, place| settings.keys(KeyAction::Window(place));
        assert_eq!(of(&settings, Place::LeftHalf), keys("ctrl+alt+left"));
        assert_eq!(of(&settings, Place::Full), keys("ctrl+alt+f"), "chosen by the user");
        assert_eq!(of(&settings, Place::Middle), None, "the keys do something else");
        assert!(!settings.lacks_ready_keys(false), "nothing more can be given");
        settings.set_keys(KeyAction::Note, keys("ctrl+alt+left"));
        assert_eq!(of(&settings, Place::LeftHalf), None, "the note has them now");
        settings.use_ready_keys(false, false);
        assert_eq!(settings.layouts.keys.count(), 1, "only the ones of the user are left");
        assert_eq!(settings.keys(KeyAction::Presenting), keys("ctrl+alt+c"));
    }

    #[test]
    fn a_place_of_the_user_goes_with_everything_that_leads_there() {
        use crate::tiling::{Corner, Extent, Own, Place};

        let mut settings = Settings::default();
        let own = Own {
            id: 0,
            name: "Mail".into(),
            width: Extent::Percent(60),
            height: Extent::Points(900),
            corner: Corner::Right,
        };
        let id = settings.layouts.save_own(own, None).unwrap();
        let (place, item) = (Place::Own(id), Item::Window(Place::Own(id)));
        settings.set_keys(KeyAction::Window(place), Some("ctrl+alt+5".parse().unwrap()));
        settings.set_keys(KeyAction::Window(Place::Full), Some("ctrl+alt+5".parse().unwrap()));
        assert_eq!(settings.keys(KeyAction::Window(place)), None, "one place for the keys");
        settings.set_keys(KeyAction::Window(place), Some("ctrl+alt+5".parse().unwrap()));
        settings.wheel.items = vec![
            item.clone().into(),
            Item::Folder(vec![item.clone().into(), Item::Window(Place::Full).into()]).into(),
        ];
        settings.quick.add(item.into(), |_| true);
        let text = toml::to_string(&settings).unwrap();
        assert_eq!(toml::from_str::<Settings>(&text).unwrap(), settings);
        settings.remove_own_place(id);
        assert!(!toml::to_string(&settings).unwrap().contains("own-"));
        assert_eq!(settings.wheel.items.len(), 1);
        assert_eq!(settings.wheel.buttons(Some(0)).len(), 1);
    }

    #[test]
    fn a_heat_limit_keeps_its_place_in_another_unit() {
        let mut system = System::default();
        system.set_fahrenheit(true);
        assert_eq!(system.hot, 203);
        assert!((system.hot_celsius() - 95.0).abs() < 0.01);
        system.hot = 200;
        system.set_fahrenheit(true);
        assert_eq!(system.hot, 200, "nothing has changed");
        system.set_fahrenheit(false);
        assert_eq!((system.hot, system.hot_celsius()), (93, 93.0));
    }

    #[test]
    fn quick_lengths_are_sorted_and_few() {
        let minutes = |quick: Quick| quick.minutes().collect::<Vec<_>>();
        let mut quick = Quick::default();
        assert_eq!(minutes(quick), [5, 15, 25, 60]);
        quick.add(10);
        quick.add(10);
        quick.add(0);
        quick.add(Quick::LONGEST + 1);
        assert_eq!(minutes(quick), [5, 10, 15, 25, 60]);
        quick.add(1);
        assert!(quick.is_full());
        quick.add(2);
        quick.remove(60);
        assert_eq!(minutes(quick), [1, 5, 10, 15, 25]);
        for known in minutes(quick) {
            quick.remove(known);
        }
        assert_eq!(minutes(quick), [0; 0], "all of them may go");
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
    fn a_list_loses_only_what_nobody_knows() {
        let folder = folder("lists");
        fs::create_dir_all(&folder).unwrap();
        let text = "[panel]\nhome = [\"limits\", \"weather\", \"music\"]\n";
        fs::write(folder.join(FILE_NAME), text).unwrap();
        let settings = Settings::load(&folder).unwrap();
        assert_eq!(settings.panel.home, [HomePart::Limits, HomePart::Music]);
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn unread_settings_are_kept_aside() {
        let folder = folder("aside");
        Settings::set_aside(&folder).unwrap();
        fs::create_dir_all(&folder).unwrap();
        Settings::set_aside(&folder).unwrap();
        fs::write(folder.join(FILE_NAME), "style = \"wide\"").unwrap();
        Settings::set_aside(&folder).unwrap();
        Settings::default().save(&folder).unwrap();
        let kept = fs::read_to_string(folder.join("settings.toml.bak")).unwrap();
        assert_eq!(kept, "style = \"wide\"");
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
