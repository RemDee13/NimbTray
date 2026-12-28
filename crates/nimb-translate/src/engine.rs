//! Translates with the languages of the [`Store`](crate::Store), all of them from or to English.
//!
//! It works in a process of its own: a second copy of this program that gives all its memory back
//! when the window closes, and that takes nothing with it when a file is broken.

use std::{
    env,
    io::{self, BufRead, Write},
    mem,
    path::{Path, PathBuf},
    process::Command,
};

use fxtranslate::engine::Engine as Model;
use serde_json::{Value, json};

use crate::process::Process;

const ARGUMENT: &str = "--translate-lines";
/// Two languages need four of them, and more are hardly in use at the same time.
const MOST: usize = 4;
/// The models know sentences. Everything longer takes very long, and gets worse.
const SENTENCE: usize = 200;
/// From here on a sentence ends at the next space.
const LONG: usize = 160;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Way {
    FromEnglish,
    ToEnglish,
}

#[derive(Debug, Default)]
pub struct Engine(Process);

impl Engine {
    pub fn translate(&self, text: &str, folder: &Path, way: Way) -> Option<String> {
        let way = if way == Way::ToEnglish { "from" } else { "to" };
        let wish = json!({ "text": text, "folder": folder.to_str()?, "way": way });
        let (state, text) = self.0.ask(command, &wish)?;
        (state == "done").then_some(text)
    }

    pub fn end(&self) {
        self.0.end();
    }
}

fn command() -> Option<Command> {
    let mut command = Command::new(env::current_exe().ok()?);
    command.arg(ARGUMENT);
    Some(command)
}

/// Answers if this process was started to translate. It ends with its input.
pub fn helper(mut arguments: impl Iterator<Item = String>) -> Option<bool> {
    if arguments.next()? != ARGUMENT {
        return None;
    }
    Some(serve(io::stdin().lock(), io::stdout().lock()).is_ok())
}

fn serve(input: impl BufRead, mut output: impl Write) -> io::Result<()> {
    let mut models = Models::default();
    for line in input.lines() {
        let done = serde_json::from_str(&line?).ok().and_then(|wish| models.answer(&wish));
        let state = if done.is_some() { "done" } else { "failed" };
        writeln!(output, "{}", json!({ "state": state, "text": done.unwrap_or_default() }))?;
        output.flush()?;
    }
    Ok(())
}

/// The latest one is the last one.
#[derive(Default)]
struct Models(Vec<(PathBuf, Model)>);

impl Models {
    fn answer(&mut self, wish: &Value) -> Option<String> {
        let of = |key: &str| wish.get(key)?.as_str();
        let way = of("way").filter(|way| ["from", "to"].contains(way))?;
        let model = self.get(&Path::new(of("folder")?).join(way))?;
        let translate = |part: &str| with_bytes(&model.translate(part));
        Some(joined(sentences(of("text")?).iter().map(|part| translate(part))))
    }

    /// `path` is the folder and the beginning of the names, such as "languages/el/from".
    fn get(&mut self, path: &Path) -> Option<&Model> {
        let known = self.0.iter().position(|(known, _)| known == path);
        let found = match known {
            Some(at) => self.0.remove(at),
            None => (path.to_owned(), load(path)?),
        };
        if self.0.len() == MOST {
            self.0.remove(0);
        }
        self.0.push(found);
        self.0.last().map(|(_, model)| model)
    }
}

fn load(path: &Path) -> Option<Model> {
    let file = |part: &str| {
        let mut name = path.as_os_str().to_owned();
        name.push(format!("-{part}"));
        PathBuf::from(name)
    };
    let both = file("vocab");
    // Languages with letters of their own have two lists of words.
    let [source, target] =
        if both.exists() { [both.clone(), both] } else { [file("source"), file("target")] };
    Model::load_mmapped(file("model"), source, target).ok()
}

/// Cuts a text where its sentences end, or at a space where one is too long.
fn sentences(text: &str) -> Vec<String> {
    let (mut all, mut part, mut count) = (Vec::new(), String::new(), 0);
    let mut letters = text.chars().peekable();
    while let Some(letter) = letters.next() {
        part.push(letter);
        count += 1;
        let gap = letters.peek().is_none_or(|next| next.is_whitespace());
        let ends = (gap && ".!?;:…".contains(letter)) || WIDE.contains(&letter);
        if ends || (count > LONG && gap) || count >= SENTENCE {
            all.push(mem::take(&mut part));
            count = 0;
        }
    }
    all.push(part);
    let trimmed = all.iter().map(|part| part.trim().to_owned());
    trimmed.filter(|part| !part.is_empty()).collect()
}

/// No space follows them.
const WIDE: [char; 3] = ['。', '！', '？'];

fn joined(parts: impl Iterator<Item = String>) -> String {
    let mut whole = String::new();
    for part in parts {
        if !whole.is_empty() && !whole.ends_with(WIDE) {
            whole.push(' ');
        }
        whole.push_str(part.trim());
    }
    whole
}

/// Letters that a model does not know come as their bytes, such as "<0xF0><0x9F>".
fn with_bytes(text: &str) -> String {
    let (mut whole, mut rest) = (Vec::new(), text);
    while let Some(at) = rest.find("<0x") {
        whole.extend_from_slice(&rest.as_bytes()[..at]);
        rest = &rest[at..];
        let digits = rest.get(3..5).filter(|_| rest.as_bytes().get(5) == Some(&b'>'));
        let length = match digits.and_then(|digits| u8::from_str_radix(digits, 16).ok()) {
            Some(byte) => {
                whole.push(byte);
                6
            }
            None => {
                whole.extend_from_slice(b"<0x");
                3
            }
        };
        rest = &rest[length..];
    }
    whole.extend_from_slice(rest.as_bytes());
    String::from_utf8_lossy(&whole).into_owned()
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::time::Instant;

    use super::*;
    use crate::{Stop, Store, languages};

    #[test]
    fn a_text_is_cut_into_sentences() {
        let of = |text| sentences(text);
        assert_eq!(of("Привет! Как дела? 3.5 км"), ["Привет!", "Как дела?", "3.5 км"]);
        assert_eq!(of("你好。我是谁？"), ["你好。", "我是谁？"]);
        assert_eq!(of(" \n "), Vec::<String>::new());
        let long = "word ".repeat(100);
        assert!(of(&long).iter().all(|part| part.chars().count() <= LONG + 5));
        assert_eq!(joined(of(&long).into_iter()), long.trim());
        let endless = "ы".repeat(450);
        assert_eq!(of(&endless).iter().map(|part| part.chars().count()).max(), Some(SENTENCE));
        assert_eq!(joined(of("你好。我是谁？").into_iter()), "你好。我是谁？");
    }

    #[test]
    fn unknown_letters_come_back() {
        assert_eq!(with_bytes("hi <0xF0><0x9F><0x99><0x82>!"), "hi 🙂!");
        assert_eq!(with_bytes("a <0xZZ> <0x4"), "a <0xZZ> <0x4");
        assert_eq!(with_bytes("<0xы>"), "<0xы>");
    }

    #[test]
    fn a_wish_that_cannot_be_done_has_an_answer() {
        let folder = env::temp_dir().join("no such language");
        let wish = json!({ "text": "привет", "folder": folder, "way": "from" });
        let mut output = Vec::new();
        serve(format!("{wish}\nnonsense\n").as_bytes(), &mut output).unwrap();
        let failed = "{\"state\":\"failed\",\"text\":\"\"}\n";
        assert_eq!(String::from_utf8(output).unwrap(), failed.repeat(2));
        assert_eq!(helper(["--other".to_owned()].into_iter()), None);
    }

    /// Downloads every language as the program does, takes some sentences there and back again, and
    /// counts the words that are still the same. `NIMBTRAY_LANGUAGES` is the server, and
    /// `NIMBTRAY_LANGUAGES_ONLY` names some of them.
    #[test]
    #[ignore = "needs the files of the languages, which take 2.4 GB"]
    fn every_language_translates() {
        const TEXTS: [(&str, &[&str]); 6] = [
            ("The red book is on the table.", &["red", "book", "table"]),
            (
                "My brother drinks coffee every morning.",
                &["brother", "drinks", "coffee", "morning"],
            ),
            ("Where is the train station?", &["where", "train", "station"]),
            ("We will meet on Thursday at ten o'clock.", &["meet", "thursday"]),
            ("The doctor speaks with the child.", &["doctor", "child"]),
            ("Thank you, the soup was very good.", &["thank", "soup", "good"]),
        ];
        let server = env::var("NIMBTRAY_LANGUAGES").unwrap();
        let only = env::var("NIMBTRAY_LANGUAGES_ONLY").unwrap_or_default();
        let folder = env::temp_dir().join(format!("nimb-languages-{}", std::process::id()));
        let store = Store::from(folder.clone(), server);
        let (all, mut bad) = (TEXTS.iter().map(|(_, words)| words.len()).sum::<usize>(), vec![]);
        for language in languages() {
            if !only.is_empty() && !only.split(' ').any(|code| code == language.code) {
                continue;
            }
            assert_eq!(store.get(language, &Stop::default(), &mut |_| {}), Ok(()));
            let mut models = Models::default();
            let mut ask = |text: &str, way| {
                let folder = folder.join(language.code);
                let wish = json!({ "text": text, "folder": folder, "way": way });
                models.answer(&wish).unwrap_or_default()
            };
            // The first one also loads both of them.
            let start = Instant::now();
            let hello = ask("Hello", "to");
            ask(&hello, "from");
            let load = start.elapsed().as_millis();
            let start = Instant::now();
            let there: Vec<_> = TEXTS.iter().map(|(text, _)| ask(text, "to")).collect();
            let back: Vec<_> = there.iter().map(|text| ask(text, "from").to_lowercase()).collect();
            let time = start.elapsed().as_millis() / (2 * TEXTS.len() as u128);
            let same = |((_, words), back): (&(&str, &[&str]), &String)| {
                words.iter().filter(|word| back.contains(**word)).count()
            };
            let count: usize = TEXTS.iter().zip(&back).map(same).sum();
            println!(
                "{:8} {count:2} of {all}, load {load} ms, sentence {time} ms: {}",
                language.code, there[0]
            );
            if count * 3 < all * 2
                || there.iter().zip(TEXTS).any(|(there, (text, _))| there == text)
            {
                bad.push((language.code, back));
            }
            drop(models);
            store.remove(language.code).unwrap();
        }
        let _ = std::fs::remove_dir_all(folder);
        assert!(bad.is_empty(), "{bad:#?}");
    }
}
