use std::fmt;

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// This system or this hardware does not offer the control. The text is a
    /// short English explanation.
    Unavailable(String),
    /// A system call failed. The code is an `OSStatus`, `IOReturn`, `HRESULT`
    /// or Win32 error, depending on the call.
    Os { call: &'static str, code: i32 },
    /// The requested level is not a number.
    InvalidValue,
    /// A handle was used from inside its own change callback.
    Reentrant,
}

impl Error {
    pub(crate) fn unavailable(reason: impl Into<String>) -> Self {
        Self::Unavailable(reason.into())
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unavailable(reason) => f.write_str(reason),
            Self::Os { call, code } => write!(f, "{call} failed with code {code} (0x{code:08X})"),
            Self::InvalidValue => f.write_str("the level is not a number"),
            Self::Reentrant => f.write_str("the handle was used from its own change callback"),
        }
    }
}

impl std::error::Error for Error {}
