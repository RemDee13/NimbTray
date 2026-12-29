//! Text that was read from a picture: from the lines that were found to something to paste.
//! And how long to wait for a picture that the user takes from the screen.

use std::time::Duration;

use serde::{Deserialize, Serialize};

/// What happens to the ends of the lines.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Lines {
    /// One line for every paragraph, heading and entry of a list.
    #[default]
    Paragraphs,
    /// Everything in a single line.
    One,
    /// As in the picture.
    Keep,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct ScreenText {
    /// Until 0.3.0 this was `breaks`, which kept every line unless somebody found the choice.
    pub lines: Lines,
    /// One of [`LANGUAGES`]. Without it the language is detected.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
}

impl ScreenText {
    /// The chosen language, if this version knows it.
    pub fn language(&self) -> Option<&'static str> {
        let wanted = self.language.as_deref()?;
        LANGUAGES.iter().map(|(code, _)| *code).find(|code| *code == wanted)
    }
}

/// What macOS can read, with the name that the language has for itself.
pub const LANGUAGES: [(&str, &str); 29] = [
    ("en-US", "English"),
    ("de-DE", "Deutsch"),
    ("es-ES", "Español"),
    ("fr-FR", "Français"),
    ("it-IT", "Italiano"),
    ("pl-PL", "Polski"),
    ("pt-BR", "Português"),
    ("tr-TR", "Türkçe"),
    ("ru-RU", "Русский"),
    ("uk-UA", "Українська"),
    ("cs-CZ", "Čeština"),
    ("da-DK", "Dansk"),
    ("nl-NL", "Nederlands"),
    ("no-NO", "Norsk"),
    ("ro-RO", "Română"),
    ("fi-FI", "Suomi"),
    ("sv-SE", "Svenska"),
    ("id-ID", "Bahasa Indonesia"),
    ("ms-MY", "Bahasa Melayu"),
    ("vi-VT", "Tiếng Việt"),
    ("ar-SA", "العربية"),
    ("hi-IN", "हिन्दी"),
    ("mr-IN", "मराठी"),
    ("th-TH", "ไทย"),
    ("zh-Hans", "简体中文"),
    ("zh-Hant", "繁體中文"),
    ("yue-Hant", "粵語"),
    ("ja-JP", "日本語"),
    ("ko-KR", "한국어"),
];

/// A line of a picture. The numbers are parts of its size, counted from the top left corner.
#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    pub left: f32,
    pub top: f32,
    pub width: f32,
    pub height: f32,
    pub text: String,
}

/// More empty space than this is the end of a paragraph. In heights of a line.
const PARAGRAPH_GAP: f32 = 0.85;
/// In a longer text it is so much more than between its other lines.
const PARAGRAPH_MORE: f32 = 0.4;
/// So many spaces between lines tell what is usual in a text.
const FEW: usize = 3;
/// A line that is so much taller or lower than the one before is a heading, or follows one.
const OTHER_SIZE: f32 = 1.35;

impl Line {
    fn bottom(&self) -> f32 {
        self.top + self.height
    }

    /// Stands to the right of `other`, as the value of a table stands beside its name.
    fn continues(&self, other: &Self) -> bool {
        let shared = self.bottom().min(other.bottom()) - self.top.max(other.top);
        shared > self.height.min(other.height) / 2.0 && self.left >= other.left + other.width
    }
}

/// Puts the lines together. They come in the order of reading.
pub fn compose(lines: &[Line], wanted: Lines) -> String {
    let mut rows: Vec<Line> = Vec::new();
    for line in lines {
        let words = line.text.trim();
        if words.is_empty() {
            continue;
        }
        match rows.last_mut().filter(|row| line.continues(row)) {
            Some(row) => {
                row.text.push(' ');
                row.text.push_str(words);
                let (top, bottom) = (row.top.min(line.top), row.bottom().max(line.bottom()));
                (row.top, row.height) = (top, bottom - top);
                row.width = line.left + line.width - row.left;
            }
            None => rows.push(Line { text: words.to_owned(), ..*line }),
        }
    }
    let usual = usual_gap(&rows);
    let mut text = String::new();
    for (index, row) in rows.iter().enumerate() {
        let Some(before) = index.checked_sub(1).map(|index| &rows[index]) else {
            text.push_str(&row.text);
            continue;
        };
        let breaks = match wanted {
            Lines::Keep => true,
            Lines::Paragraphs => starts_anew(before, row, usual),
            Lines::One => false,
        };
        if breaks {
            text.push('\n');
        } else if is_divided(&text, &row.text) {
            text.pop();
        } else if !(ends_without_space(&text) && begins_without_space(&row.text)) {
            text.push(' ');
        }
        text.push_str(&row.text);
    }
    text
}

/// The space between two lines, in heights of the higher one. The system measures the letters, so
/// a line of a few low ones says little about the size of the text.
fn gap(before: &Line, line: &Line) -> f32 {
    (line.top - before.bottom()) / before.height.max(line.height)
}

/// How far apart the lines of this text are. Pages in a browser often leave as much room between
/// their lines as others leave between paragraphs.
fn usual_gap(rows: &[Line]) -> Option<f32> {
    let gaps = rows.windows(2).map(|pair| gap(&pair[0], &pair[1]));
    let mut gaps: Vec<_> = gaps.filter(|gap| *gap > -1.0).collect();
    gaps.sort_by(f32::total_cmp);
    // Of a few lines nobody can say what is usual.
    (gaps.len() >= FEW).then(|| gaps[(gaps.len() - 1) / 2].max(0.0))
}

fn starts_anew(before: &Line, line: &Line, usual: Option<f32>) -> bool {
    let gap = gap(before, line);
    let most = usual.map_or(PARAGRAPH_GAP, |usual| usual + PARAGRAPH_MORE);
    let resized = before.height.max(line.height) > before.height.min(line.height) * OTHER_SIZE;
    // Upwards is the next column.
    gap > most
        || gap < -1.0
        || (resized && !goes_on(&before.text, &line.text))
        || is_item(&line.text)
}

/// A sentence that has not ended goes on, also when its last word has only low letters and looks
/// like a text of another size.
fn goes_on(text: &str, next: &str) -> bool {
    !text.ends_with(['.', '!', '?', ':', ';', '…']) && next.starts_with(char::is_lowercase)
}

/// An entry of a list, such as "• Milk" or "2. Milk".
fn is_item(text: &str) -> bool {
    let Some((mark, _)) = text.split_once(' ') else { return false };
    let number = mark.strip_suffix(['.', ')']);
    matches!(mark, "•" | "-" | "–" | "—" | "*" | "◦" | "▪" | "·")
        || number.is_some_and(|number| {
            (1..=3).contains(&number.len()) && number.bytes().all(|byte| byte.is_ascii_digit())
        })
}

/// A word that did not fit is divided between the two lines.
fn is_divided(text: &str, next: &str) -> bool {
    let Some(word) = text.strip_suffix(['-', '‐', '\u{ad}']) else { return false };
    word.ends_with(char::is_alphabetic) && next.starts_with(char::is_lowercase)
}

fn ends_without_space(text: &str) -> bool {
    text.chars().next_back().is_some_and(is_written_without_spaces)
}

fn begins_without_space(text: &str) -> bool {
    text.chars().next().is_some_and(is_written_without_spaces)
}

/// Thai, Chinese and Japanese have no space between words. Korean has one.
fn is_written_without_spaces(letter: char) -> bool {
    matches!(letter,
        '\u{0e00}'..='\u{0e7f}'
        | '\u{3000}'..='\u{30ff}'
        | '\u{3400}'..='\u{4dbf}'
        | '\u{4e00}'..='\u{9fff}'
        | '\u{ff00}'..='\u{ffef}')
}

/// The first line, and how many more there are.
pub fn summary(text: &str) -> (&str, usize) {
    let mut lines = text.lines().map(str::trim).filter(|line| !line.is_empty());
    (lines.next().unwrap_or_default(), lines.count())
}

/// Nobody has pressed the mouse for so long that nothing will come.
const PATIENCE: Duration = Duration::from_secs(60);
/// The picture of a large display is there a moment after the mouse was released.
const AFTER_RELEASE: Duration = Duration::from_secs(3);

/// The user has the cross of the system and draws a rectangle, or thinks better of it. The system
/// tells nobody about the second.
#[derive(Debug, Default)]
pub struct Wait {
    pressed: bool,
    released: Option<Duration>,
}

impl Wait {
    /// Whether a picture can still come. `now` is the time since the beginning.
    pub fn goes_on(&mut self, now: Duration, escape: bool, pressed: bool) -> bool {
        if escape {
            return false;
        }
        if pressed {
            (self.pressed, self.released) = (true, None);
        } else if self.pressed && self.released.is_none() {
            self.released = Some(now);
        }
        match self.released {
            Some(released) => now.saturating_sub(released) < AFTER_RELEASE,
            None => self.pressed || now < PATIENCE,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_can_come_until_the_user_gives_up() {
        let at = Duration::from_millis;
        let mut wait = Wait::default();
        assert!(wait.goes_on(at(100), false, false));
        assert!(!wait.goes_on(at(200), true, false), "Escape puts the cross away");
        let mut wait = Wait::default();
        assert!(wait.goes_on(at(59_900), false, false));
        assert!(!wait.goes_on(at(60_000), false, false), "nobody draws anything");
        let mut wait = Wait::default();
        assert!(wait.goes_on(at(50_000), false, true));
        assert!(wait.goes_on(at(90_000), false, true), "a slow hand is still drawing");
        assert!(wait.goes_on(at(90_100), false, false));
        assert!(wait.goes_on(at(92_900), false, false), "the picture is on its way");
        assert!(wait.goes_on(at(93_000), false, true), "another rectangle");
        assert!(wait.goes_on(at(94_000), false, false));
        assert!(!wait.goes_on(at(97_000), false, false), "a click is no rectangle");
    }

    /// Lines of one size below each other, each with its distance to the one before.
    fn page(lines: &[(f32, &str)]) -> Vec<Line> {
        let mut top = 0.0;
        let line = |(gap, text): &(f32, &str)| {
            top += gap * 0.05;
            let line = Line { left: 0.1, top, width: 0.5, height: 0.05, text: (*text).to_owned() };
            top += line.height;
            line
        };
        lines.iter().map(line).collect()
    }

    #[test]
    fn lines_stay_as_they_were() {
        let page =
            page(&[(0.0, "Кафе «Маяк»"), (0.3, " Ежедневно "), (2.0, "+351 21"), (0.3, " ")]);
        assert_eq!(compose(&page, Lines::Keep), "Кафе «Маяк»\nЕжедневно\n+351 21");
        assert_eq!(compose(&[], Lines::Keep), "");
    }

    #[test]
    fn what_stands_side_by_side_is_one_line() {
        let part = |left, top, text: &str| Line {
            left,
            top,
            width: 0.2,
            height: 0.04,
            text: text.to_owned(),
        };
        let table = [
            part(0.1, 0.10, "Keys"),
            part(0.6, 0.105, "⌥⇧T"),
            part(0.1, 0.20, "Language"),
            part(0.4, 0.195, "Detect"),
            part(0.7, 0.20, "Choose"),
            // Below, and not beside.
            part(0.7, 0.23, "Later"),
        ];
        let text = compose(&table, Lines::Keep);
        assert_eq!(text, "Keys ⌥⇧T\nLanguage Detect Choose\nLater");
    }

    #[test]
    fn paragraphs_are_joined() {
        let page = page(&[
            (0.0, "The panel opens at the"),
            (0.4, "top of the screen, and it"),
            (0.4, "closes again."),
            (1.2, "Next para-"),
            (0.4, "graph, well-"),
            (0.4, "Known, and 1-"),
            (0.4, "2 more."),
        ]);
        let text = compose(&page, Lines::Paragraphs);
        let joined = "The panel opens at the top of the screen, and it closes again.\n\
            Next paragraph, well- Known, and 1- 2 more.";
        assert_eq!(text, joined);
    }

    #[test]
    fn everything_can_become_one_line() {
        let page = page(&[
            (0.0, "Heading"),
            (2.0, "The panel opens at the"),
            (0.4, "top of the scr-"),
            (0.4, "een."),
            (1.5, "• Milk"),
        ]);
        let one = "Heading The panel opens at the top of the screen. • Milk";
        assert_eq!(compose(&page, Lines::One), one);
    }

    #[test]
    fn a_last_line_of_low_letters_stays_with_its_paragraph() {
        // As macOS has measured them in a picture of a page.
        let line = |top, width, height, text: &str| Line {
            left: 0.037,
            top,
            width,
            height,
            text: text.to_owned(),
        };
        let lines = [
            line(0.0707, 0.317, 0.0617, "Как устроен маяк"),
            line(0.1683, 0.899, 0.0394, "Свет маяка собирает линза Френеля, она"),
            line(0.2217, 0.919, 0.0363, "видна за тридцать"),
            line(0.2804, 0.139, 0.0261, "километров."),
            line(0.3630, 0.837, 0.0348, "Раньше смотритель поднимался к лампе"),
            line(0.4139, 0.847, 0.0343, "каждые четыре часа."),
        ];
        let joined = "Как устроен маяк\nСвет маяка собирает линза Френеля, она видна за тридцать \
            километров.\nРаньше смотритель поднимался к лампе каждые четыре часа.";
        assert_eq!(compose(&lines, Lines::Paragraphs), joined);
        let lines = [
            line(0.0991, 0.879, 0.0634, "Привет! Скинь адрес студии"),
            line(0.1896, 0.837, 0.0723, "и напиши, во сколько"),
            line(0.2750, 0.896, 0.0625, "завтра приехать и поставить"),
            line(0.3708, 0.065, 0.0458, "свет."),
        ];
        let joined =
            "Привет! Скинь адрес студии и напиши, во сколько завтра приехать и поставить свет.";
        assert_eq!(compose(&lines, Lines::Paragraphs), joined);
    }

    #[test]
    fn a_text_with_much_room_between_its_lines_is_not_torn() {
        // As on a page with lines twice as high as the letters.
        let airy = page(&[
            (0.0, "The panel opens"),
            (0.95, "at the top"),
            (0.9, "of the screen."),
            (1.6, "It closes"),
            (0.95, "again."),
        ]);
        let joined = "The panel opens at the top of the screen.\nIt closes again.";
        assert_eq!(compose(&airy, Lines::Paragraphs), joined);
        // And one whose lines nearly touch ends its paragraphs with less.
        let tight = page(&[
            (0.0, "The panel opens"),
            (0.05, "at the top"),
            (0.1, "of the screen."),
            (0.6, "It closes"),
            (0.05, "again."),
        ]);
        assert_eq!(compose(&tight, Lines::Paragraphs), joined);
    }

    #[test]
    fn lists_headings_and_columns_stay_apart() {
        let mut lines = page(&[
            (0.0, "Shopping"),
            (0.4, "• Milk and"),
            (0.4, "bread"),
            (0.4, "2. Tea"),
            (0.4, "1999. was a year"),
        ]);
        assert_eq!(
            compose(&lines, Lines::Paragraphs),
            "Shopping\n• Milk and bread\n2. Tea 1999. was a year"
        );
        lines.truncate(1);
        lines.push(Line { height: 0.08, top: 0.06, text: "Heading".into(), ..lines[0].clone() });
        lines.push(Line { left: 0.7, top: 0.0, text: "Column".into(), ..lines[0].clone() });
        assert_eq!(compose(&lines, Lines::Paragraphs), "Shopping\nHeading\nColumn");
    }

    #[test]
    fn some_languages_have_no_spaces() {
        let joined =
            |first, second| compose(&page(&[(0.0, first), (0.4, second)]), Lines::Paragraphs);
        assert_eq!(joined("屏幕顶部", "的面板"), "屏幕顶部的面板");
        assert_eq!(joined("パネルを", "開く"), "パネルを開く");
        assert_eq!(joined("แผงด้านบน", "ของจอ"), "แผงด้านบนของจอ");
        assert_eq!(joined("화면 위의", "패널"), "화면 위의 패널");
        assert_eq!(joined("打开", "NimbTray"), "打开 NimbTray");
    }

    #[test]
    fn a_text_is_told_by_its_first_line() {
        assert_eq!(summary("\n Кафе «Маяк» \n\nЕжедневно\n+351"), ("Кафе «Маяк»", 2));
        assert_eq!(summary("One"), ("One", 0));
        assert_eq!(summary(" \n"), ("", 0));
    }

    #[test]
    fn an_unknown_language_is_detected() {
        let chosen = |code: &str| ScreenText { language: Some(code.into()), ..Default::default() };
        assert_eq!(chosen("ru-RU").language(), Some("ru-RU"));
        assert_eq!(chosen("tlh").language(), None);
        assert_eq!(ScreenText::default().language(), None);
        for (index, (code, name)) in LANGUAGES.iter().enumerate() {
            assert!(!name.is_empty());
            assert!(LANGUAGES[..index].iter().all(|(other, _)| other != code), "{code}");
        }
    }
}
