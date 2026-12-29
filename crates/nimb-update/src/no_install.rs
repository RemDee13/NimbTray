//! On this system NimbTray does not replace itself, see `docs/updates.md`.

use std::{ffi::OsString, path::Path};

use nimb_core::version::Version;

use crate::{Problem, Release, Updates};

/// Never exists here.
pub enum Prepared {}

impl Updates {
    pub fn prepare(&self, _release: &Release, _app: &Path) -> Result<Prepared, Problem> {
        Err(Problem::NotInstalled)
    }
}

impl Prepared {
    pub fn version(&self) -> Version {
        match *self {}
    }

    pub fn install(self, _arguments: &[OsString]) {
        match self {}
    }
}
