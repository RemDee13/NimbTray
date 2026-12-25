//! How well the current system supports a capability.

/// Every platform module reports this, so the interface can hide or explain a control.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Support {
    Full,
    /// Works with a restriction. The text is a short English explanation.
    Limited(String),
    Unavailable(String),
}

impl Support {
    pub fn is_available(&self) -> bool {
        !matches!(self, Self::Unavailable(_))
    }
}
