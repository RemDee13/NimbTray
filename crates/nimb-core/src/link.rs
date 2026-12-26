//! Which addresses the application opens.

/// Whether this is the address of a web page.
///
/// Only these are opened. An address of another kind can start a program with chosen arguments,
/// connect to a server or change a setting, and it can come from any page or document.
pub fn is_web(text: &str) -> bool {
    let after = |scheme: &str| {
        let (start, rest) = text.split_at_checked(scheme.len())?;
        start.eq_ignore_ascii_case(scheme).then_some(rest)
    };
    after("https://").or_else(|| after("http://")).is_some_and(|rest| {
        rest.starts_with(|c: char| c.is_alphanumeric() || c == '[')
            && !rest.contains(|c: char| c.is_whitespace() || c.is_control())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_web_pages_are_opened() {
        for web in [
            "https://example.com",
            "http://example.com/a?b=1&c=2#d",
            "HTTPS://Example.com",
            "https://пример.рф/путь",
            "http://127.0.0.1:8080/",
            "http://[::1]/",
        ] {
            assert!(is_web(web), "{web}");
        }
        for other in [
            "",
            "https",
            "https://",
            "https:///etc/hosts",
            "https:example.com",
            "https://example.com and more",
            "https://example.com\n",
            " https://example.com",
            "file:///etc/hosts",
            "smb://server/folder",
            "ssh://server",
            "mailto:someone@example.com",
            "javascript:alert(1)",
            "shortcuts://run-shortcut?name=a",
            "x-apple.systempreferences:com.apple.preference.security",
            "ms-settings:privacy",
            "httpsx://example.com",
            "пример",
        ] {
            assert!(!is_web(other), "{other}");
        }
    }
}
