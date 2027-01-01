//! Notifications of other applications: what the user can choose about them.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// They come out of the island, and the system does not show them as well.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Messages {
    pub on: bool,
    pub words: Words,
    /// Lines of text at most.
    pub lines: u32,
    pub sound: Sound,
    /// The name of a sound of the system, or the path of a file.
    pub tune: String,
    /// Percent.
    pub volume: u32,
    /// Hours. 0 means until the user clears the list.
    pub keep: u32,
    /// So many can be seen without scrolling.
    pub rows: u32,
    /// The limits of the AI tools above the list.
    pub limits: bool,
    /// How many are new, on the resting island.
    pub count: bool,
    /// Everyone who has sent something so far, and what is different for them. The last one here,
    /// because its entries are tables of the settings file.
    pub apps: Vec<AppRule>,
}

/// How much can be read without opening the application.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Words {
    #[default]
    All,
    /// Who has written, but not what.
    Name,
    /// Only which application it is.
    Nothing,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Sound {
    /// The system plays what the application has chosen.
    #[default]
    System,
    /// NimbTray plays one instead.
    Own,
    Silent,
}

/// Where the notifications of an application go.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Show {
    #[default]
    Banner,
    /// Without a banner.
    List,
    Nothing,
}

/// What is different for one application. Whatever is missing is the same as for all.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct AppRule {
    /// As the system writes it in the notification.
    pub name: String,
    /// Where it is, for its icon.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub program: Option<PathBuf>,
    pub show: Show,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub words: Option<Words>,
    /// Seconds. 0 means until it is pressed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stay: Option<u32>,
    /// Empty for none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tune: Option<String>,
    /// Comes also when the others have to wait.
    pub urgent: bool,
}

impl Default for Messages {
    fn default() -> Self {
        Self {
            on: true,
            words: Words::default(),
            lines: 2,
            sound: Sound::default(),
            tune: "Glass".into(),
            volume: 60,
            keep: 24,
            rows: 4,
            limits: true,
            count: true,
            apps: Vec::new(),
        }
    }
}

impl Messages {
    /// What counts for this application.
    pub fn rule(&self, app: &str) -> AppRule {
        let known = self.apps.iter().find(|rule| rule.name == app).cloned();
        known.unwrap_or_else(|| AppRule { name: app.to_owned(), ..AppRule::default() })
    }

    pub fn change(&mut self, app: &str, change: impl FnOnce(&mut AppRule)) {
        let mut rule = self.rule(app);
        change(&mut rule);
        rule.name = app.to_owned();
        match self.apps.iter_mut().find(|known| known.name == app) {
            Some(known) => *known = rule,
            None => {
                let after = |known: &AppRule| known.name.to_lowercase() > app.to_lowercase();
                let place = self.apps.iter().position(after).unwrap_or(self.apps.len());
                self.apps.insert(place, rule);
            }
        }
    }

    /// Whether this application is on the list already, and at the same place.
    pub fn knows(&self, app: &str, program: Option<&Path>) -> bool {
        let known = self.apps.iter().find(|rule| rule.name == app);
        known.is_some_and(|rule| program.is_none() || rule.program.as_deref() == program)
    }

    /// Of two choices the one for the application counts, as long as there is one.
    pub fn words_of(&self, app: &str) -> Words {
        self.rule(app).words.unwrap_or(self.words)
    }

    /// What NimbTray plays for this application, if it plays anything. `muted` while the system
    /// has to be silent for a time, so that it cannot play the sound of the application.
    pub fn tune_of(&self, app: &str, muted: bool) -> Option<String> {
        let tune = match self.sound {
            Sound::System if !muted => return None,
            Sound::System | Sound::Own => self.rule(app).tune.unwrap_or_else(|| self.tune.clone()),
            Sound::Silent => self.rule(app).tune?,
        };
        (!tune.is_empty()).then_some(tune)
    }

    /// The system must not play its own sound then.
    pub fn mutes_system(&self) -> bool {
        self.on && self.sound != Sound::System
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn every_application_has_one_rule() {
        let mut messages = Messages::default();
        assert_eq!(messages.rule("Mail").show, Show::Banner);
        messages.change("Mail", |rule| rule.show = Show::List);
        messages.change("Chat", |rule| rule.words = Some(Words::Name));
        assert_eq!(messages.rule("Mail").show, Show::List);
        assert_eq!(
            (messages.words_of("Chat"), messages.words_of("Mail")),
            (Words::Name, Words::All)
        );
        messages.words = Words::Nothing;
        assert_eq!(
            (messages.words_of("Chat"), messages.words_of("Mail")),
            (Words::Name, Words::Nothing)
        );
        messages.change("Chat", |rule| rule.name = "Other".into());
        let names: Vec<_> = messages.apps.iter().map(|rule| &*rule.name).collect();
        assert_eq!(names, ["Chat", "Mail"], "in the order of the alphabet");

        let place = Path::new("/Applications/Chat.app");
        assert!(messages.knows("Chat", None) && !messages.knows("Notes", None));
        assert!(!messages.knows("Chat", Some(place)));
        messages.change("Chat", |rule| rule.program = Some(place.into()));
        assert!(messages.knows("Chat", Some(place)));
        assert_eq!(messages.words_of("Chat"), Words::Name, "the rest stays");
    }

    #[test]
    fn a_sound_of_an_application_goes_before_the_common_one() {
        let mut messages = Messages::default();
        messages.change("Chat", |rule| rule.tune = Some("Pop".into()));
        messages.change("Mail", |rule| rule.tune = Some(String::new()));
        assert!(!messages.mutes_system() && messages.tune_of("Chat", false).is_none());
        // The pause of the notifications has turned the sounds of the system off.
        assert_eq!(messages.tune_of("Chat", true).as_deref(), Some("Pop"));
        assert_eq!(messages.tune_of("Notes", true).as_deref(), Some("Glass"));
        assert_eq!(messages.tune_of("Mail", true), None);
        messages.sound = Sound::Own;
        assert!(messages.mutes_system());
        assert_eq!(messages.tune_of("Chat", false).as_deref(), Some("Pop"));
        assert_eq!(messages.tune_of("Mail", false), None);
        assert_eq!(messages.tune_of("Notes", false).as_deref(), Some("Glass"));
        messages.sound = Sound::Silent;
        assert_eq!(messages.tune_of("Chat", false).as_deref(), Some("Pop"));
        assert_eq!(messages.tune_of("Notes", false), None);
        messages.on = false;
        assert!(!messages.mutes_system());
    }

    #[test]
    fn the_file_can_be_read_again() {
        let mut messages = Messages::default();
        messages.change("Chat", |rule| rule.stay = Some(0));
        let text = toml::to_string(&messages).unwrap();
        assert_eq!(toml::from_str::<Messages>(&text).unwrap(), messages);
        assert_eq!(toml::from_str::<Messages>("").unwrap(), Messages::default());
    }
}
