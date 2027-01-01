//! Finds, checks and installs a new version of NimbTray. `docs/updates.md` says why it works this
//! way.
//!
//! Nothing here runs by itself, and every function waits for its result. Checking and preparing
//! belong on a thread of their own.

#[cfg(any(windows, test))]
mod exchange;
mod fetch;
pub mod handover;
#[cfg(target_os = "macos")]
mod install;
#[cfg(not(any(target_os = "macos", windows)))]
#[path = "no_install.rs"]
mod install;
mod manifest;
mod origin;
#[cfg(any(target_os = "macos", windows, test))]
mod package;
mod signature;
mod state;
#[cfg(test)]
mod tests;
#[cfg(any(target_os = "macos", windows, test))]
mod tool;

use std::{
    path::PathBuf,
    sync::{
        Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, SystemTime},
};

#[cfg(windows)]
pub use exchange::Prepared;
#[cfg(not(windows))]
pub use install::Prepared;
pub use manifest::Release;
use nimb_core::version::Version;
pub use origin::Origin;
use state::State;

/// Every release is there, and people read there what is new.
pub const RELEASES: &str = "https://github.com/RemDee13/NimbTray/releases/latest";

const REPOSITORY: &str = "https://github.com/RemDee13/NimbTray";
/// The working key and the spare one, which has never been used.
const KEYS: [&str; 2] = [
    "RWQOntxP+rwt0sCneIN+BRUFMWMWA4mbhP4LbgUnh1Q+/XoF8riW93tJ",
    "RWTINrTqbwh815Jmy9ntEYfggXaGBcILMptfq8zS90ReWBV0XTyH9Yxq",
];
/// Set only while a trial build is compiled: an address on this computer and a public key,
/// separated by a space. `cargo xtask package` takes it away, so no release has it.
const TRIAL: Option<&str> = option_env!("NIMBTRAY_TRIAL_UPDATES");
/// Nobody has seen it on the computer of a user of Windows yet. Until then only trial builds do it
/// there, see `docs/updates.md`.
#[cfg(windows)]
const REPLACES_ITSELF: bool = TRIAL.is_some();

const PAUSE: Duration = Duration::from_secs(24 * 60 * 60);
const MANIFEST: &str = "update.toml";
/// Far more than both small files need.
const LARGEST_TEXT: u64 = 64 * 1024;
const PATIENCE: Duration = Duration::from_secs(20);

/// What the user has to know. The details go to the error output.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Problem {
    /// No connection, or GitHub did not have the file.
    NoAnswer,
    /// The signature is not ours, or the file is not what the signed list promises.
    NotVerified,
    /// The files could not be replaced. The old version is still there.
    NotInstalled,
    /// Windows or an antivirus program does not let the new version run. The old one is still there.
    Blocked,
}

/// Where new versions come from, and whose signature they need.
struct Source {
    repository: String,
    keys: Vec<String>,
    /// The only protocol that is allowed, also after a redirect.
    protocol: &'static str,
}

impl Source {
    fn new(trial: Option<&str>) -> Self {
        if let Some((repository, key)) = trial.and_then(|trial| trial.split_once(' ')) {
            return Self {
                repository: repository.into(),
                keys: vec![key.into()],
                protocol: "=http",
            };
        }
        Self {
            repository: REPOSITORY.into(),
            keys: KEYS.map(Into::into).into(),
            protocol: "=https",
        }
    }
}

pub struct Updates {
    /// The private data folder.
    folder: PathBuf,
    /// The last check in seconds, for when it cannot be written there.
    checked: AtomicU64,
    source: Source,
    current: Version,
    /// A new version is being prepared, so what lies beside the program is no leftover.
    #[cfg_attr(not(any(windows, test)), allow(dead_code))]
    in_use: Mutex<bool>,
}

impl Updates {
    pub fn new(folder: PathBuf) -> Self {
        Self::with(folder, Source::new(TRIAL), Version::current())
    }

    fn with(folder: PathBuf, source: Source, current: Version) -> Self {
        let (checked, in_use) = (AtomicU64::default(), Mutex::default());
        Self { folder, checked, source, current, in_use }
    }

    /// Downloads and checks `release`. The running `program` stays as it is.
    #[cfg(windows)]
    pub fn prepare(
        &self,
        release: &Release,
        program: &std::path::Path,
    ) -> Result<Prepared, Problem> {
        exchange::prepare(self, release, program)
    }

    /// Removes what the last update has left beside `program`. It waits until the old version has
    /// ended. Call it only when this version has shown that it runs.
    #[cfg(windows)]
    pub fn remove_leftovers(&self, program: &std::path::Path) {
        exchange::remove_leftovers(self, program);
    }

    /// Whether the last check was long enough ago. A check that failed counts too.
    pub fn is_due(&self, now: SystemTime) -> bool {
        let stored = State::load(&self.folder).checked;
        let last = stored.max(self.checked.load(Ordering::Relaxed));
        let last = SystemTime::UNIX_EPOCH + Duration::from_secs(last);
        // A time in the future means that the clock was wrong once.
        now.duration_since(last).map_or(true, |passed| passed >= PAUSE)
    }

    /// The new version that the last check found, without asking again.
    pub fn known(&self) -> Option<Release> {
        let state = State::load(&self.folder);
        self.read(state.manifest.as_deref()?, &state)
    }

    /// Asks GitHub for a new version.
    pub fn check(&self, now: SystemTime) -> Result<Option<Release>, Problem> {
        let mut state = State::load(&self.folder);
        state.checked = now.duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default().as_secs();
        self.checked.store(state.checked, Ordering::Relaxed);
        let answer = self.ask(state.manifest.as_deref());
        if let Ok(text) = &answer {
            state.manifest = Some(text.clone());
        }
        if let Err(error) = state.save(&self.folder) {
            nimb_core::log_error!("cannot remember the check for updates: {error}");
        }
        answer.map(|text| self.read(&text, &state))
    }

    /// The list of the newest release, with a signature that has been checked.
    fn ask(&self, accepted: Option<&str>) -> Result<String, Problem> {
        let path = format!("releases/latest/download/{MANIFEST}");
        let text = fetch::text(&self.source, &path, LARGEST_TEXT, PATIENCE)?;
        if accepted == Some(&text) {
            return Ok(text);
        }
        let signature =
            fetch::text(&self.source, &format!("{path}.minisig"), LARGEST_TEXT, PATIENCE)?;
        signature::check(&self.source.keys, &signature, &mut text.as_bytes())?;
        Ok(text)
    }

    fn read(&self, text: &str, state: &State) -> Option<Release> {
        manifest::read(text, manifest::PACKAGE, manifest::system())
            .filter(|release| release.version > self.current)
            .map(|release| {
                let failed_before = state.failed == Some(release.version.to_string());
                Release { failed_before, blocked: failed_before && state.blocked, ..release }
            })
    }
}
