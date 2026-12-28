//! The readings beside the icon in the menu bar: which there are, what they say, and when it is
//! time to look at one.
//!
//! A new one needs a place in [`Reading`], a [`Value`] with its text in [`Value::face`], a short
//! name in [`Words`], and somebody who knows the value.

use std::{collections::HashMap, hash::Hash, time::Duration};

use serde::{Deserialize, Serialize};

use crate::settings::Settings;

const MINUTE: u64 = 60;
const HOUR: u64 = 60 * 60;
/// Shown until the first value is known.
const UNKNOWN: &str = "–";
/// Keeps a number and its unit together. Nothing breaks a line here, but a reader may.
const SPACE: char = '\u{a0}';

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Reading {
    Processor,
    Memory,
    Temperature,
    Battery,
    Network,
    Disk,
    Limits,
    Timer,
    Awake,
}

impl Reading {
    /// The order of a new installation.
    pub const ALL: [Self; 9] = [
        Self::Processor,
        Self::Memory,
        Self::Temperature,
        Self::Battery,
        Self::Network,
        Self::Disk,
        Self::Limits,
        Self::Timer,
        Self::Awake,
    ];

    /// Whether somebody has to look again and again. The others change with an event.
    pub fn is_measured(self) -> bool {
        matches!(
            self,
            Self::Processor | Self::Memory | Self::Temperature | Self::Network | Self::Disk
        )
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum BarLook {
    /// A sign with a number beside it.
    #[default]
    Sign,
    /// A short name above a small number.
    Lines,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum BatteryText {
    /// The time until it is empty or full.
    #[default]
    Left,
    Percent,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum DiskText {
    /// The room that is left.
    #[default]
    Free,
    /// The part that is taken.
    Used,
}

/// Whose limit is shown.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Plan {
    #[default]
    Claude,
    ChatGpt,
    Gemini,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Bar {
    pub on: bool,
    pub look: BarLook,
    /// Seconds between two measurements.
    pub refresh: u32,
    /// From left to right, see [`Self::order`].
    pub order: Vec<Reading>,
    /// Those of them that the user wants to see.
    pub shown: Vec<Reading>,
    pub battery: BatteryText,
    pub disk: DiskText,
    /// Which one, by its name. Empty is the disk of the system.
    pub disk_name: String,
    pub plan: Plan,
    /// The processor is orange above this percentage, once it has lasted this many seconds.
    pub busy: u32,
    pub busy_for: u32,
    /// The battery is orange when it lasts for fewer minutes.
    pub battery_low: u32,
}

impl Default for Bar {
    fn default() -> Self {
        Self {
            on: false,
            look: BarLook::default(),
            refresh: 2,
            order: Reading::ALL.to_vec(),
            shown: Vec::new(),
            battery: BatteryText::default(),
            disk: DiskText::default(),
            disk_name: String::new(),
            plan: Plan::default(),
            busy: 90,
            busy_for: 10,
            battery_low: 20,
        }
    }
}

impl Bar {
    /// Every reading once, also when the file repeats one or comes from a version that had fewer.
    pub fn order(&self) -> Vec<Reading> {
        let mut order = Vec::with_capacity(Reading::ALL.len());
        for reading in self.order.iter().chain(&Reading::ALL) {
            if !order.contains(reading) {
                order.push(*reading);
            }
        }
        order
    }

    pub fn shows(&self, reading: Reading) -> bool {
        self.shown.contains(&reading)
    }

    pub fn show(&mut self, reading: Reading, shown: bool) {
        self.shown.retain(|other| *other != reading);
        if shown {
            self.shown.push(reading);
        }
    }

    /// Nothing is chosen after the installation, so the first press shows what most people look for.
    pub fn switch(&mut self, on: bool) {
        self.on = on;
        if on && self.shown.is_empty() {
            self.shown = vec![Reading::Processor, Reading::Memory, Reading::Battery];
        }
    }

    /// Puts a reading where another one is, and the ones in between move along.
    pub fn move_reading(&mut self, reading: Reading, to: Reading) {
        let mut order = self.order();
        let place = |wanted| order.iter().position(|reading| *reading == wanted);
        if let (Some(from), Some(to)) = (place(reading), place(to)) {
            let reading = order.remove(from);
            order.insert(to, reading);
            self.order = order;
        }
    }

    /// What is wanted in the bar, from left to right.
    pub fn wanted(&self) -> Vec<Reading> {
        let mut wanted = if self.on { self.order() } else { Vec::new() };
        wanted.retain(|reading| self.shows(*reading));
        wanted
    }

    pub fn wants(&self, reading: Reading) -> bool {
        self.on && self.shows(reading)
    }
}

impl Settings {
    /// What stands in the bar now, from left to right. Nothing without the icon, and nothing from
    /// a function that is switched off.
    pub fn bar_readings(&self) -> Vec<Reading> {
        let mut wanted = if self.tray { self.bar.wanted() } else { Vec::new() };
        wanted.retain(|reading| self.can_read(*reading));
        wanted
    }

    /// Whether the function that knows this is on.
    pub fn can_read(&self, reading: Reading) -> bool {
        match reading {
            Reading::Limits => self.modules.limits,
            Reading::Timer => self.modules.timer,
            _ => true,
        }
    }

    /// Whoever wants to see a reading wants all that it needs.
    pub fn show_in_bar(&mut self, reading: Reading, shown: bool) {
        self.bar.show(reading, shown);
        if !shown {
            return;
        }
        self.tray = true;
        self.bar.on = true;
        match reading {
            Reading::Limits => {
                self.modules.limits = true;
                self.follow_plan(self.bar.plan);
            }
            Reading::Timer => self.modules.timer = true,
            _ => {}
        }
    }

    /// Shows the limit of this plan, which has to be asked for then.
    pub fn follow_plan(&mut self, plan: Plan) {
        self.bar.plan = plan;
        *match plan {
            Plan::Claude => &mut self.limits.claude,
            Plan::ChatGpt => &mut self.limits.chatgpt,
            Plan::Gemini => &mut self.limits.gemini,
        } = true;
    }
}

/// How the language of the user writes what stands in the bar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Words {
    /// Between the whole part of a number and the rest.
    pub point: char,
    pub kilobytes: String,
    pub megabytes: String,
    pub gigabytes: String,
    pub terabytes: String,
    pub minutes: String,
    pub seconds: String,
    /// The names above the numbers.
    pub processor: String,
    pub memory: String,
    pub temperature: String,
    pub battery: String,
    pub network: String,
    pub disk: String,
    pub timer: String,
    pub awake: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Charge {
    Charging,
    Discharging,
    /// Full, or held at a limit.
    Resting,
}

/// What somebody has found out. Shares go from 0 to 1.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Value {
    Processor {
        /// Known after the second look.
        share: Option<f32>,
        /// It has been above the limit for long enough, see [`Lasting`].
        busy: bool,
    },
    Memory {
        share: Option<f32>,
        /// The system says that it runs out.
        short: bool,
    },
    Temperature {
        /// In the unit of the user.
        degrees: Option<f32>,
        hot: bool,
    },
    Network {
        /// Bytes per second that come and go.
        rates: Option<(f64, f64)>,
    },
    Disk {
        /// In the gigabytes of the system.
        free: f64,
        total: f64,
        text: DiskText,
        low: bool,
    },
    Battery {
        share: Option<f32>,
        charge: Charge,
        /// Until it is empty or full. The system needs a few minutes to find out.
        left: Option<Duration>,
        text: BatteryText,
        /// Minutes, below which it is time for the charger.
        low: u32,
    },
    Limits {
        plan: Plan,
        /// The part to show, used or left.
        share: Option<f32>,
        short: bool,
    },
    Timer {
        clock: Clock,
        /// The time is up, and nobody has seen it yet.
        over: bool,
    },
    Awake {
        /// Until the computer may sleep again, if there is an end.
        left: Option<Clock>,
    },
}

/// Seconds that are left or have passed. The bar shows whole minutes until the last one, so that
/// a timer of an hour does not draw a new picture every second.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Clock {
    pub seconds: u64,
    /// A stopwatch.
    pub up: bool,
}

impl Clock {
    pub fn down(seconds: u64) -> Self {
        Self { seconds, up: false }
    }

    /// What is left is rounded up and what has passed is rounded down, as on every clock.
    fn minutes(self) -> u64 {
        if self.up { self.seconds / MINUTE } else { self.seconds.div_ceil(MINUTE) }
    }

    fn text(self, words: &Words) -> String {
        if self.seconds < MINUTE {
            return format!("{}{SPACE}{}", self.seconds, words.seconds);
        }
        match self.minutes() {
            minutes if minutes < 60 => format!("{minutes}{SPACE}{}", words.minutes),
            minutes => hours(minutes),
        }
    }

    /// Seconds until the text is another one.
    pub fn changes_in(self) -> u64 {
        match self.seconds {
            seconds if self.up && seconds >= MINUTE => MINUTE - seconds % MINUTE,
            seconds if !self.up && seconds > MINUTE => (seconds - 1) % MINUTE + 1,
            _ => 1,
        }
    }
}

/// One reading as it stands in the bar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Face {
    pub text: Text,
    /// The place that is kept for the text, so that nothing moves with every number.
    pub least: String,
    /// It is time to look at it.
    pub urgent: bool,
    /// Above the number if there is no sign, and for people who listen to the bar.
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Text {
    /// The sign says it all.
    None,
    One(String),
    /// Two small lines in every look.
    Two(String, String),
}

impl Value {
    pub fn reading(&self) -> Reading {
        match self {
            Self::Processor { .. } => Reading::Processor,
            Self::Memory { .. } => Reading::Memory,
            Self::Temperature { .. } => Reading::Temperature,
            Self::Network { .. } => Reading::Network,
            Self::Disk { .. } => Reading::Disk,
            Self::Battery { .. } => Reading::Battery,
            Self::Limits { .. } => Reading::Limits,
            Self::Timer { .. } => Reading::Timer,
            Self::Awake { .. } => Reading::Awake,
        }
    }

    pub fn face(&self, words: &Words) -> Face {
        let one = |text: Option<String>, least: &str, urgent: bool, name: &str| Face {
            text: Text::One(text.unwrap_or_else(|| UNKNOWN.to_owned())),
            least: least.to_owned(),
            urgent,
            name: name.to_owned(),
        };
        match *self {
            Self::Processor { share, busy } => {
                one(share.map(percent), "00%", busy, &words.processor)
            }
            Self::Memory { share, short } => one(share.map(percent), "00%", short, &words.memory),
            Self::Temperature { degrees, hot } => {
                let text = degrees.map(|degrees| format!("{:.0}°", degrees.round()));
                one(text, "00°", hot, &words.temperature)
            }
            Self::Network { rates } => {
                let line = |bytes: Option<f64>, arrow: char| {
                    let text = bytes.map(|bytes| rate(bytes, words));
                    format!("{}{SPACE}{arrow}", text.as_deref().unwrap_or(UNKNOWN))
                };
                let received = line(rates.map(|(received, _)| received), '↓');
                let sent = line(rates.map(|(_, sent)| sent), '↑');
                Face {
                    text: Text::Two(received, sent),
                    least: format!("000{SPACE}{}{SPACE}↓", words.kilobytes),
                    urgent: false,
                    name: words.network.clone(),
                }
            }
            Self::Disk { free, total, text, low } => match text {
                DiskText::Free => {
                    let least = format!("000{SPACE}{}", words.gigabytes);
                    one(Some(gigabytes(free, words)), &least, low, &words.disk)
                }
                DiskText::Used => {
                    let used = (total > 0.0).then(|| percent(((total - free) / total) as f32));
                    one(used, "00%", low, &words.disk)
                }
            },
            Self::Battery { share, charge, left, text, low } => {
                let left = left.filter(|_| charge != Charge::Resting);
                let minutes = left.map(|left| left.as_secs() / MINUTE);
                let urgent = charge == Charge::Discharging
                    && minutes.is_some_and(|minutes| minutes < low.into());
                let share = share.map(percent);
                match minutes.filter(|_| text == BatteryText::Left) {
                    Some(minutes) => one(Some(hours(minutes)), "0:00", urgent, &words.battery),
                    None => one(share, "00%", urgent, &words.battery),
                }
            }
            Self::Limits { plan, share, short } => {
                one(share.map(percent), "00%", short, plan.name())
            }
            Self::Timer { clock, over } => one(Some(clock.text(words)), "", over, &words.timer),
            Self::Awake { left } => match left {
                Some(clock) => one(Some(clock.text(words)), "", false, &words.awake),
                None => Face {
                    text: Text::None,
                    least: String::new(),
                    urgent: false,
                    name: words.awake.clone(),
                },
            },
        }
    }
}

impl Plan {
    /// The names of the products are the same in every language.
    pub fn name(self) -> &'static str {
        match self {
            Self::Claude => "CLAUDE",
            Self::ChatGpt => "GPT",
            Self::Gemini => "GEMINI",
        }
    }
}

fn percent(share: f32) -> String {
    format!("{:.0}%", (share.clamp(0.0, 1.0) * 100.0).round())
}

/// One digit behind the point where there is only one before it.
fn digits(number: f64, words: &Words) -> String {
    if number < 9.95 {
        format!("{number:.1}").replace('.', words.point.encode_utf8(&mut [0; 4]))
    } else {
        format!("{number:.0}")
    }
}

fn rate(bytes: f64, words: &Words) -> String {
    let bytes = bytes.max(0.0);
    if bytes < 999_500.0 {
        format!("{:.0}{SPACE}{}", bytes / 1e3, words.kilobytes)
    } else if bytes < 999_500_000.0 {
        format!("{}{SPACE}{}", digits(bytes / 1e6, words), words.megabytes)
    } else {
        format!("{}{SPACE}{}", digits(bytes / 1e9, words), words.gigabytes)
    }
}

fn gigabytes(number: f64, words: &Words) -> String {
    let number = number.max(0.0);
    if number < 999.5 {
        format!("{}{SPACE}{}", digits(number, words), words.gigabytes)
    } else {
        format!("{}{SPACE}{}", digits(number / 1000.0, words), words.terabytes)
    }
}

fn hours(minutes: u64) -> String {
    format!("{}:{:02}", minutes / (HOUR / MINUTE), minutes % (HOUR / MINUTE))
}

/// Notices when something has held for long enough without a break.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Lasting {
    since: Option<Duration>,
}

impl Lasting {
    /// `now` comes from any clock that only goes forward.
    pub fn step(&mut self, holds: bool, now: Duration, needed: Duration) -> bool {
        self.since = holds.then(|| self.since.unwrap_or(now));
        self.since.is_some_and(|since| now.saturating_sub(since) >= needed)
    }
}

/// What to draw for one reading.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Part {
    pub reading: Reading,
    /// The outline of the sign on a grid of 24 by 24, or nothing.
    pub sign: String,
    pub text: PartText,
    pub least: String,
    pub urgent: bool,
    /// For people who listen to the bar.
    pub spoken: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PartText {
    None,
    /// As large as the clock of the system.
    Large(String),
    /// A small name above a small number, both in the middle.
    Named(String, String),
    /// Two small lines that end at the same place.
    Pair(String, String),
}

impl Face {
    pub fn part(self, reading: Reading, look: BarLook, sign: &str) -> Part {
        let spoken = match &self.text {
            Text::None => self.name.clone(),
            Text::One(text) => format!("{} {text}", self.name),
            Text::Two(first, second) => format!("{} {first} {second}", self.name),
        };
        let (sign, text) = match (self.text, look) {
            // Its arrows are signs enough.
            (Text::Two(first, second), _) => (String::new(), PartText::Pair(first, second)),
            (Text::None, _) => (sign.to_owned(), PartText::None),
            (Text::One(text), BarLook::Sign) => (sign.to_owned(), PartText::Large(text)),
            (Text::One(text), BarLook::Lines) => (String::new(), PartText::Named(self.name, text)),
        };
        Part { reading, sign, text, least: self.least, urgent: self.urgent, spoken }
    }
}

/// How many of the readings fit beside the icon, from the first one on. Those at the end go first,
/// and the icon always stays.
pub fn fitting(icon: f64, widths: &[f64], gap: f64, room: f64) -> usize {
    let mut taken = icon;
    widths
        .iter()
        .take_while(|width| {
            taken += gap + **width;
            taken <= room
        })
        .count()
}

/// What is known about the room for the readings. The system hides everything, the icon as well,
/// when there is too little of it, for example beside the long menus of an application. It never
/// says how much there is, so that is learned for every application.
#[derive(Debug)]
pub struct Room<App> {
    /// Where the item ends, once it has a place.
    right: Option<f64>,
    /// How many readings were not too many, where all of them were, and where the item ended then.
    most: HashMap<App, (usize, f64)>,
    /// Not even the icon can be seen, so the width is not the reason.
    away: bool,
}

impl<App> Default for Room<App> {
    fn default() -> Self {
        Self { right: None, most: HashMap::new(), away: false }
    }
}

impl<App: Eq + Hash> Room<App> {
    /// Other readings have other widths.
    pub fn forget(&mut self) {
        self.most.clear();
    }

    /// The item stands still and can be seen. It ends at `right`.
    pub fn seen(&mut self, right: f64) {
        self.right = Some(right);
        if std::mem::take(&mut self.away) {
            self.forget();
        }
        // A number that gets longer does not move this end, only the neighbours do. It is worth
        // another try only with more room than before, or a neighbour that changes all the time
        // would make the readings come and go.
        self.most.retain(|_, (_, end)| right < *end + 0.5);
    }

    /// The item stands still and cannot be seen, with this many readings in it.
    pub fn hidden(&mut self, count: usize, app: App) {
        match count.checked_sub(1) {
            Some(fewer) => _ = self.most.insert(app, (fewer, self.right.unwrap_or_default())),
            None => self.away = true,
        }
    }

    /// Where the item ends. `None` while only the icon should be there: it finds the place.
    pub fn right(&self) -> Option<f64> {
        self.right.filter(|_| !self.away)
    }

    /// How many readings there may be at most in front of this application.
    pub fn most(&self, app: impl FnOnce() -> App) -> usize {
        if self.most.is_empty() {
            return usize::MAX;
        }
        self.most.get(&app()).map_or(usize::MAX, |(most, _)| *most)
    }
}

/// Which reading is under a point, measured from the left edge of the icon. `None` for the icon.
/// The gap between two of them belongs to both halves, so there is no dead place.
pub fn pressed(icon: f64, widths: &[f64], gap: f64, x: f64) -> Option<usize> {
    let mut end = icon + gap / 2.0;
    if x < end || widths.is_empty() {
        return None;
    }
    for (index, width) in widths.iter().enumerate() {
        end += width + gap;
        if x < end {
            return Some(index);
        }
    }
    Some(widths.len() - 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn english() -> Words {
        let word = str::to_owned;
        Words {
            point: '.',
            kilobytes: word("KB"),
            megabytes: word("MB"),
            gigabytes: word("GB"),
            terabytes: word("TB"),
            minutes: word("min"),
            seconds: word("s"),
            processor: word("CPU"),
            memory: word("MEM"),
            temperature: word("TEMP"),
            battery: word("POWER"),
            network: word("NET"),
            disk: word("DISK"),
            timer: word("TIMER"),
            awake: word("AWAKE"),
        }
    }

    fn russian() -> Words {
        let word = str::to_owned;
        Words { point: ',', kilobytes: word("КБ"), megabytes: word("МБ"), ..english() }
    }

    /// The text with ordinary spaces.
    fn text(value: Value) -> String {
        match value.face(&english()).text {
            Text::None => String::new(),
            Text::One(text) => text,
            Text::Two(first, second) => format!("{first}/{second}"),
        }
        .replace(SPACE, " ")
    }

    fn battery(charge: Charge, minutes: Option<u64>) -> Value {
        Value::Battery {
            share: Some(0.614),
            charge,
            left: minutes.map(|minutes| Duration::from_secs(minutes * 60)),
            text: BatteryText::Left,
            low: 20,
        }
    }

    #[test]
    fn nothing_is_shown_after_the_installation() {
        let bar = Bar::default();
        assert!(!bar.on && bar.wanted().is_empty() && bar.shown.is_empty());
        assert_eq!(bar.refresh, 2);
        let mut on = Bar { on: true, ..bar };
        assert!(on.wanted().is_empty(), "each has a switch of its own");
        on.switch(true);
        assert_eq!(on.wanted(), [Reading::Processor, Reading::Memory, Reading::Battery]);
        on.shown = vec![Reading::Timer];
        on.switch(false);
        assert!(on.wanted().is_empty());
        on.switch(true);
        assert_eq!(on.wanted(), [Reading::Timer], "the choice of the user stays");
    }

    #[test]
    fn the_order_is_the_one_of_the_user() {
        use Reading::{Battery, Memory, Network, Processor};

        let mut bar = Bar { on: true, order: vec![Battery, Battery], ..Bar::default() };
        assert_eq!(bar.order().len(), Reading::ALL.len(), "every one is there once");
        assert_eq!(bar.order()[..2], [Battery, Processor]);
        for reading in [Network, Memory, Battery, Battery] {
            bar.show(reading, true);
        }
        assert_eq!(bar.wanted(), [Battery, Memory, Network]);
        bar.move_reading(Battery, Network);
        assert_eq!(bar.wanted(), [Memory, Network, Battery]);
        bar.move_reading(Network, Processor);
        assert_eq!(bar.wanted(), [Network, Memory, Battery]);
        bar.show(Memory, false);
        assert_eq!(bar.wanted(), [Network, Battery]);
        assert!(bar.wants(Battery) && !bar.wants(Memory));
        bar.on = false;
        assert!(bar.wanted().is_empty() && !bar.wants(Battery) && bar.shows(Battery));
    }

    #[test]
    fn a_reading_brings_what_it_needs() {
        let mut settings = Settings { tray: false, ..Settings::default() };
        settings.modules.limits = false;
        settings.limits.gemini = false;
        settings.bar.plan = Plan::Gemini;
        settings.show_in_bar(Reading::Limits, true);
        assert_eq!(settings.bar_readings(), [Reading::Limits]);
        assert!(settings.tray && settings.modules.limits && settings.limits.gemini);
        settings.modules.limits = false;
        assert!(settings.bar_readings().is_empty(), "nobody asks for a limit then");
        settings.show_in_bar(Reading::Memory, true);
        settings.tray = false;
        assert!(settings.bar_readings().is_empty(), "the icon has gone, and they go with it");
        settings.show_in_bar(Reading::Limits, false);
        assert!(!settings.tray, "switching off brings nothing back");
    }

    /// Follows a bar that hides whatever is wider than `free` until nothing changes any more.
    /// Returns how many readings were tried one after the other.
    fn settle(room: &mut Room<&'static str>, app: &'static str, free: f64) -> Vec<usize> {
        const WIDTHS: [f64; 4] = [50.0; 4];
        let count = |room: &Room<_>| match room.right() {
            Some(right) => fitting(18.0, &WIDTHS, 10.0, right).min(room.most(|| app)),
            None => 0,
        };
        let mut tried = vec![count(room)];
        loop {
            let shown = tried[tried.len() - 1];
            if 18.0 + 60.0 * shown as f64 <= free {
                room.seen(400.0);
            } else {
                room.hidden(shown, app);
            }
            let next = count(room);
            if next == shown {
                return tried;
            }
            tried.push(next);
            assert!(tried.len() < 12, "it never comes to rest: {tried:?}");
        }
    }

    #[test]
    fn the_readings_find_their_room_and_stay_there() {
        let mut room = Room::default();
        assert_eq!(settle(&mut room, "short", 300.0), [0, 4], "the icon finds the place first");
        assert_eq!(settle(&mut room, "short", 300.0), [4]);
        assert_eq!(settle(&mut room, "long", 140.0), [4, 3, 2]);
        assert_eq!(settle(&mut room, "long", 140.0), [2], "it is known now");
        assert_eq!(settle(&mut room, "short", 300.0), [4], "and only for that application");
        room.seen(390.0);
        room.seen(400.0);
        assert_eq!(
            settle(&mut room, "long", 140.0),
            [2],
            "a neighbour that gets wider and narrower"
        );
        room.seen(450.0);
        assert_eq!(settle(&mut room, "long", 300.0), [4], "a neighbour has gone");
    }

    #[test]
    fn a_bar_that_hides_itself_brings_everything_back() {
        let mut room = Room::default();
        settle(&mut room, "any", 300.0);
        assert_eq!(settle(&mut room, "any", 0.0), [4, 3, 2, 1, 0], "nothing can be seen");
        assert_eq!(settle(&mut room, "other", 0.0), [0], "and nothing is tried meanwhile");
        assert_eq!(settle(&mut room, "any", 300.0), [0, 4]);
    }

    #[test]
    fn shares_are_whole_percent() {
        assert_eq!(text(Value::Processor { share: Some(0.144), busy: false }), "14%");
        assert_eq!(text(Value::Processor { share: Some(1.2), busy: false }), "100%");
        assert_eq!(text(Value::Processor { share: None, busy: false }), "–", "the first look");
        assert_eq!(text(Value::Memory { share: Some(0.606), short: false }), "61%");
        assert_eq!(text(Value::Temperature { degrees: Some(47.6), hot: false }), "48°");
        let limits = Value::Limits { plan: Plan::Claude, share: Some(0.29), short: false };
        assert_eq!(text(limits), "29%");
        assert_eq!(limits.face(&english()).name, "CLAUDE");
    }

    #[test]
    fn traffic_and_room_have_units() {
        let network = |received, sent| Value::Network { rates: Some((received, sent)) };
        assert_eq!(text(network(1_240_000.0, 86_400.0)), "1.2 MB ↓/86 KB ↑");
        assert_eq!(text(network(12_600_000.0, 0.0)), "13 MB ↓/0 KB ↑");
        assert_eq!(text(network(999_600.0, 1.2e9)), "1.0 MB ↓/1.2 GB ↑");
        assert_eq!(text(Value::Network { rates: None }), "– ↓/– ↑");
        let face = network(1_240_000.0, 86_400.0).face(&russian());
        let lines = ["1,2\u{a0}МБ\u{a0}↓", "86\u{a0}КБ\u{a0}↑"].map(str::to_owned);
        assert_eq!(face.text, Text::Two(lines[0].clone(), lines[1].clone()));

        let disk = |free, text| Value::Disk { free, total: 1000.0, text, low: false };
        assert_eq!(text(disk(128.4, DiskText::Free)), "128 GB");
        assert_eq!(text(disk(8.44, DiskText::Free)), "8.4 GB");
        assert_eq!(text(disk(1240.0, DiskText::Free)), "1.2 TB");
        assert_eq!(text(disk(250.0, DiskText::Used)), "75%");
        let unknown = Value::Disk { free: 0.0, total: 0.0, text: DiskText::Used, low: false };
        assert_eq!(text(unknown), "–");
    }

    #[test]
    fn the_battery_tells_the_time_when_it_is_known() {
        assert_eq!(text(battery(Charge::Discharging, Some(222))), "3:42");
        assert_eq!(text(battery(Charge::Charging, Some(48))), "0:48", "until full");
        assert_eq!(text(battery(Charge::Discharging, None)), "61%", "the first minutes");
        assert_eq!(text(battery(Charge::Resting, Some(0))), "61%", "full");
        let Value::Battery { share, charge, left, low, .. } =
            battery(Charge::Discharging, Some(222))
        else {
            unreachable!()
        };
        let percent = Value::Battery { share, charge, left, text: BatteryText::Percent, low };
        assert_eq!(text(percent), "61%");
    }

    #[test]
    fn only_a_battery_that_ends_soon_is_orange() {
        let urgent = |charge, minutes| battery(charge, minutes).face(&english()).urgent;
        assert!(urgent(Charge::Discharging, Some(18)) && urgent(Charge::Discharging, Some(0)));
        assert!(!urgent(Charge::Discharging, Some(20)));
        assert!(!urgent(Charge::Discharging, None), "nobody knows yet");
        assert!(!urgent(Charge::Charging, Some(5)) && !urgent(Charge::Resting, None));
    }

    #[test]
    fn a_clock_shows_minutes_until_the_last_one() {
        let shown = |clock| text(Value::Timer { clock, over: false });
        assert_eq!(shown(Clock::down(25 * 60)), "25 min");
        assert_eq!(shown(Clock::down(24 * 60 + 1)), "25 min");
        assert_eq!(shown(Clock::down(60)), "1 min");
        assert_eq!(shown(Clock::down(59)), "59 s");
        assert_eq!(shown(Clock::down(59 * 60 + 1)), "1:00");
        assert_eq!(shown(Clock::down(65 * 60)), "1:05");
        let up = |seconds| Clock { seconds, up: true };
        assert_eq!([up(0), up(59), up(60), up(119)].map(shown), ["0 s", "59 s", "1 min", "1 min"]);
        assert_eq!(shown(up(3600)), "1:00");
        assert_eq!(text(Value::Awake { left: Some(Clock::down(90 * 60)) }), "1:30");
        assert_eq!(text(Value::Awake { left: None }), "", "the cup says it");
    }

    #[test]
    fn a_clock_knows_when_it_changes() {
        let words = english();
        for up in [false, true] {
            for seconds in 0..4000 {
                let after = |passed| {
                    let seconds = if up { seconds + passed } else { seconds.max(passed) - passed };
                    Clock { seconds, up }.text(&words)
                };
                let wait = Clock { seconds, up }.changes_in();
                assert!((1..=60).contains(&wait));
                if up || seconds > wait {
                    assert_eq!(after(0), after(wait - 1), "{seconds} {up}: not before");
                    assert_ne!(after(0), after(wait), "{seconds} {up}: then");
                }
            }
        }
    }

    #[test]
    fn a_limit_has_to_be_passed_for_a_while() {
        let mut busy = Lasting::default();
        let mut step =
            |holds, second| busy.step(holds, Duration::from_secs(second), Duration::from_secs(10));
        assert!(!step(true, 100) && !step(true, 109));
        assert!(step(true, 110) && step(true, 112));
        assert!(!step(false, 114), "over at once");
        assert!(!step(true, 116) && !step(true, 124) && step(true, 126));
        let mut at_once = Lasting::default();
        assert!(at_once.step(true, Duration::ZERO, Duration::ZERO));
    }

    #[test]
    fn the_look_decides_between_sign_and_name() {
        let part = |value: Value, look| value.face(&english()).part(value.reading(), look, "M0 0");
        let processor = Value::Processor { share: Some(0.97), busy: true };
        let sign = part(processor, BarLook::Sign);
        assert_eq!((&*sign.sign, sign.urgent), ("M0 0", true));
        assert_eq!(sign.text, PartText::Large("97%".to_owned()));
        let lines = part(processor, BarLook::Lines);
        assert_eq!(lines.sign, "");
        assert_eq!((&*lines.spoken, &*sign.spoken), ("CPU 97%", "CPU 97%"));
        assert_eq!(lines.text, PartText::Named("CPU".to_owned(), "97%".to_owned()));
        let network = Value::Network { rates: None };
        assert_eq!(part(network, BarLook::Sign), part(network, BarLook::Lines));
        let awake = Value::Awake { left: None };
        assert_eq!(part(awake, BarLook::Lines).sign, "M0 0", "there is nothing else to show");
    }

    #[test]
    fn those_at_the_end_leave_first() {
        let widths = [40.0, 30.0, 50.0];
        assert_eq!(fitting(18.0, &widths, 10.0, 200.0), 3);
        assert_eq!(fitting(18.0, &widths, 10.0, 168.0), 3, "exactly");
        assert_eq!(fitting(18.0, &widths, 10.0, 167.0), 2);
        assert_eq!(fitting(18.0, &widths, 10.0, 70.0), 1);
        assert_eq!(fitting(18.0, &widths, 10.0, 20.0), 0, "the icon stays");
        assert_eq!(fitting(18.0, &[60.0, 5.0], 10.0, 50.0), 0, "nobody jumps the queue");
    }

    #[test]
    fn every_place_belongs_to_somebody() {
        let widths = [40.0, 30.0];
        let at = |x| pressed(18.0, &widths, 10.0, x);
        assert_eq!([at(-3.0), at(9.0), at(22.0)], [None; 3]);
        assert_eq!([at(23.0), at(50.0), at(72.0)], [Some(0); 3]);
        assert_eq!([at(73.0), at(100.0), at(200.0)], [Some(1); 3]);
        assert_eq!(pressed(18.0, &[], 10.0, 60.0), None);
    }
}
