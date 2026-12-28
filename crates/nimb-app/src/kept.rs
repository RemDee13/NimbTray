//! One line in a small file that says what runs now, so that the next start can go on with it:
//! after an update, a crash or a restart of the computer. While nothing runs, there is no file.

use std::{cell::RefCell, fs, io, path::PathBuf};

use nimb_core::files;

use crate::modules::report;

pub struct Kept {
    path: Option<PathBuf>,
    /// What the file holds.
    line: RefCell<Option<String>>,
}

impl Kept {
    /// Without a folder nothing is stored.
    pub fn new(folder: Option<PathBuf>, name: &str) -> Self {
        Self { path: folder.map(|folder| folder.join(name)), line: RefCell::default() }
    }

    /// What ran when the app ended.
    pub fn read(&self) -> Option<String> {
        let line = match fs::read_to_string(self.path.as_ref()?) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => return None,
            // A file that makes no sense is replaced or removed by the next change.
            read => read.unwrap_or_default().trim().to_owned(),
        };
        self.line.replace(Some(line.clone()));
        Some(line)
    }

    /// Stores what runs now, if that is something else than before.
    pub fn write(&self, line: Option<String>) {
        let Some(path) = self.path.as_ref().filter(|_| *self.line.borrow() != line) else {
            return;
        };
        let written = match &line {
            Some(line) => files::write_atomic(path, format!("{line}\n").as_bytes()),
            None => files::remove_if_exists(path),
        };
        // What could not be written is tried again with the next change.
        if report("remember what runs", written).is_some() {
            self.line.replace(line);
        }
    }
}
