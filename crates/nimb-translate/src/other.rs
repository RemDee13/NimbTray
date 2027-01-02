//! A system that does not translate. Windows at least knows languages, and Linux their names.

use crate::Reply;

pub fn translates() -> bool {
    false
}

#[derive(Debug, Default)]
pub struct Session {}

impl Session {
    pub fn translate(&self, _text: &str, _from: &str, _to: &str) -> Reply {
        Reply::Cannot
    }

    pub fn can(&self, _from: &str, _to: &str) -> bool {
        false
    }

    pub fn ready(&self, _languages: &[&str]) -> Vec<String> {
        Vec::new()
    }

    #[cfg(windows)]
    pub fn detect(&self, text: &str, likely: &[&str], others: &[&str]) -> Option<String> {
        use nimb_core::search::translate::same;

        /// Windows needs a sentence, and says something wrong for most words.
        const SHORTEST: usize = 20;
        if text.chars().count() < SHORTEST {
            return None;
        }
        let known = |found: &String| {
            let mut all = likely.iter().chain(others);
            all.find(|language| same(language, found)).map(|language| (*language).to_owned())
        };
        nimb_system::languages_of(text).iter().find_map(known)
    }

    #[cfg(not(windows))]
    pub fn detect(&self, _text: &str, _likely: &[&str], _others: &[&str]) -> Option<String> {
        None
    }

    pub fn speaks(&self, _language: &str) -> bool {
        false
    }

    pub fn say(&self, _text: &str, _language: &str, _volume: f32) -> bool {
        false
    }

    pub fn end(&self) {}
}

pub fn name(language: &str, shown_in: &str) -> Option<String> {
    #[cfg(any(windows, target_os = "linux"))]
    return nimb_system::language_name(language, shown_in);
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        let _ = (language, shown_in);
        None
    }
}
