//! Gives the Windows program its icon and the details that Explorer shows.
//!
//! The linker takes them from a compiled resource file. Its format is simple, so it is written
//! here and not by a tool that would have to be installed.

use std::{env, error::Error, fs, path::Path};

const ICON: &str = "../../assets/icon/nimbtray.ico";

const RT_ICON: u16 = 3;
const RT_GROUP_ICON: u16 = 14;
const RT_VERSION: u16 = 16;
/// American English and UTF-16. The details are not translated.
const LANGUAGE: u16 = 0x0409;
const UNICODE: u16 = 1200;

fn main() -> Result<(), Box<dyn Error>> {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed={ICON}");
    if env::var("CARGO_CFG_TARGET_ENV").as_deref() != Ok("msvc") {
        return Ok(());
    }
    let mut file = Vec::new();
    // Every such file starts with an empty resource.
    add(&mut file, 0, 0, 0, &[]);
    add_icon(&mut file, &fs::read(ICON)?)?;
    add(&mut file, RT_VERSION, 1, LANGUAGE, &details(&env::var("CARGO_PKG_VERSION")?)?);
    let path = Path::new(&env::var("OUT_DIR")?).join("nimbtray.res");
    fs::write(&path, file)?;
    println!("cargo:rustc-link-arg-bins={}", path.display());
    Ok(())
}

/// One resource with a numbered type and a numbered name.
fn add(file: &mut Vec<u8>, kind: u16, name: u16, language: u16, contents: &[u8]) {
    for number in [contents.len() as u32, 32] {
        file.extend(number.to_le_bytes());
    }
    // 0xffff says that a number follows and not a text.
    for number in [0xffff, kind, 0xffff, name, 0, 0, 0, language, 0, 0, 0, 0] {
        file.extend(number.to_le_bytes());
    }
    file.extend(contents);
    align(file);
}

fn align(bytes: &mut Vec<u8>) {
    bytes.resize(bytes.len().next_multiple_of(4), 0);
}

/// Every size of the icon becomes a resource of its own, and a list holds them together.
fn add_icon(file: &mut Vec<u8>, icon: &[u8]) -> Result<(), Box<dyn Error>> {
    let short = |place: usize| u16::from_le_bytes([icon[place], icon[place + 1]]);
    let long =
        |place: usize| (u32::from(short(place + 2)) << 16 | u32::from(short(place))) as usize;
    let mut group = icon.get(..6).ok_or("the icon is empty")?.to_vec();
    for index in 0..short(4) {
        let entry = 6 + 16 * usize::from(index);
        let (size, place) = (long(entry + 8), long(entry + 12));
        // The same entry as in the file, with the number of the resource instead of the place.
        group.extend(&icon[entry..entry + 12]);
        group.extend((index + 1).to_le_bytes());
        add(file, RT_ICON, index + 1, 0, &icon[place..place + size]);
    }
    add(file, RT_GROUP_ICON, 1, 0, &group);
    Ok(())
}

fn details(version: &str) -> Result<Vec<u8>, Box<dyn Error>> {
    let mut numbers = version.split(['.', '-', '+']).map(str::parse::<u16>);
    let mut number = || numbers.next().and_then(Result::ok).ok_or("the version is not a.b.c");
    let (major, minor, patch) = (number()?, number()?, number()?);

    let mut fixed = Vec::new();
    let high = u32::from(major) << 16 | u32::from(minor);
    let low = u32::from(patch) << 16;
    // Signature, version of this format, file and product version, no flags, a Windows program.
    for value in [0xfeef_04bd, 0x0001_0000, high, low, high, low, 0x3f, 0, 0x0004_0004, 1, 0, 0, 0]
    {
        fixed.extend(value.to_le_bytes());
    }

    let texts = [
        ("CompanyName", "RemDee13"),
        ("FileDescription", "NimbTray"),
        ("FileVersion", version),
        ("InternalName", "nimbtray"),
        ("LegalCopyright", "Copyright 2026 RemDee13. GPL-3.0-or-later."),
        ("OriginalFilename", "NimbTray.exe"),
        ("ProductName", "NimbTray"),
        ("ProductVersion", version),
    ];
    let texts: Vec<_> = texts
        .iter()
        .map(|(name, text)| {
            let text = wide(text);
            block(name, true, text.len() as u16 / 2, &text, &[])
        })
        .collect();
    let table = block(&format!("{LANGUAGE:04X}{UNICODE:04X}"), true, 0, &[], &texts);
    let translation = [LANGUAGE.to_le_bytes(), UNICODE.to_le_bytes()].concat();
    let children = [
        block("StringFileInfo", true, 0, &[], &[table]),
        block("VarFileInfo", true, 0, &[], &[block("Translation", false, 4, &translation, &[])]),
    ];
    Ok(block("VS_VERSION_INFO", false, fixed.len() as u16, &fixed, &children))
}

/// A named value with further blocks inside. Lengths of texts are counted in letters.
fn block(name: &str, text: bool, length: u16, value: &[u8], children: &[Vec<u8>]) -> Vec<u8> {
    let mut bytes = Vec::new();
    for number in [0, length, u16::from(text)] {
        bytes.extend(number.to_le_bytes());
    }
    bytes.extend(wide(name));
    align(&mut bytes);
    bytes.extend(value);
    for child in children {
        align(&mut bytes);
        bytes.extend(child);
    }
    let length = bytes.len() as u16;
    bytes[..2].copy_from_slice(&length.to_le_bytes());
    bytes
}

/// UTF-16 with a zero at the end.
fn wide(text: &str) -> Vec<u8> {
    text.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect()
}
