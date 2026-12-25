//! Compares versions such as `2.1.273`.

/// The first word that looks like a version. Tools add their name before or after it.
pub fn find(text: &[u8]) -> Option<String> {
    let text = String::from_utf8_lossy(text);
    let mut words = text.split_whitespace().map(|word| word.trim_start_matches('v'));
    words.find(|word| parts(word).is_some()).map(str::to_owned)
}

/// An unknown form counts as new, because a wrong "too old" would stop a working tool.
pub fn is_older(found: &str, needed: &str) -> bool {
    match (parts(found), parts(needed)) {
        (Some(found), Some(needed)) => found < needed,
        _ => false,
    }
}

fn parts(version: &str) -> Option<[u32; 3]> {
    let mut parts = version.split(['.', '-', '+']).map(|part| part.parse().ok());
    Some([parts.next()??, parts.next()??, parts.next()??])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions() {
        assert_eq!(find(b"2.1.116 (Claude Code)\n").as_deref(), Some("2.1.116"));
        assert_eq!(find(b"agy version v1.5.32\n").as_deref(), Some("1.5.32"));
        assert_eq!(find(b"0.180.0-alpha.5.1").as_deref(), Some("0.180.0-alpha.5.1"));
        assert_eq!(find(b"no version"), None);
        assert!(is_older("2.1.116", "2.1.273"));
        assert!(is_older("1.99.0", "2.0.0"));
        assert!(!is_older("2.1.273", "2.1.273"));
        assert!(!is_older("2.10.0", "2.9.0"));
        assert!(!is_older("next", "2.9.0"));
    }
}
