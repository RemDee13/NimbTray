//! Talks to the program in `helper/`.

use std::{
    env,
    path::{Path, PathBuf},
    process::Command,
    sync::LazyLock,
};

use objc2_foundation::{NSLocale, NSOperatingSystemVersion, NSProcessInfo, NSString};
use serde_json::{Value, json};

use nimb_extras::Process;

use crate::Reply;

const HELPER: &str = "nimbtray-translate";
/// From here on the system translates. The helper also knows languages and voices before that.
const TRANSLATES: NSOperatingSystemVersion =
    NSOperatingSystemVersion { majorVersion: 26, minorVersion: 0, patchVersion: 0 };

#[derive(Debug, Default)]
pub struct Session(Process);

fn path() -> Option<PathBuf> {
    let program = env::current_exe().and_then(|path| path.canonicalize()).ok()?;
    candidates(&program).into_iter().find(|path| path.exists())
}

/// In an application bundle the helper is in `Contents/Helpers`. In a Cargo build it is next to
/// the program.
fn candidates(program: &Path) -> Vec<PathBuf> {
    let mut folders = Vec::new();
    if let Some(folder) = program.parent() {
        if folder.ends_with("Contents/MacOS") {
            folders.push(folder.with_file_name("Helpers"));
        }
        folders.push(folder.to_owned());
    }
    // Test programs are deep inside Cargo's build folder. Released programs must not search
    // folders outside their own bundle.
    if cfg!(debug_assertions) {
        folders.extend(program.ancestors().skip(2).take(4).map(Path::to_owned));
    }
    folders.into_iter().map(|folder| folder.join(HELPER)).collect()
}

impl Session {
    fn ask(&self, wish: &Value) -> Option<(String, String)> {
        self.0.ask(|| path().map(Command::new), wish)
    }

    pub fn translate(&self, text: &str, from: &str, to: &str) -> Reply {
        if !translates() {
            return Reply::Cannot;
        }
        let wish = json!({ "what": "translate", "text": text, "from": from, "to": to });
        let Some((state, text)) = self.ask(&wish) else { return Reply::Failed };
        match &*state {
            "done" => Reply::Done(text),
            "unknown" => Reply::Cannot,
            _ => Reply::Failed,
        }
    }

    /// Whether both languages are here.
    pub fn can(&self, from: &str, to: &str) -> bool {
        let answer = self.ask(&json!({ "what": "can", "from": from, "to": to }));
        translates() && answer.is_some_and(|(state, _)| state == "done")
    }

    /// Those of the languages that are here.
    pub fn ready(&self, languages: &[&str]) -> Vec<String> {
        if !translates() {
            return Vec::new();
        }
        let answer = self.ask(&json!({ "what": "ready", "likely": languages }));
        let list = answer.map(|(_, list)| list).unwrap_or_default();
        list.split_whitespace().map(str::to_owned).collect()
    }

    pub fn detect(&self, text: &str, likely: &[&str], others: &[&str]) -> Option<String> {
        let wish = json!({ "what": "detect", "text": text, "likely": likely, "others": others });
        let (state, language) = self.ask(&wish)?;
        (state == "done").then_some(language)
    }

    pub fn speaks(&self, language: &str) -> bool {
        let answer = self.ask(&json!({ "what": "speaks", "to": language }));
        answer.is_some_and(|(state, _)| state == "done")
    }

    pub fn say(&self, text: &str, language: &str, volume: f32) -> bool {
        let wish = json!({ "what": "say", "text": text, "to": language, "volume": volume });
        self.ask(&wish).is_some_and(|(state, _)| state == "done")
    }

    pub fn end(&self) {
        self.0.end();
    }
}

pub fn translates() -> bool {
    static TRANSLATES_HERE: LazyLock<bool> = LazyLock::new(|| {
        NSProcessInfo::processInfo().isOperatingSystemAtLeastVersion(TRANSLATES) && path().is_some()
    });
    *TRANSLATES_HERE
}

pub fn name(language: &str, shown_in: &str) -> Option<String> {
    let locale = NSLocale::localeWithLocaleIdentifier(&NSString::from_str(shown_in));
    let name = locale.localizedStringForLocaleIdentifier(&NSString::from_str(language));
    let name = name.to_string();
    (!name.is_empty() && name != language).then_some(name)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::{
        sync::Arc,
        thread,
        time::{Duration, Instant},
    };

    use super::*;

    #[test]
    fn a_released_program_looks_only_into_its_bundle() {
        let program = Path::new("/Applications/NimbTray.app/Contents/MacOS/nimbtray");
        let first = &candidates(program)[0];
        assert_eq!(
            first,
            Path::new("/Applications/NimbTray.app/Contents/Helpers/nimbtray-translate")
        );
    }

    #[test]
    fn the_system_names_languages() {
        assert_eq!(name("pt-BR", "ru").as_deref(), Some("португальский (Бразилия)"));
        assert_eq!(name("th", "en").as_deref(), Some("Thai"));
    }

    #[test]
    fn the_language_of_a_word_is_found() {
        if path().is_none() {
            return;
        }
        let session = Session::default();
        let of = |text, home: [&str; 2]| {
            let likely = ["uk", "de", "es", "fr", "it", "pt", "pl", "th", "ja", "zh-Hans"];
            let likely: Vec<_> = home.into_iter().chain(likely).collect();
            session.detect(text, &likely, &["bg", "el", "ka", "cs", "kk"])
        };
        for (text, language) in [
            // Without a hint the system takes this one for Bulgarian.
            ("привет", "ru"),
            ("дякую", "uk"),
            ("hello", "en"),
            ("Bom dia,\n\"tudo\" bem?", "pt"),
            ("สวัสดี", "th"),
            ("გამარჯობა", "ka"),
            ("Dobrý den, jak se máte?", "cs"),
        ] {
            assert_eq!(of(text, ["ru", "en"]).as_deref(), Some(language), "{text}");
        }
        assert_eq!(of("chat", ["en", "es"]).as_deref(), Some("en"));
        // No version of the system knows Greek.
        assert_eq!(session.translate("привет", "ru", "el"), Reply::Cannot);
        assert!(!session.can("en", "el"));
        assert!(!session.ready(&["ru", "el"]).contains(&"el".to_owned()));
    }

    #[test]
    fn nothing_starts_after_the_end() {
        if path().is_none() {
            return;
        }
        let session = Arc::new(Session::default());
        let own = session.clone();
        let start = Instant::now();
        // It asks one thing after the other, as a window that is about to close.
        let asks = thread::spawn(move || {
            while own.detect("привет", &["ru", "en"], &[]).is_some() {
                assert!(start.elapsed() < Duration::from_secs(10));
            }
        });
        thread::sleep(Duration::from_millis(300));
        session.end();
        asks.join().unwrap();
        assert!(session.0.has_ended());
        assert_eq!(session.detect("привет", &["ru", "en"], &[]), None);
    }

    /// Needs the languages of the system, which are not on every computer.
    #[test]
    #[ignore = "translates with the languages of this computer"]
    fn a_word_is_translated() {
        let session = Session::default();
        assert_eq!(session.translate("привет", "ru", "pt-BR"), Reply::Done("olá".to_owned()));
        assert!(session.speaks("pt-BR") && !session.speaks("ka"));
        // Without a sound.
        assert!(session.say("olá, tudo bem?", "pt-BR", 0.0));
        thread::sleep(Duration::from_millis(400));
        assert!(session.say("bom dia, tudo bem?", "pt-BR", 0.0), "another text comes at once");
        thread::sleep(Duration::from_millis(400));
        assert!(!session.say("bom dia, tudo bem?", "pt-BR", 0.0), "the second press ends it");
    }
}
