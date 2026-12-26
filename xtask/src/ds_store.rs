//! Writes the file in which Finder keeps the look of a folder: `.DS_Store`.
//!
//! Finder can write it itself, but only on a computer with a screen and a permission to control
//! Finder. The format is not documented by Apple. It is a small tree of records in the pages of a
//! block allocator, and for one window a single page is enough.

use std::{fmt::Write as _, fs, io::Write as _, path::Path, process::Command, process::Stdio};

use crate::Result;

/// How a window shows its folder. All sizes are points.
pub struct Window<'a> {
    /// With the title bar.
    pub size: (u32, u32),
    pub icon_size: u32,
    pub text_size: u32,
    /// Seen from the volume, for example `.background/picture.tiff`.
    pub background: &'a str,
    /// The names of the files and the places of the middles of their icons.
    pub icons: &'a [(&'a str, (u32, u32))],
}

/// Writes the look of the root folder of a mounted volume.
pub fn write(volume: &Path, name: &str, window: &Window) -> Result<()> {
    let alias = alias(volume, name, window.background)?;
    let (width, height) = window.size;
    let bounds = format!("{{{{200, 160}}, {{{width}, {height}}}}}");
    let frame = plist(&format!(
        "<key>ContainerShowSidebar</key><false/><key>ShowPathbar</key><false/>\
         <key>ShowSidebar</key><false/><key>ShowStatusBar</key><false/>\
         <key>ShowTabView</key><false/><key>ShowToolbar</key><false/>\
         <key>WindowBounds</key><string>{bounds}</string>"
    ))?;
    let view = plist(&format!(
        "<key>arrangeBy</key><string>none</string>\
         <key>backgroundColorBlue</key><real>1</real><key>backgroundColorGreen</key><real>1</real>\
         <key>backgroundColorRed</key><real>1</real>\
         <key>backgroundImageAlias</key><data>{}</data><key>backgroundType</key><integer>2</integer>\
         <key>gridOffsetX</key><real>0</real><key>gridOffsetY</key><real>0</real>\
         <key>gridSpacing</key><real>100</real><key>iconSize</key><real>{}</real>\
         <key>labelOnBottom</key><true/><key>showIconPreview</key><false/>\
         <key>showItemInfo</key><false/><key>textSize</key><real>{}</real>\
         <key>viewOptionsVersion</key><integer>1</integer>",
        base64(&alias),
        window.icon_size,
        window.text_size,
    ))?;

    let mut records = vec![
        (".", *b"bwsp", blob(&frame)),
        (".", *b"icvp", blob(&view)),
        // Marks the settings above as present.
        (".", *b"vSrn", [b"long".as_slice(), &1u32.to_be_bytes()].concat()),
    ];
    for &(file, (x, y)) in window.icons {
        let place = [x, y, 0xffff_ffff, 0xffff_0000].map(u32::to_be_bytes).concat();
        records.push((file, *b"Iloc", blob(&place)));
    }
    records.sort_by_key(|(file, id, _)| (file.to_lowercase(), *id));
    fs::write(volume.join(".DS_Store"), pages(&records)?)?;
    Ok(())
}

type Record<'a> = (&'a str, [u8; 4], Vec<u8>);

fn blob(contents: &[u8]) -> Vec<u8> {
    [b"blob".as_slice(), &(contents.len() as u32).to_be_bytes(), contents].concat()
}

/// All places in the file are counted from its fifth byte.
const START: usize = 4;
/// Three blocks: the list of blocks, the head of the tree, and its only page. The size of a block
/// is a power of two, which stands in the lowest five bits of its address.
const LIST: (usize, u32) = (2048, 11);
const HEAD: (usize, u32) = (32, 5);
const PAGE: (usize, u32) = (4096, 12);

fn pages(records: &[Record]) -> Result<Vec<u8>> {
    // No page follows this one.
    let mut page = numbers(&[0, records.len() as u32]);
    for (file, id, value) in records {
        let name: Vec<u16> = file.encode_utf16().collect();
        page.extend((name.len() as u32).to_be_bytes());
        page.extend(name.iter().flat_map(|unit| unit.to_be_bytes()));
        page.extend(id);
        page.extend(value);
    }
    if page.len() > 1 << PAGE.1 {
        return Err(format!("the look of the window needs {} bytes, too many", page.len()).into());
    }

    // The page with the root of the tree, levels below it, records, pages, size of a page.
    let head = numbers(&[2, 0, records.len() as u32, 1, 1 << PAGE.1]);

    let mut list = numbers(&[3, 0]);
    // The addresses always fill whole groups of 256.
    let addresses = [LIST, HEAD, PAGE].map(|(place, size)| place as u32 | size);
    list.extend(numbers(&addresses));
    list.resize(8 + 256 * 4, 0);
    list.extend(numbers(&[1]));
    list.extend(b"\x04DSDB");
    list.extend(numbers(&[1]));
    // Free blocks of every size. Here each size is free once, right after the smaller ones, apart
    // from the sizes that are used above or are too small for the head of the file.
    for size in 0..32 {
        let free = (6..31).contains(&size) && size != LIST.1 && size != PAGE.1;
        list.extend(if free { numbers(&[1, 1 << size]) } else { numbers(&[0]) });
    }

    let mut file = vec![0; START + PAGE.0 + (1 << PAGE.1)];
    let mut put = |place: usize, bytes: &[u8]| file[place..][..bytes.len()].copy_from_slice(bytes);
    put(0, &numbers(&[1]));
    put(START, b"Bud1");
    put(START + 4, &numbers(&[LIST.0 as u32, 1 << LIST.1, LIST.0 as u32]));
    put(START + HEAD.0, &head);
    put(START + LIST.0, &list);
    put(START + PAGE.0, &page);
    Ok(file)
}

fn numbers(numbers: &[u32]) -> Vec<u8> {
    numbers.iter().flat_map(|number| number.to_be_bytes()).collect()
}

/// Tells Finder where the background picture is: an alias record of the second version.
fn alias(volume: &Path, name: &str, file: &str) -> Result<Vec<u8>> {
    let (folder, picture) = file.rsplit_once('/').ok_or("the picture has to be in a folder")?;
    let place = volume.join(file);
    let created = |path: &Path| -> Result<u32> {
        /// From 1904, where these dates begin, to 1970.
        const EPOCH: u64 = 2_082_844_800;
        let since = fs::metadata(path)?.created()?.duration_since(std::time::UNIX_EPOCH)?;
        Ok(u32::try_from(since.as_secs() + EPOCH)?)
    };
    let volume_date = created(volume)?;
    let file_date = created(&place)?;
    let folder_id = file_id(&volume.join(folder))?;

    let mut alias = Vec::new();
    // For no program in particular, the length comes later, version 2, a file.
    alias.extend(numbers(&[0]));
    alias.extend([0, 0, 0, 2, 0, 0]);
    alias.extend(short_text(name, 28)?);
    alias.extend(numbers(&[volume_date]));
    // HFS+ on a disk that can be ejected.
    alias.extend(*b"H+\0\x05");
    alias.extend(numbers(&[folder_id]));
    alias.extend(short_text(picture, 64)?);
    alias.extend(numbers(&[file_id(&place)?, file_date, 0, 0]));
    // No relative path, no attributes of the volume, reserved.
    alias.extend([0xff; 4]);
    alias.extend([0; 16]);

    let mut tag = |number: i16, contents: &[u8]| {
        alias.extend(number.to_be_bytes());
        alias.extend((contents.len() as u16).to_be_bytes());
        alias.extend(contents);
        if contents.len() % 2 == 1 {
            alias.push(0);
        }
    };
    let wide = |text: &str| -> Vec<u8> {
        let units: Vec<u16> = text.encode_utf16().collect();
        let length = units.len() as u16;
        [length].iter().chain(&units).flat_map(|unit| unit.to_be_bytes()).collect()
    };
    let fine = |date: u32| (u64::from(date) << 16).to_be_bytes();
    tag(0, folder.as_bytes());
    tag(16, &fine(volume_date));
    tag(17, &fine(file_date));
    tag(1, &numbers(&[folder_id]));
    tag(2, format!("{name}:{}", file.replace('/', ":")).as_bytes());
    tag(14, &wide(picture));
    tag(15, &wide(name));
    tag(18, format!("/{file}").as_bytes());
    tag(19, format!("/Volumes/{name}").as_bytes());
    tag(-1, &[]);
    let length = u16::try_from(alias.len())?;
    alias[4..6].copy_from_slice(&length.to_be_bytes());
    Ok(alias)
}

#[cfg(unix)]
fn file_id(path: &Path) -> Result<u32> {
    Ok(u32::try_from(std::os::unix::fs::MetadataExt::ino(&fs::metadata(path)?))?)
}

#[cfg(not(unix))]
fn file_id(_: &Path) -> Result<u32> {
    Err("disk images are made on macOS".into())
}

/// The length in one byte, the text, and zeros up to `size`.
fn short_text(text: &str, size: usize) -> Result<Vec<u8>> {
    if text.len() >= size || !text.is_ascii() {
        return Err(format!("`{text}` does not fit into an alias").into());
    }
    let mut bytes = vec![text.len() as u8];
    bytes.extend(text.as_bytes());
    bytes.resize(size, 0);
    Ok(bytes)
}

/// Finder reads the binary form.
fn plist(entries: &str) -> Result<Vec<u8>> {
    let text = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?><plist version=\"1.0\"><dict>{entries}</dict></plist>"
    );
    let mut plutil = Command::new("/usr/bin/plutil")
        .args(["-convert", "binary1", "-o", "-", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    plutil.stdin.take().ok_or("plutil takes no text")?.write_all(text.as_bytes())?;
    let answer = plutil.wait_with_output()?;
    if !answer.status.success() {
        return Err("plutil refused the settings of the window".into());
    }
    Ok(answer.stdout)
}

fn base64(bytes: &[u8]) -> String {
    const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut text = String::new();
    for group in bytes.chunks(3) {
        let bits = group.iter().fold(0u32, |bits, byte| bits << 8 | u32::from(*byte))
            << (8 * (3 - group.len()));
        for index in 0..4 {
            let letter = LETTERS[(bits >> (18 - 6 * index)) as usize & 63];
            let _ = text.write_char(if index > group.len() { '=' } else { char::from(letter) });
        }
    }
    text
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn base64_fills_the_last_group() {
        for (text, expected) in [("", ""), ("M", "TQ=="), ("Ma", "TWE="), ("Man", "TWFu")] {
            assert_eq!(base64(text.as_bytes()), expected);
        }
    }

    #[test]
    fn records_are_found_through_the_list_of_blocks() {
        let records = [(".", *b"vSrn", [b"long".as_slice(), &[0, 0, 0, 1]].concat())];
        let file = pages(&records).unwrap();
        let number = |place: usize| u32::from_be_bytes(file[place..place + 4].try_into().unwrap());
        assert_eq!(&file[..8], b"\0\0\0\x01Bud1");
        // Every block lies at a multiple of its size, which the lowest bits of its address tell.
        let block = |index: usize| {
            let address = number(START + number(8) as usize + 8 + 4 * index);
            let (place, size) = (address & !31, 1 << (address & 31));
            assert_eq!(place % size, 0);
            START + place as usize
        };
        let head = block(1);
        assert_eq!((number(head + 4), number(head + 8)), (0, 1), "one page, one record");
        let page = block(number(head) as usize);
        assert_eq!((number(page + 4), number(page + 8)), (1, 1), "one record, one letter");
        assert_eq!(&file[page + 12..page + 26], b"\0.vSrnlong\0\0\0\x01");
    }

    #[test]
    fn too_much_for_one_page_is_refused() {
        assert!(pages(&[(".", *b"icvp", blob(&[0; 5000]))]).is_err());
        assert!(short_text("a name that is much too long", 28).is_err());
    }
}
