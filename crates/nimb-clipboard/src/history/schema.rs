//! Opening the database and moving older versions forward.

use crate::{Error, Result, files};
use rusqlite::{Connection, OpenFlags, TransactionBehavior};
use std::path::Path;

/// One step per released version. Steps are never edited after a release, only added.
const MIGRATIONS: &[&str] = &["
    CREATE TABLE entries (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        -- Order in the list, newest highest. Not a time, because clocks can jump.
        seq INTEGER NOT NULL UNIQUE,
        kind INTEGER NOT NULL,
        hash INTEGER NOT NULL,
        size INTEGER NOT NULL,
        pinned INTEGER NOT NULL DEFAULT 0,
        created_at INTEGER NOT NULL,
        used_at INTEGER NOT NULL,
        source TEXT,
        preview TEXT NOT NULL,
        items INTEGER NOT NULL,
        width INTEGER,
        height INTEGER,
        -- Large columns stay last, so that listing does not read them from disk.
        thumb BLOB,
        body
    );
    CREATE INDEX entries_hash ON entries (hash);
    CREATE TABLE formats (
        entry_id INTEGER NOT NULL REFERENCES entries (id) ON DELETE CASCADE,
        kind INTEGER NOT NULL,
        data BLOB NOT NULL
    );
    CREATE INDEX formats_entry ON formats (entry_id);
"];

pub fn open(path: &Path) -> Result<Connection> {
    // SQLite gives its journal files the access mode of the database, so create that first.
    files::ensure_private_file(path)?;
    let flags = OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let mut connection = Connection::open_with_flags(path, flags)?;
    connection.execute_batch(
        // Freed pages are zeroed and returned to the system, so deleted text does not linger in
        // the file. Temporary data stays in memory for the same reason. 512 KB of page cache.
        "PRAGMA auto_vacuum = FULL;
         PRAGMA secure_delete = ON;
         PRAGMA temp_store = MEMORY;
         PRAGMA foreign_keys = ON;
         PRAGMA cache_size = -512;",
    )?;
    migrate(&mut connection, MIGRATIONS)?;
    Ok(connection)
}

fn migrate(connection: &mut Connection, steps: &[&str]) -> Result<()> {
    let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let found: i64 = transaction.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    let supported = steps.len() as i64;
    let done = usize::try_from(found).map_err(|_| Error::Corrupt)?;
    let Some(missing) = steps.get(done..) else {
        return Err(Error::NewerVersion { found, supported });
    };
    if missing.is_empty() {
        return Ok(());
    }
    for step in missing {
        transaction.execute_batch(step)?;
    }
    transaction.pragma_update(None, "user_version", supported)?;
    transaction.commit()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::TempDir;

    fn version(connection: &Connection) -> i64 {
        connection.query_row("PRAGMA user_version", [], |row| row.get(0)).unwrap()
    }

    #[test]
    fn new_file_gets_the_current_version_and_settings() {
        let dir = TempDir::new();
        let path = dir.path().join("history.db");
        let connection = open(&path).unwrap();
        assert_eq!(version(&connection), MIGRATIONS.len() as i64);
        let number = |name: &str| -> i64 {
            connection.query_row(&format!("PRAGMA {name}"), [], |row| row.get(0)).unwrap()
        };
        assert_eq!(number("auto_vacuum"), 1);
        assert_eq!(number("secure_delete"), 1);
        assert_eq!(number("foreign_keys"), 1);
    }

    #[test]
    fn missing_steps_run_once_and_keep_data() {
        let mut connection = Connection::open_in_memory().unwrap();
        let first = "CREATE TABLE a (x); INSERT INTO a VALUES (1);";
        let second = "ALTER TABLE a ADD COLUMN y DEFAULT 5;";
        migrate(&mut connection, &[first]).unwrap();
        migrate(&mut connection, &[first, second]).unwrap();
        migrate(&mut connection, &[first, second]).unwrap();
        assert_eq!(version(&connection), 2);
        let sum: i64 =
            connection.query_row("SELECT sum(x + y) FROM a", [], |row| row.get(0)).unwrap();
        assert_eq!(sum, 6);
    }

    #[test]
    fn failed_step_changes_nothing() {
        let mut connection = Connection::open_in_memory().unwrap();
        migrate(&mut connection, &["CREATE TABLE a (x);"]).unwrap();
        let steps = ["CREATE TABLE a (x);", "CREATE TABLE b (x);", "nonsense"];
        assert!(migrate(&mut connection, &steps).is_err());
        assert_eq!(version(&connection), 1);
        assert!(connection.execute_batch("SELECT * FROM b").is_err());
    }

    #[test]
    fn newer_file_is_refused_and_left_alone() {
        let dir = TempDir::new();
        let path = dir.path().join("history.db");
        open(&path).unwrap().pragma_update(None, "user_version", 99).unwrap();
        assert!(matches!(open(&path), Err(Error::NewerVersion { found: 99, .. })));
        assert_eq!(version(&Connection::open(&path).unwrap()), 99);
    }
}
