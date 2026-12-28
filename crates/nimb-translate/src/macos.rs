//! Talks to the program in `helper/`.

use std::{
    env,
    io::{BufRead, BufReader, Write},
    mem,
    path::{Path, PathBuf},
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
};

use objc2_foundation::{NSLocale, NSOperatingSystemVersion, NSProcessInfo, NSString};
use serde_json::{Value, json};

use crate::Answer;

const HELPER: &str = "nimbtray-translate";
const SINCE: NSOperatingSystemVersion =
    NSOperatingSystemVersion { majorVersion: 26, minorVersion: 0, patchVersion: 0 };

/// The program while it runs. The child has a lock of its own, so that it can be ended while
/// somebody waits for an answer.
#[derive(Debug)]
struct Helper {
    child: Mutex<Child>,
    pipes: Mutex<(ChildStdin, BufReader<ChildStdout>)>,
}

#[derive(Debug, Default)]
enum State {
    #[default]
    Waits,
    Runs(Arc<Helper>),
    /// Nobody wants an answer any more, so nothing starts again.
    Ended,
}

#[derive(Debug, Default)]
pub struct Session(Mutex<State>);

/// A thread that has failed leaves nothing half done here.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn path() -> Option<PathBuf> {
    if !NSProcessInfo::processInfo().isOperatingSystemAtLeastVersion(SINCE) {
        return None;
    }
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

impl Helper {
    fn start(path: &Path) -> Option<Self> {
        let mut command = Command::new(path);
        // It needs nothing from the surroundings of this program.
        command.env_clear().stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
        let mut child = command.spawn().ok()?;
        let pipes = child.stdin.take().zip(child.stdout.take().map(BufReader::new))?;
        Some(Self { child: Mutex::new(child), pipes: Mutex::new(pipes) })
    }

    fn ask(&self, wish: &Value) -> Option<Value> {
        let (input, output) = &mut *lock(&self.pipes);
        writeln!(input, "{wish}").ok()?;
        input.flush().ok()?;
        let mut line = String::new();
        output.read_line(&mut line).ok()?;
        serde_json::from_str(&line).ok()
    }

    fn end(&self) {
        let mut child = lock(&self.child);
        // It may have ended by itself.
        let _ = child.kill();
        let _ = child.wait();
    }
}

impl Session {
    fn helper(&self) -> Option<Arc<Helper>> {
        let mut state = lock(&self.0);
        match &*state {
            State::Runs(helper) => Some(helper.clone()),
            State::Ended => None,
            State::Waits => {
                let helper = Arc::new(Helper::start(&path()?)?);
                *state = State::Runs(helper.clone());
                Some(helper)
            }
        }
    }

    /// The answer as the helper gives it: what became of the wish, and a text.
    fn ask(&self, wish: &Value) -> Option<(String, String)> {
        let helper = self.helper()?;
        let Some(answer) = helper.ask(wish) else {
            // It is gone, and the next wish starts another one.
            let mut state = lock(&self.0);
            if matches!(&*state, State::Runs(other) if Arc::ptr_eq(other, &helper)) {
                *state = State::Waits;
            }
            drop(state);
            helper.end();
            return None;
        };
        let text = |key: &str| answer.get(key)?.as_str().map(str::to_owned);
        Some((text("state")?, text("text")?))
    }

    pub fn translate(&self, text: &str, from: &str, to: &str) -> Answer {
        let wish = json!({ "what": "translate", "text": text, "from": from, "to": to });
        let Some((state, text)) = self.ask(&wish) else { return Answer::Failed };
        match &*state {
            "done" => Answer::Done(text),
            "missing" => Answer::Missing,
            "unknown" => Answer::Unknown,
            _ => Answer::Failed,
        }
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
        let state = mem::replace(&mut *lock(&self.0), State::Ended);
        if let State::Runs(helper) = state {
            helper.end();
        }
    }
}

/// Nobody ends a session that fails, and a helper must not outlive it.
impl Drop for Session {
    fn drop(&mut self) {
        self.end();
    }
}

pub fn is_available() -> bool {
    path().is_some()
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
        if !is_available() {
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
        assert_eq!(session.translate("привет", "ru", "el"), Answer::Unknown);
    }

    #[test]
    fn a_helper_that_is_gone_is_started_again() {
        if !is_available() {
            return;
        }
        // It ends without an answer.
        let broken = Arc::new(Helper::start(Path::new("/usr/bin/true")).unwrap());
        let session = Session(Mutex::new(State::Runs(broken)));
        assert_eq!(session.translate("привет", "ru", "en"), Answer::Failed);
        assert_eq!(session.detect("привет", &["ru", "en"], &[]).as_deref(), Some("ru"));
    }

    #[test]
    fn nothing_starts_after_the_end() {
        if !is_available() {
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
        assert!(matches!(&*lock(&session.0), State::Ended));
        assert_eq!(session.detect("привет", &["ru", "en"], &[]), None);
    }

    /// Needs the languages of the system, which are not on every computer.
    #[test]
    #[ignore = "translates with the languages of this computer"]
    fn a_word_is_translated() {
        let session = Session::default();
        assert_eq!(session.translate("привет", "ru", "pt-BR"), Answer::Done("olá".to_owned()));
        assert!(session.speaks("pt-BR") && !session.speaks("ka"));
        // Without a sound.
        assert!(session.say("olá, tudo bem?", "pt-BR", 0.0));
        thread::sleep(Duration::from_millis(400));
        assert!(!session.say("olá, tudo bem?", "pt-BR", 0.0), "the second press ends it");
    }
}
