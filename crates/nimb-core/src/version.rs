//! Versions of NimbTray: three numbers.

use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version(pub u32, pub u32, pub u32);

impl Version {
    /// The version of this build. All crates share it.
    pub fn current() -> Self {
        Self::parse(env!("CARGO_PKG_VERSION")).unwrap_or(Self(0, 0, 0))
    }

    /// Knows only the three numbers. What follows a hyphen or a plus is left out.
    pub fn parse(text: &str) -> Option<Self> {
        let numbers = text.trim().split(['-', '+']).next()?;
        let mut numbers = numbers.split('.').map(|number| number.parse().ok());
        let version = Self(numbers.next()??, numbers.next()??, numbers.next()??);
        numbers.next().is_none().then_some(version)
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.0, self.1, self.2)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_are_compared_as_numbers() {
        assert!(Version::parse("0.10.0") > Version::parse("0.9.1"));
        assert_eq!(Version::parse("1.2.3-rc.1\n"), Some(Version(1, 2, 3)));
        assert_eq!(Version(1, 20, 3).to_string(), "1.20.3");
        for wrong in ["", "1.2", "1.2.3.4", "1.x.3", "-1.2.3", "Unreleased"] {
            assert_eq!(Version::parse(wrong), None, "{wrong}");
        }
    }
}
