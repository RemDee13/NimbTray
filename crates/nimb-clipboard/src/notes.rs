//! Named notes, one file each in the `notes` folder.
//!
//! The first line of a file is the name and the rest is the text, so the notes stay readable
//! without the app. A file that another program has saved in another encoding is read as well as
//! possible, and a copy of it stays beside the note before the first change.
//!
//! Autosave has no timer of its own. Pass every change to [`NoteStore::edit`], sleep for
//! [`NoteStore::next_save_in`] and call [`NoteStore::save_due`]. Dropping the store saves what
//! is left.

use crate::{Error, Result, files};
use std::{
    borrow::Cow,
    collections::BTreeMap,
    fmt,
    fs::{self, File},
    io::{self, BufRead, BufReader, Read},
    path::{Path, PathBuf},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

const FOLDER: &str = "notes";
const EXTENSION: &str = "txt";
/// Added to the name of a file whose contents were not understood completely.
const ORIGINAL: &str = "original";
/// As much of a first line as is looked at.
const MAX_NAME_BYTES: u64 = 4 * 1024;
const MAX_NAME_CHARS: usize = 200;
/// Saves this long after the last change.
const QUIET: Duration = Duration::from_secs(1);
/// Saves at least this often during steady typing.
const LONGEST: Duration = Duration::from_secs(5);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct NoteId(u64);

#[derive(Clone, PartialEq, Eq)]
pub struct Note {
    pub name: String,
    pub text: String,
}

#[derive(Clone, PartialEq, Eq)]
pub struct NoteInfo {
    pub id: NoteId,
    pub name: String,
    pub modified: SystemTime,
}

pub struct NoteStore {
    folder: PathBuf,
    unsaved: BTreeMap<NoteId, Unsaved>,
}

struct Unsaved {
    note: Note,
    due: Instant,
    latest: Instant,
}

impl NoteStore {
    pub fn open(data_dir: &Path) -> Result<Self> {
        let folder = data_dir.join(FOLDER);
        files::create_private_dir(&folder)?;
        for file in fs::read_dir(&folder)? {
            let path = file?.path();
            if files::is_temp(&path) {
                files::remove_if_exists(&path)?;
            }
        }
        Ok(Self { folder, unsaved: BTreeMap::new() })
    }

    /// Where the files are.
    pub fn folder(&self) -> &Path {
        &self.folder
    }

    /// All notes in one text, last changed first, with what is not saved yet.
    pub fn export(&self) -> Result<String> {
        let mut out = String::new();
        for info in self.list()? {
            let note = self.read(info.id)?;
            let line = "=".repeat(note.name.chars().count());
            let text = note.text.trim_end();
            out.push_str(&format!("{}\n{line}\n\n{text}\n\n\n", note.name));
        }
        out.truncate(out.trim_end().len());
        out.push('\n');
        Ok(out)
    }

    /// All notes, last changed first. Reads only the names.
    pub fn list(&self) -> Result<Vec<NoteInfo>> {
        let mut notes = Vec::new();
        for file in fs::read_dir(&self.folder)? {
            let file = file?;
            let Some(id) = id_of(&file.path()) else { continue };
            // One file that cannot be read must not hide the others.
            let Ok(modified) = file.metadata().and_then(|data| data.modified()) else { continue };
            let Ok(name) = read_name(&file.path()) else { continue };
            notes.push(NoteInfo { id, name, modified });
        }
        notes.sort_by_key(|note| std::cmp::Reverse((note.modified, note.id)));
        Ok(notes)
    }

    /// Creates an empty note. Names may repeat.
    pub fn create(&mut self, name: &str) -> Result<NoteId> {
        // Based on the clock, so the number of a deleted note is not given out again.
        let millis =
            SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |time| time.as_millis());
        let mut id = NoteId(u64::try_from(millis).unwrap_or(0));
        for file in fs::read_dir(&self.folder)? {
            if let Some(existing) = id_of(&file?.path()) {
                id = id.max(NoteId(existing.0.saturating_add(1)));
            }
        }
        self.write(id, &Note { name: clean_name(name), text: String::new() })?;
        Ok(id)
    }

    /// The note with its latest changes, saved or not.
    pub fn read(&self, id: NoteId) -> Result<Note> {
        if let Some(unsaved) = self.unsaved.get(&id) {
            return Ok(unsaved.note.clone());
        }
        let contents = self.contents(id)?;
        let (contents, _) = decode(&contents);
        let (name, text) = contents.split_once('\n').unwrap_or((&contents, ""));
        Ok(Note { name: clean_name(name), text: text.into() })
    }

    fn contents(&self, id: NoteId) -> Result<Vec<u8>> {
        let mut contents = Vec::new();
        self.open_file(id)?.read_to_end(&mut contents)?;
        Ok(contents)
    }

    /// Keeps a copy of a file that would lose something once the note is written.
    fn keep_original(&self, id: NoteId) -> Result<()> {
        let contents = self.contents(id)?;
        let copy = self.path(id).with_added_extension(ORIGINAL);
        if decode(&contents).1 || copy.exists() {
            return Ok(());
        }
        Ok(files::write_atomic(&copy, &contents)?)
    }

    /// Replaces the text in memory and schedules a save.
    pub fn edit(&mut self, id: NoteId, text: impl Into<String>) -> Result<()> {
        self.edit_at(id, text.into(), Instant::now())
    }

    fn edit_at(&mut self, id: NoteId, text: String, now: Instant) -> Result<()> {
        if let Some(unsaved) = self.unsaved.get_mut(&id) {
            unsaved.note.text = text;
            unsaved.due = (now + QUIET).min(unsaved.latest);
            return Ok(());
        }
        let mut note = self.read(id)?;
        if note.text != text {
            self.keep_original(id)?;
            note.text = text;
            self.unsaved.insert(id, Unsaved { note, due: now + QUIET, latest: now + LONGEST });
        }
        Ok(())
    }

    /// Time until [`Self::save_due`] has something to do. `None` while everything is saved.
    pub fn next_save_in(&self) -> Option<Duration> {
        self.next_save_after(Instant::now())
    }

    fn next_save_after(&self, now: Instant) -> Option<Duration> {
        let due = self.unsaved.values().map(|unsaved| unsaved.due).min()?;
        Some(due.saturating_duration_since(now))
    }

    /// Saves the notes whose time has come.
    pub fn save_due(&mut self) -> Result<()> {
        self.save_until(Some(Instant::now()))
    }

    /// Saves everything now, for example when the panel closes.
    pub fn flush(&mut self) -> Result<()> {
        self.save_until(None)
    }

    /// A note that cannot be written stays in memory and is tried again after a pause.
    fn save_until(&mut self, now: Option<Instant>) -> Result<()> {
        let is_due = |unsaved: &Unsaved| now.is_none_or(|now| unsaved.due <= now);
        let ids: Vec<_> =
            self.unsaved.iter().filter(|(_, u)| is_due(u)).map(|(id, _)| *id).collect();
        let mut result = Ok(());
        for id in ids {
            let Some(mut unsaved) = self.unsaved.remove(&id) else { continue };
            if let Err(error) = self.write(id, &unsaved.note) {
                unsaved.latest = Instant::now() + LONGEST;
                unsaved.due = unsaved.latest;
                self.unsaved.insert(id, unsaved);
                result = Err(error);
            }
        }
        result
    }

    /// Changes the name and saves the note at once.
    pub fn rename(&mut self, id: NoteId, name: &str) -> Result<()> {
        let mut note = self.read(id)?;
        if !self.unsaved.contains_key(&id) {
            self.keep_original(id)?;
        }
        note.name = clean_name(name);
        self.write(id, &note)?;
        self.unsaved.remove(&id);
        Ok(())
    }

    /// Deletes the note for good.
    pub fn delete(&mut self, id: NoteId) -> Result<()> {
        files::remove_if_exists(&self.path(id).with_added_extension(ORIGINAL))?;
        match fs::remove_file(self.path(id)) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                self.unsaved.remove(&id).map(|_| ()).ok_or(Error::NotFound)
            }
            Err(error) => Err(error.into()),
            Ok(()) => {
                self.unsaved.remove(&id);
                Ok(())
            }
        }
    }

    fn write(&self, id: NoteId, note: &Note) -> Result<()> {
        let contents = format!("{}\n{}", note.name, note.text);
        Ok(files::write_atomic(&self.path(id), contents.as_bytes())?)
    }

    fn open_file(&self, id: NoteId) -> Result<File> {
        File::open(self.path(id)).map_err(|error| match error.kind() {
            io::ErrorKind::NotFound => Error::NotFound,
            _ => error.into(),
        })
    }

    fn path(&self, id: NoteId) -> PathBuf {
        self.folder.join(format!("{}.{EXTENSION}", id.0))
    }
}

impl Drop for NoteStore {
    fn drop(&mut self) {
        // Nobody is left to tell about an error here. Call `flush` first to see it.
        let _ = self.flush();
    }
}

fn id_of(path: &Path) -> Option<NoteId> {
    let name = path.file_name()?.to_str()?;
    name.strip_suffix(EXTENSION)?.strip_suffix('.')?.parse().ok().map(NoteId)
}

fn read_name(path: &Path) -> Result<String> {
    let mut line = Vec::new();
    BufReader::new(File::open(path)?.take(MAX_NAME_BYTES)).read_until(b'\n', &mut line)?;
    if line.starts_with(&[0xff, 0xfe]) {
        // The line feed has a second half.
        line.push(0);
    }
    Ok(clean_name(&decode(&line).0))
}

/// The text, and whether every byte of it was understood. Editors that do not write UTF-8 usually
/// write UTF-16 with a mark at the beginning.
fn decode(bytes: &[u8]) -> (Cow<'_, str>, bool) {
    let wide = |unit: fn([u8; 2]) -> u16| {
        let units = bytes[2..].as_chunks().0.iter().map(|pair| unit(*pair));
        let exact = char::decode_utf16(units.clone()).all(|character| character.is_ok());
        let text: String =
            char::decode_utf16(units).map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER)).collect();
        (Cow::from(text), exact && bytes.len() % 2 == 0)
    };
    match bytes {
        [0xff, 0xfe, ..] => wide(u16::from_le_bytes),
        [0xfe, 0xff, ..] => wide(u16::from_be_bytes),
        _ => {
            let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
            let text = String::from_utf8_lossy(bytes);
            let exact = matches!(text, Cow::Borrowed(_));
            (text, exact)
        }
    }
}

/// The name takes one line of the file, so it cannot contain line breaks.
fn clean_name(name: &str) -> String {
    let single_line = name.replace(|c: char| c.is_control(), " ");
    single_line.trim().chars().take(MAX_NAME_CHARS).collect()
}

impl fmt::Debug for Note {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Note({} bytes)", self.text.len())
    }
}

impl fmt::Debug for NoteInfo {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "NoteInfo({:?})", self.id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::TempDir;

    fn text_on_disk(dir: &TempDir, id: NoteId) -> String {
        NoteStore::open(dir.path()).unwrap().read(id).unwrap().text
    }

    #[test]
    fn notes_survive_reopening() {
        let dir = TempDir::new();
        let mut store = NoteStore::open(dir.path()).unwrap();
        let first = store.create("Покупки\nна неделю").unwrap();
        let second = store.create("").unwrap();
        assert_ne!(first, second);
        // The times of files go on in steps of some milliseconds on Linux.
        std::thread::sleep(std::time::Duration::from_millis(20));
        store.edit(first, "milk\r\n\nbread\n").unwrap();
        drop(store);

        let store = NoteStore::open(dir.path()).unwrap();
        let note = Note {
            name: "Покупки на неделю".into(), text: "milk\r\n\nbread\n".into()
        };
        assert!(store.read(first).unwrap() == note);
        assert!(store.read(second).unwrap() == Note { name: "".into(), text: "".into() });
        let names: Vec<_> = store.list().unwrap().into_iter().map(|info| info.name).collect();
        assert_eq!(names, ["Покупки на неделю", ""]);
    }

    #[test]
    fn all_notes_go_into_one_text() {
        let dir = TempDir::new();
        let mut store = NoteStore::open(dir.path()).unwrap();
        assert_eq!(store.export().unwrap(), "\n");
        let old = store.create("Список").unwrap();
        store.edit(old, "milk\n\nbread\n\n").unwrap();
        store.flush().unwrap();
        let past = SystemTime::now() - Duration::from_secs(60);
        File::options().write(true).open(store.path(old)).unwrap().set_modified(past).unwrap();
        let new = store.create("New").unwrap();
        store.edit(new, "not saved yet").unwrap();
        let expected = "New\n===\n\nnot saved yet\n\n\nСписок\n======\n\nmilk\n\nbread\n";
        assert_eq!(store.export().unwrap(), expected);
    }

    #[test]
    fn autosave_waits_for_a_pause_but_not_forever() {
        let dir = TempDir::new();
        let mut store = NoteStore::open(dir.path()).unwrap();
        let id = store.create("a").unwrap();
        assert_eq!(store.next_save_in(), None);

        let start = Instant::now();
        let at = |millis| start + Duration::from_millis(millis);
        store.edit_at(id, "1".into(), start).unwrap();
        assert_eq!(store.next_save_after(start), Some(QUIET));
        store.save_until(Some(at(500))).unwrap();
        assert_eq!(text_on_disk(&dir, id), "");
        assert_eq!(store.read(id).unwrap().text, "1");

        // Each change moves the save, up to five seconds after the first one.
        for step in 1..=9 {
            store.edit_at(id, step.to_string(), at(step * 500)).unwrap();
        }
        assert_eq!(store.next_save_after(at(4500)), Some(Duration::from_millis(500)));
        store.save_until(Some(at(5000))).unwrap();
        assert_eq!(text_on_disk(&dir, id), "9");
        assert_eq!(store.next_save_in(), None);
    }

    #[test]
    fn unchanged_text_is_not_saved_again() {
        let dir = TempDir::new();
        let mut store = NoteStore::open(dir.path()).unwrap();
        let id = store.create("a").unwrap();
        store.edit(id, "").unwrap();
        assert_eq!(store.next_save_in(), None);
    }

    #[test]
    fn renaming_keeps_unsaved_text() {
        let dir = TempDir::new();
        let mut store = NoteStore::open(dir.path()).unwrap();
        let id = store.create("a").unwrap();
        store.edit(id, "text").unwrap();
        store.rename(id, " b ").unwrap();
        assert!(store.read(id).unwrap() == Note { name: "b".into(), text: "text".into() });
        assert_eq!(text_on_disk(&dir, id), "text");
        assert_eq!(store.next_save_in(), None);
    }

    #[test]
    fn deleted_note_does_not_come_back() {
        let dir = TempDir::new();
        let mut store = NoteStore::open(dir.path()).unwrap();
        let id = store.create("a").unwrap();
        store.edit(id, "text").unwrap();
        store.delete(id).unwrap();
        store.flush().unwrap();
        assert!(store.list().unwrap().is_empty());
        assert!(matches!(store.edit(id, "more"), Err(Error::NotFound)));
        assert!(matches!(store.delete(id), Err(Error::NotFound)));
    }

    #[test]
    fn failed_save_keeps_the_text_in_memory() {
        let dir = TempDir::new();
        let mut store = NoteStore::open(dir.path()).unwrap();
        let id = store.create("a").unwrap();
        store.edit(id, "text").unwrap();
        fs::remove_dir_all(dir.path().join(FOLDER)).unwrap();
        assert!(store.flush().is_err());
        assert_eq!(store.read(id).unwrap().text, "text");
        assert!(store.next_save_in().unwrap() > QUIET);

        files::create_private_dir(&dir.path().join(FOLDER)).unwrap();
        store.flush().unwrap();
        assert_eq!(text_on_disk(&dir, id), "text");
    }

    #[test]
    fn foreign_and_leftover_files_are_handled() {
        let dir = TempDir::new();
        let folder = dir.path().join(FOLDER);
        let mut store = NoteStore::open(dir.path()).unwrap();
        store.create("a").unwrap();
        fs::write(folder.join("readme.md"), b"x").unwrap();
        fs::write(folder.join("5.txt.tmp"), b"half").unwrap();
        let store = NoteStore::open(dir.path()).unwrap();
        assert_eq!(store.list().unwrap().len(), 1);
        assert!(!folder.join("5.txt.tmp").exists());
        assert!(folder.join("readme.md").exists());
    }

    #[test]
    fn a_file_of_another_editor_hides_nothing_and_loses_nothing() {
        let dir = TempDir::new();
        let folder = dir.path().join(FOLDER);
        let mut store = NoteStore::open(dir.path()).unwrap();
        store.create("mine").unwrap();
        let text = "Имя\r\nпервая\nвторая";
        let little: Vec<u8> =
            [0xfeff].into_iter().chain(text.encode_utf16()).flat_map(u16::to_le_bytes).collect();
        let big: Vec<u8> =
            [0xfeff].into_iter().chain(text.encode_utf16()).flat_map(u16::to_be_bytes).collect();
        // "Имя", a line break and "да" in Windows-1251.
        let old = b"\xc8\xec\xff\n\xe4\xe0";
        fs::write(folder.join("1.txt"), &little).unwrap();
        fs::write(folder.join("2.txt"), &big).unwrap();
        fs::write(folder.join("3.txt"), old).unwrap();
        fs::write(folder.join("4.txt"), "\u{feff}С меткой\nтекст").unwrap();
        fs::create_dir(folder.join("5.txt")).unwrap();

        let names: BTreeMap<_, _> =
            store.list().unwrap().into_iter().map(|note| (note.id.0, note.name)).collect();
        assert_eq!(names.len(), 5);
        assert_eq!((&*names[&1], &*names[&2], &*names[&4]), ("Имя", "Имя", "С меткой"));
        for id in [1, 2] {
            let note = store.read(NoteId(id)).unwrap();
            assert!(note == Note { name: "Имя".into(), text: "первая\nвторая".into() });
            store.edit(NoteId(id), "новое").unwrap();
            assert!(!folder.join(format!("{id}.txt.original")).exists(), "nothing was lost");
        }
        // The old letters cannot be read, so the file stays as it was beside the changed note.
        store.edit(NoteId(3), "more").unwrap();
        store.rename(NoteId(3), "renamed").unwrap();
        store.flush().unwrap();
        assert_eq!(fs::read(folder.join("3.txt.original")).unwrap(), old);
        assert_eq!(fs::read(folder.join("3.txt")).unwrap(), b"renamed\nmore");
        assert_eq!(store.list().unwrap().len(), 5);
        store.delete(NoteId(3)).unwrap();
        assert!(!folder.join("3.txt.original").exists());
    }

    #[test]
    fn debug_output_shows_no_contents() {
        let note = Note { name: "secret".into(), text: "secret".into() };
        assert!(!format!("{note:?}").contains("secret"));
    }
}
