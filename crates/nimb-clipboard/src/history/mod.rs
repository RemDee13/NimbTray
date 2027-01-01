//! Clipboard history on SQLite.
//!
//! The database is `history.db` in the data folder. Images live next to it in `history-images`,
//! named by entry. The store does nothing on its own: limits are applied when it is opened,
//! listed or added to.

mod schema;

use crate::{
    Content, Error, Kind, Result, Rich, RichKind, SourceApp, Text, files, image, privacy::normalize,
};
use rusqlite::{
    Connection, OptionalExtension, Row, Transaction, TransactionBehavior, params, types::Value,
    types::ValueRef,
};
use std::{
    collections::HashMap,
    fmt, fs, io,
    path::{Path, PathBuf},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

const DATABASE: &str = "history.db";
const IMAGES: &str = "history-images";
const PREVIEW_CHARS: usize = 300;
const THUMBNAIL_SIZE: (u32, u32) = (320, 200);

/// Identifies an entry. Never reused, even after the entry is deleted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct EntryId(i64);

/// When to forget old entries. Pinned entries are exempt and do not count.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    pub max_entries: usize,
    pub max_total_bytes: u64,
    /// Counted from the last time the entry was copied or used.
    pub max_age: Duration,
    /// Anything larger is not stored at all.
    pub max_entry_bytes: u64,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_entries: 500,
            max_total_bytes: 200 * 1024 * 1024,
            max_age: Duration::from_secs(30 * 24 * 60 * 60),
            max_entry_bytes: 20 * 1024 * 1024,
        }
    }
}

/// Which entries to list. The default is all of them, newest first.
#[derive(Clone, Default)]
pub struct Query {
    /// Finds texts and paths that contain this, without regard to case in any language.
    pub text: String,
    pub kind: Option<Kind>,
    pub pinned: Option<bool>,
    pub offset: usize,
    /// Zero means no limit.
    pub limit: usize,
}

/// A light description of an entry for lists.
#[derive(Clone, PartialEq, Eq)]
pub struct Summary {
    pub id: EntryId,
    pub kind: Kind,
    /// The beginning of a text, or file names, one per line. Empty for images.
    pub preview: String,
    pub size: u64,
    pub pinned: bool,
    pub created_at: SystemTime,
    pub used_at: SystemTime,
    pub source: Option<SourceApp>,
    /// Number of files, 1 for other kinds.
    pub items: usize,
    /// Width and height of an image.
    pub dimensions: Option<(u32, u32)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Added {
    New(EntryId),
    /// The same contents were already stored, and moved to the top.
    Moved(EntryId),
}

impl Added {
    pub fn id(self) -> EntryId {
        match self {
            Self::New(id) | Self::Moved(id) => id,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Clear {
    Everything,
    KeepPinned,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Totals {
    pub entries: usize,
    pub pinned: usize,
    pub bytes: u64,
}

pub struct HistoryStore {
    connection: Connection,
    images: PathBuf,
    limits: Limits,
}

impl HistoryStore {
    /// Opens or creates the history in `data_dir` and applies the limits.
    pub fn open(data_dir: &Path, limits: Limits) -> Result<Self> {
        let images = data_dir.join(IMAGES);
        files::create_private_dir(&images)?;
        let connection = schema::open(&data_dir.join(DATABASE))?;
        let mut store = Self { connection, images, limits };
        store.reconcile_images()?;
        store.prune()?;
        Ok(store)
    }

    /// Whether a history was ever stored in this folder.
    pub fn exists(data_dir: &Path) -> bool {
        data_dir.join(DATABASE).exists()
    }

    /// Applies the limits while the history is not in use. Creates nothing if there is none.
    /// No store may be open for this folder.
    pub fn trim(data_dir: &Path, limits: Limits) -> Result<()> {
        if Self::exists(data_dir) { Self::open(data_dir, limits).map(drop) } else { Ok(()) }
    }

    /// Deletes the history files without opening them. Also works when they are damaged.
    /// No store may be open for this folder.
    pub fn erase(data_dir: &Path) -> Result<()> {
        for name in [DATABASE, "history.db-journal", "history.db-wal", "history.db-shm"] {
            files::remove_if_exists(&data_dir.join(name))?;
        }
        match fs::remove_dir_all(data_dir.join(IMAGES)) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error.into()),
            _ => Ok(()),
        }
    }

    pub fn limits(&self) -> Limits {
        self.limits
    }

    /// Replaces the limits and applies them at once.
    pub fn set_limits(&mut self, limits: Limits) -> Result<()> {
        self.limits = limits;
        self.prune()
    }

    /// Stores new contents on top, or moves an equal entry there.
    ///
    /// Contents that are empty or over the limits are refused with [`Error::Empty`] or
    /// [`Error::TooLarge`].
    pub fn add(&mut self, content: &Content, source: Option<&SourceApp>) -> Result<Added> {
        self.add_at(content, source, now())
    }

    /// The same for contents that were made ready before, so that nobody waits for that.
    pub fn add_ready(&mut self, ready: Ready, source: Option<&SourceApp>) -> Result<Added> {
        self.store(ready, source, now())
    }

    fn add_at(&mut self, content: &Content, source: Option<&SourceApp>, now: i64) -> Result<Added> {
        self.store(Ready::new(content)?, source, now)
    }

    fn store(&mut self, ready: Ready, source: Option<&SourceApp>, now: i64) -> Result<Added> {
        let Ready { content, record } = ready;
        let size = content.size();
        let limit = self.limits.max_entry_bytes.min(self.limits.max_total_bytes);
        if size > limit {
            return Err(Error::TooLarge { size, limit });
        }

        let transaction = begin(&mut self.connection)?;
        let added = match find_equal(&transaction, &self.images, content, &record)? {
            Some(id) => {
                // The formatting may differ even when the plain text is the same. Keep the newest.
                transaction.execute(
                    "UPDATE entries SET seq = (SELECT max(seq) + 1 FROM entries), used_at = ?2,
                     size = ?3, source = coalesce(?4, source) WHERE id = ?1",
                    params![id, now, to_sql(size), source.map(|app| &app.id)],
                )?;
                transaction.execute("DELETE FROM formats WHERE entry_id = ?1", [id])?;
                insert_formats(&transaction, id, content)?;
                transaction.commit()?;
                Added::Moved(EntryId(id))
            }
            None => {
                let id = insert(&transaction, content, &record, size, source, now)?;
                let path = image_path(&self.images, id);
                if let Content::Image(png) = content {
                    files::write_atomic(&path, png)?;
                }
                if let Err(error) = transaction.commit() {
                    let _ = files::remove_if_exists(&path);
                    return Err(error.into());
                }
                Added::New(EntryId(id))
            }
        };
        self.prune_at(now)?;
        Ok(added)
    }

    /// Entries that match `query`, newest first. Expired entries are removed beforehand.
    pub fn list(&mut self, query: &Query) -> Result<Vec<Summary>> {
        self.prune()?;
        let needle = query.text.trim().to_lowercase();
        let limit = if query.limit == 0 { usize::MAX } else { query.limit };

        let mut statement = self.connection.prepare(
            "SELECT id, kind, preview, size, pinned, created_at, used_at, source, items, width,
             height, CASE WHEN ?3 THEN body END FROM entries
             WHERE (?1 IS NULL OR kind = ?1) AND (?2 IS NULL OR pinned = ?2)
             ORDER BY seq DESC",
        )?;
        // Full contents are read from disk only for a search.
        let searching = !needle.is_empty();
        let mut rows =
            statement.query(params![query.kind.map(kind_code), query.pinned, searching])?;
        let mut found = Vec::new();
        let mut skipped = 0;
        while found.len() < limit {
            let Some(row) = rows.next()? else { break };
            if searching && !matches(row.get_ref(11)?, &needle) {
                continue;
            }
            if skipped < query.offset {
                skipped += 1;
                continue;
            }
            found.push(summary(row)?);
        }
        Ok(found)
    }

    /// The full contents, for pasting.
    pub fn load(&self, id: EntryId) -> Result<Content> {
        let (kind, body) = self.connection.query_row(
            "SELECT kind, body FROM entries WHERE id = ?1",
            [id.0],
            |row| Ok((row.get::<_, i64>(0)?, row.get::<_, Value>(1)?)),
        )?;
        match (kind_from_code(kind)?, body) {
            (Kind::Text, Value::Text(plain)) => {
                let mut statement = self
                    .connection
                    .prepare("SELECT kind, data FROM formats WHERE entry_id = ?1 ORDER BY kind")?;
                let rows =
                    statement.query_map([id.0], |row| Ok((row.get::<_, i64>(0)?, row.get(1)?)))?;
                let mut rich = Vec::new();
                for row in rows {
                    let (code, data) = row?;
                    rich.push(Rich { kind: rich_from_code(code)?, data });
                }
                Ok(Content::Text(Text { plain, rich }))
            }
            (Kind::Files, Value::Blob(paths)) => Ok(Content::Files(split_paths(&paths)?)),
            (Kind::Image, _) => match fs::read(image_path(&self.images, id.0)) {
                Ok(png) => Ok(Content::Image(png)),
                Err(error) if error.kind() == io::ErrorKind::NotFound => Err(Error::NotFound),
                Err(error) => Err(error.into()),
            },
            _ => Err(Error::Corrupt),
        }
    }

    /// A small PNG for an image entry. `None` for other kinds and for images that could not be
    /// scaled down.
    pub fn thumbnail(&self, id: EntryId) -> Result<Option<Vec<u8>>> {
        let sql = "SELECT thumb FROM entries WHERE id = ?1";
        Ok(self.connection.query_row(sql, [id.0], |row| row.get(0))?)
    }

    /// Moves an entry to the top after it was pasted.
    pub fn mark_used(&mut self, id: EntryId) -> Result<()> {
        let changed = self.connection.execute(
            "UPDATE entries SET seq = (SELECT max(seq) + 1 FROM entries), used_at = ?2
             WHERE id = ?1",
            params![id.0, now()],
        )?;
        found(changed)
    }

    /// Pinned entries stay until they are deleted by hand. Unpinned, an old one has its whole time
    /// again, because it must not disappear under the pointer.
    pub fn set_pinned(&mut self, id: EntryId, pinned: bool) -> Result<()> {
        let sql = "UPDATE entries SET pinned = ?2, used_at = CASE WHEN ?2 THEN used_at ELSE ?3 END
             WHERE id = ?1";
        found(self.connection.execute(sql, params![id.0, pinned, now()])?)?;
        if pinned { Ok(()) } else { self.prune() }
    }

    /// Removes the entry and its image file. If the file cannot be removed, the entry stays and
    /// the error is returned, so nothing is left behind unnoticed.
    pub fn delete(&mut self, id: EntryId) -> Result<()> {
        files::remove_if_exists(&image_path(&self.images, id.0))?;
        found(self.connection.execute("DELETE FROM entries WHERE id = ?1", [id.0])?)
    }

    /// Removes everything, or everything that is not pinned.
    pub fn clear(&mut self, clear: Clear) -> Result<()> {
        let keep_pinned = clear == Clear::KeepPinned;
        let sql = "DELETE FROM entries WHERE NOT (pinned AND ?1)";
        self.connection.execute(sql, [keep_pinned])?;
        self.reconcile_images()
    }

    pub fn totals(&self) -> Result<Totals> {
        let sql = "SELECT count(*), coalesce(sum(pinned), 0), coalesce(sum(size), 0) FROM entries";
        Ok(self.connection.query_row(sql, [], |row| {
            Ok(Totals {
                entries: from_sql(row.get(0)?) as usize,
                pinned: from_sql(row.get(1)?) as usize,
                bytes: from_sql(row.get(2)?),
            })
        })?)
    }

    /// How many entries came from each application, without the pinned ones. The identifiers are
    /// written in small letters.
    pub fn sources(&self) -> Result<HashMap<String, usize>> {
        let sql = "SELECT source, count(*) FROM entries
            WHERE source IS NOT NULL AND NOT pinned GROUP BY source";
        let mut statement = self.connection.prepare(sql)?;
        let mut rows = statement.query([])?;
        let mut sources = HashMap::new();
        while let Some(row) = rows.next()? {
            let count = from_sql(row.get(1)?) as usize;
            *sources.entry(normalize(&row.get::<_, String>(0)?)).or_default() += count;
        }
        Ok(sources)
    }

    /// Removes what came from this application, except for what is pinned.
    pub fn delete_from(&mut self, app: &SourceApp) -> Result<()> {
        let app = normalize(&app.id);
        let transaction = begin(&mut self.connection)?;
        let mut victims = Vec::new();
        {
            // Compared here, because the database knows only the small letters of English.
            let sql = "SELECT id, source FROM entries WHERE source IS NOT NULL AND NOT pinned";
            let mut statement = transaction.prepare(sql)?;
            let mut rows = statement.query([])?;
            while let Some(row) = rows.next()? {
                if normalize(&row.get::<_, String>(1)?) == app {
                    victims.push(row.get::<_, i64>(0)?);
                }
            }
        }
        for id in victims {
            transaction.execute("DELETE FROM entries WHERE id = ?1", [id])?;
        }
        transaction.commit()?;
        self.reconcile_images()
    }

    /// Applies the limits now. Only needed to enforce the age limit while the store stays open
    /// and is neither listed nor added to.
    pub fn prune(&mut self) -> Result<()> {
        self.prune_at(now())
    }

    fn prune_at(&mut self, now: i64) -> Result<()> {
        let oldest = now.saturating_sub_unsigned(millis(self.limits.max_age));
        let mut victims = Vec::new();
        let mut clock_moved_back = false;
        {
            let mut statement = self.connection.prepare(
                "SELECT id, size, used_at FROM entries WHERE NOT pinned ORDER BY seq DESC",
            )?;
            let mut rows = statement.query([])?;
            let (mut kept, mut bytes) = (0, 0u64);
            while let Some(row) = rows.next()? {
                let (size, used_at) = (from_sql(row.get(1)?), row.get::<_, i64>(2)?);
                clock_moved_back |= used_at > now;
                let total = bytes.saturating_add(size);
                if kept >= self.limits.max_entries
                    || total > self.limits.max_total_bytes
                    || used_at < oldest
                {
                    victims.push(row.get::<_, i64>(0)?);
                } else {
                    kept += 1;
                    bytes = total;
                }
            }
        }
        if clock_moved_back {
            // Entries from the future would otherwise never expire.
            let sql = "UPDATE entries SET used_at = ?1 WHERE used_at > ?1";
            self.connection.execute(sql, [now])?;
        }
        if victims.is_empty() {
            return Ok(());
        }
        let transaction = begin(&mut self.connection)?;
        for id in victims {
            // An entry whose file is busy stays for now and is tried again next time.
            if files::remove_if_exists(&image_path(&self.images, id)).is_ok() {
                transaction.execute("DELETE FROM entries WHERE id = ?1", [id])?;
            }
        }
        transaction.commit()?;
        Ok(())
    }

    /// Removes image files without an entry and entries without their image file. Either can be
    /// left by a crash.
    fn reconcile_images(&mut self) -> Result<()> {
        // The lock keeps a second process from adding an image halfway through.
        let transaction = begin(&mut self.connection)?;
        let mut expected = std::collections::BTreeSet::new();
        {
            let mut statement = transaction.prepare("SELECT id FROM entries WHERE kind = ?1")?;
            let mut rows = statement.query([kind_code(Kind::Image)])?;
            while let Some(row) = rows.next()? {
                expected.insert(row.get::<_, i64>(0)?);
            }
        }
        let mut failed = None;
        for file in fs::read_dir(&self.images)? {
            let path = file?.path();
            let id = path
                .file_name()
                .and_then(|name| name.to_str()?.strip_suffix(".png")?.parse::<i64>().ok());
            if id.is_some_and(|id| expected.remove(&id)) {
                continue;
            }
            // Go on after a failure, so that as much as possible is gone.
            if let Err(error) = files::remove_if_exists(&path) {
                failed = Some(error);
            }
        }
        for id in expected {
            transaction.execute("DELETE FROM entries WHERE id = ?1", [id])?;
        }
        transaction.commit()?;
        failed.map_or(Ok(()), |error| Err(error.into()))
    }
}

/// Contents with everything that is derived from them. For a large picture this takes a while.
pub struct Ready<'a> {
    content: &'a Content,
    record: Record,
}

impl<'a> Ready<'a> {
    pub fn new(content: &'a Content) -> Result<Self> {
        Ok(Self { content, record: Record::new(content)? })
    }
}

/// What is derived from the contents before they are written.
struct Record {
    hash: i64,
    body: Value,
    preview: String,
    items: usize,
    dimensions: Option<(u32, u32)>,
    thumb: Option<Vec<u8>>,
}

impl Record {
    fn new(content: &Content) -> Result<Self> {
        match content {
            Content::Text(text) => {
                let visible = text.plain.trim_start();
                if visible.is_empty() {
                    return Err(Error::Empty);
                }
                Ok(Self {
                    hash: hash(text.plain.as_bytes()),
                    body: Value::Text(text.plain.clone()),
                    preview: visible.chars().take(PREVIEW_CHARS).collect(),
                    items: 1,
                    dimensions: None,
                    thumb: None,
                })
            }
            Content::Image(png) => {
                let dimensions = image::dimensions(png).ok_or(Error::InvalidImage)?;
                let (max_width, max_height) = THUMBNAIL_SIZE;
                Ok(Self {
                    hash: hash(png),
                    body: Value::Null,
                    preview: String::new(),
                    items: 1,
                    dimensions: Some(dimensions),
                    thumb: image::thumbnail(png, max_width, max_height),
                })
            }
            Content::Files(paths) => {
                if paths.is_empty() {
                    return Err(Error::Empty);
                }
                let body = join_paths(paths)?;
                let names = paths.iter().filter_map(|path| path.file_name()?.to_str());
                let mut preview = String::new();
                for name in names {
                    if !preview.is_empty() {
                        preview.push('\n');
                    }
                    preview.push_str(name);
                    if preview.len() > PREVIEW_CHARS {
                        break;
                    }
                }
                Ok(Self {
                    hash: hash(&body),
                    body: Value::Blob(body),
                    preview: preview.chars().take(PREVIEW_CHARS).collect(),
                    items: paths.len(),
                    dimensions: None,
                    thumb: None,
                })
            }
        }
    }
}

fn begin(connection: &mut Connection) -> Result<Transaction<'_>> {
    Ok(connection.transaction_with_behavior(TransactionBehavior::Immediate)?)
}

/// Finds an entry with the same contents. The hash only narrows the search, so two different
/// contents are never taken for one.
fn find_equal(
    transaction: &Transaction<'_>,
    images: &Path,
    content: &Content,
    record: &Record,
) -> Result<Option<i64>> {
    let kind = kind_code(content.kind());
    let Content::Image(png) = content else {
        return Ok(transaction
            .query_row(
                "SELECT id FROM entries WHERE hash = ?1 AND kind = ?2 AND body = ?3",
                params![record.hash, kind, record.body],
                |row| row.get(0),
            )
            .optional()?);
    };
    let mut statement = transaction
        .prepare("SELECT id FROM entries WHERE hash = ?1 AND kind = ?2 AND size = ?3")?;
    let mut rows = statement.query(params![record.hash, kind, to_sql(content.size())])?;
    while let Some(row) = rows.next()? {
        let id = row.get(0)?;
        if fs::read(image_path(images, id)).is_ok_and(|stored| stored == *png) {
            return Ok(Some(id));
        }
    }
    Ok(None)
}

fn insert(
    transaction: &Transaction<'_>,
    content: &Content,
    record: &Record,
    size: u64,
    source: Option<&SourceApp>,
    now: i64,
) -> Result<i64> {
    transaction.execute(
        "INSERT INTO entries (seq, kind, hash, size, created_at, used_at, source, preview, items,
         width, height, thumb, body)
         VALUES ((SELECT coalesce(max(seq), 0) + 1 FROM entries), ?1, ?2, ?3, ?4, ?4, ?5, ?6, ?7,
         ?8, ?9, ?10, ?11)",
        params![
            kind_code(content.kind()),
            record.hash,
            to_sql(size),
            now,
            source.map(|app| &app.id),
            record.preview,
            to_sql(record.items as u64),
            record.dimensions.map(|size| size.0),
            record.dimensions.map(|size| size.1),
            record.thumb,
            record.body,
        ],
    )?;
    let id = transaction.last_insert_rowid();
    insert_formats(transaction, id, content)?;
    Ok(id)
}

fn insert_formats(transaction: &Transaction<'_>, id: i64, content: &Content) -> Result<()> {
    if let Content::Text(text) = content {
        for rich in &text.rich {
            transaction.execute(
                "INSERT INTO formats (entry_id, kind, data) VALUES (?1, ?2, ?3)",
                params![id, rich_code(rich.kind), rich.data],
            )?;
        }
    }
    Ok(())
}

fn summary(row: &Row<'_>) -> Result<Summary> {
    let dimensions = row.get::<_, Option<u32>>(9)?.zip(row.get(10)?);
    Ok(Summary {
        id: EntryId(row.get(0)?),
        kind: kind_from_code(row.get(1)?)?,
        preview: row.get(2)?,
        size: from_sql(row.get(3)?),
        pinned: row.get(4)?,
        created_at: time(row.get(5)?),
        used_at: time(row.get(6)?),
        source: row.get::<_, Option<String>>(7)?.map(|id| SourceApp { id }),
        items: from_sql(row.get(8)?) as usize,
        dimensions,
    })
}

/// `needle` must be in lower case already.
fn matches(body: ValueRef<'_>, needle: &str) -> bool {
    match body {
        ValueRef::Text(text) | ValueRef::Blob(text) => {
            String::from_utf8_lossy(text).to_lowercase().contains(needle)
        }
        _ => false,
    }
}

/// Paths are stored with a zero byte in between, the one character no path can contain.
fn join_paths(paths: &[PathBuf]) -> Result<Vec<u8>> {
    let mut joined = Vec::new();
    for path in paths {
        let text = path.to_str().filter(|_| path.is_absolute()).ok_or(Error::InvalidPath)?;
        if !joined.is_empty() {
            joined.push(0);
        }
        joined.extend(text.as_bytes());
    }
    Ok(joined)
}

fn split_paths(joined: &[u8]) -> Result<Vec<PathBuf>> {
    let text = std::str::from_utf8(joined).map_err(|_| Error::Corrupt)?;
    Ok(text.split('\0').map(PathBuf::from).collect())
}

fn image_path(images: &Path, id: i64) -> PathBuf {
    images.join(format!("{id}.png"))
}

fn found(changed: usize) -> Result<()> {
    if changed == 0 { Err(Error::NotFound) } else { Ok(()) }
}

/// 64-bit FNV-1a. Written out because the standard library does not promise the same result in
/// every release, and this one is saved to disk.
fn hash(bytes: &[u8]) -> i64 {
    let hash = bytes.iter().fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
        (hash ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3)
    });
    hash.cast_signed()
}

// These numbers are saved to disk and must not change.

fn kind_code(kind: Kind) -> i64 {
    match kind {
        Kind::Text => 1,
        Kind::Image => 2,
        Kind::Files => 3,
    }
}

fn kind_from_code(code: i64) -> Result<Kind> {
    match code {
        1 => Ok(Kind::Text),
        2 => Ok(Kind::Image),
        3 => Ok(Kind::Files),
        _ => Err(Error::Corrupt),
    }
}

fn rich_code(kind: RichKind) -> i64 {
    match kind {
        RichKind::Html => 1,
        RichKind::Rtf => 2,
    }
}

fn rich_from_code(code: i64) -> Result<RichKind> {
    match code {
        1 => Ok(RichKind::Html),
        2 => Ok(RichKind::Rtf),
        _ => Err(Error::Corrupt),
    }
}

fn to_sql(number: u64) -> i64 {
    i64::try_from(number).unwrap_or(i64::MAX)
}

fn from_sql(number: i64) -> u64 {
    u64::try_from(number).unwrap_or(0)
}

/// Milliseconds since 1970.
fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |elapsed| to_sql(millis(elapsed)))
}

fn millis(duration: Duration) -> u64 {
    u64::try_from(duration.as_millis()).unwrap_or(u64::MAX)
}

fn time(millis: i64) -> SystemTime {
    UNIX_EPOCH + Duration::from_millis(from_sql(millis))
}

impl fmt::Debug for Summary {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Summary({:?}, {:?}, {} bytes)", self.id, self.kind, self.size)
    }
}

impl fmt::Debug for Query {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Query")
            .field("text_bytes", &self.text.len())
            .field("kind", &self.kind)
            .field("pinned", &self.pinned)
            .field("offset", &self.offset)
            .field("limit", &self.limit)
            .finish()
    }
}

#[cfg(test)]
mod tests;
