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

/// The address of the page that somebody types, also without its beginning.
pub fn typed(text: &str) -> Option<String> {
    let text = text.trim();
    if is_web(text) {
        return Some(text.to_owned());
    }
    let page = format!("https://{text}");
    let host = text.split(['/', '?', '#', ':']).next().unwrap_or_default();
    // A sentence that ends with a dot, a number and a file name are not meant as one.
    let last = host.rsplit_once('.').map_or("", |(_, last)| last);
    let named = last.chars().count() >= 2 && last.chars().all(char::is_alphabetic);
    let mail = text.contains('@') && !text.contains('/');
    (named && !mail && is_web(&page)).then_some(page)
}

/// The site of an address, without what all of them begin with.
pub fn host(address: &str) -> &str {
    let rest = address.split_once("://").map_or(address, |(_, rest)| rest);
    let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let host = host.rsplit_once('@').map_or(host, |(_, host)| host);
    host.strip_prefix("www.").unwrap_or(host)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_is_typed_without_its_beginning() {
        for (text, page) in [
            (" https://example.com/a ", "https://example.com/a"),
            ("rust-lang.org/learn", "https://rust-lang.org/learn"),
            ("пример.рф", "https://пример.рф"),
            ("example.com:8080/a?b", "https://example.com:8080/a?b"),
        ] {
            assert_eq!(typed(text).as_deref(), Some(page), "{text}");
        }
        for text in
            ["", "word", "Milk.", "3.14", "two words.com", "a@example.com", "smb://a.example"]
        {
            assert_eq!(typed(text), None, "{text}");
        }
    }

    #[test]
    fn a_site_is_known_by_its_host() {
        assert_eq!(host("https://www.example.com/a?b"), "example.com");
        assert_eq!(host("https://me@maps.example.com"), "maps.example.com");
    }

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
