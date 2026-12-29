//! What was pressed, as one line that others can read.

use std::time::Duration;

use super::Keys;

/// A key that is let go later was held for something else.
const TAP: Duration = Duration::from_millis(400);
/// So many letters of a text are in sight. The first ones go when there are more.
const LETTERS: usize = 24;
const ITEMS: usize = 4;

/// The keys that change what the others do. Their names are those of macOS, see
/// [`Shortcut`](crate::shortcut::Shortcut).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Held {
    pub control: bool,
    pub option: bool,
    pub shift: bool,
    pub command: bool,
}

impl Held {
    fn count(self) -> usize {
        [self.control, self.option, self.shift, self.command].into_iter().filter(|on| *on).count()
    }

    /// Whether a letter with it does something instead of being written.
    fn commands(self) -> bool {
        self.control || self.option || self.command
    }

    fn names(self, signs: bool) -> impl Iterator<Item = &'static str> {
        let names = [
            (self.control, "⌃", "Ctrl"),
            (self.option, "⌥", "Alt"),
            (self.shift, "⇧", "Shift"),
            (self.command, "⌘", "Win"),
        ];
        let held = names.into_iter().filter(|(on, ..)| *on);
        held.map(move |(_, sign, word)| if signs { sign } else { word })
    }
}

/// A key that writes nothing, or nothing that could be seen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Named {
    Return,
    Tab,
    Space,
    Backspace,
    Delete,
    Escape,
    Left,
    Right,
    Up,
    Down,
    Home,
    End,
    PageUp,
    PageDown,
    CapsLock,
    Insert,
    PrintScreen,
    Menu,
    Function(u8),
}

impl Named {
    fn text(self, signs: bool) -> String {
        // The font of the system has no other sign for Return, and none for Tab and the pages.
        let (sign, word) = match self {
            Self::Return => ("⏎", "Enter"),
            Self::Tab => ("tab", "Tab"),
            Self::Space => ("Space", "Space"),
            Self::Backspace => ("⌫", "Backspace"),
            Self::Delete => ("⌦", "Delete"),
            Self::Escape => ("esc", "Esc"),
            Self::Left => ("←", "←"),
            Self::Right => ("→", "→"),
            Self::Up => ("↑", "↑"),
            Self::Down => ("↓", "↓"),
            Self::Home => ("↖", "Home"),
            Self::End => ("↘", "End"),
            Self::PageUp => ("page up", "PgUp"),
            Self::PageDown => ("page down", "PgDn"),
            Self::CapsLock => ("⇪", "Caps Lock"),
            Self::Insert => ("Insert", "Insert"),
            Self::PrintScreen => ("PrtSc", "PrtSc"),
            Self::Menu => ("Menu", "Menu"),
            Self::Function(number) => return format!("F{number}"),
        };
        if signs { sign } else { word }.to_owned()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Pressed {
    Named(Named),
    /// What it writes now, and the letter that shortcuts know it by. Both depend on the layout of
    /// the keyboard.
    Letter {
        text: String,
        letter: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stroke {
    pub held: Held,
    pub key: Pressed,
}

/// One key in the picture, or a text that was typed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cap {
    pub text: String,
    /// Shown behind it if there is more than one.
    pub times: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Item {
    /// Without a name only the keys that are held.
    Keys {
        held: Held,
        name: Option<Name>,
        times: u32,
    },
    Text(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Name {
    Named(Named),
    Letter(String),
}

impl Item {
    fn letters(&self) -> usize {
        match self {
            Self::Text(text) => text.chars().count(),
            Self::Keys { .. } => 2,
        }
    }
}

/// All times are measured from the same beginning.
#[derive(Debug, Default)]
pub struct Line {
    items: Vec<Item>,
    /// The first item is a shortcut, and what is typed next begins a line of its own.
    closed: bool,
    touched: Duration,
    held: Held,
    /// One key went down alone, and nothing has happened since.
    alone: Option<(Held, Duration)>,
}

impl Line {
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// Whether there is something new to see.
    pub fn press(&mut self, stroke: Stroke, keys: Keys, keep: Duration, now: Duration) -> bool {
        self.alone = None;
        self.look(keep, now);
        let Stroke { held, key } = stroke;
        let is_function = matches!(key, Pressed::Named(Named::Function(_)));
        let closes = held.commands() || is_function;
        if keys == Keys::Nothing || (keys == Keys::Shortcuts && !closes) {
            return false;
        }
        let name = match key {
            Pressed::Named(Named::Space) if held.count() == 0 && self.adds(" ") => {
                self.touched = now;
                return true;
            }
            Pressed::Named(named) => Name::Named(named),
            Pressed::Letter { letter, .. } if closes => {
                if letter.is_empty() {
                    return false;
                }
                Name::Letter(letter.to_uppercase())
            }
            // The first half of a letter with an accent writes nothing yet.
            Pressed::Letter { text, .. } if text.chars().all(char::is_control) => return false,
            Pressed::Letter { text, .. } => {
                if !self.adds(&text) {
                    self.add(Item::Text(text), false);
                }
                self.touched = now;
                return true;
            }
        };
        self.again(held, Some(name), closes, now);
        true
    }

    /// The keys that are held now. Whoever presses one of them alone wants to see it as well.
    pub fn hold(&mut self, held: Held, keys: Keys, keep: Duration, now: Duration) -> bool {
        let before = std::mem::replace(&mut self.held, held);
        if held.count() > before.count() {
            self.alone = (before.count() == 0 && held.count() == 1).then_some((held, now));
            return false;
        }
        let Some((alone, since)) = self.alone.take() else { return false };
        if held.count() > 0 || keys != Keys::All || now.saturating_sub(since) > TAP {
            return false;
        }
        self.look(keep, now);
        self.again(alone, None, true, now);
        true
    }

    /// Something else was done with the keys that are held, such as a click.
    pub fn use_held(&mut self) {
        self.alone = None;
    }

    /// Nothing of it is left afterwards.
    pub fn clear(&mut self) {
        self.items.clear();
        self.closed = false;
        self.alone = None;
    }

    /// Time has passed. Whether the line is gone now.
    pub fn look(&mut self, keep: Duration, now: Duration) -> bool {
        let over = !self.items.is_empty() && now >= self.touched + keep;
        if over {
            self.items.clear();
            self.closed = false;
        }
        over
    }

    /// When to call [`Self::look`].
    pub fn ends(&self, keep: Duration) -> Option<Duration> {
        (!self.items.is_empty()).then(|| self.touched + keep)
    }

    /// `signs` is for the keyboard of a Mac.
    pub fn caps(&self, signs: bool) -> Vec<Cap> {
        let mut caps = Vec::new();
        for item in &self.items {
            match item {
                Item::Text(text) => caps.push(Cap { text: text.clone(), times: 1 }),
                Item::Keys { held, name, times } => {
                    let cap = |text: String| Cap { text, times: 1 };
                    caps.extend(held.names(signs).map(|name| cap(name.to_owned())));
                    caps.extend(name.as_ref().map(|name| match name {
                        Name::Named(named) => cap(named.text(signs)),
                        Name::Letter(letter) => cap(letter.clone()),
                    }));
                    if let Some(last) = caps.last_mut() {
                        last.times = *times;
                    }
                }
            }
        }
        caps
    }

    /// Writes on where the last text ends.
    fn adds(&mut self, more: &str) -> bool {
        let Some(Item::Text(text)) = self.items.last_mut().filter(|_| !self.closed) else {
            return false;
        };
        text.push_str(more);
        let extra = text.chars().count().saturating_sub(LETTERS);
        if let Some((start, _)) = text.char_indices().nth(extra) {
            text.drain(..start);
        }
        self.shorten();
        true
    }

    fn add(&mut self, item: Item, closes: bool) {
        if closes || self.closed {
            self.items.clear();
        }
        self.closed = closes;
        self.items.push(item);
        self.shorten();
    }

    /// The same once more is a number.
    fn again(&mut self, held: Held, name: Option<Name>, closes: bool, now: Duration) {
        self.touched = now;
        if let Some(Item::Keys { held: last, name: known, times }) = self.items.last_mut()
            && *last == held
            && *known == name
        {
            *times = times.saturating_add(1);
            return;
        }
        self.add(Item::Keys { held, name, times: 1 }, closes);
    }

    /// The newest is always there.
    fn shorten(&mut self) {
        while self.items.len() > 1
            && (self.items.len() > ITEMS
                || self.items.iter().map(Item::letters).sum::<usize>() > LETTERS + 6)
        {
            self.items.remove(0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEEP: Duration = Duration::from_secs(2);
    const COMMAND: Held = Held { control: false, option: false, shift: false, command: true };
    const SHIFT: Held = Held { control: false, option: false, shift: true, command: false };
    const NONE: Held = Held { control: false, option: false, shift: false, command: false };

    fn at(milliseconds: u64) -> Duration {
        Duration::from_millis(milliseconds)
    }

    fn letter(held: Held, text: &str, letter: &str) -> Stroke {
        Stroke { held, key: Pressed::Letter { text: text.into(), letter: letter.into() } }
    }

    fn named(held: Held, named: Named) -> Stroke {
        Stroke { held, key: Pressed::Named(named) }
    }

    fn write(line: &mut Line, text: &str, now: Duration) {
        for one in text.chars() {
            let stroke = if one == ' ' {
                named(NONE, Named::Space)
            } else {
                letter(NONE, &one.to_string(), "x")
            };
            line.press(stroke, Keys::All, KEEP, now);
        }
    }

    fn shown(line: &Line) -> Vec<String> {
        let caps = line.caps(true).into_iter();
        caps.map(|Cap { text, times }| if times > 1 { format!("{text}×{times}") } else { text })
            .collect()
    }

    #[test]
    fn letters_become_a_word() {
        let mut line = Line::default();
        write(&mut line, "привет, мир", at(0));
        line.press(named(NONE, Named::Return), Keys::All, KEEP, at(300));
        assert_eq!(shown(&line), ["привет, мир", "⏎"]);
        assert_eq!(line.caps(false)[1].text, "Enter");
        assert_eq!(line.ends(KEEP), Some(at(2300)));
        assert!(!line.look(KEEP, at(2299)) && line.look(KEEP, at(2300)));
        assert!(line.is_empty() && line.ends(KEEP).is_none());
    }

    #[test]
    fn a_shortcut_stands_alone() {
        let mut line = Line::default();
        write(&mut line, "abc", at(0));
        line.press(letter(COMMAND, "с", "c"), Keys::All, KEEP, at(100));
        assert_eq!(shown(&line), ["⌘", "C"]);
        line.press(letter(COMMAND, "м", "v"), Keys::All, KEEP, at(200));
        line.press(letter(COMMAND, "м", "v"), Keys::All, KEEP, at(300));
        assert_eq!(shown(&line), ["⌘", "V×2"]);
        write(&mut line, "d", at(400));
        assert_eq!(shown(&line), ["d"]);
        let three = Held { control: true, ..SHIFT };
        line.press(letter(three, "", "t"), Keys::All, KEEP, at(500));
        assert_eq!(shown(&line), ["⌃", "⇧", "T"]);
        assert_eq!(line.caps(false)[0].text, "Ctrl");
    }

    #[test]
    fn a_repeated_key_is_counted() {
        let mut line = Line::default();
        for index in 0..6 {
            line.press(named(NONE, Named::Backspace), Keys::All, KEEP, at(index * 100));
        }
        assert_eq!(shown(&line), ["⌫×6"]);
        line.press(named(NONE, Named::Backspace), Keys::All, KEEP, at(5000));
        assert_eq!(shown(&line), ["⌫"], "the old ones are gone");
        line.press(named(SHIFT, Named::Tab), Keys::All, KEEP, at(5100));
        assert_eq!(shown(&line), ["⌫", "⇧", "tab"]);
    }

    #[test]
    fn nobody_sees_a_text_if_only_shortcuts_are_shown() {
        let mut line = Line::default();
        let mut press = |stroke, keys| line.press(stroke, keys, KEEP, at(0));
        assert!(!press(letter(NONE, "a", "a"), Keys::Shortcuts));
        assert!(!press(letter(SHIFT, "A", "a"), Keys::Shortcuts));
        assert!(!press(named(NONE, Named::Return), Keys::Shortcuts));
        assert!(press(named(NONE, Named::Function(5)), Keys::Shortcuts));
        assert!(press(letter(COMMAND, "a", "a"), Keys::Shortcuts));
        assert!(!press(letter(COMMAND, "a", "a"), Keys::Nothing));
        assert_eq!(shown(&line), ["⌘", "A"]);
        assert!(!line.hold(SHIFT, Keys::Shortcuts, KEEP, at(10)));
        assert!(!line.hold(NONE, Keys::Shortcuts, KEEP, at(20)));
    }

    #[test]
    fn a_key_pressed_alone_is_shown_when_it_is_let_go() {
        let mut line = Line::default();
        let tap = |line: &mut Line, from: u64, to: u64| {
            assert!(!line.hold(SHIFT, Keys::All, KEEP, at(from)));
            line.hold(NONE, Keys::All, KEEP, at(to))
        };
        assert!(tap(&mut line, 0, 100) && tap(&mut line, 200, 300));
        assert_eq!(shown(&line), ["⇧×2"]);
        line.clear();
        assert!(!tap(&mut line, 1000, 1900), "it was held");
        line.hold(SHIFT, Keys::All, KEEP, at(2000));
        line.press(letter(SHIFT, "Я", "z"), Keys::All, KEEP, at(2050));
        assert!(!line.hold(NONE, Keys::All, KEEP, at(2100)));
        assert_eq!(shown(&line), ["Я"]);
        line.hold(COMMAND, Keys::All, KEEP, at(2200));
        line.use_held();
        assert!(!line.hold(NONE, Keys::All, KEEP, at(2250)), "it was a click");
    }

    #[test]
    fn a_long_text_keeps_its_end() {
        let mut line = Line::default();
        write(&mut line, "one two three four five six seven", at(0));
        let caps = shown(&line);
        assert_eq!(caps.len(), 1);
        assert_eq!(caps[0].chars().count(), LETTERS);
        assert!(caps[0].ends_with("six seven"));
        for named in [Named::Left, Named::Right, Named::Up, Named::Down, Named::Tab] {
            line.press(self::named(NONE, named), Keys::All, KEEP, at(10));
        }
        assert_eq!(shown(&line), ["→", "↑", "↓", "tab"]);
        // Half of a letter with an accent.
        assert!(!line.press(letter(NONE, "", ""), Keys::All, KEEP, at(20)));
    }
}
