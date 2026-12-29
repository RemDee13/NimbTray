//! What is on the pictures and videos of the user, as far as they were looked at. There are only
//! names of things, texts and numbers here, never a picture.

use std::{
    collections::{HashMap, HashSet},
    fs::{self, Metadata},
    io,
    path::{Path, PathBuf},
    time::UNIX_EPOCH,
};

use nimb_core::search::{
    alike::{self, Judge, Likeness, Numbers},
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
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Sight {
    /// By the name that the system has for it, and how sure it is, of a hundred.
    pub things: Vec<(String, Span, u8)>,
    pub texts: Vec<(String, Span)>,
    /// What the model says. `None` if it was not asked, or could not say anything.
    pub views: Option<Vec<(Numbers, Span)>>,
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
    pub part: Part,
}

/// What is missing about a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    /// Its things and texts, as the system sees them.
    Words,
    /// What the model says.
    Numbers,
    Both,
}

impl Part {
    pub fn has_words(self) -> bool {
        self != Self::Numbers
    }

    pub fn has_numbers(self) -> bool {
        self != Self::Words
    }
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
    /// Only a little like what was typed. The others come first.
    pub is_similar: bool,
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
#[derive(Clone, Copy)]
struct Row {
    id: i64,
    mark: Mark,
    tries: i64,
    is_whole: bool,
    reached: u32,
    /// The same for the model.
    is_described: bool,
    shown: u32,
}

/// What is still to do, and from which second on. Without a row it is everything.
fn missing(row: Option<&Row>, describes: bool) -> Vec<(u32, Part)> {
    let all = if describes { Part::Both } else { Part::Words };
    let Some(row) = row else { return vec![(0, all)] };
    if row.tries >= MOST_TRIES {
        return Vec::new();
    }
    let is_bare = describes && !row.is_described;
    match (row.is_whole, is_bare) {
        (true, false) => Vec::new(),
        (true, true) => vec![(row.shown, Part::Numbers)],
        (false, false) => vec![(row.reached, Part::Words)],
        (false, true) if row.reached == row.shown => vec![(row.reached, Part::Both)],
        (false, true) => vec![(row.reached, Part::Words), (row.shown, Part::Numbers)],
    }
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

    /// What is still to be looked at, the newest first and the videos after the pictures. Two
    /// tasks for one file follow each other. Files that were only moved are known again, and with
    /// `whole` those that are gone are forgotten. `describes` if there is a model.
    pub fn plan(
        &mut self,
        files: impl IntoIterator<Item = (PathBuf, Kind)>,
        describes: bool,
        whole: bool,
    ) -> base::Result<(Vec<Task>, Progress)> {
        let mut rows = self.rows()?;
        let mut tasks = Vec::new();
        let mut progress = Progress::default();
        let mut add = |path: PathBuf, kind, mark: Mark, row: Option<Row>| {
            let known = row.filter(|row| row.mark == mark);
            let missing = missing(known.as_ref(), describes);
            if missing.is_empty() {
                match kind {
                    Kind::Video => progress.seen_videos += 1,
                    _ => progress.seen_pictures += 1,
                }
            }
            for (from, part) in missing {
                tasks.push((mark.modified, Task { path: path.clone(), kind, from, part }));
            }
        };
        let (mut pictures, mut videos) = (0, 0);
        let mut strangers = Vec::new();
        for (path, kind) in files {
            let count = match kind {
                Kind::Picture => &mut pictures,
                Kind::Video => &mut videos,
                Kind::Other | Kind::Folder | Kind::Document => continue,
            };
            let Ok(data) = fs::metadata(&path) else { continue };
            // It would have to be loaded from the cloud.
            if crate::names::is_far(&data) || !can_be_seen(&path, kind) {
                continue;
            }
            *count += 1;
            let mark = Mark::of(&data);
            match path.to_str().and_then(|path| rows.remove(path)) {
                Some(row) => add(path, kind, mark, Some(row)),
                None => strangers.push((path, kind, mark, node(&data))),
            }
        }
        for (path, kind, mark, node) in strangers {
            let row = self.moved(node, mark, &rows)?.map(|(old, row)| {
                rows.remove(&old);
                row
            });
            if let Some(row) = row {
                let path = path.to_string_lossy();
                self.0.execute("UPDATE seen SET path = ?1 WHERE id = ?2", params![path, row.id])?;
            }
            add(path, kind, mark, row);
        }
        (progress.pictures, progress.videos) = (pictures, videos);
        if whole {
            let gone = rows.iter().filter(|(path, _)| !is_away(Path::new(path)));
            self.forget(gone.map(|(_, row)| row.id))?;
        }
        tasks.sort_by_key(|(modified, task)| (task.kind == Kind::Video, -modified));
        Ok((tasks.into_iter().map(|(_, task)| task).collect(), progress))
    }

    fn rows(&self) -> base::Result<HashMap<String, Row>> {
        let mut statement = self.0.prepare(
            "SELECT path, id, modified, size, tries, whole, reached, described, shown FROM seen",
        )?;
        let rows = statement.query_map([], |row| {
            let known = Row {
                id: row.get(1)?,
                mark: Mark { modified: row.get(2)?, size: row.get(3)? },
                tries: row.get(4)?,
                is_whole: row.get(5)?,
                reached: row.get(6)?,
                is_described: row.get(7)?,
                shown: row.get(8)?,
            };
            Ok((row.get(0)?, known))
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
                return Ok(Some((path, Row { mark, ..*row })));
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
        if let Some(id) = self.id(&path)?.filter(|_| task.from == 0) {
            match task.part {
                Part::Numbers => {
                    self.0.execute("DELETE FROM views WHERE file = ?1", [id]).map(drop)
                }
                // It is another file now.
                Part::Words | Part::Both => clear(&self.0, id),
            }?;
        }
        self.0.execute(
            "INSERT INTO seen (path, node, modified, size, kind, length, reached, whole, tries)
             VALUES (?1, ?2, ?3, ?4, ?5, 0, ?6, 0, 1)
             ON CONFLICT (path) DO UPDATE SET
                 tries = CASE WHEN modified = ?3 AND size = ?4 THEN tries + 1 ELSE 1 END,
                 node = ?2, modified = ?3, size = ?4, kind = ?5,
                 reached = CASE WHEN ?7 THEN ?6 ELSE reached END,
                 whole = CASE WHEN ?7 THEN 0 ELSE whole END,
                 shown = CASE WHEN ?7 AND ?6 = 0 THEN 0 ELSE shown END,
                 described = CASE WHEN ?7 AND ?6 = 0 THEN 0 ELSE described END",
            params![
                path,
                node(&data),
                mark.modified,
                mark.size,
                task.kind as u8,
                task.from,
                task.part.has_words()
            ],
        )?;
        Ok(())
    }

    /// The process has to end, and what it looks at is not to blame. It counts for a file that has
    /// ended a process before.
    pub fn pardon(&self) -> base::Result<()> {
        let sql = "UPDATE seen SET tries = 0 WHERE tries = 1";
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
        let cannot_be_seen = sight.is_none();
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
        for (numbers, span) in sight.views.iter().flatten() {
            let steps: Vec<u8> = numbers.steps.iter().map(|step| step.cast_unsigned()).collect();
            transaction.execute(
                "INSERT INTO views (file, begins, ends, scale, steps) VALUES (?1, ?2, ?3, ?4, ?5)",
                params![id, span.from, span.to, numbers.scale, steps],
            )?;
        }
        let is_whole = sight.reached >= sight.length;
        transaction.execute(
            "UPDATE seen SET tries = 0, length = ?2 WHERE id = ?1",
            params![id, sight.length],
        )?;
        if task.part.has_words() {
            transaction.execute(
                "UPDATE seen SET whole = ?2, reached = ?3 WHERE id = ?1",
                params![id, is_whole, sight.reached],
            )?;
        }
        // What nobody can look at is done too.
        if task.part.has_numbers() && (sight.views.is_some() || cannot_be_seen) {
            transaction.execute(
                "UPDATE seen SET described = ?2, shown = ?3 WHERE id = ?1",
                params![id, is_whole, sight.reached],
            )?;
        }
        transaction.commit()
    }

    /// The most sure ones first, and those that are only similar at the end. `phrase` is what the
    /// model says about the words, if it is there.
    pub fn find(
        &self,
        things: &Things,
        wanted: &Wanted,
        phrase: Option<&Numbers>,
    ) -> base::Result<Vec<Found>> {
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
        let mut similar = HashMap::new();
        if let Some(phrase) = phrase {
            for (file, (spans, likeness)) in self.alike(phrase, &alike::key(wanted.text()))? {
                match likeness {
                    Likeness::Shows(sure) => {
                        let known = files.entry(file).or_default();
                        known.0.extend(spans);
                        known.1 = known.1.max(sure);
                    }
                    Likeness::Similar(sure) if !files.contains_key(&file) => {
                        similar.insert(file, (spans, sure, None));
                    }
                    Likeness::Similar(_) => {}
                }
            }
        }
        let files = files.into_iter().map(|(file, found)| (file, found, false));
        let similar = similar.into_iter().map(|(file, found)| (file, found, true));
        let mut found = Vec::new();
        let mut statement = self.0.prepare("SELECT path, kind, length FROM seen WHERE id = ?1")?;
        for (file, (spans, sure, text), is_similar) in files.chain(similar) {
            let about = statement.query_row([file], |row| {
                let (path, kind): (String, u8) = (row.get(0)?, row.get(1)?);
                Ok((PathBuf::from(path), Kind::from_number(kind), row.get(2)?))
            });
            let (path, kind, length) = about?;
            found.push(Found { path, kind, spans: joined(spans), length, sure, is_similar, text });
        }
        found.sort_by(|one, other| {
            let order = one.is_similar.cmp(&other.is_similar).then(other.sure.cmp(&one.sure));
            order.then_with(|| one.path.cmp(&other.path))
        });
        Ok(found)
    }

    /// When each file shows something like the phrase, and how much. `key` is that of
    /// [`alike::key`].
    fn alike(
        &self,
        phrase: &Numbers,
        key: &str,
    ) -> base::Result<HashMap<i64, (Vec<Span>, Likeness)>> {
        let mut statement = self.0.prepare("SELECT file, begins, ends, scale, steps FROM views")?;
        let mut rows = statement.query([])?;
        let (mut all, mut near) = (Vec::new(), Vec::new());
        while let Some(row) = rows.next()? {
            let alike = phrase.alike_bytes(row.get(3)?, row.get_ref(4)?.as_blob()?);
            all.push(alike);
            if Judge::is_near(alike) {
                near.push((row.get(0)?, Span { from: row.get(1)?, to: row.get(2)? }, alike));
            }
        }
        let mut statement = self.0.prepare("SELECT file FROM wrongs WHERE phrase = ?1")?;
        let wrongs = statement.query_map([key], |row| row.get(0))?;
        let wrongs: HashSet<i64> = wrongs.collect::<base::Result<_>>()?;
        near.retain(|(file, ..)| !wrongs.contains(file));
        let judge = Judge::new(&mut all);
        let mut files: HashMap<i64, (Vec<Span>, Likeness)> = HashMap::new();
        for (file, span, alike) in near {
            let Some(likeness) = judge.of(alike) else { continue };
            let known = files.entry(file).or_insert((Vec::new(), likeness));
            match (known.1, likeness) {
                (Likeness::Shows(sure), Likeness::Shows(other)) => {
                    known.1 = Likeness::Shows(sure.max(other));
                }
                (Likeness::Similar(sure), Likeness::Similar(other)) => {
                    known.1 = Likeness::Similar(sure.max(other));
                }
                // Only the moments that really show it count.
                (Likeness::Similar(_), Likeness::Shows(_)) => *known = (Vec::new(), likeness),
                (Likeness::Shows(_), Likeness::Similar(_)) => continue,
            }
            known.0.push(span);
        }
        Ok(files)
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
        let sql = "INSERT OR IGNORE INTO wrongs (file, phrase) VALUES (?1, ?2)";
        self.0.execute(sql, params![file, alike::key(wanted.text())]).map(drop)
    }

    /// Forgets what the model has said, because it is gone. The things and texts stay.
    pub fn forget_numbers(&self) -> base::Result<()> {
        self.0.execute_batch(
            "BEGIN;
             DELETE FROM views; DELETE FROM wrongs; UPDATE seen SET described = 0, shown = 0;
             COMMIT;
             PRAGMA incremental_vacuum;
             PRAGMA wal_checkpoint(TRUNCATE);",
        )
    }

    /// Forgets every picture and video, and gives the room back to the disk.
    pub fn erase(&self) -> base::Result<()> {
        self.0.execute_batch(
            "BEGIN;
             DELETE FROM things; DELETE FROM texts; DELETE FROM seen; DELETE FROM names;
             DELETE FROM views; DELETE FROM wrongs;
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
    for table in ["things", "texts", "views", "wrongs"] {
        base.execute(&format!("DELETE FROM {table} WHERE file = ?1"), [file])?;
    }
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
            self.seen.plan(files, false, true).unwrap()
        }

        fn look(&mut self, name: &str, sight: &Sight) {
            let (tasks, _) = self.plan();
            let task = tasks.iter().find(|task| task.path.ends_with(name)).unwrap();
            self.seen.begin(task).unwrap();
            self.seen.finish(task, Some(sight)).unwrap();
        }

        fn find(&self, text: &str) -> Vec<(String, Vec<Span>)> {
            let found = self.seen.find(&self.things, &Wanted::new(text).unwrap(), None).unwrap();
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

    #[test]
    fn the_model_puts_the_similar_ones_at_the_end() {
        let mut album = Album::new("numbers");
        for name in ["a.jpg", "b.jpg", "c.jpg", "d.mov"] {
            album.folder.write(name, name);
        }
        // So much of each picture is like the phrase.
        let at = |alike: f32| Numbers::new(&[alike, (1.0 - alike * alike).sqrt()]).unwrap();
        let phrase = Numbers::new(&[1.0, 0.0]).unwrap();
        let of = |views: &[(f32, u32, u32)]| {
            let view =
                |(alike, from, to): &(f32, u32, u32)| (at(*alike), Span { from: *from, to: *to });
            Some(views.iter().map(view).collect())
        };
        let sight = |views: &[(f32, u32, u32)]| Sight { views: of(views), ..Sight::default() };
        let film = Sight { length: 9, reached: 9, ..sight(&[(0.15, 4, 6), (0.09, 0, 2)]) };
        for (name, sight) in [
            ("a.jpg", sight(&[(0.09, 0, 0)])),
            ("b.jpg", sight(&[(0.02, 0, 0), (0.12, 0, 0)])),
            ("c.jpg", sight(&[(0.05, 0, 0)])),
            ("d.mov", film),
        ] {
            let files = album.files();
            let (tasks, _) = album.seen.plan(files, true, true).unwrap();
            let task = tasks.iter().find(|task| task.path.ends_with(name)).unwrap();
            album.seen.begin(task).unwrap();
            album.seen.finish(task, Some(&sight)).unwrap();
        }
        let find = |album: &Album, text: &str| -> Vec<(String, bool, Vec<Span>)> {
            let wanted = Wanted::new(text).unwrap();
            let found = album.seen.find(&album.things, &wanted, Some(&phrase)).unwrap();
            let name = |path: &Path| path.file_name().unwrap().to_str().unwrap().to_owned();
            let found = found.into_iter();
            found.map(|found| (name(&found.path), found.is_similar, found.spans)).collect()
        };
        let expected = [
            ("d.mov".to_owned(), false, vec![Span { from: 4, to: 6 }]),
            ("b.jpg".to_owned(), false, vec![PICTURE]),
            ("a.jpg".to_owned(), true, vec![PICTURE]),
        ];
        assert_eq!(find(&album, "красная куртка"), expected);

        // The user knows better, also with another form of the words.
        let wanted = Wanted::new("красные куртки").unwrap();
        album.seen.is_wrong(&album.folder.0.join("d.mov"), &album.things, &wanted).unwrap();
        assert_eq!(find(&album, "красная куртка").len(), 2);
        assert_eq!(find(&album, "море").len(), 3, "only this phrase was wrong");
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
        let numbers = |seed: i64| -> Vec<f32> {
            (0..768).map(|place| ((seed * 31 + place) as f32).sin()).collect()
        };
        for view in 0..100_000 {
            let Numbers { scale, steps } = Numbers::new(&numbers(view)).unwrap();
            let steps: Vec<u8> = steps.iter().map(|step| step.cast_unsigned()).collect();
            let row = params![view % 10_000, scale, steps];
            base.execute("INSERT INTO views VALUES (?1, 0, 0, ?2, ?3)", row).unwrap();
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
        let phrase = Numbers::new(&numbers(-7)).unwrap();
        let begun = std::time::Instant::now();
        let found = album.seen.find(&album.things, &Wanted::new("zzz").unwrap(), Some(&phrase));
        println!("a phrase: {} in {:?}", found.unwrap().len(), begun.elapsed());
        println!("{} KB", album.seen.size().unwrap() / 1024);
    }
}
