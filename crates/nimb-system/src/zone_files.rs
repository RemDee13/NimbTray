//! The files of the time zone database, which macOS and Linux have.

use std::{fs, path::Path};

use nimb_core::{support::Support, world::zone::Zone};

const FOLDERS: [&str; 3] = ["/usr/share/zoneinfo", "/usr/lib/zoneinfo", "/usr/share/lib/zoneinfo"];
/// A link into the database on macOS and on nearly every Linux.
const LOCAL: &str = "/etc/localtime";
/// Where Debian writes the name as a text.
const LOCAL_NAME: &str = "/etc/timezone";

pub fn support() -> Support {
    match FOLDERS.iter().any(|folder| Path::new(folder).is_dir()) {
        true => Support::Full,
        false => Support::Unavailable("the time zone database is not installed".to_owned()),
    }
}

/// A zone such as "Europe/Lisbon".
pub fn read(name: &str) -> Option<Zone> {
    let files = FOLDERS.iter().map(|folder| Path::new(folder).join(name));
    let mut files = files.filter(|_| is_name(name)).filter_map(|file| fs::read(file).ok());
    files.next().and_then(|bytes| Zone::read(&bytes))
}

/// The name of the zone that the computer is in.
pub fn local() -> Option<String> {
    let link = fs::read_link(LOCAL).ok();
    let named = || fs::read_to_string(LOCAL_NAME).ok().map(|name| name.trim().to_owned());
    link.and_then(|link| name_of(&link)).or_else(named).filter(|name| is_name(name))
}

/// The part of a path after the folder of the database.
fn name_of(link: &Path) -> Option<String> {
    let mut parts = link.iter().filter_map(|part| part.to_str());
    parts.find(|part| part.starts_with("zoneinfo"))?;
    let name: Vec<&str> = parts.collect();
    (!name.is_empty()).then(|| name.join("/"))
}

/// Nothing that could lead out of the folder.
fn is_name(name: &str) -> bool {
    let letter = |byte: u8| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'+');
    !name.is_empty() && name.split('/').all(|part| !part.is_empty() && part.bytes().all(letter))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_name_of_a_zone_is_the_end_of_the_link() {
        for (link, name) in [
            ("/var/db/timezone/zoneinfo/Asia/Bangkok", Some("Asia/Bangkok")),
            ("/usr/share/zoneinfo/America/Argentina/Salta", Some("America/Argentina/Salta")),
            ("../usr/share/zoneinfo/UTC", Some("UTC")),
            ("/usr/share/zoneinfo.default/Europe/Lisbon", Some("Europe/Lisbon")),
            ("/usr/share/zoneinfo", None),
            ("/somewhere/else", None),
        ] {
            assert_eq!(name_of(Path::new(link)).as_deref(), name, "{link}");
        }
    }

    #[test]
    fn a_name_cannot_lead_out_of_the_database() {
        for name in
            ["", "/", "/etc/passwd", "../passwd", "Asia/../../passwd", "Asia//Bangkok", "a b"]
        {
            assert!(!is_name(name) && read(name).is_none(), "{name}");
        }
        assert!(is_name("America/Port-au-Prince") && is_name("Etc/GMT+5"));
    }
}
