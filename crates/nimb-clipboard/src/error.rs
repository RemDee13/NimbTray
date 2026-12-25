use std::{fmt, io};

pub type Result<T, E = Error> = std::result::Result<T, E>;

/// Messages never contain clipboard text, note text or file names, so they are safe to log.
#[derive(Debug)]
pub enum Error {
    Io(io::Error),
    Database(rusqlite::Error),
    /// The file was written by a newer version of the app and was left untouched.
    NewerVersion {
        found: i64,
        supported: i64,
    },
    /// The file exists but is not in a format this crate wrote.
    Corrupt,
    NotFound,
    /// Nothing worth storing, such as an empty text.
    Empty,
    TooLarge {
        size: u64,
        limit: u64,
    },
    /// A relative path, or a path that is not valid Unicode.
    InvalidPath,
    InvalidImage,
    /// The entry has no text form.
    NoPlainText,
    /// macOS allows clipboard access from the main thread only.
    NotMainThread,
    /// This operating system or clipboard does not offer the operation.
    Unsupported(&'static str),
    /// An operating system call failed.
    Platform(&'static str),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(f, "file error: {error}"),
            Self::Database(error) => write!(f, "database error: {error}"),
            Self::NewerVersion { found, supported } => {
                write!(f, "data version {found} is newer than the supported version {supported}")
            }
            Self::Corrupt => f.write_str("the data file is damaged"),
            Self::NotFound => f.write_str("not found"),
            Self::Empty => f.write_str("nothing to store"),
            Self::TooLarge { size, limit } => {
                write!(f, "{size} bytes is over the limit of {limit} bytes")
            }
            Self::InvalidPath => f.write_str("the path is relative or not valid Unicode"),
            Self::InvalidImage => f.write_str("the image cannot be read"),
            Self::NoPlainText => f.write_str("the entry has no text form"),
            Self::NotMainThread => f.write_str("must be called on the main thread"),
            Self::Unsupported(what) => write!(f, "not supported: {what}"),
            Self::Platform(what) => write!(f, "system call failed: {what}"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            Self::Database(error) => Some(error),
            _ => None,
        }
    }
}

impl From<io::Error> for Error {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

impl From<rusqlite::Error> for Error {
    fn from(error: rusqlite::Error) -> Self {
        match error {
            rusqlite::Error::QueryReturnedNoRows => Self::NotFound,
            error => Self::Database(error),
        }
    }
}
