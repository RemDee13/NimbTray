//! The languages of the interface.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Language {
    #[default]
    System,
    English,
    German,
    Spanish,
    French,
    Italian,
    Polish,
    Portuguese,
    Turkish,
    Russian,
    Ukrainian,
    Thai,
    Chinese,
    Japanese,
    Korean,
}

impl Language {
    /// In the order of the list in the settings, without the choice of the system.
    pub const ALL: [Self; 14] = [
        Self::English,
        Self::German,
        Self::Spanish,
        Self::French,
        Self::Italian,
        Self::Polish,
        Self::Portuguese,
        Self::Turkish,
        Self::Russian,
        Self::Ukrainian,
        Self::Thai,
        Self::Chinese,
        Self::Japanese,
        Self::Korean,
    ];

    /// The folder with its texts. The originals are English and have none.
    pub fn code(self) -> &'static str {
        match self {
            Self::System | Self::English => "",
            Self::German => "de",
            Self::Spanish => "es",
            Self::French => "fr",
            Self::Italian => "it",
            Self::Polish => "pl",
            Self::Portuguese => "pt-BR",
            Self::Turkish => "tr",
            Self::Russian => "ru",
            Self::Ukrainian => "uk",
            Self::Thai => "th",
            Self::Chinese => "zh-Hans",
            Self::Japanese => "ja",
            Self::Korean => "ko",
        }
    }

    /// As its speakers write it, so that they find it in any language.
    pub fn name(self) -> &'static str {
        match self {
            Self::System => "",
            Self::English => "English",
            Self::German => "Deutsch",
            Self::Spanish => "Español",
            Self::French => "Français",
            Self::Italian => "Italiano",
            Self::Polish => "Polski",
            Self::Portuguese => "Português (Brasil)",
            Self::Turkish => "Türkçe",
            Self::Russian => "Русский",
            Self::Ukrainian => "Українська",
            Self::Thai => "ไทย",
            Self::Chinese => "简体中文",
            Self::Japanese => "日本語",
            Self::Korean => "한국어",
        }
    }

    /// The one that is meant, which is never [`Self::System`]. `wanted` is what the system says,
    /// such as "pt-PT" or "zh_CN.UTF-8".
    pub fn or_system(self, wanted: Option<&str>) -> Self {
        match self {
            Self::System => wanted.map_or(Self::English, Self::of_system),
            other => other,
        }
    }

    fn of_system(name: &str) -> Self {
        let name = name.to_ascii_lowercase();
        let mut parts = name.split(['-', '_', '.', '@']);
        let language = parts.next().unwrap_or_default();
        if language == "zh" {
            // The traditional characters are not there yet, and one is no stand-in for the other.
            let traditional = parts.any(|part| ["hant", "tw", "hk", "mo"].contains(&part));
            return if traditional { Self::English } else { Self::Chinese };
        }
        let speaks = |known: &Self| known.code().split('-').next() == Some(language);
        Self::ALL.into_iter().skip(1).find(speaks).unwrap_or(Self::English)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_language_of_the_system_is_understood() {
        let of = |name| Language::System.or_system(Some(name));
        for (name, language) in [
            ("ru-TH", Language::Russian),
            ("en-US", Language::English),
            ("pt-PT", Language::Portuguese),
            ("de_AT.UTF-8", Language::German),
            ("uk-UA", Language::Ukrainian),
            ("zh-Hans-CN", Language::Chinese),
            ("zh_CN.UTF-8", Language::Chinese),
            ("zh-Hant-TW", Language::English),
            ("zh_HK", Language::English),
            ("ja", Language::Japanese),
            ("sv-SE", Language::English),
            ("C.UTF-8", Language::English),
            ("", Language::English),
        ] {
            assert_eq!(of(name), language, "{name}");
        }
        assert_eq!(Language::System.or_system(None), Language::English);
        assert_eq!(Language::Thai.or_system(Some("ru")), Language::Thai);
    }

    #[test]
    fn each_language_is_there_once() {
        for (index, language) in Language::ALL.into_iter().enumerate() {
            assert!(!language.name().is_empty());
            for other in &Language::ALL[index + 1..] {
                assert_ne!(language.name(), other.name());
                assert_ne!(language.code(), other.code());
            }
        }
    }
}
