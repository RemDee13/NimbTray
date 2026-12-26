//! What is new in this version, and whether the user has seen it.

use std::{fs, io, path::Path, rc::Rc};

use nimb_core::files;
use nimb_ui::NewsPart;
use slint::{ModelRc, SharedString, VecModel};

/// Holds the version whose news was shown last.
const FILE: &str = "seen-version";
const ENGLISH: &str = include_str!("../../../CHANGELOG.md");
const RUSSIAN: &str = include_str!("../news/ru.md");

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version(u32, u32, u32);

impl Version {
    pub fn current() -> Self {
        Self::parse(env!("CARGO_PKG_VERSION")).unwrap_or(Self(0, 0, 0))
    }

    /// Knows only the three numbers. What follows a hyphen or a plus is left out.
    fn parse(text: &str) -> Option<Self> {
        let numbers = text.trim().split(['-', '+']).next()?;
        let mut numbers = numbers.split('.').map(|number| number.parse().ok());
        let version = Self(numbers.next()??, numbers.next()??, numbers.next()??);
        numbers.next().is_none().then_some(version)
    }
}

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
pub fn remember(folder: &Path, Version(major, minor, patch): Version) -> io::Result<()> {
    files::write_atomic(&folder.join(FILE), format!("{major}.{minor}.{patch}\n").as_bytes())
}

/// The news of the current version, or of all versions since the one before the update.
pub fn model(russian: bool, updated_from: Option<Version>) -> ModelRc<NewsPart> {
    let parts = parse(if russian { RUSSIAN } else { ENGLISH });
    let parts = select(&parts, updated_from, Version::current()).into_iter().map(|part| {
        let lines: VecModel<SharedString> = part.lines.iter().map(|line| (*line).into()).collect();
        NewsPart { version: part.name.into(), lines: Rc::new(lines).into() }
    });
    Rc::new(parts.collect::<VecModel<_>>()).into()
}

struct Part<'a> {
    name: &'a str,
    version: Version,
    lines: Vec<&'a str>,
}

/// Newest first. Everything else in the file is for readers of the repository.
fn parse(text: &str) -> Vec<Part<'_>> {
    let mut parts: Vec<Part> = Vec::new();
    for line in text.lines() {
        if let Some(name) = line.strip_prefix("## ") {
            let name = name.trim();
            if let Some(version) = Version::parse(name) {
                parts.push(Part { name, version, lines: Vec::new() });
            }
        } else if let (Some(line), Some(part)) = (line.strip_prefix("- "), parts.last_mut()) {
            part.lines.push(line.trim());
        }
    }
    parts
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
        assert_eq!(parse(TEXT)[0].lines, ["c", "d"]);
    }

    #[test]
    fn versions_are_compared_as_numbers() {
        assert!(Version::parse("0.10.0") > Version::parse("0.9.1"));
        assert_eq!(Version::parse("1.2.3-rc.1\n"), Some(Version(1, 2, 3)));
        for wrong in ["", "1.2", "1.2.3.4", "1.x.3", "Unreleased"] {
            assert_eq!(Version::parse(wrong), None, "{wrong}");
        }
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
            parse(text).iter().map(|part| (part.version, part.lines.len())).collect()
        };
        let english = shape(ENGLISH);
        assert_eq!(english, shape(RUSSIAN));
        assert!(english.is_sorted_by(|a, b| a.0 > b.0), "newest first");
        assert!(english.iter().all(|(_, lines)| *lines > 0));
        let current = Version::current();
        assert!(
            current == Version(0, 0, 0) || english.iter().any(|(version, _)| *version == current),
            "CHANGELOG.md has nothing about this version"
        );
    }
}
