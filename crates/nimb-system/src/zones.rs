//! The time zones that the system knows, and the one that the computer is in.
//!
//! The names are those of the IANA database. macOS and Linux keep it in files. Windows has rules
//! of its own under other names, but its library ICU has the same database.

#[cfg(windows)]
#[path = "windows_zones.rs"]
mod system;
#[cfg(not(windows))]
#[path = "zone_files.rs"]
mod system;

pub use system::{local, read, support};

#[cfg(test)]
mod tests {
    use nimb_core::world::places::{Places, before};

    use super::*;

    #[test]
    fn every_zone_of_the_list_can_be_read() {
        // A computer without the database hides the page. Windows and macOS always have it.
        let always = cfg!(any(windows, target_os = "macos"));
        if !support().is_available() && !always {
            return;
        }
        let places = Places::get();
        let points = places.cities.iter().map(|city| city.point).chain(places.others.clone());
        let names: std::collections::BTreeSet<_> = points.map(|point| point.zone).collect();
        for name in names {
            // A system that is a few years old does not know the newest names yet.
            let known = std::iter::once(name).chain(before(name)).any(|name| read(name).is_some());
            assert!(known, "{name}");
        }
        let local = local();
        assert!(local.is_some() || !always);
        assert!(local.is_none_or(|name| read(&name).is_some()));
    }
}
