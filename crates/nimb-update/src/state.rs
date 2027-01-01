//! What the updater remembers between two checks.

use std::{fs, io, path::Path};

use nimb_core::files;
use serde::{Deserialize, Serialize};

const FILE: &str = "updates.toml";

#[derive(Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct State {
    /// Seconds since 1970.
    pub checked: u64,
    /// The version that did not start here.
    pub failed: Option<String>,
    /// And the reason was that Windows did not let it run.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub blocked: bool,
    /// The last list with a valid signature.
    pub manifest: Option<String>,
}

impl State {
    /// Without a readable file everything starts anew. Nothing here is worth a message.
    pub fn load(folder: &Path) -> Self {
        let text = fs::read_to_string(folder.join(FILE)).unwrap_or_default();
        toml::from_str(&text).unwrap_or_default()
    }

    pub fn save(&self, folder: &Path) -> io::Result<()> {
        let text = toml::to_string(self).map_err(io::Error::other)?;
        files::write_atomic(&folder.join(FILE), text.as_bytes())
    }
}
