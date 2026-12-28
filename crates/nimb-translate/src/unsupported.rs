use crate::Answer;

pub fn is_available() -> bool {
    false
}

#[derive(Debug, Default)]
pub struct Session;

impl Session {
    pub fn translate(&self, _text: &str, _from: &str, _to: &str) -> Answer {
        Answer::Unknown
    }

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
    #[cfg(windows)]
    return nimb_system::language_name(language, shown_in);
    #[cfg(not(windows))]
    {
        let _ = (language, shown_in);
        None
    }
}
