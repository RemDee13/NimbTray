//! The line of a document in which a word was found. The document is read only when its row is
//! about to be seen.

use std::{
    fs::File,
    io::{self, Read},
    path::Path,
};

use nimb_core::search::fit::{Excerpt, Wanted, excerpt};

/// Of a plain text. The rest of a longer one is rarely what somebody looks for.
const LONGEST: u64 = 4 * 1024 * 1024;

/// The number is that of the page, if there are pages.
pub fn find(path: &Path, wanted: &Wanted) -> Option<(Excerpt, Option<u32>)> {
    #[cfg(target_os = "macos")]
    if let Some(found) = crate::macos::text::find(path, wanted) {
        return Some(found);
    }
    let text = read(path).ok()??;
    let end = path.extension().and_then(|end| end.to_str()).unwrap_or_default();
    let text = if ["html", "htm", "xhtml"].contains(&end.to_lowercase().as_str()) {
        without_tags(&text)
    } else {
        text
    };
    Some((excerpt(&text, wanted)?, None))
}

/// `None` if it is no text.
fn read(path: &Path) -> io::Result<Option<String>> {
    let mut bytes = Vec::new();
    File::open(path)?.take(LONGEST).read_to_end(&mut bytes)?;
    Ok(decode(&bytes))
}

fn decode(bytes: &[u8]) -> Option<String> {
    let wide = |from: fn([u8; 2]) -> u16| {
        let units: Vec<_> = bytes[2..].as_chunks().0.iter().map(|pair| from(*pair)).collect();
        Some(String::from_utf16_lossy(&units))
    };
    match bytes {
        [0xff, 0xfe, ..] => return wide(u16::from_le_bytes),
        [0xfe, 0xff, ..] => return wide(u16::from_be_bytes),
        _ => {}
    }
    if bytes.contains(&0) {
        return None;
    }
    match std::str::from_utf8(bytes) {
        Ok(text) => Some(text.to_owned()),
        // The limit has cut a letter.
        Err(error) if error.error_len().is_none() => {
            Some(String::from_utf8_lossy(&bytes[..error.valid_up_to()]).into_owned())
        }
        Err(_) => Some(bytes.iter().map(|byte| cyrillic(*byte)).collect()),
    }
}

/// The old Russian encoding of Windows, which is the most likely one here.
fn cyrillic(byte: u8) -> char {
    match byte {
        0xc0..=0xff => char::from_u32(u32::from(byte) - 0xc0 + 0x410).unwrap_or(' '),
        0xa8 => 'Ё',
        0xb8 => 'ё',
        0x80.. => ' ',
        _ => byte.into(),
    }
}

fn without_tags(text: &str) -> String {
    let mut plain = String::with_capacity(text.len() / 2);
    let mut rest = text;
    while let Some(at) = rest.find('<') {
        plain.push_str(&rest[..at]);
        plain.push(' ');
        rest = &rest[at..];
        let starts =
            |name: &str| rest.get(1..=name.len()).is_some_and(|tag| tag.eq_ignore_ascii_case(name));
        // What stands in these two is for the browser.
        let end = match ["script", "style"].into_iter().find(|name| starts(name)) {
            Some(name) => {
                let close = rest.to_ascii_lowercase().find(&format!("</{name}"));
                close.and_then(|close| Some(close + rest[close..].find('>')?))
            }
            None => rest.find('>'),
        };
        // It goes on to the end of the page.
        rest = end.map_or("", |end| &rest[end + 1..]);
    }
    plain.push_str(rest);
    for (code, letter) in
        [("&nbsp;", " "), ("&lt;", "<"), ("&gt;", ">"), ("&quot;", "\""), ("&amp;", "&")]
    {
        plain = plain.replace(code, letter);
    }
    plain
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::base::tests::Folder;

    fn found(path: &Path, text: &str) -> Option<String> {
        let (excerpt, _) = find(path, &Wanted::new(text).unwrap())?;
        Some(format!("{}[{}]{}", excerpt.before, excerpt.found, excerpt.after))
    }

    #[test]
    fn a_word_is_found_in_a_plain_text() {
        let folder = Folder::new("text");
        let path = folder.write("a.txt", "Первая строка.\nЗалог 45 000 рублей.");
        assert_eq!(found(&path, "залог").unwrap(), "Первая строка. [Залог] 45 000 рублей.");
        assert_eq!(found(&path, "ананас"), None);
        let page = "<html><style>залог{}</style><p>Наш&nbsp;<b>залог</b> здесь</p><script>залог";
        let path = folder.write("a.html", page);
        assert_eq!(found(&path, "залог").unwrap(), "Наш [залог] здесь");
    }

    #[test]
    fn old_encodings_are_read_too() {
        assert_eq!(decode(&[0xcf, 0xf0, 0xe8, 0xe2, 0xe5, 0xf2, 0x20, 0xb8]).unwrap(), "Привет ё");
        assert_eq!(decode(&[0xff, 0xfe, 0x1f, 0x04, 0x20, 0x00]).unwrap(), "П ");
        assert_eq!(decode("цена".as_bytes().split_last().unwrap().1).unwrap(), "цен");
        assert_eq!(decode(&[0x50, 0x4b, 0, 3]), None);
    }

    /// Documents of the system itself are made with its own tool.
    #[cfg(target_os = "macos")]
    #[test]
    fn documents_of_an_office_are_read() {
        let folder = Folder::new("office");
        let text = folder.write("a.txt", "Арендатор вносит залог 45 000 рублей.");
        for end in ["docx", "rtf", "odt", "doc"] {
            let path = folder.0.join(format!("a.{end}"));
            let made = std::process::Command::new("/usr/bin/textutil")
                .args(["-convert", end, "-output"])
                .args([&path, &text])
                .status();
            assert!(made.unwrap().success());
            let expected = "Арендатор вносит [залог] 45 000 рублей.";
            assert_eq!(found(&path, "залог").as_deref(), Some(expected), "{end}");
        }
    }
}
