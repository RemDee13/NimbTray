//! A list of files, links and short texts to pick up later.
//!
//! The shelf keeps references only. It never moves, copies or deletes the user's files. The list
//! is small, so it is held in memory and saved to `shelf.txt` after every change.
//!
//! Only a picture from the clipboard has no file yet. It gets one in a folder of the shelf, and
//! that file goes with the item.

use crate::{Error, Result, files};
use nimb_core::link;
use std::{
    fmt, fs, io,
    path::{Path, PathBuf},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

const FILE: &str = "shelf.txt";
const HEADER: &str = "nimbtray-shelf ";
/// Up to 0.1.2 nothing had a name.
const VERSION: i64 = 2;
/// The pictures that came from the clipboard.
const PICTURES: &str = "shelf";
/// Both of them, after a shelf that could not be read.
const FILE_ASIDE: &str = "shelf.txt.bak";
const PICTURES_ASIDE: &str = "shelf.bak";
const MAX_ITEM_BYTES: u64 = 256 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ItemId(u64);

#[derive(Clone, PartialEq, Eq)]
pub enum Item {
    /// An absolute path to a file or a folder.
    File(PathBuf),
    /// The address of a web page. The shelf keeps other addresses as text.
    Link(String),
    Text(String),
}

impl Item {
    fn from_address(address: String) -> Self {
        if link::is_web(&address) { Self::Link(address) } else { Self::Text(address) }
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct ShelfEntry {
    pub id: ItemId,
    pub item: Item,
    /// Given by the user or by the page itself.
    pub name: Option<String>,
    pub added_at: SystemTime,
}

impl ShelfEntry {
    /// Whether the file is gone. Asks the disk on every call, so call it when the shelf is shown,
    /// and not from the interface thread: a disconnected network drive can take seconds.
    pub fn is_missing(&self) -> bool {
        let Item::File(path) = &self.item else { return false };
        // Lack of access is not proof that the file is gone.
        matches!(
            path.symlink_metadata().map_err(|error| error.kind()),
            Err(io::ErrorKind::NotFound | io::ErrorKind::NotADirectory)
        )
    }
}

pub struct Shelf {
    path: PathBuf,
    pictures: PathBuf,
    entries: Vec<ShelfEntry>,
    /// Only grows while the shelf is open, so a stale id never points to a newer item.
    next_id: u64,
}

impl Shelf {
    pub fn open(data_dir: &Path) -> Result<Self> {
        files::create_private_dir(data_dir)?;
        let path = data_dir.join(FILE);
        let entries = match fs::read(&path) {
            Ok(bytes) => parse(std::str::from_utf8(&bytes).map_err(|_| Error::Corrupt)?)?,
            Err(error) if error.kind() == io::ErrorKind::NotFound => Vec::new(),
            Err(error) => return Err(error.into()),
        };
        let highest = entries.iter().map(|entry| entry.id.0).max().unwrap_or(0);
        let pictures = data_dir.join(PICTURES);
        Ok(Self { path, pictures, entries, next_id: highest.saturating_add(1) })
    }

    /// Begins with an empty shelf if there is one that cannot be read, and keeps that one aside.
    pub fn open_anew(data_dir: &Path) -> Result<Self> {
        match Self::open(data_dir) {
            Err(Error::Corrupt | Error::NewerVersion { .. }) => {}
            opened => return opened,
        }
        remove_aside(data_dir)?;
        match fs::rename(data_dir.join(PICTURES), data_dir.join(PICTURES_ASIDE)) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error.into()),
            _ => {}
        }
        fs::rename(data_dir.join(FILE), data_dir.join(FILE_ASIDE))?;
        Self::open(data_dir)
    }

    /// In the order the user sees.
    pub fn entries(&self) -> &[ShelfEntry] {
        &self.entries
    }

    /// Adds to the end. An item that is already there keeps its place.
    pub fn add(&mut self, item: Item) -> Result<ItemId> {
        let item = match item {
            Item::Link(address) => Item::from_address(address),
            other => other,
        };
        let size = match &item {
            Item::File(path) => {
                path.to_str().filter(|_| path.is_absolute()).ok_or(Error::InvalidPath)?.len()
            }
            Item::Link(text) | Item::Text(text) => text.len(),
        } as u64;
        if size == 0 {
            return Err(Error::Empty);
        }
        if size > MAX_ITEM_BYTES {
            return Err(Error::TooLarge { size, limit: MAX_ITEM_BYTES });
        }
        if let Some(entry) = self.entries.iter().find(|entry| entry.item == item) {
            return Ok(entry.id);
        }
        let id = ItemId(self.next_id);
        self.change(|entries| {
            entries.push(ShelfEntry { id, item, name: None, added_at: now() });
            Ok(())
        })?;
        self.next_id = self.next_id.saturating_add(1);
        Ok(id)
    }

    /// Stores a picture that has no file. `title` becomes the name of the file.
    pub fn add_picture(&mut self, png: &[u8], title: &str) -> Result<ItemId> {
        files::create_private_dir(&self.pictures)?;
        let free = |number: u32| {
            let count = if number > 1 { format!(" {number}") } else { String::new() };
            let path = self.pictures.join(format!("{title}{count}.png"));
            (!path.exists()).then_some(path)
        };
        let path = (1..1000).find_map(free).ok_or(Error::InvalidPath)?;
        files::write_atomic(&path, png)?;
        self.add(Item::File(path))
    }

    /// Whether the file belongs to the shelf, and not to the user.
    pub fn is_own(&self, path: &Path) -> bool {
        path.parent() == Some(&*self.pictures)
    }

    /// Deletes the pictures of items that are gone, if they are older than `age`. An application
    /// that has just got one may still be reading it.
    pub fn sweep(&self, age: Duration) -> Result<()> {
        let files = match fs::read_dir(&self.pictures) {
            Ok(files) => files,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
            Err(error) => return Err(error.into()),
        };
        for file in files {
            let path = file?.path();
            let used = |entry: &ShelfEntry| matches!(&entry.item, Item::File(own) if *own == path);
            let written = path.metadata().and_then(|about| about.modified());
            let old = written.is_ok_and(|at| at.elapsed().is_ok_and(|passed| passed >= age));
            if old && !self.entries.iter().any(used) {
                fs::remove_file(path)?;
            }
        }
        Ok(())
    }

    /// Without any text it has the usual name again.
    pub fn rename(&mut self, id: ItemId, name: &str) -> Result<()> {
        let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
        self.change(|entries| {
            let index = position(entries, id)?;
            if let Some(entry) = entries.get_mut(index) {
                entry.name = Some(name).filter(|name| !name.is_empty());
            }
            Ok(())
        })
    }

    /// The file that the shelf has made for this item.
    fn own_file(&self, id: ItemId) -> Option<&Path> {
        match &self.entries.iter().find(|entry| entry.id == id)?.item {
            Item::File(path) => Some(&**path).filter(|path| self.is_own(path)),
            _ => None,
        }
    }

    /// An application has just got the item. From now on it has some time to read the file, see
    /// [`Self::sweep`].
    pub fn hand_over(&self, id: ItemId) -> Result<()> {
        let Some(path) = self.own_file(id) else { return Ok(()) };
        fs::File::options().write(true).open(path)?.set_modified(SystemTime::now())?;
        Ok(())
    }

    /// Takes the item off the shelf, together with the file that the shelf has made for it.
    pub fn discard(&mut self, id: ItemId) -> Result<()> {
        let own = self.own_file(id).map(Path::to_owned);
        self.remove(id)?;
        if let Some(path) = own {
            files::remove_if_exists(&path)?;
        }
        Ok(())
    }

    /// Takes the item off the shelf. The file itself stays where it is.
    pub fn remove(&mut self, id: ItemId) -> Result<()> {
        self.change(|entries| {
            let index = position(entries, id)?;
            entries.remove(index);
            Ok(())
        })
    }

    /// Takes everything off the shelf that has been there for longer than `age`.
    pub fn forget(&mut self, age: Duration) -> Result<()> {
        let now = SystemTime::now();
        // An error means that the clock was set back.
        let is_old = |entry: &ShelfEntry| {
            now.duration_since(entry.added_at).is_ok_and(|passed| passed > age)
        };
        if !self.entries.iter().any(is_old) {
            return Ok(());
        }
        self.change(|entries| {
            entries.retain(|entry| !is_old(entry));
            Ok(())
        })
    }

    /// Moves an item to a new place. An index past the end means the end.
    pub fn move_to(&mut self, id: ItemId, index: usize) -> Result<()> {
        self.change(|entries| {
            let entry = entries.remove(position(entries, id)?);
            entries.insert(index.min(entries.len()), entry);
            Ok(())
        })
    }

    /// Empties the shelf. Pictures that an application may still be reading go later, see
    /// [`Self::sweep`].
    pub fn clear(&mut self) -> Result<()> {
        let ids: Vec<_> = self.entries.iter().map(|entry| entry.id).collect();
        let own: Vec<_> =
            ids.into_iter().filter_map(|id| self.own_file(id)).map(Path::to_owned).collect();
        self.change(|entries| {
            entries.clear();
            Ok(())
        })?;
        for path in own {
            files::remove_if_exists(&path)?;
        }
        self.path.parent().map_or(Ok(()), remove_aside)
    }

    /// Applies a change only if it can be saved, so memory and disk stay equal.
    fn change(&mut self, change: impl FnOnce(&mut Vec<ShelfEntry>) -> Result<()>) -> Result<()> {
        let mut entries = self.entries.clone();
        change(&mut entries)?;
        files::write_atomic(&self.path, format(&entries).as_bytes())?;
        self.entries = entries;
        Ok(())
    }
}

fn remove_aside(data_dir: &Path) -> Result<()> {
    match fs::remove_dir_all(data_dir.join(PICTURES_ASIDE)) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error.into()),
        _ => {}
    }
    Ok(files::remove_if_exists(&data_dir.join(FILE_ASIDE))?)
}

fn position(entries: &[ShelfEntry], id: ItemId) -> Result<usize> {
    entries.iter().position(|entry| entry.id == id).ok_or(Error::NotFound)
}

/// One line per item: number, time in milliseconds, kind, name and value, separated by tabs. A
/// name has no tabs of its own.
fn format(entries: &[ShelfEntry]) -> String {
    let mut out = format!("{HEADER}{VERSION}\n");
    for entry in entries {
        let (kind, value) = match &entry.item {
            Item::File(path) => ("file", path.to_string_lossy()),
            Item::Link(link) => ("link", link.into()),
            Item::Text(text) => ("text", text.into()),
        };
        let time = entry.added_at.duration_since(UNIX_EPOCH).unwrap_or_default().as_millis();
        let (name, value) = (entry.name.as_deref().unwrap_or_default(), escape(&value));
        out.push_str(&format!("{}\t{time}\t{kind}\t{}\t{value}\n", entry.id.0, escape(name)));
    }
    out
}

fn parse(text: &str) -> Result<Vec<ShelfEntry>> {
    let mut lines = text.lines();
    let version = lines.next().and_then(|line| line.strip_prefix(HEADER)?.parse::<i64>().ok());
    match version {
        Some(version @ 1..=VERSION) => {
            lines.map(|line| parse_line(line, version > 1).ok_or(Error::Corrupt)).collect()
        }
        Some(found) if found > VERSION => Err(Error::NewerVersion { found, supported: VERSION }),
        _ => Err(Error::Corrupt),
    }
}

fn parse_line(line: &str, named: bool) -> Option<ShelfEntry> {
    let mut parts = line.splitn(if named { 5 } else { 4 }, '\t');
    let id = ItemId(parts.next()?.parse().ok()?);
    let added_at = UNIX_EPOCH.checked_add(Duration::from_millis(parts.next()?.parse().ok()?))?;
    let kind = parts.next()?;
    let name = if named { unescape(parts.next()?)? } else { String::new() };
    let value = unescape(parts.next()?)?;
    let item = match kind {
        "file" => Item::File(value.into()),
        // Earlier versions stored every address as a link.
        "link" => Item::from_address(value),
        "text" => Item::Text(value),
        _ => return None,
    };
    Some(ShelfEntry { id, item, name: Some(name).filter(|name| !name.is_empty()), added_at })
}

/// Keeps an item on one line.
fn escape(value: &str) -> String {
    value.replace('\\', "\\\\").replace('\n', "\\n").replace('\r', "\\r")
}

fn unescape(value: &str) -> Option<String> {
    let mut out = String::with_capacity(value.len());
    let mut chars = value.chars();
    while let Some(c) = chars.next() {
        out.push(match c {
            '\\' => match chars.next()? {
                '\\' => '\\',
                'n' => '\n',
                'r' => '\r',
                _ => return None,
            },
            c => c,
        });
    }
    Some(out)
}

/// Whole milliseconds, as saved.
fn now() -> SystemTime {
    let elapsed = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    UNIX_EPOCH + Duration::from_millis(u64::try_from(elapsed.as_millis()).unwrap_or(0))
}

impl fmt::Debug for Item {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::File(_) => "File(..)",
            Self::Link(_) => "Link(..)",
            Self::Text(_) => "Text(..)",
        })
    }
}

impl fmt::Debug for ShelfEntry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "ShelfEntry({:?}, {:?})", self.id, self.item)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::TempDir;

    fn text(value: &str) -> Item {
        Item::Text(value.into())
    }

    fn items(shelf: &Shelf) -> Vec<Item> {
        shelf.entries().iter().map(|entry| entry.item.clone()).collect()
    }

    #[test]
    fn items_survive_reopening() {
        let dir = TempDir::new();
        let added = [
            Item::File(dir.path().join("имя с пробелом\tи табом.txt")),
            Item::Link("https://example.com/?a=1&b=2".into()),
            text("two\nlines\r\nand \\n a backslash \u{2028}"),
        ];
        let mut shelf = Shelf::open(dir.path()).unwrap();
        for item in &added {
            shelf.add(item.clone()).unwrap();
        }
        let reopened = Shelf::open(dir.path()).unwrap();
        assert!(reopened.entries() == shelf.entries());
        assert!(items(&reopened) == added);
    }

    #[test]
    fn only_web_addresses_are_links() {
        let dir = TempDir::new();
        let mut shelf = Shelf::open(dir.path()).unwrap();
        let others = ["smb://server/folder", "shortcuts://run-shortcut?name=a", "mailto:a@b.c"];
        for address in others {
            shelf.add(Item::Link(address.into())).unwrap();
        }
        assert!(items(&shelf) == others.map(text));

        // A file from before this rule.
        let path = dir.path().join(FILE);
        let lines = "1\t0\tlink\tssh://server\n2\t0\tlink\thttps://example.com\n";
        fs::write(&path, format!("{HEADER}1\n{lines}")).unwrap();
        let shelf = Shelf::open(dir.path()).unwrap();
        assert!(items(&shelf) == [text("ssh://server"), Item::Link("https://example.com".into())]);
    }

    #[test]
    fn names_are_kept_and_taken_back() {
        let dir = TempDir::new();
        let mut shelf = Shelf::open(dir.path()).unwrap();
        let link = shelf.add(Item::Link("https://example.com".into())).unwrap();
        let note = shelf.add(text("with\ta tab")).unwrap();
        shelf.rename(link, "  Карта\tи \\ маршрут\n").unwrap();
        let mut shelf = Shelf::open(dir.path()).unwrap();
        let names: Vec<_> = shelf.entries().iter().map(|entry| entry.name.clone()).collect();
        assert_eq!(names, [Some("Карта и \\ маршрут".to_owned()), None]);
        assert!(items(&shelf)[1] == text("with\ta tab"));
        shelf.rename(link, " ").unwrap();
        assert!(shelf.entries().iter().all(|entry| entry.name.is_none()));
        shelf.remove(note).unwrap();
        assert!(matches!(shelf.rename(note, "gone"), Err(Error::NotFound)));
    }

    #[test]
    fn a_picture_goes_with_its_item() {
        let dir = TempDir::new();
        let mut shelf = Shelf::open(dir.path()).unwrap();
        shelf.sweep(Duration::ZERO).unwrap();
        let first = shelf.add_picture(b"one", "Image").unwrap();
        shelf.add_picture(b"two", "Image").unwrap();
        let paths: Vec<_> = items(&shelf)
            .into_iter()
            .map(|item| match item {
                Item::File(path) => path,
                _ => panic!("a picture is a file"),
            })
            .collect();
        assert!(paths.iter().all(|path| shelf.is_own(path)));
        assert_eq!(fs::read(&paths[1]).unwrap(), b"two");
        assert_eq!(paths[1].file_name().unwrap(), "Image 2.png");

        shelf.remove(first).unwrap();
        shelf.sweep(Duration::from_secs(600)).unwrap();
        assert!(paths[0].exists(), "somebody may still be reading it");
        shelf.sweep(Duration::ZERO).unwrap();
        assert!(!paths[0].exists());
        assert!(paths[1].exists());
        assert!(!shelf.is_own(&dir.path().join(FILE)));
    }

    #[test]
    fn a_picture_that_was_handed_over_stays_for_a_while() {
        let dir = TempDir::new();
        let mut shelf = Shelf::open(dir.path()).unwrap();
        let [taken, thrown, kept] =
            ["taken", "thrown", "kept"].map(|name| shelf.add_picture(b"png", name).unwrap());
        let [taken_at, thrown_at, kept_at] =
            [taken, thrown, kept].map(|id| shelf.own_file(id).unwrap().to_owned());
        // It was put there long ago.
        let old = SystemTime::now() - Duration::from_secs(3600);
        fs::File::options().write(true).open(&taken_at).unwrap().set_modified(old).unwrap();
        shelf.hand_over(taken).unwrap();
        shelf.remove(taken).unwrap();
        shelf.discard(thrown).unwrap();
        shelf.sweep(Duration::from_secs(600)).unwrap();
        assert!(taken_at.exists(), "somebody may still be reading it");
        assert!(!thrown_at.exists());
        shelf.clear().unwrap();
        assert!(taken_at.exists());
        assert!(!kept_at.exists());
    }

    #[test]
    fn a_shelf_that_cannot_be_read_is_kept_aside() {
        let dir = TempDir::new();
        let [file, aside] = [FILE, FILE_ASIDE].map(|name| dir.path().join(name));
        for damaged in ["something else", "nimbtray-shelf 3\nanything"] {
            let mut shelf = Shelf::open_anew(dir.path()).unwrap();
            shelf.add_picture(b"png", "Image").unwrap();
            fs::write(&file, damaged).unwrap();
            let mut shelf = Shelf::open_anew(dir.path()).unwrap();
            assert!(shelf.entries().is_empty());
            assert_eq!(fs::read_to_string(&aside).unwrap(), damaged);
            assert!(dir.path().join(PICTURES_ASIDE).join("Image.png").exists());
            shelf.add(text("a")).unwrap();
            assert!(items(&Shelf::open_anew(dir.path()).unwrap()) == [text("a")]);
        }
        Shelf::open_anew(dir.path()).unwrap().clear().unwrap();
        assert!(!aside.exists());
        assert!(!dir.path().join(PICTURES_ASIDE).exists());
    }

    #[test]
    fn files_are_referenced_and_never_touched() {
        let dir = TempDir::new();
        let file = dir.path().join("report.txt");
        fs::write(&file, b"data").unwrap();
        let mut shelf = Shelf::open(dir.path()).unwrap();
        let id = shelf.add(Item::File(file.clone())).unwrap();
        let link = shelf.add(Item::Link("https://example.com".into())).unwrap();
        assert!(shelf.entries().iter().all(|entry| !entry.is_missing()));

        let moved = dir.path().join("moved.txt");
        fs::rename(&file, &moved).unwrap();
        let missing: Vec<_> =
            shelf.entries().iter().filter(|e| e.is_missing()).map(|e| e.id).collect();
        assert_eq!(missing, [id]);

        fs::rename(&moved, &file).unwrap();
        shelf.remove(id).unwrap();
        shelf.remove(link).unwrap();
        shelf.clear().unwrap();
        assert_eq!(fs::read(&file).unwrap(), b"data");
    }

    #[test]
    fn order_and_repeats() {
        let dir = TempDir::new();
        let mut shelf = Shelf::open(dir.path()).unwrap();
        let a = shelf.add(text("a")).unwrap();
        let b = shelf.add(text("b")).unwrap();
        let c = shelf.add(text("c")).unwrap();
        assert_eq!(shelf.add(text("a")).unwrap(), a);
        shelf.move_to(a, 99).unwrap();
        shelf.move_to(c, 0).unwrap();
        assert!(items(&shelf) == [text("c"), text("b"), text("a")]);
        shelf.remove(b).unwrap();
        assert!(matches!(shelf.remove(b), Err(Error::NotFound)));
        let d = shelf.add(text("d")).unwrap();
        shelf.remove(d).unwrap();
        assert!(shelf.add(text("e")).unwrap() > d);
        shelf.remove(shelf.entries()[2].id).unwrap();
        assert!(items(&Shelf::open(dir.path()).unwrap()) == [text("c"), text("a")]);
    }

    #[test]
    fn old_items_are_forgotten() {
        const DAY: Duration = Duration::from_secs(24 * 60 * 60);
        let dir = TempDir::new();
        let ago = |days: u32| {
            let at = SystemTime::now() - days * DAY - Duration::from_secs(60);
            at.duration_since(UNIX_EPOCH).unwrap().as_millis()
        };
        let lines = format!("1\t{}\ttext\told\n2\t{}\ttext\tnew\n", ago(7), ago(6));
        let path = dir.path().join(FILE);
        // As the first version wrote it, without names.
        fs::write(&path, format!("{HEADER}1\n{lines}")).unwrap();
        let mut shelf = Shelf::open(dir.path()).unwrap();
        shelf.add(text("future")).unwrap();
        shelf.forget(8 * DAY).unwrap();
        assert_eq!(shelf.entries().len(), 3);
        shelf.forget(7 * DAY).unwrap();
        assert!(items(&shelf) == [text("new"), text("future")]);
        assert!(items(&Shelf::open(dir.path()).unwrap()) == items(&shelf));
    }

    #[test]
    fn unusable_items_are_refused() {
        let dir = TempDir::new();
        let mut shelf = Shelf::open(dir.path()).unwrap();
        assert!(matches!(shelf.add(text("")), Err(Error::Empty)));
        assert!(matches!(shelf.add(Item::File("a.txt".into())), Err(Error::InvalidPath)));
        let huge = text(&"x".repeat(MAX_ITEM_BYTES as usize + 1));
        assert!(matches!(shelf.add(huge), Err(Error::TooLarge { .. })));
        assert!(shelf.entries().is_empty());
    }

    #[test]
    fn damaged_or_newer_files_are_left_alone() {
        let dir = TempDir::new();
        let path = dir.path().join(FILE);
        for (contents, newer) in [
            ("nimbtray-shelf 3\nanything", true),
            ("something else", false),
            ("", false),
            ("nimbtray-shelf 1\n1\t0\ttext", false),
            ("nimbtray-shelf 1\n1\t0\ttext\tbad \\escape", false),
            ("nimbtray-shelf 2\n1\t0\ttext\tno name", false),
        ] {
            fs::write(&path, contents).unwrap();
            match Shelf::open(dir.path()) {
                Err(Error::NewerVersion { found: 3, .. }) => assert!(newer),
                Err(Error::Corrupt) => assert!(!newer),
                _ => panic!("opened a file it should refuse"),
            }
            assert_eq!(fs::read_to_string(&path).unwrap(), contents);
        }
    }

    #[test]
    fn failed_save_changes_nothing() {
        let dir = TempDir::new();
        let data = dir.path().join("data");
        let mut shelf = Shelf::open(&data).unwrap();
        shelf.add(text("a")).unwrap();
        fs::remove_dir_all(&data).unwrap();
        assert!(shelf.add(text("b")).is_err());
        assert!(items(&shelf) == [text("a")]);
    }

    #[test]
    fn debug_output_shows_no_contents() {
        let entry =
            ShelfEntry { id: ItemId(1), item: text("secret"), name: None, added_at: UNIX_EPOCH };
        assert!(!format!("{entry:?}").contains("secret"));
    }
}
