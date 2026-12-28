//! What the user has opened from the window: for the empty field, and so that the same letters
//! find the same thing next time.

use std::collections::VecDeque;

/// More than this nobody scrolls through, and older habits do not count any more.
const MOST: usize = 200;
/// Longer lines are damaged.
const LONGEST: usize = 4096;
/// A choice made with the same letters says more than one made with others.
const SAME_LETTERS: u32 = 10;

/// One thing that was opened.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Opened {
    /// What it is, in the words of whoever has found it.
    pub key: String,
    /// The letters that have found it, as [`super::fit::Wanted::text`] has them.
    pub letters: String,
}

/// The newest first. Every key with every text is there once.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Memory(VecDeque<Opened>);

impl Memory {
    pub fn read(text: &str) -> Self {
        let lines = text.lines().filter(|line| line.len() <= LONGEST);
        let opened = lines.filter_map(|line| line.split_once('\t'));
        let opened = opened.filter(|(_, key)| !key.is_empty());
        Self(
            opened
                .map(|(letters, key)| Opened { key: key.to_owned(), letters: letters.to_owned() })
                .take(MOST)
                .collect(),
        )
    }

    pub fn write(&self) -> String {
        self.0.iter().map(|opened| format!("{}\t{}\n", opened.letters, opened.key)).collect()
    }

    pub fn remember(&mut self, key: &str, letters: &str) {
        // Such a name would come back as two.
        if key.is_empty() || key.contains(char::is_control) || key.len() + letters.len() >= LONGEST
        {
            return;
        }
        let letters = letters.replace(char::is_control, " ");
        self.0.retain(|opened| opened.key != key || opened.letters != letters);
        self.0.push_front(Opened { key: key.to_owned(), letters });
        self.0.truncate(MOST);
    }

    /// It is gone, or the user does not want to see it here.
    pub fn forget(&mut self, key: &str) {
        self.0.retain(|opened| opened.key != key);
    }

    /// Everything that was opened, each thing once.
    pub fn recent(&self) -> impl Iterator<Item = &str> {
        let first = |index: &usize| {
            !self.0.iter().take(*index).any(|earlier| earlier.key == self.0[*index].key)
        };
        (0..self.0.len()).filter(first).map(|index| self.0[index].key.as_str())
    }

    /// How much speaks for `key`. Zero if it was never opened with letters like these.
    pub fn weight(&self, key: &str, letters: &str) -> u32 {
        let own = self.0.iter().enumerate().filter(|(_, opened)| opened.key == key);
        let weights = own.filter_map(|(age, opened)| {
            // Whoever has typed "saf" once will type "sa" the next time, or "safar".
            let same = if opened.letters == letters {
                SAME_LETTERS
            } else if !letters.is_empty()
                && (opened.letters.starts_with(letters) || letters.starts_with(&opened.letters))
                && !opened.letters.is_empty()
            {
                1
            } else {
                return None;
            };
            let age = u32::try_from(age).unwrap_or(u32::MAX);
            Some(same * 1000 + 999u32.saturating_sub(age))
        });
        weights.max().unwrap_or(0)
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_last_one_comes_first() {
        let mut memory = Memory::default();
        memory.remember("app:Notes", "no");
        memory.remember("app:Safari", "saf");
        memory.remember("app:Notes", "not");
        assert_eq!(memory.recent().collect::<Vec<_>>(), ["app:Notes", "app:Safari"]);
        memory.forget("app:Notes");
        assert_eq!(memory.recent().collect::<Vec<_>>(), ["app:Safari"]);
    }

    #[test]
    fn it_comes_back_from_the_file() {
        let mut memory = Memory::default();
        memory.remember("file:/tmp/Договор.docx", "дог");
        memory.remember("app:Notes", "");
        memory.remember("file:/tmp/a\nb", "a");
        memory.remember("file:/tmp/tab", "a\tb");
        assert_eq!(Memory::read(&memory.write()), memory);
        assert_eq!(memory.recent().count(), 3);
        assert_eq!(Memory::read("no tab here\n\t\n"), Memory::default());
    }

    #[test]
    fn the_same_letters_count_most() {
        let mut memory = Memory::default();
        memory.remember("app:Notes", "n");
        memory.remember("app:News", "ne");
        assert!(memory.weight("app:Notes", "n") > memory.weight("app:News", "n"));
        assert!(memory.weight("app:News", "n") > 0);
        assert_eq!(memory.weight("app:News", "safari"), 0);
        assert_eq!(memory.weight("app:Safari", "n"), 0);
        // Opened from the empty field, so no letters lead there.
        memory.remember("app:Mail", "");
        assert_eq!(memory.weight("app:Mail", "ma"), 0);
    }

    #[test]
    fn it_does_not_grow_for_ever() {
        let mut memory = Memory::default();
        for number in 0..MOST * 2 {
            memory.remember(&format!("file:{number}"), "a");
        }
        assert_eq!(memory.recent().count(), MOST);
    }
}
