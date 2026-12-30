//! The file with everything that was found once. It belongs to this computer and to this user, and
//! it can be deleted at any time: the next search begins it again.

use std::{io, path::Path, time::Duration};

use nimb_core::files;
use rusqlite::{Connection, OpenFlags, TransactionBehavior};

pub type Result<T> = rusqlite::Result<T>;

/// One step per released version. Steps are never edited after a release, only added.
const STEPS: &[&str] = &[
    "
    CREATE TABLE folders (
        id INTEGER PRIMARY KEY,
        path TEXT NOT NULL UNIQUE,
        -- The date of the folder when it was read, in nanoseconds.
        modified INTEGER NOT NULL,
        -- What is in it, see names.rs.
        entries TEXT NOT NULL
    );
    -- Pictures and videos, see seen.rs.
    CREATE TABLE seen (
        id INTEGER PRIMARY KEY,
        path TEXT NOT NULL UNIQUE,
        -- The number on its disk, by which it is known after it was moved.
        node INTEGER NOT NULL,
        modified INTEGER NOT NULL,
        size INTEGER NOT NULL,
        kind INTEGER NOT NULL,
        -- Of a video, in seconds, and how much of it was seen.
        length INTEGER NOT NULL,
        reached INTEGER NOT NULL,
        whole INTEGER NOT NULL,
        -- How often somebody began to look at it without coming to an end.
        tries INTEGER NOT NULL
    );
    CREATE INDEX seen_node ON seen (node);
    CREATE TABLE names (
        id INTEGER PRIMARY KEY,
        name TEXT NOT NULL UNIQUE
    );
    CREATE TABLE things (
        thing INTEGER NOT NULL,
        file INTEGER NOT NULL,
        begins INTEGER NOT NULL,
        ends INTEGER NOT NULL,
        -- Of a hundred, or zero if the user has said that it is wrong.
        sure INTEGER NOT NULL,
        PRIMARY KEY (thing, file, begins)
    ) WITHOUT ROWID;
    CREATE INDEX things_file ON things (file);
    CREATE TABLE texts (
        file INTEGER NOT NULL,
        begins INTEGER NOT NULL,
        ends INTEGER NOT NULL,
        text TEXT NOT NULL,
        -- The same in small letters, for a quick look.
        plain TEXT NOT NULL,
        PRIMARY KEY (file, begins)
    ) WITHOUT ROWID;
",
    "
    -- What is on a picture as numbers of a model, see nimb_core::search::alike.
    CREATE TABLE views (
        file INTEGER NOT NULL,
        begins INTEGER NOT NULL,
        ends INTEGER NOT NULL,
        scale REAL NOT NULL,
        steps BLOB NOT NULL
    );
    CREATE INDEX views_file ON views (file);
    -- Phrases of which the user has said that they are wrong for a file.
    CREATE TABLE wrongs (
        file INTEGER NOT NULL,
        phrase TEXT NOT NULL,
        PRIMARY KEY (file, phrase)
    ) WITHOUT ROWID;
    -- The same as `whole` and `reached`, but for the model.
    ALTER TABLE seen ADD COLUMN described INTEGER NOT NULL DEFAULT 0;
    ALTER TABLE seen ADD COLUMN shown INTEGER NOT NULL DEFAULT 0;
",
];

/// Opens the file or begins a new one. A broken one is of no use, so it goes. For every other
/// error it stays, because hours of looking at pictures are in it.
pub fn open(path: &Path) -> io::Result<Connection> {
    match connect(path) {
        Ok(connection) => Ok(connection),
        Err(error) if !is_broken(&error) => Err(io::Error::other(error)),
        Err(error) => {
            nimb_core::log_error!("begin the search base again: {error}");
            remove(path)?;
            connect(path).map_err(io::Error::other)
        }
    }
}

/// The user can do it too. Nothing else is lost with it.
pub fn remove(path: &Path) -> io::Result<()> {
    for end in ["", "-wal", "-shm", "-journal"] {
        let mut name = path.as_os_str().to_owned();
        name.push(end);
        files::remove_if_exists(Path::new(&name))?;
    }
    Ok(())
}

/// How much of the disk it takes.
#[cfg(test)]
pub fn size(path: &Path) -> u64 {
    std::fs::metadata(path).map_or(0, |file| file.len())
}

/// Something else is in the file, or tables that this version does not know.
fn is_broken(error: &rusqlite::Error) -> bool {
    use rusqlite::ErrorCode::{DatabaseCorrupt, NotADatabase, Unknown};
    let code = error.sqlite_error_code();
    matches!(error, rusqlite::Error::InvalidQuery)
        || matches!(code, Some(DatabaseCorrupt | NotADatabase | Unknown))
}

fn connect(path: &Path) -> Result<Connection> {
    // SQLite gives its other files the access mode of this one, so it is created first.
    files::ensure_private_file(path)
        .map_err(|error| rusqlite::Error::ToSqlConversionFailure(Box::new(error)))?;
    let flags = OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let mut connection = Connection::open_with_flags(path, flags)?;
    connection.busy_timeout(Duration::from_secs(3))?;
    // The window reads while something else may write. After a crash the last changes are read
    // from the disk again, so nothing has to wait for it.
    connection.execute_batch(
        "PRAGMA auto_vacuum = INCREMENTAL;
         PRAGMA journal_mode = WAL;
         PRAGMA synchronous = NORMAL;
         PRAGMA temp_store = MEMORY;
         PRAGMA cache_size = -1024;",
    )?;
    let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let done: i64 = transaction.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    let done = usize::try_from(done).ok().and_then(|done| STEPS.get(done..));
    let missing = done.ok_or(rusqlite::Error::InvalidQuery)?;
    for step in missing {
        transaction.execute_batch(step)?;
    }
    transaction.pragma_update(None, "user_version", STEPS.len() as i64)?;
    transaction.commit()?;
    Ok(connection)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
pub mod tests {
    use std::{fs, path::PathBuf};

    use super::*;

    /// A folder of a test, which goes with it.
    pub struct Folder(pub PathBuf);

    impl Folder {
        pub fn new(name: &str) -> Self {
            let folder = std::env::temp_dir();
            // The system calls it by another name, and the search has to find the same one.
            let folder = folder.canonicalize().unwrap();
            let folder = folder.join(format!("nimb-search-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&folder);
            fs::create_dir_all(&folder).unwrap();
            Self(folder)
        }

        pub fn write(&self, name: &str, text: &str) -> PathBuf {
            let path = self.0.join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, text).unwrap();
            path
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn a_broken_base_begins_again() {
        let folder = Folder::new("broken");
        let path = folder.0.join("base");
        let folders = |connection: &Connection| -> u32 {
            connection.query_row("SELECT count(*) FROM folders", [], |row| row.get(0)).unwrap()
        };
        let base = open(&path).unwrap();
        base.execute("INSERT INTO folders VALUES (1, '/a', 5, '')", []).unwrap();
        drop(base);
        assert_eq!(folders(&open(&path).unwrap()), 1, "it stays");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
        }

        remove(&path).unwrap();
        fs::write(&path, "this is something else entirely, and long enough to be read").unwrap();
        assert_eq!(folders(&open(&path).unwrap()), 0);
        assert!(size(&path) > 0);
        remove(&path).unwrap();
        assert_eq!(fs::read_dir(&folder.0).unwrap().count(), 0);
    }

    /// Such as a full disk, where the files beside the base cannot be written.
    #[test]
    fn an_error_of_the_disk_deletes_nothing() {
        let folder = Folder::new("disk");
        let path = folder.0.join("base");
        drop(open(&path).unwrap());
        let before = fs::read(&path).unwrap();
        let failure = |code| rusqlite::Error::SqliteFailure(rusqlite::ffi::Error::new(code), None);
        assert!(!is_broken(&failure(rusqlite::ffi::SQLITE_IOERR)));
        assert!(!is_broken(&failure(rusqlite::ffi::SQLITE_FULL)));
        assert!(is_broken(&failure(rusqlite::ffi::SQLITE_NOTADB)));
        // Nothing can be written there, whatever the reason is.
        fs::create_dir(folder.0.join("base-wal")).unwrap();
        assert!(open(&path).is_err());
        assert_eq!(fs::read(&path).unwrap(), before);
        fs::remove_dir(folder.0.join("base-wal")).unwrap();
        assert!(open(&path).is_ok());
    }

    #[test]
    fn the_base_of_a_newer_version_begins_again() {
        let folder = Folder::new("newer");
        let path = folder.0.join("base");
        open(&path).unwrap().pragma_update(None, "user_version", 900).unwrap();
        let version: i64 =
            open(&path).unwrap().query_row("PRAGMA user_version", [], |row| row.get(0)).unwrap();
        assert_eq!(version, STEPS.len() as i64);
    }
}
