//! The forms in which Linux programs hand over what is copied. X11 and Wayland use the same names.

use crate::{Content, Error, Result, RichKind, privacy};
use std::{fs, path::Path, sync::Arc};

pub const PLAIN: &str = "text/plain;charset=utf-8";
pub const HTML: &str = "text/html";
pub const RTF: &str = "text/rtf";
pub const PNG: &str = "image/png";
pub const FILES: &str = "text/uri-list";
/// Older file managers know only this one. Its first line says whether the files are to be moved.
const OLD_FILES: &str = "x-special/gnome-copied-files";

/// The names of a text, the best one first. The last one is that of the time before Unicode.
pub const TEXTS: [&str; 5] = [PLAIN, "text/plain;charset=UTF-8", "UTF8_STRING", "text/plain", OLD];
const OLD: &str = "STRING";
/// Office programs write one of the others.
pub const RTFS: [&str; 3] = [RTF, "application/rtf", "text/richtext"];
pub const FILE_LISTS: [&str; 2] = [FILES, OLD_FILES];

/// Password managers add this to a password. All history programs on Linux look away then.
const PASSWORD: &str = "x-kde-passwordManagerHint";

/// Questions about the contents, and not one of their forms.
const QUESTIONS: [&str; 8] = [
    "TARGETS",
    "TIMESTAMP",
    "MULTIPLE",
    "SAVE_TARGETS",
    "DELETE",
    "INSERT_PROPERTY",
    "INSERT_SELECTION",
    "INCR",
];

/// One form of what is copied.
#[derive(Clone)]
pub struct Part {
    pub name: String,
    pub data: Arc<[u8]>,
}

impl Part {
    pub fn new(name: &str, data: impl Into<Arc<[u8]>>) -> Self {
        Self { name: name.to_owned(), data: data.into() }
    }

    /// So that the watcher skips it.
    pub fn own_mark() -> Self {
        Self::new(privacy::OWN_COPY, *b"1")
    }
}

/// Whether nobody may keep this, whatever it is.
pub fn is_private(names: &[String]) -> bool {
    names.iter().any(|name| name.eq_ignore_ascii_case(PASSWORD))
}

pub fn is_own(names: &[String]) -> bool {
    names.iter().any(|name| name == privacy::OWN_COPY)
}

/// Whether this form is worth to be kept when something else takes its place for a moment. Many
/// programs offer a picture in ten formats, and one of them is enough.
pub fn is_worth_keeping(name: &str, all: &[String]) -> bool {
    let is_spare = name.starts_with("image/") && name != PNG && all.iter().any(|one| one == PNG);
    !QUESTIONS.contains(&name) && name != privacy::OWN_COPY && !is_spare
}

pub fn decode_text(name: &str, bytes: &[u8]) -> Option<String> {
    // Some programs count the zero at the end of a C text.
    let end = bytes.iter().rposition(|byte| *byte != 0)? + 1;
    let bytes = &bytes[..end];
    Some(match std::str::from_utf8(bytes) {
        Ok(text) => text.to_owned(),
        // Each byte is a letter of Latin-1, which is how Unicode begins.
        Err(_) if name == OLD => bytes.iter().copied().map(char::from).collect(),
        Err(_) => String::from_utf8_lossy(bytes).into_owned(),
    })
}

/// The paths, if everything in the list is a file of this computer. A list can also hold addresses
/// of web pages.
pub fn decode_paths(bytes: &[u8]) -> Option<Vec<std::path::PathBuf>> {
    use std::{ffi::OsString, os::unix::ffi::OsStringExt};

    let text = std::str::from_utf8(bytes).ok()?;
    let lines = text.split(['\r', '\n']).map(|line| line.trim_end_matches('\0'));
    let lines = lines.filter(|line| !line.is_empty() && !line.starts_with('#'));
    let paths: Option<Vec<_>> = lines
        .enumerate()
        .filter(|(index, line)| !(*index == 0 && matches!(*line, "copy" | "cut")))
        .map(|(_, line)| {
            let rest = line.strip_prefix("file:")?;
            // The name of the computer may stand between the slashes.
            let path = rest
                .strip_prefix("//")
                .map_or(Some(rest), |rest| rest.find('/').map(|at| &rest[at..]))?;
            let path = unescape(path)?;
            path.starts_with(b"/").then(|| OsString::from_vec(path).into())
        })
        .collect();
    paths.filter(|paths| !paths.is_empty())
}

fn unescape(text: &str) -> Option<Vec<u8>> {
    let mut bytes = text.bytes();
    let mut plain = Vec::with_capacity(text.len());
    while let Some(byte) = bytes.next() {
        plain.push(if byte == b'%' {
            let mut digit = || char::from(bytes.next()?).to_digit(16);
            u8::try_from(digit()? * 16 + digit()?).ok()?
        } else {
            byte
        });
    }
    Some(plain)
}

fn escape(path: &str) -> String {
    use std::fmt::Write;

    let mut address = String::from("file://");
    for byte in path.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'/' | b'-' | b'_' | b'.' | b'~' => {
                address.push(char::from(byte));
            }
            // Writing into a text cannot fail.
            _ => _ = write!(address, "%{byte:02X}"),
        }
    }
    address
}

/// Everything that is offered for this content, with our mark.
pub fn encode(content: &Content) -> Result<Vec<Part>> {
    let mut parts = Vec::new();
    let add_text = |parts: &mut Vec<Part>, text: &str| {
        let data: Arc<[u8]> = text.as_bytes().into();
        // The oldest form has no letters beyond those of Latin-1.
        let names = TEXTS.into_iter().filter(|name| *name != OLD || text.is_ascii());
        parts.extend(names.map(|name| Part::new(name, data.clone())));
    };
    match content {
        Content::Text(text) => {
            add_text(&mut parts, &text.plain);
            for rich in &text.rich {
                let data: Arc<[u8]> = rich.data.as_slice().into();
                let names: &[&str] = match rich.kind {
                    RichKind::Html => &[HTML],
                    RichKind::Rtf => &RTFS,
                };
                parts.extend(names.iter().map(|name| Part::new(name, data.clone())));
            }
        }
        Content::Image(png) => parts.push(Part::new(PNG, png.as_slice())),
        Content::Files(paths) => {
            if paths.is_empty() {
                return Err(Error::Empty);
            }
            let paths: Option<Vec<&str>> = paths.iter().map(|path| path.to_str()).collect();
            let paths = paths.ok_or(Error::InvalidPath)?;
            let addresses: Vec<_> = paths.iter().map(|path| escape(path)).collect();
            let list: String = addresses.iter().map(|address| format!("{address}\r\n")).collect();
            parts.push(Part::new(FILES, list.into_bytes()));
            let old = format!("copy\n{}", addresses.join("\n"));
            parts.push(Part::new(OLD_FILES, old.into_bytes()));
            // For everything that only takes a text, as file managers do it.
            add_text(&mut parts, &paths.join("\n"));
        }
    }
    parts.push(Part::own_mark());
    Ok(parts)
}

/// The same for something that is pasted at once. A file with one picture goes as the picture too,
/// and not as a path: a field for texts would take that instead.
pub fn encode_lent(content: &Content) -> Result<Vec<Part>> {
    let mut parts = encode(content)?;
    if let Content::Files(paths) = content
        && let [path] = &paths[..]
        && let Some(picture) = picture(path)
    {
        parts.retain(|part| !TEXTS.contains(&part.name.as_str()));
        parts.push(picture);
    }
    Ok(parts)
}

fn picture(path: &Path) -> Option<Part> {
    /// More than any sticker has.
    const MOST: u64 = 32 << 20;

    if fs::metadata(path).ok()?.len() > MOST {
        return None;
    }
    let data = fs::read(path).ok()?;
    let name = match &data[..] {
        [b'G', b'I', b'F', b'8', ..] => "image/gif",
        [0x89, b'P', b'N', b'G', ..] => PNG,
        [0xFF, 0xD8, 0xFF, ..] => "image/jpeg",
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => "image/webp",
        _ => return None,
    };
    Some(Part::new(name, data))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Rich, Text};
    use std::path::PathBuf;

    fn names(names: &[&str]) -> Vec<String> {
        names.iter().map(|name| (*name).to_owned()).collect()
    }

    fn part<'a>(parts: &'a [Part], name: &str) -> Option<&'a [u8]> {
        parts.iter().find(|part| part.name == name).map(|part| &*part.data)
    }

    #[test]
    fn passwords_and_own_copies_are_known_by_a_mark() {
        assert!(is_private(&names(&["UTF8_STRING", "x-kde-passwordManagerHint"])));
        assert!(is_private(&names(&["x-kde-passwordmanagerhint"])));
        assert!(!is_private(&names(&["UTF8_STRING", "text/plain"])));
        assert!(is_own(&names(&["text/plain", privacy::OWN_COPY])));
        assert!(!is_own(&names(&["text/plain"])));
    }

    #[test]
    fn a_text_is_read_in_every_form() {
        assert_eq!(decode_text(PLAIN, "привет".as_bytes()).as_deref(), Some("привет"));
        assert_eq!(decode_text("UTF8_STRING", b"word\0").as_deref(), Some("word"));
        assert_eq!(decode_text(OLD, b"caf\xe9").as_deref(), Some("café"));
        assert_eq!(decode_text(PLAIN, b"caf\xe9").as_deref(), Some("caf\u{fffd}"));
        assert_eq!(decode_text(PLAIN, b""), None);
        assert_eq!(decode_text(PLAIN, b"\0\0"), None);
    }

    #[test]
    fn a_list_of_files_is_read() {
        let paths = |text: &str| decode_paths(text.as_bytes());
        let two = Some(vec![PathBuf::from("/a b.txt"), "/я".into()]);
        assert_eq!(paths("file:///a%20b.txt\r\nfile:///%D1%8F\r\n"), two);
        assert_eq!(paths("copy\nfile:///a%20b.txt\nfile:///%D1%8F"), two);
        assert_eq!(paths("# from here\nfile://here/a"), Some(vec!["/a".into()]));
        assert_eq!(paths("file:/a\0"), Some(vec!["/a".into()]));
        // One that is not a file makes it something else.
        assert_eq!(paths("file:///a\nhttps://example.org/b"), None);
        for broken in ["", "copy", "file://", "file:///a%2", "file:a", "/a"] {
            assert_eq!(paths(broken), None, "{broken}");
        }
    }

    #[test]
    fn files_survive_the_way() {
        let files = vec![PathBuf::from("/home/me/a b#1.txt"), "/tmp/мой файл".into()];
        let parts = encode(&Content::Files(files.clone())).unwrap();
        for name in FILE_LISTS {
            assert_eq!(decode_paths(part(&parts, name).unwrap()).as_ref(), Some(&files), "{name}");
        }
        let text = part(&parts, PLAIN).unwrap();
        assert_eq!(text, "/home/me/a b#1.txt\n/tmp/мой файл".as_bytes());
        assert!(matches!(encode(&Content::Files(Vec::new())), Err(Error::Empty)));
    }

    #[test]
    fn a_lent_picture_goes_as_itself_and_not_as_a_path() {
        let folder = std::env::temp_dir().join(format!("nimbtray-lent-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let (moving, note) = (folder.join("a.gif"), folder.join("a.txt"));
        fs::write(&moving, b"GIF89a and more").unwrap();
        fs::write(&note, b"a note").unwrap();
        let lent = |files: &[&PathBuf]| {
            encode_lent(&Content::Files(files.iter().map(|file| file.to_path_buf()).collect()))
        };
        let parts = lent(&[&moving]).unwrap();
        assert_eq!(part(&parts, "image/gif"), Some(&b"GIF89a and more"[..]));
        assert_eq!(decode_paths(part(&parts, FILES).unwrap()), Some(vec![moving.clone()]));
        assert!(TEXTS.iter().all(|name| part(&parts, name).is_none()));
        assert!(part(&parts, privacy::OWN_COPY).is_some());
        for files in [&[&note][..], &[&moving, &note]] {
            let parts = lent(files).unwrap();
            assert!(part(&parts, PLAIN).is_some() && part(&parts, "image/gif").is_none());
        }
        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn a_text_is_offered_with_its_formatting_and_our_mark() {
        let rich = vec![Rich { kind: RichKind::Html, data: b"<b>x</b>".to_vec() }];
        let parts = encode(&Content::Text(Text { plain: "x".into(), rich })).unwrap();
        for name in TEXTS {
            assert_eq!(part(&parts, name), Some(&b"x"[..]), "{name}");
        }
        assert_eq!(part(&parts, HTML), Some(&b"<b>x</b>"[..]));
        assert!(part(&parts, privacy::OWN_COPY).is_some());
        let parts = encode(&Content::text("я")).unwrap();
        assert!(part(&parts, OLD).is_none() && part(&parts, PLAIN).is_some());
    }

    #[test]
    fn only_real_forms_are_kept_and_one_picture() {
        let all = names(&["TARGETS", "image/bmp", PNG, "text/html"]);
        let kept: Vec<_> = all.iter().filter(|name| is_worth_keeping(name, &all)).collect();
        assert_eq!(kept, [PNG, "text/html"]);
        let all = names(&["image/bmp"]);
        assert!(is_worth_keeping("image/bmp", &all));
    }
}
