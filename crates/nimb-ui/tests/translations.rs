//! Every text of the interface has a translation, and no translation is left over.
#![allow(clippy::unwrap_used)]

use std::{collections::BTreeSet, fs, path::Path};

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
        // says how something is, or as the name of a sound.
        for context in ["short", "state", "sound"] {
            source = source.replace(&format!("@tr(\"{context}\" => \""), "@tr(\"");
        }
        used.extend(quoted(&source, "@tr(\""));
    }
    assert!(used.len() > 40, "the texts were not found: {used:?}");
    for language in ["ru", "xx"] {
        let file = root.join(format!("lang/{language}/LC_MESSAGES/nimb-ui.po"));
        let source = fs::read_to_string(file).unwrap();
        assert_eq!(used, quoted(&source, "msgid \""), "{language}");
        assert_eq!(source.matches("msgstr \"\"").count(), 1, "{language}: empty translation");
    }
}
