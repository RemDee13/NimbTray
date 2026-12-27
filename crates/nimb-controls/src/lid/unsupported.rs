//! Not implemented yet for this system.

use std::{io, path::Path};

/// Cannot be created here.
pub struct Hold(std::convert::Infallible);

impl Hold {
    pub fn new(
        _program: &Path,
        _folder: &Path,
        _told: impl FnOnce(bool) + Send + 'static,
    ) -> io::Result<Self> {
        Err(io::ErrorKind::Unsupported.into())
    }

    pub fn end(self) {
        match self.0 {}
    }

    pub fn leave(self) {
        match self.0 {}
    }
}

pub fn is_portable() -> bool {
    false
}

pub fn is_left_over(_folder: &Path) -> bool {
    false
}

pub fn is_allowed() -> bool {
    false
}

pub fn permission_script() -> String {
    String::new()
}

pub fn removal_script(_held: bool) -> String {
    String::new()
}

pub fn keep(_folder: &Path) -> io::Result<()> {
    Err(io::ErrorKind::Unsupported.into())
}
