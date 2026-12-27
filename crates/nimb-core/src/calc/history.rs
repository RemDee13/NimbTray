//! The last calculations.

/// More than a line can show, so that a wider panel shows more.
const LONGEST: usize = 20;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// As it was typed.
    pub text: String,
    /// As it was shown.
    pub result: String,
}

/// The newest first.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct History(Vec<Entry>);

impl History {
    pub fn read(stored: &str) -> Self {
        let entries = stored.lines().filter_map(|line| {
            let (text, result) = line.split_once('\t')?;
            Some(Entry { text: text.to_owned(), result: result.to_owned() })
        });
        Self(entries.take(LONGEST).collect())
    }

    pub fn stored(&self) -> String {
        self.0.iter().map(|entry| format!("{}\t{}\n", entry.text, entry.result)).collect()
    }

    /// Says whether something changed. The same calculation is not there twice.
    pub fn add(&mut self, text: &str, result: &str) -> bool {
        let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
        let entry = Entry { text, result: result.replace(['\t', '\n'], " ") };
        if entry.text.is_empty() || self.0.first() == Some(&entry) {
            return false;
        }
        self.0.retain(|other| other.text != entry.text);
        self.0.insert(0, entry);
        self.0.truncate(LONGEST);
        true
    }

    pub fn entries(&self) -> &[Entry] {
        &self.0
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_newest_is_first_and_nothing_is_there_twice() {
        let mut history = History::default();
        assert!(history.add("1 + 1", "2"));
        assert!(history.add("  5   миль ", "8,05\u{a0}км"));
        assert!(!history.add("5 миль", "8,05\u{a0}км"));
        assert!(history.add("1 + 1", "2"));
        let texts: Vec<_> = history.entries().iter().map(|entry| entry.text.as_str()).collect();
        assert_eq!(texts, ["1 + 1", "5 миль"]);
        assert!(!history.add(" ", "0"));
    }

    #[test]
    fn it_is_read_as_it_was_stored() {
        let mut history = History::default();
        for number in 0..30 {
            history.add(&format!("{number}\t+ 1"), &format!("{}\n", number + 1));
        }
        assert_eq!(history.entries().len(), LONGEST);
        assert_eq!(history.entries()[0].text, "29 + 1");
        assert_eq!(History::read(&history.stored()), history);
        assert_eq!(History::read("nothing\n\n"), History::default());
    }
}
