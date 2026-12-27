//! What is new in this version, and whether the user has seen it.

use std::{fs, io, path::Path, rc::Rc};

use nimb_core::{files, version::Version};
use nimb_ui::{NewsBlock, NewsKind, NewsPart};
use slint::{ModelRc, SharedString, VecModel};

/// Holds the version whose news was shown last.
const FILE: &str = "seen-version";
const ENGLISH: &str = include_str!("../../../CHANGELOG.md");
const RUSSIAN: &str = include_str!("../news/ru.md");
/// The headings in both files, in the order in which the blocks are shown.
const KINDS: [(NewsKind, [&str; 2]); 3] = [
    (NewsKind::Added, ["Added", "Добавлено"]),
    (NewsKind::Removed, ["Removed", "Убрано"]),
    (NewsKind::Fixed, ["Fixed", "Исправлено"]),
];

/// The version before this one, if the app was updated and its news has not been shown yet.
/// After the first start there is nothing new.
pub fn updated_from(folder: &Path, current: Version) -> Option<Version> {
    let seen = fs::read_to_string(folder.join(FILE)).ok().as_deref().and_then(Version::parse);
    if seen.is_none() {
        crate::modules::report("remember the version", remember(folder, current));
    }
    seen.filter(|seen| *seen < current)
}

/// The news of this version will not come up by itself again.
pub fn remember(folder: &Path, version: Version) -> io::Result<()> {
    files::write_atomic(&folder.join(FILE), format!("{version}\n").as_bytes())
}

/// The news of the current version, or of all versions since the one before the update.
pub fn model(russian: bool, updated_from: Option<Version>) -> ModelRc<NewsPart> {
    let parts = parse(if russian { RUSSIAN } else { ENGLISH });
    let parts = select(&parts, updated_from, Version::current()).into_iter().map(|part| {
        let blocks = part.blocks().map(|(kind, lines)| {
            let lines: VecModel<SharedString> = lines.into_iter().map(Into::into).collect();
            NewsBlock { kind, lines: Rc::new(lines).into() }
        });
        let blocks = Rc::new(blocks.collect::<VecModel<_>>());
        NewsPart { version: part.name.into(), blocks: blocks.into() }
    });
    Rc::new(parts.collect::<VecModel<_>>()).into()
}

struct Part<'a> {
    name: &'a str,
    version: Version,
    lines: Vec<(NewsKind, &'a str)>,
}

impl<'a> Part<'a> {
    /// Without those that would be empty.
    fn blocks(&self) -> impl Iterator<Item = (NewsKind, Vec<&'a str>)> {
        let of = |kind| self.lines.iter().filter(move |line| line.0 == kind).map(|line| line.1);
        let blocks = KINDS.map(|(kind, _)| (kind, of(kind).collect::<Vec<_>>()));
        blocks.into_iter().filter(|(_, lines)| !lines.is_empty())
    }
}

/// Newest first. Everything else in the file is for readers of the repository.
fn parse(text: &str) -> Vec<Part<'_>> {
    let (mut parts, mut kind) = (Vec::<Part>::new(), NewsKind::Added);
    for line in text.lines() {
        if let Some(name) = line.strip_prefix("## ") {
            let name = name.trim();
            if let Some(version) = Version::parse(name) {
                parts.push(Part { name, version, lines: Vec::new() });
                kind = NewsKind::Added;
            }
        } else if let Some(name) = line.strip_prefix("### ") {
            kind = kind_of(name).unwrap_or(NewsKind::Added);
        } else if let (Some(line), Some(part)) = (line.strip_prefix("- "), parts.last_mut()) {
            part.lines.push((kind, line.trim()));
        }
    }
    parts
}

fn kind_of(heading: &str) -> Option<NewsKind> {
    KINDS.iter().find(|(_, names)| names.contains(&heading.trim())).map(|(kind, _)| *kind)
}

fn select<'a, 'b>(
    parts: &'a [Part<'b>],
    updated_from: Option<Version>,
    current: Version,
) -> Vec<&'a Part<'b>> {
    let wanted = |part: &&Part| match updated_from {
        Some(before) => before < part.version && part.version <= current,
        None => part.version == current,
    };
    let chosen: Vec<_> = parts.iter().filter(wanted).collect();
    // A development build has no entry of its own yet.
    if chosen.is_empty() { parts.first().into_iter().collect() } else { chosen }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    const TEXT: &str =
        "# Title\n- not news\n## 0.2.0\r\n- c\r\n- d\n\n## 0.1.1\n- b\n## 0.1.0\n- a\n";

    fn names(updated_from: Option<Version>, current: Version) -> Vec<&'static str> {
        select(&parse(TEXT), updated_from, current).iter().map(|part| part.name).collect()
    }

    #[test]
    fn an_update_shows_everything_that_was_skipped() {
        let current = Version(0, 2, 0);
        assert_eq!(names(None, current), ["0.2.0"]);
        assert_eq!(names(Some(Version(0, 1, 1)), current), ["0.2.0"]);
        assert_eq!(names(Some(Version(0, 1, 0)), current), ["0.2.0", "0.1.1"]);
        assert_eq!(names(None, Version(0, 1, 1)), ["0.1.1"]);
        assert_eq!(names(None, Version(0, 0, 0)), ["0.2.0"]);
    }

    #[test]
    fn what_was_added_comes_before_what_was_removed_and_fixed() {
        let blocks = |text| parse(text)[0].blocks().collect::<Vec<_>>();
        let (added, removed, fixed) = (NewsKind::Added, NewsKind::Removed, NewsKind::Fixed);
        assert_eq!(blocks(TEXT), [(added, vec!["c", "d"])], "without headings");
        let mixed =
            "## 0.2.0\n### Fixed\r\n- f\n### Added\n- a\n- b\n### Убрано\n- r\n## 0.1.0\n- z\n";
        assert_eq!(
            blocks(mixed),
            [(added, vec!["a", "b"]), (removed, vec!["r"]), (fixed, vec!["f"])]
        );
        assert_eq!(parse(mixed)[1].lines, [(added, "z")], "the next version begins anew");
    }

    #[test]
    fn news_comes_once_and_only_after_an_update() {
        let folder = std::env::temp_dir().join(format!("nimb-news-{}", std::process::id()));
        files::ensure_private_dir(&folder).unwrap();
        let (old, new) = (Version(0, 1, 0), Version(0, 2, 0));
        assert_eq!(updated_from(&folder, old), None, "first start");
        assert_eq!(updated_from(&folder, old), None, "second start");
        assert_eq!(updated_from(&folder, new), Some(old), "after the update");
        assert_eq!(updated_from(&folder, new), Some(old), "not shown yet");
        remember(&folder, new).unwrap();
        assert_eq!(updated_from(&folder, new), None, "shown");
        assert_eq!(updated_from(&folder, old), None, "an older version");
        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn both_languages_tell_the_same() {
        let shape = |text| -> Vec<_> {
            let kinds = |part: &Part| part.lines.iter().map(|line| line.0).collect::<Vec<_>>();
            parse(text).iter().map(|part| (part.version, kinds(part))).collect()
        };
        for heading in [ENGLISH, RUSSIAN].iter().flat_map(|text| text.lines()) {
            let known = heading.strip_prefix("### ").is_none_or(|name| kind_of(name).is_some());
            assert!(known, "{heading}");
        }
        let english = shape(ENGLISH);
        assert_eq!(english, shape(RUSSIAN));
        assert!(english.is_sorted_by(|a, b| a.0 > b.0), "newest first");
        assert!(english.iter().all(|(_, lines)| !lines.is_empty()));
        let current = Version::current();
        assert!(
            current == Version(0, 0, 0) || english.iter().any(|(version, _)| *version == current),
            "CHANGELOG.md has nothing about this version"
        );
    }
}
