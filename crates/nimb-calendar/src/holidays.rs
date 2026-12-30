//! Fetches the holidays of the chosen countries and keeps them for the time without a network.
//!
//! One small file for each country, asked for when the page is open and the stored one is older
//! than a week. Nothing about the user is sent: the address only names the country.

use std::{
    fs, io,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::Duration,
};

use nimb_core::{
    calendar::{
        countries::Country,
        holidays::{self, Day},
    },
    files,
};

/// The holidays of a country change once in some months.
const FRESH: Duration = Duration::from_secs(7 * 24 * 3600);
/// The files have about 100 KB.
const LONGEST: u64 = 4 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Loaded {
    pub days: Vec<Day>,
    /// The network did not answer, and these are the days of the last time, or none at all.
    pub stale: bool,
}

/// What is stored for a country, without the network.
pub fn stored(folder: &Path, country: &Country, russian: bool) -> Option<Loaded> {
    let file = file(folder, country, russian);
    let age = fs::metadata(&file).ok()?.modified().ok().and_then(|at| at.elapsed().ok());
    let text = read(&file)?;
    // A clock that was set back makes the file look as if it came from the future.
    let stale = age.is_none_or(|age| age > FRESH);
    Some(Loaded { days: holidays::read(&text, russian), stale })
}

/// The stored days if they are fresh, otherwise those from the network. Can take some seconds.
pub fn load(folder: &Path, country: &Country, russian: bool) -> Loaded {
    let stored = stored(folder, country, russian);
    if let Some(stored) = stored.as_ref().filter(|stored| !stored.stale) {
        return stored.clone();
    }
    match fetch(&country.address(russian)) {
        Ok(text) => {
            let kept = files::ensure_private_dir(folder).and_then(|()| {
                files::write_atomic(&file(folder, country, russian), text.as_bytes())
            });
            if let Err(error) = kept {
                nimb_core::log_error!("cannot store the holidays: {error}");
            }
            Loaded { days: holidays::read(&text, russian), stale: false }
        }
        Err(error) => {
            nimb_core::log_error!("cannot load the holidays: {error}");
            Loaded { days: stored.map(|stored| stored.days).unwrap_or_default(), stale: true }
        }
    }
}

/// Removes the files of countries that are not chosen any more, and those in the other language.
pub fn tidy(folder: &Path, chosen: &[&Country], russian: bool) {
    let Ok(entries) = fs::read_dir(folder) else { return };
    let wanted: Vec<_> = chosen.iter().map(|country| file(folder, country, russian)).collect();
    for path in entries.flatten().map(|entry| entry.path()) {
        let ours = path.extension().is_some_and(|kind| kind == "ics");
        if ours && !wanted.contains(&path) {
            let _ = fs::remove_file(path);
        }
    }
}

fn file(folder: &Path, country: &Country, russian: bool) -> PathBuf {
    folder.join(format!("{}.{}.ics", country.code, if russian { "ru" } else { "en" }))
}

fn read(file: &Path) -> Option<String> {
    if fs::metadata(file).ok()?.len() > LONGEST {
        return None;
    }
    fs::read_to_string(file).ok().filter(|text| is_calendar(text))
}

/// A page about an error has another beginning.
fn is_calendar(text: &str) -> bool {
    text.starts_with("BEGIN:VCALENDAR") && text.trim_end().ends_with("END:VCALENDAR")
}

/// With the `curl` that belongs to the system.
fn fetch(address: &str) -> io::Result<String> {
    let curl = if cfg!(windows) {
        let root = std::env::var_os("SystemRoot").ok_or(io::ErrorKind::NotFound)?;
        PathBuf::from(root).join("System32").join("curl.exe")
    } else {
        PathBuf::from("/usr/bin/curl")
    };
    let mut command = Command::new(curl);
    command
        // First, so that no settings file of the user is read.
        .arg("-q")
        .args(["--silent", "--fail", "--location", "--max-redirs", "3", "--tlsv1.2"])
        .args(["--proto", "=https", "--proto-redir", "=https", "--compressed"])
        .args(["--connect-timeout", "10", "--max-time", "30"])
        .args(["--max-filesize", &LONGEST.to_string(), "--user-agent", "NimbTray"])
        .args(["--url", address])
        // Neither a proxy nor anything else from the environment of the user.
        .env_clear()
        .stdin(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        std::os::windows::process::CommandExt::creation_flags(&mut command, CREATE_NO_WINDOW);
        // Without it Windows cannot open a connection.
        command.envs(std::env::var_os("SystemRoot").map(|root| ("SystemRoot", root)));
    }
    let output = command.output()?;
    if !output.status.success() {
        return Err(io::Error::other(format!("curl: {}", output.status)));
    }
    let text = String::from_utf8(output.stdout).map_err(io::Error::other)?;
    if is_calendar(&text) { Ok(text) } else { Err(io::ErrorKind::InvalidData.into()) }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::time::SystemTime;

    use nimb_core::calendar::countries;

    use super::*;

    fn folder(name: &str) -> PathBuf {
        let folder =
            std::env::temp_dir().join(format!("nimb-holidays-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(&folder).unwrap();
        folder
    }

    const FILE: &str = "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nDTSTART;VALUE=DATE:20270101\r\n\
        SUMMARY:New Year's Day\r\nDESCRIPTION:Public holiday\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";

    #[test]
    fn a_fresh_file_needs_no_network() {
        let folder = folder("fresh");
        let thailand = countries::find("th").unwrap();
        assert_eq!(stored(&folder, thailand, true), None);
        fs::write(folder.join("th.ru.ics"), FILE).unwrap();
        let loaded = load(&folder, thailand, true);
        assert!(!loaded.stale);
        assert_eq!(loaded.days[0].name, "Новый год");
        // The other language is another file.
        assert_eq!(stored(&folder, thailand, false), None);

        let old = SystemTime::now() - FRESH - Duration::from_secs(60);
        fs::File::options()
            .append(true)
            .open(folder.join("th.ru.ics"))
            .unwrap()
            .set_modified(old)
            .unwrap();
        let old = stored(&folder, thailand, true).unwrap();
        assert!(old.stale && old.days.len() == 1);
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn only_calendars_are_kept_and_only_chosen_ones() {
        let folder = folder("tidy");
        let thailand = countries::find("th").unwrap();
        fs::write(folder.join("th.ru.ics"), "<html>Sorry</html>").unwrap();
        assert_eq!(stored(&folder, thailand, true), None);
        for name in ["th.ru.ics", "th.en.ics", "de.ru.ics", "notes.txt"] {
            fs::write(folder.join(name), FILE).unwrap();
        }
        tidy(&folder, &[thailand], true);
        let mut left: Vec<_> =
            fs::read_dir(&folder).unwrap().map(|entry| entry.unwrap().file_name()).collect();
        left.sort();
        assert_eq!(left, ["notes.txt", "th.ru.ics"]);
        fs::remove_dir_all(folder).unwrap();
    }

    /// One request to the network. Run it by hand: `cargo test -p nimb-calendar -- --ignored`.
    #[test]
    #[ignore = "needs the network"]
    fn the_real_file_is_understood() {
        let folder = folder("network");
        let loaded = load(&folder, countries::find("th").unwrap(), true);
        assert!(!loaded.stale && loaded.days.len() > 50);
        assert!(folder.join("th.ru.ics").exists());
        fs::remove_dir_all(folder).unwrap();
    }
}
