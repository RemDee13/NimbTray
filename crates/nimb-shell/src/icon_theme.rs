//! What the files of a Linux desktop say about icons. Nothing here asks the system, so that the
//! tests run everywhere.
//!
//! - Themes: <https://specifications.freedesktop.org/icon-theme/latest/>
//! - Kinds of files: <https://specifications.freedesktop.org/shared-mime-info/latest/>

use std::collections::HashMap;

/// A theme, as its `index.theme` describes it.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Theme {
    /// Themes that have what this one does not have.
    pub inherits: Vec<String>,
    pub folders: Vec<Folder>,
}

/// A folder of a theme, and for how many pixels its icons were drawn.
#[derive(Debug, PartialEq, Eq)]
pub struct Folder {
    pub name: String,
    least: u32,
    most: u32,
}

impl Folder {
    /// How badly its icons fit. A large one that gets smaller looks better than the other way
    /// round.
    pub fn distance(&self, side: u32) -> u32 {
        const WORSE: u32 = 8;

        if side > self.most { (side - self.most) * WORSE } else { self.least.saturating_sub(side) }
    }
}

/// The value of a key in a group such as `[Icon Theme]`.
pub fn value<'a>(text: &'a str, group: &str, key: &str) -> Option<&'a str> {
    groups(text).find(|(name, _)| *name == group)?.1.into_iter().find_map(|line| {
        let (known, value) = line.split_once('=')?;
        (known.trim_end() == key).then(|| value.trim_start())
    })
}

/// The groups of such a file with their lines.
fn groups(text: &str) -> impl Iterator<Item = (&str, Vec<&str>)> {
    let mut lines = text.lines().map(str::trim).peekable();
    std::iter::from_fn(move || {
        let name = loop {
            let line = lines.next()?;
            if let Some(name) = line.strip_prefix('[').and_then(|line| line.strip_suffix(']')) {
                break name;
            }
        };
        let mut inside = Vec::new();
        while let Some(line) = lines.next_if(|line| !line.starts_with('[')) {
            inside.push(line);
        }
        Some((name, inside))
    })
}

pub fn theme(text: &str) -> Theme {
    let groups: HashMap<&str, HashMap<&str, &str>> = groups(text)
        .map(|(name, lines)| {
            let pairs = lines.into_iter().filter_map(|line| line.split_once('='));
            (name, pairs.map(|(key, value)| (key.trim_end(), value.trim_start())).collect())
        })
        .collect();
    let Some(about) = groups.get("Icon Theme") else { return Theme::default() };
    let list = |key: &str| about.get(key).copied().unwrap_or_default().split(',').map(str::trim);
    let folder = |name: &str| {
        let about = groups.get(name)?;
        let number = |key: &str| about.get(key)?.parse::<u32>().ok();
        let (size, scale) = (number("Size")?, number("Scale").unwrap_or(1));
        let (least, most) = match about.get("Type").copied() {
            Some("Fixed") => (size, size),
            Some("Scalable") => {
                (number("MinSize").unwrap_or(size), number("MaxSize").unwrap_or(size))
            }
            _ => {
                let around = number("Threshold").unwrap_or(2);
                (size.saturating_sub(around), size.saturating_add(around))
            }
        };
        let (least, most) = (least.saturating_mul(scale), most.saturating_mul(scale));
        Some(Folder { name: name.to_owned(), least, most })
    };
    Theme {
        inherits: list("Inherits").filter(|name| !name.is_empty()).map(str::to_owned).collect(),
        folders: list("Directories").chain(list("ScaledDirectories")).filter_map(folder).collect(),
    }
}

/// The kinds of files by the ends of their names, from `globs2`: `50:text/x-python:*.py`. The line
/// with the greater weight wins, and the first one of the same weight.
pub fn kinds(text: &str) -> HashMap<String, String> {
    let mut kinds: HashMap<String, (u32, String)> = HashMap::new();
    for line in text.lines() {
        let mut parts = line.splitn(4, ':');
        let (Some(weight), Some(kind), Some(name)) = (parts.next(), parts.next(), parts.next())
        else {
            continue;
        };
        let (Ok(weight), Some(end)) = (weight.parse::<u32>(), name.strip_prefix("*.")) else {
            continue;
        };
        if end.contains(['*', '?', '[']) {
            continue;
        }
        let end = end.to_lowercase();
        if kinds.get(&end).is_none_or(|(known, _)| *known < weight) {
            kinds.insert(end, (weight, kind.to_owned()));
        }
    }
    kinds.into_iter().map(|(end, (_, kind))| (end, kind)).collect()
}

/// The kind of a file by its name. The longest end that is known counts: `tar.gz` before `gz`.
pub fn kind_of<'a>(name: &str, kinds: &'a HashMap<String, String>) -> Option<&'a str> {
    let name = name.to_lowercase();
    let ends = name.match_indices('.').map(|(at, _)| &name[at + 1..]);
    ends.filter_map(|end| kinds.get(end)).map(String::as_str).next()
}

/// The names of the icon for a kind of file, the best one first. `general` is that of
/// `generic-icons`, such as `application/pdf:x-office-document`.
pub fn icons_of(kind: &str, general: &str) -> Vec<String> {
    let own = kind.replace('/', "-");
    let line = general.lines().find_map(|line| line.strip_prefix(kind)?.strip_prefix(':'));
    let media = kind.split('/').next().unwrap_or_default();
    let mut names = vec![own];
    names.extend(line.map(|name| name.trim().to_owned()));
    names.push(format!("{media}-x-generic"));
    names
}

/// A drawing that asks for this many pixels on its longer side. Without that it would be decoded
/// in its own size, which is small for most icons, and be blurred afterwards.
pub fn with_side(drawing: &str, side: u32) -> Option<String> {
    let start = drawing.match_indices("<svg").map(|(at, _)| at + 4);
    let start = start.into_iter().find(|at| drawing[*at..].starts_with(char::is_whitespace))?;
    let (inside, end) = attributes(&drawing[start..])?;
    let find = |key: &str| inside.iter().find(|(name, ..)| *name == key).map(|(_, value, _)| value);
    let number = |key: &str| {
        let text = find(key)?.trim().trim_end_matches("px");
        text.parse::<f64>().ok().filter(|number| *number > 0.0)
    };
    let view = find("viewBox").map(|view| {
        let numbers = view.split([' ', ',', '\n', '\t']).filter(|part| !part.is_empty());
        numbers.filter_map(|part| part.parse::<f64>().ok()).collect::<Vec<_>>()
    });
    let (width, height) = match view.as_deref() {
        Some(&[_, _, width, height]) if width > 0.0 && height > 0.0 => (width, height),
        _ => (number("width")?, number("height")?),
    };
    let share = f64::from(side) / width.max(height);
    let mut text = String::with_capacity(drawing.len() + 64);
    text.push_str(&drawing[..start]);
    text.push_str(&format!(" width=\"{}\" height=\"{}\"", width * share, height * share));
    if view.is_none() {
        text.push_str(&format!(" viewBox=\"0 0 {width} {height}\""));
    }
    for (name, _, whole) in &inside {
        if !matches!(*name, "width" | "height") {
            text.push(' ');
            text.push_str(whole);
        }
    }
    text.push_str(&drawing[start + end..]);
    Some(text)
}

/// Name, value and the whole text of each attribute, and where they end.
type Attributes<'a> = (Vec<(&'a str, &'a str, &'a str)>, usize);

fn attributes(text: &str) -> Option<Attributes<'_>> {
    let mut all = Vec::new();
    let mut at = 0;
    loop {
        at += text[at..].find(|letter: char| !letter.is_whitespace())?;
        if text[at..].starts_with(['>', '/']) {
            return Some((all, at));
        }
        let equals = at + text[at..].find('=')?;
        let quote = equals + 1 + text[equals + 1..].find(['"', '\''])?;
        let mark = text[quote..].chars().next()?;
        let end = quote + 1 + text[quote + 1..].find(mark)?;
        all.push((text[at..equals].trim(), &text[quote + 1..end], &text[at..=end]));
        at = end + 1;
    }
}

/// How a photo in a JPEG file has to be turned: a number from 1 to 8, as EXIF has it.
pub fn orientation(file: &[u8]) -> u8 {
    find_orientation(file).filter(|number| (1..=8).contains(number)).unwrap_or(1)
}

fn find_orientation(file: &[u8]) -> Option<u8> {
    const ORIENTATION: u16 = 0x0112;

    let mut rest = file.strip_prefix(&[0xff, 0xd8])?;
    let exif = loop {
        let [0xff, kind, high, low, ..] = *rest else { return None };
        // The picture itself begins.
        if kind == 0xda {
            return None;
        }
        let long = usize::from(u16::from_be_bytes([high, low]));
        let part = rest.get(4..2 + long)?;
        if let Some(exif) = part.strip_prefix(b"Exif\0\0").filter(|_| kind == 0xe1) {
            break exif;
        }
        rest = rest.get(2 + long..)?;
    };
    let is_little = exif.starts_with(b"II");
    let short = |at: usize| {
        let bytes = exif.get(at..at.checked_add(2)?)?.try_into().ok()?;
        Some(if is_little { u16::from_le_bytes(bytes) } else { u16::from_be_bytes(bytes) })
    };
    let bytes = exif.get(4..8)?.try_into().ok()?;
    let list = if is_little { u32::from_le_bytes(bytes) } else { u32::from_be_bytes(bytes) };
    let list = usize::try_from(list).ok()?;
    let entries = (0..usize::from(short(list)?)).map(|number| list + 2 + number * 12);
    let entry = entries.into_iter().find(|entry| short(*entry) == Some(ORIENTATION))?;
    short(entry + 8)?.try_into().ok()
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    const INDEX: &str = "\
[Icon Theme]
Name=Test
Inherits=Parent, hicolor
Directories=48x48/apps,scalable/apps,16x16/apps,missing
ScaledDirectories=24x24@2x/apps

[48x48/apps]
Size=48
Type=Fixed

[scalable/apps]
Size=128
MinSize=8
MaxSize=512
Type=Scalable

[16x16/apps]
Size=16

[24x24@2x/apps]
Size=24
Scale=2
Type=Fixed
";

    #[test]
    fn a_theme_says_where_its_icons_are() {
        let theme = theme(INDEX);
        assert_eq!(theme.inherits, ["Parent", "hicolor"]);
        let names: Vec<_> = theme.folders.iter().map(|folder| folder.name.as_str()).collect();
        assert_eq!(names, ["48x48/apps", "scalable/apps", "16x16/apps", "24x24@2x/apps"]);
        let distances = |side| theme.folders.iter().map(|folder| folder.distance(side)).collect();
        let at_48: Vec<u32> = distances(48);
        assert_eq!(at_48, [0, 0, 240, 0]);
        let at_32: Vec<u32> = distances(32);
        assert_eq!(at_32, [16, 0, 112, 16], "a larger one is better than a smaller one");
        assert_eq!(super::theme("nothing"), Theme::default());
    }

    #[test]
    fn a_value_belongs_to_its_group() {
        let text = "[General]\nTheme=wrong\n[Icons]\nTheme = breeze-dark\n";
        assert_eq!(value(text, "Icons", "Theme"), Some("breeze-dark"));
        assert_eq!(value(text, "Icons", "Other"), None);
        assert_eq!(value(text, "Sounds", "Theme"), None);
    }

    #[test]
    fn a_file_has_its_kind_from_the_end_of_its_name() {
        let kinds = kinds(
            "# a comment\n50:application/gzip:*.gz\n50:application/x-compressed-tar:*.tar.gz\n\
             50:text/x-python:*.py\n60:text/x-python3:*.py\n50:text/x-other:*.PY\n\
             50:text/x-makefile:makefile\n50:image/png:*.png:cs\n50:text/x-readme:readme*\n",
        );
        let kind = |name: &str| kind_of(name, &kinds);
        assert_eq!(kind("a.tar.gz"), Some("application/x-compressed-tar"));
        assert_eq!(kind("a.b.gz"), Some("application/gzip"));
        assert_eq!(kind("run.py"), Some("text/x-python3"));
        assert_eq!(kind("PHOTO.PNG"), Some("image/png"));
        assert_eq!(kind("без конца"), None);
    }

    #[test]
    fn a_kind_has_a_general_icon() {
        let general = "application/pdf:x-office-document\napplication/pdf-x:other\n";
        let pdf = icons_of("application/pdf", general);
        assert_eq!(pdf, ["application-pdf", "x-office-document", "application-x-generic"]);
        assert_eq!(icons_of("image/png", general), ["image-png", "image-x-generic"]);
    }

    #[test]
    fn a_drawing_gets_another_size() {
        let small =
            "<?xml version=\"1.0\"?>\n<svg xmlns=\"a\" width='16' height=\"8px\"><g/></svg>";
        let wanted = "<?xml version=\"1.0\"?>\n<svg width=\"64\" height=\"32\" \
                      viewBox=\"0 0 16 8\" xmlns=\"a\"><g/></svg>";
        assert_eq!(with_side(small, 64).as_deref(), Some(wanted));
        let view = "<svg viewBox=\"0 0 24 24\" width=\"100%\"/>";
        let wanted = "<svg width=\"48\" height=\"48\" viewBox=\"0 0 24 24\"/>";
        assert_eq!(with_side(view, 48).as_deref(), Some(wanted));
        for broken in ["", "<svg", "<svg >", "<svg width=\"a\">", "<svgx width=\"1\">"] {
            assert_eq!(with_side(broken, 48), None, "{broken}");
        }
    }

    #[test]
    fn a_photo_says_how_it_lies() {
        // A part before it, then the list with one entry, in both ways to write a number.
        let photo = |turned: u8| {
            let mut file = vec![0xff, 0xd8, 0xff, 0xe0, 0, 4, 1, 2, 0xff, 0xe1, 0, 34];
            file.extend(b"Exif\0\0MM\0*\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01\0");
            file.extend([turned, 0, 0, 0, 0, 0, 0, 0xff, 0xda]);
            file
        };
        assert_eq!(orientation(&photo(6)), 6);
        assert_eq!(orientation(&photo(1)), 1);
        assert_eq!(orientation(&photo(200)), 1);
        let mut little = vec![0xff, 0xd8, 0xff, 0xe1, 0, 34];
        little.extend(b"Exif\0\0II*\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0\x08\0");
        little.extend([0; 6]);
        assert_eq!(orientation(&little), 8);
        for end in 0..little.len() {
            orientation(&little[..end]);
        }
        assert_eq!(orientation(b"\x89PNG"), 1);
    }
}
