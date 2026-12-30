//! The names of the files in the folders of the user.
//!
//! The base has one row for each folder. When the search opens, only the dates of the folders are
//! compared, and a folder is read again if something was added, removed or renamed in it.

use std::{
    collections::{HashMap, HashSet, VecDeque},
    fs::{self, Metadata},
    io,
    path::{Path, PathBuf},
    time::UNIX_EPOCH,
};

use nimb_core::search::{
    Filter, Group,
    files::{Kind, goes_into, is_bundle, is_hidden, is_secret},
    fit::{Fit, Wanted, plain},
};
use rusqlite::{Connection, params};

use crate::{base, finder::is_away};

/// So many folders are written at once.
const PORTION: usize = 200;
/// Nobody has so many files in one folder on purpose.
const MOST_IN_FOLDER: usize = 100_000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Name {
    pub path: PathBuf,
    pub kind: Kind,
    pub fit: Fit,
    /// Seconds. It is as old as the last look at the folder.
    pub modified: i64,
}

pub struct Names {
    base: Connection,
    folders: Vec<Folder>,
    places: HashMap<String, usize>,
    /// Those of the last look that the system does not let this program read.
    closed: Vec<PathBuf>,
    /// Folders that the user does not want to see.
    without: Vec<PathBuf>,
}

/// How many files fit, of each group in the window.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Counts {
    pub files: usize,
    pub pictures: usize,
    pub videos: usize,
}

impl Counts {
    pub fn of(&mut self, kind: Kind) -> &mut usize {
        match kind {
            Kind::Picture => &mut self.pictures,
            Kind::Video => &mut self.videos,
            Kind::Other | Kind::Folder | Kind::Document => &mut self.files,
        }
    }
}

struct Folder {
    path: String,
    modified: i64,
    /// Three parts for each file, and none of them can contain what separates them: what it is
    /// with its date, its name, and the name as [`plain`] writes it.
    entries: String,
}

struct Entry<'a> {
    kind: Kind,
    modified: i64,
    name: &'a str,
    plain: &'a str,
}

const END: char = '\0';

impl Folder {
    fn entries(&self) -> impl Iterator<Item = Entry<'_>> {
        let mut parts = self.entries.split_terminator(END);
        std::iter::from_fn(move || {
            let (first, name, plain) = (parts.next()?, parts.next()?, parts.next()?);
            let (kind, modified) = first.split_at_checked(1)?;
            Some(Entry {
                kind: Kind::from_number(kind.parse().ok()?),
                modified: modified.parse().ok()?,
                name,
                plain,
            })
        })
    }
}

impl Names {
    pub fn open(path: &Path) -> io::Result<Self> {
        let base = base::open(path)?;
        let folders = read(&base).map_err(io::Error::other)?;
        let places = folders.iter().enumerate();
        let places = places.map(|(place, folder)| (folder.path.clone(), place)).collect();
        Ok(Self { base, folders, places, closed: Vec::new(), without: Vec::new() })
    }

    pub fn without(self, without: Vec<PathBuf>) -> Self {
        Self { without, ..self }
    }

    pub fn closed(&self) -> &[PathBuf] {
        &self.closed
    }

    pub fn is_empty(&self) -> bool {
        self.folders.is_empty()
    }

    /// Looks for changes below the `roots`. `goes_on` runs between two folders with `true` when
    /// there is something new, and ends it with `false`. The answer is whether it came to its end.
    pub fn refresh(
        &mut self,
        roots: &[PathBuf],
        goes_on: &mut dyn FnMut(&Self, bool) -> bool,
    ) -> bool {
        let mut waiting: VecDeque<PathBuf> = roots.iter().cloned().collect();
        let mut seen = HashSet::new();
        let mut changed = Vec::new();
        let mut whole = true;
        self.closed.clear();
        while let Some(folder) = waiting.pop_front() {
            let Some(path) = folder.to_str().map(str::to_owned) else { continue };
            // A folder can stand below another one of them.
            if self.without.contains(&folder) || !seen.insert(path.clone()) {
                continue;
            }
            let Some(modified) = fs::metadata(&folder).ok().and_then(|data| date(&data)) else {
                seen.remove(&path);
                if is_away(&folder) {
                    // It is known until the disk comes back, or until nobody wants it any more.
                    let own = self.folders.iter().map(|own| &own.path);
                    seen.extend(own.filter(|own| Path::new(own).starts_with(&folder)).cloned());
                }
                continue;
            };
            let known = self.places.get(&path).copied();
            let mut is_new = false;
            if known.is_none_or(|place| self.folders[place].modified != modified) {
                let entries = match list(&folder) {
                    Ok(entries) => entries,
                    Err(error) => {
                        let is_closed = error.kind() == io::ErrorKind::PermissionDenied;
                        if is_closed && roots.contains(&folder) {
                            self.closed.push(folder);
                        }
                        seen.remove(&path);
                        continue;
                    }
                };
                let folder = Folder { path: path.clone(), modified, entries };
                let place = known.unwrap_or(self.folders.len());
                if known.is_some() {
                    self.folders[place] = folder;
                } else {
                    self.folders.push(folder);
                    self.places.insert(path.clone(), place);
                }
                changed.push(place);
                is_new = true;
            }
            let place = self.places[&path];
            let below = self.folders[place].entries();
            let below = below.filter(|entry| entry.kind == Kind::Folder && goes_into(entry.name));
            waiting.extend(below.map(|entry| folder.join(entry.name)));
            if changed.len() >= PORTION {
                self.write(&changed);
                changed.clear();
            }
            if !goes_on(self, is_new) {
                whole = false;
                break;
            }
        }
        self.write(&changed);
        if whole {
            self.forget(&seen);
        }
        whole
    }

    fn write(&mut self, places: &[usize]) {
        if places.is_empty() {
            return;
        }
        let write = || -> base::Result<()> {
            let transaction = self.base.unchecked_transaction()?;
            {
                let mut statement = transaction.prepare(
                    "INSERT INTO folders (path, modified, entries) VALUES (?1, ?2, ?3)
                     ON CONFLICT (path) DO UPDATE SET modified = ?2, entries = ?3",
                )?;
                for place in places {
                    let folder = &self.folders[*place];
                    statement.execute(params![folder.path, folder.modified, folder.entries])?;
                }
            }
            transaction.commit()
        };
        if let Err(error) = write() {
            // The next search reads these folders again.
            nimb_core::log_error!("cannot keep the names of files: {error}");
        }
    }

    /// Removes the folders that are gone, or that nobody wants to search any more.
    fn forget(&mut self, seen: &HashSet<String>) {
        let gone: Vec<_> = self.folders.extract_if(.., |own| !seen.contains(&own.path)).collect();
        if gone.is_empty() {
            return;
        }
        let places = self.folders.iter().enumerate();
        self.places = places.map(|(place, folder)| (folder.path.clone(), place)).collect();
        let remove = || -> base::Result<()> {
            let transaction = self.base.unchecked_transaction()?;
            for folder in &gone {
                transaction.execute("DELETE FROM folders WHERE path = ?1", [&folder.path])?;
            }
            transaction.commit()?;
            self.base.execute_batch("PRAGMA incremental_vacuum;")
        };
        if let Err(error) = remove() {
            nimb_core::log_error!("cannot forget the names of files: {error}");
        }
    }

    /// The best `most` of each group that the user wants to see, and how many there are of all of
    /// them. The newest comes first among equals.
    pub fn find(&self, wanted: &Wanted, filter: Filter, most: usize) -> (Vec<Name>, Counts) {
        let mut groups: HashMap<Group, Vec<_>> = HashMap::new();
        let mut counts = Counts::default();
        for folder in &self.folders {
            for entry in folder.entries() {
                let Some(fit) = wanted.fit_plain(entry.plain) else { continue };
                let is_it =
                    |without: &PathBuf| *without == Path::new(&folder.path).join(entry.name);
                if self.without.iter().any(is_it) {
                    continue;
                }
                *counts.of(entry.kind) += 1;
                let group = Group::of(entry.kind);
                if filter.takes(group) {
                    groups.entry(group).or_default().push((fit, entry, folder));
                }
            }
        }
        let order = |(fit, entry, _): &(Fit, Entry, &Folder)| (*fit, -entry.modified);
        let mut found = Vec::new();
        for mut group in groups.into_values() {
            if group.len() > most {
                group.select_nth_unstable_by_key(most, order);
                group.truncate(most);
            }
            found.append(&mut group);
        }
        found.sort_by_key(order);
        let name = |(fit, entry, folder): (Fit, Entry, &Folder)| Name {
            path: Path::new(&folder.path).join(entry.name),
            kind: entry.kind,
            fit,
            modified: entry.modified,
        };
        (found.into_iter().map(name).collect(), counts)
    }

    /// Every file of one kind, for those that look inside.
    pub fn all(&self, kind: Kind) -> impl Iterator<Item = PathBuf> {
        self.folders.iter().flat_map(move |folder| {
            let own = folder.entries().filter(move |entry| entry.kind == kind);
            own.map(|entry| Path::new(&folder.path).join(entry.name))
        })
    }

    pub fn count(&self) -> usize {
        self.folders.iter().map(|folder| folder.entries().count()).sum()
    }
}

fn read(base: &Connection) -> base::Result<Vec<Folder>> {
    let mut statement = base.prepare("SELECT path, modified, entries FROM folders")?;
    let folder = |row: &rusqlite::Row| {
        Ok(Folder { path: row.get(0)?, modified: row.get(1)?, entries: row.get(2)? })
    };
    statement.query_map([], folder)?.collect()
}

fn list(folder: &Path) -> io::Result<String> {
    let mut entries = String::new();
    for entry in fs::read_dir(folder)?.take(MOST_IN_FOLDER) {
        let Ok(entry) = entry else { continue };
        let name = entry.file_name();
        // Another program can hardly open a name that is no text.
        let Some(name) = name.to_str() else { continue };
        let Ok(data) = entry.metadata() else { continue };
        if is_hidden(name) || is_secret(name, data.is_dir()) || data.file_type().is_symlink() {
            continue;
        }
        let kind = match data.is_dir() {
            // Listing a folder that is only in the cloud would load it.
            true if is_bundle(name) || is_far(&data) => Kind::of_file(name),
            true => Kind::Folder,
            false => Kind::of_file(name),
        };
        let modified = date(&data).unwrap_or(0) / 1_000_000_000;
        let plain = plain(name);
        entries.push_str(&format!("{}{modified}{END}{name}{END}{plain}{END}", kind as u8));
    }
    Ok(entries)
}

/// In nanoseconds. `None` for what is there without a date.
fn date(data: &Metadata) -> Option<i64> {
    let since = data.modified().ok()?.duration_since(UNIX_EPOCH).unwrap_or_default();
    since.as_nanos().try_into().ok()
}

/// Whether its contents are only in the cloud. Reading them would load them.
pub fn is_far(data: &Metadata) -> bool {
    #[cfg(target_os = "macos")]
    {
        const DATALESS: u32 = 0x4000_0000;
        std::os::macos::fs::MetadataExt::st_flags(data) & DATALESS != 0
    }
    #[cfg(windows)]
    {
        const OFFLINE: u32 = 0x1000;
        const RECALL_ON_OPEN: u32 = 0x4_0000;
        const RECALL_ON_DATA_ACCESS: u32 = 0x40_0000;
        let attributes = std::os::windows::fs::MetadataExt::file_attributes(data);
        attributes & (OFFLINE | RECALL_ON_OPEN | RECALL_ON_DATA_ACCESS) != 0
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    {
        let _ = data;
        false
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::time::Instant;

    use super::*;
    use crate::base::tests::Folder as Test;

    fn find(names: &Names, text: &str) -> Vec<String> {
        let (found, counts) = names.find(&Wanted::new(text).unwrap(), Filter::All, 50);
        assert_eq!(found.len(), counts.files + counts.pictures + counts.videos);
        found.iter().map(|name| name.path.file_name().unwrap().to_str().unwrap().into()).collect()
    }

    #[test]
    fn names_are_found_and_changes_are_noticed() {
        let test = Test::new("names");
        let home = test.0.join("Documents");
        let root = [home.clone()];
        test.write("Documents/Договор аренды.docx", "");
        test.write("Documents/2026/Договор подряда.pdf", "");
        test.write("Documents/2026/deep/Letter.txt", "");
        test.write("Documents/.hidden/Договор.txt", "");
        test.write("Documents/server.pem", "");
        test.write("Documents/code/node_modules/dogovor/index.js", "");
        let path = test.0.join("base");
        let mut names = Names::open(&path).unwrap();
        assert!(names.is_empty());
        let mut read = 0;
        assert!(names.refresh(&root, &mut |_, is_new| {
            read += u32::from(is_new);
            true
        }));
        assert_eq!(read, 4, "Documents, 2026, deep and code");
        assert_eq!(find(&names, "догов").len(), 2);
        assert_eq!(find(&names, "аренд"), ["Договор аренды.docx"]);
        assert_eq!(find(&names, "node_modules"), ["node_modules"], "the folder and nothing in it");
        for text in ["index", "pem", "hidden"] {
            assert!(find(&names, text).is_empty(), "{text}");
        }

        // Another start reads it from the base and finds nothing new.
        drop(names);
        let mut names = Names::open(&path).unwrap();
        assert_eq!(find(&names, "letter"), ["Letter.txt"]);
        assert!(names.refresh(&root, &mut |_, is_new| {
            assert!(!is_new);
            true
        }));

        fs::rename(home.join("2026/deep/Letter.txt"), home.join("2026/deep/Brief.txt")).unwrap();
        fs::remove_dir_all(home.join("code")).unwrap();
        assert!(names.refresh(&root, &mut |_, _| true));
        assert!(find(&names, "letter").is_empty());
        assert_eq!(find(&names, "brief"), ["Brief.txt"]);
        assert!(find(&names, "node").is_empty(), "the folder is gone");

        // Nobody wants to search there any more.
        assert!(names.refresh(&[], &mut |_, _| true));
        assert!(names.is_empty());
        assert!(Names::open(&path).unwrap().is_empty());
    }

    #[test]
    fn the_look_can_be_interrupted_and_goes_on_later() {
        let test = Test::new("interrupted");
        for index in 0..20 {
            test.write(&format!("Documents/{index}/file {index}.txt"), "");
        }
        let (path, root) = (test.0.join("base"), [test.0.join("Documents")]);
        let mut names = Names::open(&path).unwrap();
        let mut left = 5;
        assert!(!names.refresh(&root, &mut |_, _| {
            left -= 1;
            left > 0
        }));
        assert_eq!(find(&names, "file").len(), 4, "what is there can be found");
        drop(names);
        let mut names = Names::open(&path).unwrap();
        assert!(names.refresh(&root, &mut |_, _| true));
        assert_eq!(find(&names, "file").len(), 20);
    }

    #[test]
    fn the_nearest_name_comes_first() {
        let test = Test::new("order");
        for name in ["old report.txt", "Report 2026.png", "report", "unreported.txt"] {
            test.write(&format!("d/{name}"), "");
        }
        let mut names = Names::open(&test.0.join("base")).unwrap();
        assert!(names.refresh(&[test.0.join("d")], &mut |_, _| true));
        let expected = ["report", "Report 2026.png", "old report.txt", "unreported.txt"];
        assert_eq!(find(&names, "report"), expected);
        let report = Wanted::new("report").unwrap();
        let (found, counts) = names.find(&report, Filter::All, 2);
        let all = Counts { files: 3, pictures: 1, videos: 0 };
        assert_eq!((found.len(), counts), (3, all), "two files and the picture");
        let (found, counts) = names.find(&report, Filter::Videos, 2);
        assert_eq!((found.len(), counts), (0, all));
        let (found, _) = names.find(&report, Filter::Files, 2);
        assert_eq!(found[0].fit, Fit::Exact);
    }

    #[cfg(unix)]
    #[test]
    fn a_closed_folder_is_told() {
        use std::os::unix::fs::PermissionsExt;
        let test = Test::new("closed");
        test.write("open/letter.txt", "");
        test.write("closed/letter.txt", "");
        let closed = test.0.join("closed");
        let mode = |mode| fs::set_permissions(&closed, fs::Permissions::from_mode(mode)).unwrap();
        mode(0o000);
        let roots = [test.0.join("open"), closed.clone()];
        let mut names = Names::open(&test.0.join("base")).unwrap();
        assert!(names.refresh(&roots, &mut |_, _| true));
        assert_eq!(names.closed(), std::slice::from_ref(&closed));
        assert_eq!(find(&names, "letter").len(), 1);
        mode(0o700);
        assert!(names.refresh(&roots, &mut |_, _| true));
        assert!(names.closed().is_empty());
        assert_eq!(find(&names, "letter").len(), 2);
    }

    /// `cargo test --release -p nimb-search -- --ignored --nocapture many`
    #[test]
    #[ignore = "makes a hundred thousand names"]
    fn many_names_are_fast() {
        let test = Test::new("many");
        for folder in 0..2000 {
            let folder = test.0.join(format!("d/{}/{folder}", folder / 50));
            fs::create_dir_all(&folder).unwrap();
            for file in 0..50 {
                fs::write(folder.join(format!("Отчёт о работе {file} IMG_{file}.txt")), "")
                    .unwrap();
            }
        }
        let (path, root) = (test.0.join("base"), [test.0.join("d")]);
        let time = |what: &str, begin: Instant| println!("{what}: {:?}", begin.elapsed());
        let mut names = Names::open(&path).unwrap();
        let begin = Instant::now();
        assert!(names.refresh(&root, &mut |_, _| true));
        time("the first look", begin);
        println!("{} names, {} KB", names.count(), base::size(&path) / 1024);
        drop(names);
        let begin = Instant::now();
        let mut names = Names::open(&path).unwrap();
        time("open", begin);
        let begin = Instant::now();
        assert!(names.refresh(&root, &mut |_, _| true));
        time("nothing new", begin);
        for text in ["отч", "img 4", "абот", "zzz"] {
            let begin = Instant::now();
            let counts = names.find(&Wanted::new(text).unwrap(), Filter::All, 50).1;
            time(&format!("{text}, {counts:?}"), begin);
        }
    }
}
