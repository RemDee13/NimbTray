//! The compiled time zone database that comes with the system, and the zone the computer is in.
//!
//! macOS and Linux keep it in files. Windows has rules of its own under other names, so it needs
//! either its library ICU or a copy of the database in the program. Until then [`support`] says
//! that it is missing.

use std::{fs, io, path::Path};

use nimb_core::support::Support;

const FOLDERS: [&str; 3] = ["/usr/share/zoneinfo", "/usr/lib/zoneinfo", "/usr/share/lib/zoneinfo"];
/// A link into the database on macOS and on nearly every Linux.
const LOCAL: &str = "/etc/localtime";
/// Where Debian writes the name as a text.
const LOCAL_NAME: &str = "/etc/timezone";

pub fn support() -> Support {
    if cfg!(windows) {
        return Support::Unavailable("Windows has no time zone files".to_owned());
    }
    match FOLDERS.iter().any(|folder| Path::new(folder).is_dir()) {
        true => Support::Full,
        false => Support::Unavailable("the time zone database is not installed".to_owned()),
    }
}

/// The file of a zone such as "Europe/Lisbon".
pub fn read(name: &str) -> io::Result<Vec<u8>> {
    if !is_name(name) {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "not the name of a zone"));
    }
    let mut result = Err(io::ErrorKind::NotFound.into());
    for folder in FOLDERS {
        result = fs::read(Path::new(folder).join(name));
        if result.is_ok() {
            break;
        }
    }
    result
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
            assert!(!is_name(name) && read(name).is_err(), "{name}");
        }
        assert!(is_name("America/Port-au-Prince") && is_name("Etc/GMT+5"));
    }

    #[test]
    #[cfg(unix)]
    fn every_zone_of_the_list_is_in_the_database_and_can_be_read() {
        use nimb_core::world::{places::Places, zone::Zone};

        if !support().is_available() {
            return;
        }
        let places = Places::get();
        let points = places.cities.iter().map(|city| city.point).chain(places.others.clone());
        for point in points {
            // A system that is a few years old does not know the newest names yet.
            let names =
                std::iter::once(point.zone).chain(nimb_core::world::places::before(point.zone));
            let bytes = names.filter_map(|name| read(name).ok()).next();
            assert!(bytes.is_some_and(|bytes| Zone::read(&bytes).is_some()), "{}", point.zone);
        }
        assert!(local().is_none_or(|name| read(&name).is_ok()));
    }
}
