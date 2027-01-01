//! Every text of the interface has a translation, and no translation is left over.
#![allow(clippy::unwrap_used)]

use std::{collections::BTreeSet, fs, path::Path};

use nimb_core::language::Language;

/// Everything between `start` and the next quote that is not escaped.
fn quoted(source: &str, start: &str) -> BTreeSet<String> {
    let texts = source.split(start).skip(1).map(|rest| {
        let mut escaped = false;
        let is_text = |c: &char| {
            let end = *c == '"' && !escaped;
            escaped = *c == '\\' && !escaped;
            !end
        };
        rest.chars().take_while(is_text).collect::<String>()
    });
    texts.filter(|text| !text.is_empty()).collect()
}

#[test]
fn all_texts_are_translated() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut used = BTreeSet::new();
    for file in fs::read_dir(root.join("ui")).unwrap() {
        let mut source = fs::read_to_string(file.unwrap().path()).unwrap();
        // The same text can have another translation where there is little room, in a row that
        // says how something is, as the name of a sound, a month or a page, in a date, for the
        // room a thing takes, for a program that nobody holds back, for languages,
        // for keys, for how something is drawn, for no gap, after a number, for a button that
        // ends a pause, or for a time of day.
        for context in [
            "short",
            "state",
            "sound",
            "month",
            "long",
            "reminder",
            "date",
            "column",
            "space",
            "page",
            "programs",
            "languages",
            "a language",
            "a time in a video",
            "download",
            "verb",
            "a window",
            "keys",
            "look",
            "a gap",
            "after a number",
            "pause",
            "clock",
        ] {
            source = source.replace(&format!("@tr(\"{context}\" => \""), "@tr(\"");
        }
        used.extend(quoted(&source, "@tr(\""));
    }
    assert!(used.len() > 40, "the texts were not found: {used:?}");
    for language in languages() {
        let source = texts_of(root, &language);
        assert_eq!(used, quoted(&source, "msgid \""), "{language}");
        assert_eq!(source.matches("msgstr \"\"").count(), 1, "{language}: empty translation");
    }
}

fn texts_of(root: &Path, language: &str) -> String {
    fs::read_to_string(root.join(format!("lang/{language}/LC_MESSAGES/nimb-ui.po"))).unwrap()
}

/// Of the list in the settings, and the one for the tests.
fn languages() -> BTreeSet<String> {
    let codes = Language::ALL.map(Language::code).into_iter().filter(|code| !code.is_empty());
    codes.chain(["xx"]).map(Into::into).collect()
}

#[test]
fn every_language_of_the_list_has_its_folder() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let folders = fs::read_dir(root.join("lang")).unwrap();
    let folders = folders.map(|entry| entry.unwrap().file_name().into_string().unwrap());
    let folders: BTreeSet<_> = folders.filter(|name| !name.starts_with('.')).collect();
    assert_eq!(folders, languages());
}

/// A translation that lost one would show a text without its number.
#[test]
fn placeholders_are_translated_too() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let marks = |line: &str| {
        let mut marks: Vec<_> = line.match_indices('{').map(|(at, _)| &line[at..at + 2]).collect();
        marks.sort_unstable();
        marks.join(" ")
    };
    for language in languages() {
        let mut original = String::new();
        for line in texts_of(root, &language).lines() {
            if line.starts_with("msgid \"") {
                original = marks(line);
            } else if line.starts_with("msgstr") {
                assert_eq!(original, marks(line), "{language}: {line}");
            }
        }
    }
}
