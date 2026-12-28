//! What is on the pictures and videos of the user, as far as they were looked at. There are only
//! names of things and texts here, never a picture.

use std::{
    collections::HashMap,
    fs::{self, Metadata},
    io,
    path::{Path, PathBuf},
    time::UNIX_EPOCH,
};

use nimb_core::search::{
    files::Kind,
    fit::{Excerpt, Wanted, excerpt, plain},
    things::{Things, mentions},
    words::root,
};
use rusqlite::{Connection, OptionalExtension, params, params_from_iter};

use crate::{base, finder::is_away};

/// A file that has ended the process so often is left alone.
const MOST_TRIES: i64 = 2;
/// The base takes no question of any length, and a few words leave out nearly everything.
const MOST_ROOTS: usize = 16;
/// A text is as good as a thing that is this sure.
const SURE: u8 = 100;

/// When a thing or a text is there, in seconds from the beginning. A picture has only zeros.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Span {
    pub from: u32,
    pub to: u32,
}

/// What was seen on one picture or video.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Sight {
    /// By the name that the system has for it, and how sure it is, of a hundred.
    pub things: Vec<(String, Span, u8)>,
    pub texts: Vec<(String, Span)>,
    /// Of a video, in seconds.
    pub length: u32,
    /// Of a video, so many seconds of it. The rest comes another time.
    pub reached: u32,
}

/// A file to look at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Task {
    pub path: PathBuf,
    pub kind: Kind,
    /// The second to go on from.
    pub from: u32,
}

/// A picture or a video that shows what was typed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    pub path: PathBuf,
    pub kind: Kind,
    /// When it can be seen, in order. A picture has one of them.
    pub spans: Vec<Span>,
    pub length: u32,
    /// Of a hundred.
    pub sure: u8,
    /// The text on it, if that is what was typed.
    pub text: Option<Excerpt>,
}

/// How far the looking has come.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Progress {
    pub pictures: usize,
    pub videos: usize,
    pub seen_pictures: usize,
    pub seen_videos: usize,
}

impl Progress {
    pub fn is_done(&self) -> bool {
        self.seen_pictures >= self.pictures && self.seen_videos >= self.videos
    }
}

pub struct Seen(Connection);

/// A row of the base about a file.
struct Row {
    id: i64,
    mark: Mark,
    is_whole: bool,
    tries: i64,
    reached: u32,
}

/// By these the same file is known again.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Mark {
    modified: i64,
    size: i64,
}

impl Mark {
    fn of(data: &Metadata) -> Self {
        let since = data.modified().ok().and_then(|date| date.duration_since(UNIX_EPOCH).ok());
        let modified = since.and_then(|since| since.as_secs().try_into().ok()).unwrap_or(0);
        Self { modified, size: data.len().try_into().unwrap_or(i64::MAX) }
    }
}

/// The number of a file on its disk, which stays when it is moved. Zero where there is none.
fn node(data: &Metadata) -> i64 {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        data.ino().cast_signed()
    }
    #[cfg(not(unix))]
    {
        let _ = data;
        0
    }
}

impl Seen {
    pub fn open(path: &Path) -> io::Result<Self> {
        base::open(path).map(Self)
    }

    /// What is still to be looked at, the newest first and the videos after the pictures. Files
    /// that were only moved are known again, and with `whole` those that are gone are forgotten.
    pub fn plan(
        &mut self,
        files: impl IntoIterator<Item = (PathBuf, Kind)>,
        whole: bool,
    ) -> base::Result<(Vec<Task>, Progress)> {
        let mut rows = self.rows()?;
        let mut tasks = Vec::new();
        let mut progress = Progress::default();
        let mut strangers = Vec::new();
        for (path, kind) in files {
            let (count, seen) = match kind {
                Kind::Picture => (&mut progress.pictures, &mut progress.seen_pictures),
                Kind::Video => (&mut progress.videos, &mut progress.seen_videos),
                Kind::Other | Kind::Folder | Kind::Document => continue,
            };
            let Ok(data) = fs::metadata(&path) else { continue };
            // It would have to be loaded from the cloud.
            if crate::names::is_far(&data) || !can_be_seen(&path, kind) {
                continue;
            }
            *count += 1;
            let mark = Mark::of(&data);
            let row = path.to_str().and_then(|path| rows.remove(path));
            let known = row.as_ref().filter(|row| row.mark == mark);
            if known.is_some_and(|row| row.is_whole || row.tries >= MOST_TRIES) {
                *seen += 1;
                continue;
            }
            let from = known.map_or(0, |row| row.reached);
            let task = Task { path, kind, from };
            if row.is_none() {
                strangers.push((tasks.len(), node(&data), mark));
            }
            tasks.push((mark.modified, task));
        }
        let mut known_again = Vec::new();
        for (index, node, mark) in strangers {
            let Some((old, row)) = self.moved(node, mark, &rows)? else { continue };
            rows.remove(&old);
            let task = &mut tasks[index].1;
            let path = task.path.to_string_lossy();
            self.0.execute("UPDATE seen SET path = ?1 WHERE id = ?2", params![path, row.id])?;
            task.from = row.reached;
            if row.is_whole || row.tries >= MOST_TRIES {
                known_again.push(index);
                match task.kind {
                    Kind::Video => progress.seen_videos += 1,
                    _ => progress.seen_pictures += 1,
                }
            }
        }
        if whole {
            let gone = rows.iter().filter(|(path, _)| !is_away(Path::new(path)));
            self.forget(gone.map(|(_, row)| row.id))?;
        }
        let tasks = tasks.into_iter().enumerate();
        let mut tasks: Vec<_> = tasks
            .filter(|(index, _)| known_again.binary_search(index).is_err())
            .map(|(_, task)| task)
            .collect();
        tasks.sort_by_key(|(modified, task)| (task.kind == Kind::Video, -modified));
        Ok((tasks.into_iter().map(|(_, task)| task).collect(), progress))
    }

    fn rows(&self) -> base::Result<HashMap<String, Row>> {
        let mut statement =
            self.0.prepare("SELECT path, id, modified, size, whole, tries, reached FROM seen")?;
        let rows = statement.query_map([], |row| {
            let mark = Mark { modified: row.get(2)?, size: row.get(3)? };
            let (is_whole, tries, reached) = (row.get(4)?, row.get(5)?, row.get(6)?);
            Ok((row.get(0)?, Row { id: row.get(1)?, mark, is_whole, tries, reached }))
        })?;
        rows.collect()
    }

    /// The row of a file that had another name before.
    fn moved(
        &self,
        node: i64,
        mark: Mark,
        rows: &HashMap<String, Row>,
    ) -> base::Result<Option<(String, Row)>> {
        if node == 0 {
            return Ok(None);
        }
        let mut statement = self
            .0
            .prepare("SELECT path FROM seen WHERE node = ?1 AND modified = ?2 AND size = ?3")?;
        let paths =
            statement.query_map(params![node, mark.modified, mark.size], |row| row.get(0))?;
        for path in paths {
            let path: String = path?;
            // A copy that is still there keeps its row.
            if let Some(row) = rows.get(&path).filter(|_| !Path::new(&path).exists()) {
                let row = Row { mark, ..*row };
                return Ok(Some((path, row)));
            }
        }
        Ok(None)
    }

    fn forget(&mut self, files: impl Iterator<Item = i64>) -> base::Result<()> {
        let transaction = self.0.transaction()?;
        for id in files {
            clear(&transaction, id)?;
            transaction.execute("DELETE FROM seen WHERE id = ?1", [id])?;
        }
        transaction.commit()?;
        self.0.execute_batch("PRAGMA incremental_vacuum;")
    }

    /// Remembers that somebody looks at it now, because a broken file can end the whole process.
    pub fn begin(&self, task: &Task) -> base::Result<()> {
        let Ok(data) = fs::metadata(&task.path) else { return Ok(()) };
        let mark = Mark::of(&data);
        let path = task.path.to_string_lossy();
        if task.from == 0 {
            // It is another file now.
            let old = self.id(&path)?;
            old.map_or(Ok(()), |id| clear(&self.0, id))?;
        }
        self.0.execute(
            "INSERT INTO seen (path, node, modified, size, kind, length, reached, whole, tries)
             VALUES (?1, ?2, ?3, ?4, ?5, 0, ?6, 0, 1)
             ON CONFLICT (path) DO UPDATE SET
                 tries = CASE WHEN modified = ?3 AND size = ?4 THEN tries + 1 ELSE 1 END,
                 node = ?2, modified = ?3, size = ?4, kind = ?5, reached = ?6, whole = 0",
            params![path, node(&data), mark.modified, mark.size, task.kind as u8, task.from],
        )?;
        Ok(())
    }

    /// The process has to end, and what it looks at is not to blame. It counts for a file that has
    /// ended a process before.
    pub fn pardon(&self) -> base::Result<()> {
        let sql = "UPDATE seen SET tries = 0 WHERE whole = 0 AND tries = 1";
        self.0.execute(sql, []).map(drop)
    }

    fn id(&self, path: &str) -> base::Result<Option<i64>> {
        let sql = "SELECT id FROM seen WHERE path = ?1";
        self.0.query_row(sql, [path], |row| row.get(0)).optional()
    }

    /// Keeps what was seen. `None` if nobody can look at this file.
    pub fn finish(&mut self, task: &Task, sight: Option<&Sight>) -> base::Result<()> {
        let path = task.path.to_string_lossy();
        let Some(id) = self.id(&path)? else { return Ok(()) };
        let transaction = self.0.transaction()?;
        let nothing = Sight::default();
        let sight = sight.unwrap_or(&nothing);
        for (name, span, sure) in &sight.things {
            transaction.execute("INSERT OR IGNORE INTO names (name) VALUES (?1)", [name])?;
            transaction.execute(
                "INSERT OR REPLACE INTO things (thing, file, begins, ends, sure)
                 SELECT id, ?2, ?3, ?4, ?5 FROM names WHERE name = ?1",
                params![name, id, span.from, span.to, sure],
            )?;
        }
        for (text, span) in &sight.texts {
            transaction.execute(
                "INSERT OR REPLACE INTO texts (file, begins, ends, text, plain)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![id, span.from, span.to, text, plain(text)],
            )?;
        }
        transaction.execute(
            "UPDATE seen SET whole = ?2, tries = 0, length = ?3, reached = ?4 WHERE id = ?1",
            params![id, sight.reached >= sight.length, sight.length, sight.reached],
        )?;
        transaction.commit()
    }

    /// The best ones first, and the most sure ones before the others.
    pub fn find(&self, things: &Things, wanted: &Wanted) -> base::Result<Vec<Found>> {
        let mut files: HashMap<i64, (Vec<Span>, u8, Option<Excerpt>)> = HashMap::new();
        let mut together: Option<HashMap<i64, Vec<(Span, u8)>>> = None;
        for names in things.find(wanted) {
            let shown = self.showing(&names)?;
            together = Some(match together {
                None => shown,
                Some(before) => both(&before, &shown),
            });
        }
        for (file, spans) in together.into_iter().flatten() {
            let sure = spans.iter().map(|(_, sure)| *sure).max().unwrap_or(0);
            files.insert(file, (spans.into_iter().map(|(span, _)| span).collect(), sure, None));
        }
        // The base leaves out most of them, and only the others are looked at closely.
        let roots: Vec<_> = wanted.words().iter().take(MOST_ROOTS).map(|word| root(word)).collect();
        let has_all = vec!["instr(plain, ?)"; roots.len()].join(" AND ");
        let sql = format!("SELECT file, begins, ends, text FROM texts WHERE {has_all}");
        let mut statement = self.0.prepare(&sql)?;
        let mut rows = statement.query(params_from_iter(roots))?;
        while let Some(row) = rows.next()? {
            let text = row.get_ref(3)?.as_str()?;
            let Some(found) = says(text, wanted) else { continue };
            let span = Span { from: row.get(1)?, to: row.get(2)? };
            let (spans, sure, excerpt) = files.entry(row.get(0)?).or_default();
            spans.push(span);
            *sure = SURE;
            excerpt.get_or_insert(found);
        }
        let mut found = Vec::new();
        let mut statement = self.0.prepare("SELECT path, kind, length FROM seen WHERE id = ?1")?;
        for (file, (spans, sure, text)) in files {
            let about = statement.query_row([file], |row| {
                let (path, kind): (String, u8) = (row.get(0)?, row.get(1)?);
                Ok((PathBuf::from(path), Kind::from_number(kind), row.get(2)?))
            });
            let (path, kind, length) = about?;
            found.push(Found { path, kind, spans: joined(spans), length, sure, text });
        }
        found.sort_by(|one, other| other.sure.cmp(&one.sure).then(one.path.cmp(&other.path)));
        Ok(found)
    }

    fn showing(&self, names: &[&str]) -> base::Result<HashMap<i64, Vec<(Span, u8)>>> {
        let mut statement = self.0.prepare(
            "SELECT file, begins, ends, sure FROM things
             WHERE thing = (SELECT id FROM names WHERE name = ?1) AND sure > 0",
        )?;
        let mut files: HashMap<i64, Vec<(Span, u8)>> = HashMap::new();
        for name in names {
            let mut rows = statement.query([name])?;
            while let Some(row) = rows.next()? {
                let span = Span { from: row.get(1)?, to: row.get(2)? };
                files.entry(row.get(0)?).or_default().push((span, row.get(3)?));
            }
        }
        Ok(files)
    }

    /// The user says that this is something else.
    pub fn is_wrong(&self, path: &Path, things: &Things, wanted: &Wanted) -> base::Result<()> {
        let Some(file) = self.id(&path.to_string_lossy())? else { return Ok(()) };
        for name in things.find(wanted).into_iter().flatten() {
            self.0.execute(
                "UPDATE things SET sure = 0
                 WHERE file = ?1 AND thing = (SELECT id FROM names WHERE name = ?2)",
                params![file, name],
            )?;
        }
        Ok(())
    }

    /// Forgets every picture and video, and gives the room back to the disk.
    pub fn erase(&self) -> base::Result<()> {
        self.0.execute_batch(
            "BEGIN;
             DELETE FROM things; DELETE FROM texts; DELETE FROM seen; DELETE FROM names;
             COMMIT;
             PRAGMA incremental_vacuum;
             PRAGMA wal_checkpoint(TRUNCATE);",
        )
    }

    /// In bytes, without the room that is free inside of it.
    pub fn size(&self) -> base::Result<u64> {
        let number = |name: &str| self.0.pragma_query_value(None, name, |row| row.get::<_, i64>(0));
        let pages = number("page_count")? - number("freelist_count")?;
        Ok((pages * number("page_size")?).try_into().unwrap_or(0))
    }
}

fn clear(base: &Connection, file: i64) -> base::Result<()> {
    base.execute("DELETE FROM things WHERE file = ?1", [file])?;
    base.execute("DELETE FROM texts WHERE file = ?1", [file])?;
    Ok(())
}

/// Whether the system can open it at all. The others are found only by their names.
fn can_be_seen(path: &Path, kind: Kind) -> bool {
    let end = path.extension().and_then(|end| end.to_str()).unwrap_or_default().to_lowercase();
    match kind {
        Kind::Picture => !matches!(end.as_str(), "svg" | "ico"),
        Kind::Video => !matches!(end.as_str(), "mkv" | "webm" | "wmv" | "flv"),
        Kind::Other | Kind::Folder | Kind::Document => false,
    }
}

/// The words as they were typed, or in another form.
fn says(text: &str, wanted: &Wanted) -> Option<Excerpt> {
    let found = excerpt(text, wanted);
    let has_all = || wanted.fit(text).is_some() || mentions(text, wanted);
    match found {
        Some(found) => has_all().then_some(found),
        // One letter stands nearly everywhere.
        None if wanted.text().chars().nth(1).is_none() => None,
        None => mentions(text, wanted).then(|| Excerpt {
            before: String::new(),
            found: String::new(),
            after: text.split_whitespace().take(20).collect::<Vec<_>>().join(" "),
        }),
    }
}

/// Where one thing is there while the other one is too.
fn both(
    one: &HashMap<i64, Vec<(Span, u8)>>,
    other: &HashMap<i64, Vec<(Span, u8)>>,
) -> HashMap<i64, Vec<(Span, u8)>> {
    let mut files = HashMap::new();
    for (file, spans) in one {
        let Some(others) = other.get(file) else { continue };
        let mut shared = Vec::new();
        for (span, sure) in spans {
            for (second, second_sure) in others {
                let (from, to) = (span.from.max(second.from), span.to.min(second.to));
                if from <= to {
                    shared.push((Span { from, to }, *sure.min(second_sure)));
                }
            }
        }
        if !shared.is_empty() {
            files.insert(*file, shared);
        }
    }
    files
}

/// In order, and what touches is one.
fn joined(mut spans: Vec<Span>) -> Vec<Span> {
    spans.sort_unstable();
    let mut joined: Vec<Span> = Vec::new();
    for span in spans {
        match joined.last_mut() {
            Some(last) if span.from <= last.to => last.to = last.to.max(span.to),
            _ => joined.push(span),
        }
    }
    joined
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::base::tests::Folder;

    const PICTURE: Span = Span { from: 0, to: 0 };

    fn thing(name: &str, from: u32, to: u32, sure: u8) -> (String, Span, u8) {
        (name.to_owned(), Span { from, to }, sure)
    }

    fn picture(things: &[(&str, u8)]) -> Sight {
        let things = things.iter().map(|(name, sure)| thing(name, 0, 0, *sure)).collect();
        Sight { things, ..Sight::default() }
    }

    struct Album {
        folder: Folder,
        seen: Seen,
        things: Things,
    }

    impl Album {
        fn new(name: &str) -> Self {
            let folder = Folder::new(name);
            let seen = Seen::open(&folder.0.join("base")).unwrap();
            Self { folder, seen, things: Things::default() }
        }

        fn files(&self) -> Vec<(PathBuf, Kind)> {
            let files = fs::read_dir(&self.folder.0).unwrap();
            let files = files.map(|entry| entry.unwrap().path());
            let kind = |path: &Path| Kind::of_file(path.file_name().unwrap().to_str().unwrap());
            files.map(|path| (path.clone(), kind(&path))).collect()
        }

        fn plan(&mut self) -> (Vec<Task>, Progress) {
            let files = self.files();
            self.seen.plan(files, true).unwrap()
        }

        fn look(&mut self, name: &str, sight: &Sight) {
            let (tasks, _) = self.plan();
            let task = tasks.iter().find(|task| task.path.ends_with(name)).unwrap();
            self.seen.begin(task).unwrap();
            self.seen.finish(task, Some(sight)).unwrap();
        }

        fn find(&self, text: &str) -> Vec<(String, Vec<Span>)> {
            let found = self.seen.find(&self.things, &Wanted::new(text).unwrap()).unwrap();
            let name = |found: &Found| found.path.file_name().unwrap().to_str().unwrap().to_owned();
            found.iter().map(|found| (name(found), found.spans.clone())).collect()
        }
    }

    #[test]
    fn a_picture_is_found_by_what_is_on_it() {
        let mut album = Album::new("album");
        for name in ["a.jpg", "b.png", "c.jpg", "notes.txt"] {
            album.folder.write(name, name);
        }
        let (tasks, progress) = album.plan();
        assert_eq!((tasks.len(), progress.pictures, progress.seen_pictures), (3, 3, 0));
        album.look("a.jpg", &picture(&[("pineapple", 40), ("fruit", 90)]));
        album.look("b.png", &picture(&[("pineapple", 95), ("table", 50)]));
        let text = ("Договор аренды от 14 марта".to_owned(), PICTURE);
        album.look("c.jpg", &Sight { texts: vec![text], ..Sight::default() });
        // The surest one comes first.
        assert_eq!(
            album.find("ананасы"),
            [("b.png".to_owned(), vec![PICTURE]), ("a.jpg".to_owned(), vec![PICTURE])]
        );
        assert_eq!(album.find("ананас на столе").len(), 1);
        assert_eq!(album.find("аренда").len(), 1, "another form of the word");
        assert_eq!(album.find("ДОГ").len(), 1, "the first letters are enough");
        assert!(album.find(&"договор аренды кошка ".repeat(2000)).is_empty(), "a whole page");
        assert_eq!(album.find("договор аренды")[0].0, "c.jpg");
        assert!(album.find("кошка").is_empty());
        let (tasks, progress) = album.plan();
        assert!(tasks.is_empty() && progress.is_done());

        let wrong = album.folder.0.join("b.png");
        let wanted = Wanted::new("ананас").unwrap();
        album.seen.is_wrong(&wrong, &album.things, &wanted).unwrap();
        assert_eq!(album.find("ананас")[0].0, "a.jpg");
        assert_eq!(album.find("стол")[0].0, "b.png", "only this thing was wrong");
        album.seen.erase().unwrap();
        assert!(album.find("ананас").is_empty());
        assert_eq!(album.plan().0.len(), 3);
    }

    #[test]
    fn a_video_tells_when() {
        let mut album = Album::new("film");
        album.folder.write("film.mov", "film");
        let things = vec![
            thing("pineapple", 34, 42, 80),
            thing("pineapple", 90, 94, 50),
            thing("market", 0, 60, 70),
            thing("table", 40, 91, 70),
        ];
        let sight = Sight { things, length: 100, reached: 60, ..Sight::default() };
        album.look("film.mov", &sight);
        let spans = |spans: &[(u32, u32)]| {
            spans.iter().map(|(from, to)| Span { from: *from, to: *to }).collect::<Vec<_>>()
        };
        assert_eq!(album.find("ананас")[0].1, spans(&[(34, 42), (90, 94)]));
        assert_eq!(album.find("ананас на столе")[0].1, spans(&[(40, 42), (90, 91)]));

        // It goes on where it was interrupted, and what was found stays.
        let (tasks, progress) = album.plan();
        assert_eq!((tasks[0].from, progress.is_done()), (60, false));
        let rest = Sight { length: 100, reached: 100, ..Sight::default() };
        album.look("film.mov", &rest);
        assert!(album.plan().0.is_empty());
        assert_eq!(album.find("ананас")[0].1.len(), 2);
    }

    #[test]
    fn a_file_is_known_again() {
        let mut album = Album::new("again");
        album.folder.write("a.jpg", "one");
        album.look("a.jpg", &picture(&[("cat", 90)]));
        let (old, new) = (album.folder.0.join("a.jpg"), album.folder.0.join("z.jpg"));
        fs::rename(&old, &new).unwrap();
        #[cfg(unix)]
        {
            let (tasks, progress) = album.plan();
            assert!(tasks.is_empty() && progress.is_done(), "{tasks:?}");
            assert_eq!(album.find("кошка")[0].0, "z.jpg");
        }
        // Another picture with the same name.
        album.folder.write("z.jpg", "something longer");
        assert_eq!(album.plan().0.len(), 1);
        album.look("z.jpg", &picture(&[("dog", 90)]));
        assert!(album.find("кошка").is_empty());
        assert_eq!(album.find("собака").len(), 1);
        fs::remove_file(&new).unwrap();
        album.plan();
        assert!(album.find("собака").is_empty());
    }

    #[test]
    fn a_file_is_not_to_blame_when_the_user_comes_back() {
        let mut album = Album::new("back");
        album.folder.write("large.jpg", "large");
        for _ in 0..2 * MOST_TRIES {
            let (tasks, _) = album.plan();
            album.seen.begin(&tasks[0]).unwrap();
            album.seen.pardon().unwrap();
        }
        assert_eq!(album.plan().0.len(), 1);
    }

    #[test]
    fn a_file_that_ends_everything_is_left_alone() {
        let mut album = Album::new("bad");
        album.folder.write("bad.jpg", "bad");
        for _ in 0..MOST_TRIES {
            let (tasks, _) = album.plan();
            // And here the process ends.
            album.seen.begin(&tasks[0]).unwrap();
        }
        let (tasks, progress) = album.plan();
        assert!(tasks.is_empty() && progress.is_done());
        // It gets another chance when somebody has changed it.
        album.folder.write("bad.jpg", "a good one now");
        assert_eq!(album.plan().0.len(), 1);
    }

    /// Run by hand: `cargo test --release -p nimb-search -- --ignored --nocapture quick`.
    #[test]
    #[ignore = "takes a while"]
    fn a_large_album_is_quick() {
        let album = Album::new("large");
        let base = &album.seen.0;
        base.execute_batch("BEGIN; INSERT INTO names VALUES (1, 'pineapple'), (2, 'cat');")
            .unwrap();
        for file in 0..10_000 {
            base.execute(
                "INSERT INTO seen (id, path, node, modified, size, kind, length, reached, whole, tries)
                 VALUES (?1, 'p' || ?1, ?1, 0, 0, 2, 0, 0, 1, 0)",
                [file],
            )
            .unwrap();
            let thing = if file % 50 == 0 { 1 } else { 2 };
            base.execute("INSERT INTO things VALUES (?1, ?2, 0, 0, 50)", [thing, file]).unwrap();
        }
        let text = "Lorem ipsum dolor sit amet, consectetur adipiscing elit, sed do. ".repeat(4);
        for second in 0..60_000 {
            let row = params![second % 10_000, second, text];
            base.execute("INSERT INTO texts VALUES (?1, ?2, ?2, ?3, lower(?3))", row).unwrap();
        }
        base.execute_batch("COMMIT;").unwrap();
        for wanted in ["ананас", "eiusmod", "dolor"] {
            let begun = std::time::Instant::now();
            let found = album.find(wanted).len();
            println!("{wanted}: {found} in {:?}", begun.elapsed());
        }
        println!("{} KB", album.seen.size().unwrap() / 1024);
    }
}
