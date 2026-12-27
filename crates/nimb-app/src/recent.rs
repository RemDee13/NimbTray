//! What was used last, one line for each, the last one first.

use std::{fs, path::PathBuf};

use nimb_core::{emoji::remember, files};

use crate::modules::report;

#[derive(Debug, Clone)]
pub struct Recent {
    path: Option<PathBuf>,
    most: usize,
}

impl Recent {
    /// Without a folder nothing is remembered.
    pub fn new(folder: Option<&PathBuf>, name: &str, most: usize) -> Self {
        Self { path: folder.map(|folder| folder.join(name)), most }
    }

    pub fn read(&self) -> Vec<String> {
        // Without the file nothing was used yet.
        let text = self.path.as_ref().and_then(|path| fs::read_to_string(path).ok());
        text.unwrap_or_default().lines().take(self.most).map(str::to_owned).collect()
    }

    pub fn add(&self, used: &str) {
        let mut recent = self.read();
        remember(&mut recent, used, self.most);
        self.write(&recent);
    }

    pub fn write(&self, recent: &[String]) {
        let Some(path) = &self.path else { return };
        let kept = if recent.is_empty() {
            files::remove_if_exists(path)
        } else {
            files::write_atomic(path, (recent.join("\n") + "\n").as_bytes())
        };
        report("remember what was used", kept);
    }

    pub fn is_empty(&self) -> bool {
        !self.path.as_ref().is_some_and(|path| path.exists())
    }
}
