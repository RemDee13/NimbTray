//! What the search window finds, in which order, and what the user can choose about it.

pub mod alike;
pub mod facts;
pub mod files;
pub mod fit;
pub mod looking;
pub mod memory;
pub mod place;
pub mod question;
pub mod things;
pub mod translate;
pub mod words;

use std::{
    cmp::Reverse,
    ops::RangeInclusive,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};

use crate::shortcut::Shortcut;
use files::{Kind, Place};
use translate::Translate;

/// Nobody reads more rows of one group in a small window.
pub const MOST_ROWS: u32 = 20;
const MOST_OF_ONE: u32 = 60;
/// What stands for the question in an address.
pub const PLACE: &str = "%s";
const LONGEST_ADDRESS: usize = 500;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Search {
    /// Keys that open and close the window in every application.
    #[serde(with = "keys")]
    pub shortcut: Option<Shortcut>,
    /// No other application gets these keys, where the system can do that.
    pub alone: bool,
    pub display: Display,
    /// Sums and the time in other places. They always come first.
    pub answers: bool,
    pub groups: Groups,
    pub files: Files,
    pub looking: Looking,
    pub questions: Questions,
    pub engine: Engine,
    pub assistant: Assistant,
    pub translate: Translate,
    /// Remembers what was opened, for the empty field and for the order.
    pub remember: bool,
}

impl Default for Search {
    fn default() -> Self {
        Self {
            shortcut: FIRST_KEYS.parse().ok(),
            alone: true,
            display: Display::default(),
            answers: true,
            groups: Groups::default(),
            files: Files::default(),
            looking: Looking::default(),
            questions: Questions::default(),
            engine: Engine::default(),
            assistant: Assistant::default(),
            translate: Translate::default(),
            remember: true,
        }
    }
}

/// On Windows, Alt with the space bar belongs to the menu of a window.
const FIRST_KEYS: &str = if cfg!(target_os = "macos") { "alt+Space" } else { "ctrl+alt+Space" };

/// Where the window opens.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Display {
    /// On the display with the pointer.
    #[default]
    Pointer,
    Main,
}

/// The search for files.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Files {
    pub choice: Choice,
    pub places: Vec<Place>,
    /// The system has asked the user about folders such as Documents. It does that only once, and
    /// only after the user has pressed for it here.
    pub asked: bool,
    /// Folders and applications that are never shown.
    pub without: Vec<PathBuf>,
}

impl Files {
    pub fn shows(&self, path: &Path) -> bool {
        !self.without.iter().any(|without| path.starts_with(without))
    }
}

impl Default for Files {
    fn default() -> Self {
        Self {
            choice: Choice::default(),
            places: Place::READY.to_vec(),
            asked: false,
            without: Vec::new(),
        }
    }
}

/// Nothing is read before the user has said so.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Choice {
    /// The window offers it.
    #[default]
    Open,
    On,
    Off,
}

/// How pictures and videos are looked at, so that things and words on them can be found.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Looking {
    /// Nothing is looked at before the user has pressed for it.
    pub on: bool,
    pub pictures: bool,
    /// Without them, everywhere the search looks for files.
    pub picture_places: Option<Vec<Place>>,
    pub videos: bool,
    pub video_places: Option<Vec<Place>>,
    /// Also so that a description finds them. That needs the model, which the user downloads.
    pub describe: bool,
    /// Seconds between two pictures of a video.
    pub step: u32,
    pub when: When,
    /// So many minutes without a key or the mouse mean that nobody is there.
    pub away: u32,
    /// The computer does not fall asleep on the charger before everything is seen.
    pub awake: bool,
    /// Megabytes of the base.
    pub limit: u32,
}

impl Looking {
    pub const STEPS: RangeInclusive<u32> = 1..=60;
    pub const AWAY: RangeInclusive<u32> = 1..=120;
    pub const LIMITS: RangeInclusive<u32> = 50..=9999;

    pub fn tidy(&mut self) {
        let within = |number: &mut u32, range: RangeInclusive<u32>| {
            *number = (*number).clamp(*range.start(), *range.end());
        };
        within(&mut self.step, Self::STEPS);
        within(&mut self.away, Self::AWAY);
        within(&mut self.limit, Self::LIMITS);
    }
}

impl Default for Looking {
    fn default() -> Self {
        Self {
            on: false,
            pictures: true,
            picture_places: None,
            videos: true,
            // Films in every other folder take hours, and few of them are of the user.
            video_places: Some(vec![Place::Videos, Place::Downloads]),
            describe: true,
            step: 2,
            when: When::default(),
            away: 5,
            awake: true,
            limit: 500,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum When {
    #[default]
    AwayOnCharger,
    Away,
    AtOnce,
}

/// When a question goes to Wikipedia.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Questions {
    #[default]
    OnPress,
    /// As soon as nobody types any more, if the text begins like a question.
    AtOnce,
    Off,
}

/// Where the browser searches.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Engine {
    #[default]
    Google,
    Yandex,
    DuckDuckGo,
    /// The address of the user, with [`PLACE`] in it.
    Own(String),
}

impl Engine {
    pub const READY: [Self; 3] = [Self::Google, Self::Yandex, Self::DuckDuckGo];

    /// The same in every language. `None` for the address of the user.
    pub fn name(&self) -> Option<&'static str> {
        match self {
            Self::Google => Some("Google"),
            Self::Yandex => Some("Yandex"),
            Self::DuckDuckGo => Some("DuckDuckGo"),
            Self::Own(_) => None,
        }
    }

    pub fn address(&self, question: &str) -> String {
        let form = match self {
            Self::Google => "https://www.google.com/search?q=%s",
            Self::Yandex => "https://yandex.ru/search/?text=%s",
            Self::DuckDuckGo => "https://duckduckgo.com/?q=%s",
            Self::Own(form) => form,
        };
        fill(form, question)
    }
}

/// Whom the browser asks for an answer in whole sentences.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Assistant {
    /// Needs neither a key nor an account.
    #[default]
    DuckAi,
    ChatGpt,
    Claude,
    Nobody,
    /// The address of the user, with [`PLACE`] in it.
    Own(String),
}

impl Assistant {
    pub const READY: [Self; 4] = [Self::DuckAi, Self::ChatGpt, Self::Claude, Self::Nobody];

    pub fn name(&self) -> Option<&'static str> {
        match self {
            Self::DuckAi => Some("Duck.ai"),
            Self::ChatGpt => Some("ChatGPT"),
            Self::Claude => Some("Claude"),
            Self::Nobody | Self::Own(_) => None,
        }
    }

    pub fn address(&self, question: &str) -> Option<String> {
        let form = match self {
            Self::DuckAi => "https://duck.ai/?q=%s",
            Self::ChatGpt => "https://chatgpt.com/?q=%s",
            Self::Claude => "https://claude.ai/new?q=%s",
            Self::Nobody => return None,
            Self::Own(form) => form,
        };
        Some(fill(form, question))
    }
}

fn fill(form: &str, question: &str) -> String {
    form.replacen(PLACE, &in_address(question.trim()), 1)
}

/// The name of the server, for a row that would otherwise have none.
pub fn server(form: &str) -> &str {
    let rest = form.split_once("://").map_or(form, |(_, rest)| rest);
    let server = rest.split(['/', '?', '#']).next().unwrap_or_default();
    server.strip_prefix("www.").unwrap_or(server)
}

/// Whether a browser can open what the user has typed, and there is a place for the question.
pub fn is_address(form: &str) -> bool {
    let server = server(form);
    form.starts_with("https://")
        && form.len() <= LONGEST_ADDRESS
        && form.contains(PLACE)
        && server.contains('.')
        && !server.contains(['%', '@'])
        && !form.contains(|letter: char| letter.is_whitespace() || letter.is_control())
}

/// Everything except plain letters and digits is written as bytes.
pub fn in_address(text: &str) -> String {
    let mut address = String::with_capacity(text.len());
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"-_.~".contains(&byte) {
            address.push(byte.into());
        } else {
            address.push_str(&format!("%{byte:02X}"));
        }
    }
    address
}

/// Whether an answer of the calculator is one that somebody has asked for. "m" is also a metre, but
/// here it begins a word.
pub fn is_sum(text: &str) -> bool {
    let text = text.trim();
    (text.contains(|letter: char| letter.is_ascii_digit())
        || text.split_whitespace().nth(1).is_some())
        && !is_only_written_so(text)
}

/// A date, a time or a phone number looks like a sum: "2026-12-30", "10:30", "8-800-555-35-35".
/// With spaces between them the numbers are one.
fn is_only_written_so(text: &str) -> bool {
    let lengths = |sign: char| -> Option<Vec<usize>> {
        let is_number = |part: &str| part.bytes().all(|letter| letter.is_ascii_digit());
        text.split(sign).map(|part| is_number(part).then_some(part.len())).collect()
    };
    let is_time = matches!(lengths(':').as_deref(), Some([1 | 2, 2] | [1 | 2, 2, 2]));
    is_time
        || lengths('-').is_some_and(|parts| match parts[..] {
            [4, 1 | 2, 1 | 2] | [1 | 2, 1 | 2, 4] => true,
            [1, 3, ..] => parts.len() > 3 && parts.iter().sum::<usize>() == 11,
            _ => false,
        })
}

/// What stands together in the list. The answer comes before all of them, and the internet after.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Group {
    Programs,
    /// The pages, the settings and the buttons of NimbTray.
    Own,
    Videos,
    Pictures,
    Files,
    /// Inside of documents.
    Text,
}

impl Group {
    pub const ALL: [Self; Groups::COUNT] =
        [Self::Programs, Self::Own, Self::Videos, Self::Pictures, Self::Files, Self::Text];

    /// Where the name of a file stands.
    pub fn of(kind: Kind) -> Self {
        match kind {
            Kind::Picture => Self::Pictures,
            Kind::Video => Self::Videos,
            Kind::Other | Kind::Folder | Kind::Document => Self::Files,
        }
    }
}

/// What the user wants to see of everything that fits.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Filter {
    #[default]
    All,
    Files,
    Pictures,
    Videos,
    Text,
}

impl Filter {
    pub const ALL: [Self; 5] = [Self::All, Self::Files, Self::Pictures, Self::Videos, Self::Text];

    pub fn takes(self, group: Group) -> bool {
        self.group().is_none_or(|own| own == group)
    }

    fn group(self) -> Option<Group> {
        match self {
            Self::All => None,
            Self::Files => Some(Group::Files),
            Self::Pictures => Some(Group::Pictures),
            Self::Videos => Some(Group::Videos),
            Self::Text => Some(Group::Text),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub struct GroupLine {
    pub group: Group,
    pub on: bool,
    pub rows: u32,
}

/// Every group once, in the order of the user.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "Vec<GroupLine>", into = "Vec<GroupLine>")]
pub struct Groups([GroupLine; Groups::COUNT]);

impl Groups {
    const COUNT: usize = 6;

    pub fn iter(&self) -> impl Iterator<Item = GroupLine> {
        self.0.into_iter()
    }

    /// With one kind only there is space for many rows of it, even if the user does not want it
    /// among the others.
    pub fn only(self, filter: Filter) -> Self {
        let Some(wanted) = filter.group() else { return self };
        let line =
            |line: GroupLine| GroupLine { on: line.group == wanted, rows: MOST_OF_ONE, ..line };
        Self(self.0.map(line))
    }

    pub fn line(&self, group: Group) -> GroupLine {
        let line = self.0.iter().find(|line| line.group == group);
        line.copied().unwrap_or(GroupLine { group, on: false, rows: 0 })
    }

    pub fn change(&mut self, group: Group, change: impl FnOnce(&mut GroupLine)) {
        if let Some(line) = self.0.iter_mut().find(|line| line.group == group) {
            change(line);
            *line = GroupLine { group, rows: line.rows.clamp(1, MOST_ROWS), on: line.on };
        }
    }

    pub fn move_line(&mut self, from: usize, to: usize) {
        if from < self.0.len() && to < self.0.len() {
            if from < to {
                self.0[from..=to].rotate_left(1);
            } else {
                self.0[to..=from].rotate_right(1);
            }
        }
    }
}

impl Default for Groups {
    fn default() -> Self {
        let line = |group, rows| GroupLine { group, on: true, rows };
        Self([
            line(Group::Programs, 3),
            line(Group::Own, 3),
            line(Group::Videos, 3),
            line(Group::Pictures, 5),
            line(Group::Files, 5),
            line(Group::Text, 3),
        ])
    }
}

impl From<Vec<GroupLine>> for Groups {
    /// A group that this version adds comes where a new installation has it.
    fn from(lines: Vec<GroupLine>) -> Self {
        let first = Self::default();
        let mut own: Vec<GroupLine> = Vec::with_capacity(Self::COUNT);
        for line in lines {
            if !own.iter().any(|other| other.group == line.group) {
                own.push(GroupLine { rows: line.rows.clamp(1, MOST_ROWS), ..line });
            }
        }
        for (place, line) in first.0.into_iter().enumerate() {
            if !own.iter().any(|other| other.group == line.group) {
                own.insert(place.min(own.len()), line);
            }
        }
        own.try_into().map_or(first, Self)
    }
}

impl From<Groups> for Vec<GroupLine> {
    fn from(groups: Groups) -> Self {
        groups.0.to_vec()
    }
}

/// Something that was found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found<T> {
    pub group: Group,
    pub fit: fit::Fit,
    /// How often and how lately the user has chosen it, see [`memory::Memory::weight`].
    pub weight: u32,
    pub item: T,
}

/// Rows that stand together. The best one of all stands alone and without a name.
#[derive(Debug, PartialEq, Eq)]
pub struct Section<T> {
    pub group: Option<Group>,
    pub items: Vec<T>,
    /// Those that are not shown.
    pub more: usize,
}

/// Puts what was found into the order of the window. Within a group the best comes first, and
/// what is equally good keeps its order.
pub fn arrange<T>(found: Vec<Found<T>>, groups: &Groups) -> Vec<Section<T>> {
    let place = |group: Group| groups.0.iter().position(|line| line.group == group);
    let mut found: Vec<_> = found.into_iter().filter(|found| groups.line(found.group).on).collect();
    found.sort_by_key(|found| (Reverse(found.weight), found.fit));
    let mut sections = Vec::new();
    // Something inside a word is no reason to come before everything else.
    let sure = |found: &Found<T>| found.weight > 0 || found.fit <= fit::Fit::Begins;
    let best = found.iter().take_while(|found| sure(found)).enumerate();
    let best = best.min_by_key(|(_, found)| (Reverse(found.weight), found.fit, place(found.group)));
    if let Some((index, _)) = best {
        let best = found.remove(index);
        sections.push(Section { group: None, items: vec![best.item], more: 0 });
    }
    for line in groups.iter().filter(|line| line.on) {
        let own = found.extract_if(.., |found| found.group == line.group);
        let mut items: Vec<T> = own.map(|found| found.item).collect();
        let more = items.len().saturating_sub(line.rows as usize);
        items.truncate(line.rows as usize);
        if !items.is_empty() {
            sections.push(Section { group: Some(line.group), items, more });
        }
    }
    sections
}

/// Without keys there has to be something in the file, because the keys of a new installation are
/// used where there is nothing.
pub(crate) mod keys {
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    use crate::shortcut::Shortcut;

    const NONE: &str = "none";

    pub fn serialize<S: Serializer>(keys: &Option<Shortcut>, to: S) -> Result<S::Ok, S::Error> {
        match keys {
            Some(keys) => keys.serialize(to),
            None => to.serialize_str(NONE),
        }
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(from: D) -> Result<Option<Shortcut>, D::Error> {
        let text = String::deserialize(from)?;
        if text == NONE {
            return Ok(None);
        }
        text.parse().map(Some).map_err(|_| serde::de::Error::custom("unknown keys"))
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::{fit::Fit, *};

    fn found(group: Group, fit: Fit, weight: u32, item: &'static str) -> Found<&'static str> {
        Found { group, fit, weight, item }
    }

    fn shown(sections: &[Section<&'static str>]) -> Vec<(Option<Group>, Vec<&'static str>, usize)> {
        sections
            .iter()
            .map(|section| (section.group, section.items.clone(), section.more))
            .collect()
    }

    #[test]
    fn a_unit_alone_is_no_sum() {
        for text in ["2+2", "5 km", "сто рублей", "eur usd", "15% от 4200", "100-20-30", "10 : 30"]
        {
            assert!(is_sum(text), "{text}");
        }
        for text in ["", "m", " usd ", "евро"] {
            assert!(!is_sum(text), "{text}");
        }
    }

    #[test]
    fn a_date_a_time_and_a_phone_number_are_no_sums() {
        for text in
            ["2026-12-30", "30-12-2026", "10:30", "9:05:10", "8-800-555-35-35", "1-800-555-0199"]
        {
            assert!(!is_sum(text), "{text}");
        }
    }

    #[test]
    fn settings_come_back_from_the_file() {
        let own = Engine::Own("https://example.com/?find=%s".to_owned());
        let mut search = Search { shortcut: None, engine: own, ..Search::default() };
        search.groups.move_line(2, 0);
        search.groups.change(Group::Own, |line| line.on = false);
        for search in [Search::default(), search] {
            let text = toml::to_string(&search).unwrap();
            assert_eq!(toml::from_str::<Search>(&text).unwrap(), search, "{text}");
        }
        assert_eq!(toml::from_str::<Search>("").unwrap(), Search::default());
        assert!(Search::default().shortcut.is_some());
    }

    #[test]
    fn every_group_is_there_once() {
        let line = |group, rows| GroupLine { group, on: true, rows };
        let groups = Groups::from(vec![line(Group::Files, 900), line(Group::Files, 2)]);
        let order: Vec<_> = groups.iter().map(|line| line.group).collect();
        let all = Groups::default().iter().map(|line| line.group).collect::<Vec<_>>();
        assert_eq!(order, all);
        assert_eq!(groups.line(Group::Files).rows, MOST_ROWS);
        let mut groups = Groups::default();
        groups.move_line(0, 2);
        let order: Vec<_> = groups.iter().take(3).map(|line| line.group).collect();
        assert_eq!(order, [Group::Own, Group::Videos, Group::Programs]);
        groups.move_line(0, 7);
        groups.change(Group::Own, |line| line.rows = 0);
        assert_eq!(groups.line(Group::Own).rows, 1);
    }

    #[test]
    fn the_best_comes_first_and_the_groups_follow() {
        let list = vec![
            found(Group::Files, Fit::Begins, 0, "Mail merge.docx"),
            found(Group::Programs, Fit::Inside, 0, "Gmail"),
            found(Group::Programs, Fit::Begins, 0, "Mail"),
        ];
        let sections = arrange(list, &Groups::default());
        assert_eq!(
            shown(&sections),
            [
                (None, vec!["Mail"], 0),
                (Some(Group::Programs), vec!["Gmail"], 0),
                (Some(Group::Files), vec!["Mail merge.docx"], 0),
            ]
        );
    }

    #[test]
    fn what_was_chosen_before_wins() {
        let list = || {
            vec![
                found(Group::Programs, Fit::Exact, 0, "Notes"),
                found(Group::Files, Fit::Inside, 3, "My notes.txt"),
                found(Group::Files, Fit::Inside, 9, "Old notes.txt"),
            ]
        };
        let sections = arrange(list(), &Groups::default());
        assert_eq!(sections[0].items, ["Old notes.txt"]);
        let mut groups = Groups::default();
        groups.change(Group::Files, |line| line.on = false);
        assert_eq!(shown(&arrange(list(), &groups)), [(None, vec!["Notes"], 0)]);
    }

    #[test]
    fn a_weak_fit_is_never_the_best() {
        let list = vec![found(Group::Files, Fit::Inside, 0, "Trinity.pdf")];
        let sections = arrange(list, &Groups::default());
        assert_eq!(shown(&sections), [(Some(Group::Files), vec!["Trinity.pdf"], 0)]);
    }

    #[test]
    fn too_many_rows_are_counted() {
        let names = ["1", "2", "3", "4", "5", "6", "7", "8", "9"];
        let list = names.map(|name| found(Group::Files, Fit::Word, 0, name)).to_vec();
        let sections = arrange(list, &Groups::default());
        assert_eq!(shown(&sections), [(Some(Group::Files), names[..5].to_vec(), 4)]);
        let only = Groups::default().only(Filter::Files);
        let list = names.map(|name| found(Group::Files, Fit::Word, 0, name)).into_iter();
        let list = list.chain([found(Group::Programs, Fit::Exact, 9, "Files")]).collect();
        assert_eq!(shown(&arrange(list, &only)), [(Some(Group::Files), names.to_vec(), 0)]);
    }

    #[test]
    fn a_question_goes_into_an_address() {
        let address = Engine::Google.address(" кофе & чай ");
        let words = "%D0%BA%D0%BE%D1%84%D0%B5%20%26%20%D1%87%D0%B0%D0%B9";
        assert_eq!(address, format!("https://www.google.com/search?q={words}"));
        assert_eq!(Assistant::Nobody.address("a"), None);
        // The question cannot bring a second place with it.
        let own = Engine::Own("https://a.example/%s".to_owned());
        assert_eq!(own.address("%s"), "https://a.example/%25s");
    }

    #[test]
    fn only_a_real_address_is_taken() {
        for good in ["https://a.example/?q=%s", "https://www.example.com/%s/all"] {
            assert!(is_address(good), "{good}");
        }
        for bad in [
            "",
            "https://a.example/",
            "http://a.example/%s",
            "file:///etc/%s",
            "https://%s.example/",
            "https://name@a.example/%s",
            "https://a.example/ %s",
            "https://nowhere/%s",
        ] {
            assert!(!is_address(bad), "{bad}");
        }
        assert_eq!(server("https://www.example.com/?q=%s"), "example.com");
    }
}
