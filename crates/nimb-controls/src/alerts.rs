//! Keeps the system from playing its own sound for a notification.
//!
//! macOS plays the sounds of notifications at the volume of its alerts, so they are silent while
//! that is off. A file remembers what it was, and it comes back even after a crash.

use std::{
    fs, io,
    path::{Path, PathBuf},
    process::Command,
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    thread,
};

use nimb_core::files;

/// Whether the system can be kept from it.
pub const AVAILABLE: bool = cfg!(target_os = "macos");

const PROGRAM: &str = "/usr/bin/osascript";
const READ: &str = "alert volume of (get volume settings)";

/// The volume of the alerts from 0 to 100.
trait Volume: Send + Sync {
    fn read(&self) -> io::Result<u32>;
    fn write(&self, volume: u32) -> io::Result<()>;
}

struct System;

impl Volume for System {
    fn read(&self) -> io::Result<u32> {
        let text = run(READ)?;
        text.trim().parse().map_err(io::Error::other)
    }

    fn write(&self, volume: u32) -> io::Result<()> {
        run(&format!("set volume alert volume {volume}")).map(drop)
    }
}

/// The only public way to this volume.
fn run(script: &str) -> io::Result<String> {
    let output = Command::new(PROGRAM).args(["-e", script]).output()?;
    if !output.status.success() {
        return Err(io::Error::other(format!("osascript ended with {}", output.status)));
    }
    String::from_utf8(output.stdout).map_err(io::Error::other)
}

struct State {
    /// Exists while the volume is off because of us, and holds what it was.
    file: PathBuf,
    volume: Box<dyn Volume>,
    muted: AtomicBool,
    /// One change at a time. The last wish counts.
    turn: Mutex<()>,
}

impl State {
    fn follow(&self) -> io::Result<()> {
        let _turn = self.turn.lock().unwrap_or_else(PoisonError::into_inner);
        if self.muted.load(Ordering::Acquire) { self.mute() } else { self.restore() }
    }

    fn mute(&self) -> io::Result<()> {
        let now = self.volume.read()?;
        if now == 0 {
            // By us before a crash, or by the user. Then there is nothing to remember.
            return Ok(());
        }
        files::write_atomic(&self.file, now.to_string().as_bytes())?;
        self.volume.write(0)
    }

    fn restore(&self) -> io::Result<()> {
        let before = match fs::read_to_string(&self.file) {
            Ok(text) => text.trim().parse::<u32>().unwrap_or(100).min(100),
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
            Err(error) => return Err(error),
        };
        // Otherwise the user has chosen another one in the meantime.
        if self.volume.read()? == 0 {
            self.volume.write(before)?;
        }
        fs::remove_file(&self.file)
    }
}

/// Turns the alerts of the system off and on. Does nothing on other systems.
pub struct Alerts(Option<Arc<State>>);

impl Alerts {
    /// `file` remembers the volume. Without one, nothing is ever changed.
    pub fn new(file: Option<&Path>) -> Self {
        Self(file.filter(|_| AVAILABLE).map(|file| Arc::new(State::new(file, Box::new(System)))))
    }

    /// Returns at once, because the helper of the system needs a moment.
    pub fn set_muted(&self, muted: bool) {
        let Some(state) = &self.0 else { return };
        let changed = state.muted.swap(muted, Ordering::AcqRel) != muted;
        // The file is there when an earlier run could not bring the volume back.
        if !changed && (muted || !state.file.exists()) {
            return;
        }
        let state = Arc::clone(state);
        thread::spawn(move || {
            if let Err(error) = state.follow() {
                nimb_core::log_error!("cannot change the volume of the alerts: {error}");
            }
        });
    }

    /// What the volume was before it was turned off here. `None` while the system plays its own
    /// sounds, or if the user has turned them off.
    pub fn volume_before(&self) -> Option<u32> {
        let state = self.0.as_ref().filter(|state| state.muted.load(Ordering::Acquire))?;
        fs::read_to_string(&state.file).ok()?.trim().parse().ok()
    }

    /// Before the program ends. Waits until the volume is back.
    pub fn restore(&self) {
        let Some(state) = &self.0 else { return };
        state.muted.store(false, Ordering::Release);
        if let Err(error) = state.follow() {
            nimb_core::log_error!("cannot bring back the volume of the alerts: {error}");
        }
    }
}

impl State {
    fn new(file: &Path, volume: Box<dyn Volume>) -> Self {
        Self {
            file: file.to_owned(),
            volume,
            muted: AtomicBool::new(false),
            turn: Mutex::default(),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::AtomicU32;

    use super::*;

    struct Sample(Arc<AtomicU32>);

    impl Volume for Sample {
        fn read(&self) -> io::Result<u32> {
            Ok(self.0.load(Ordering::Relaxed))
        }

        fn write(&self, volume: u32) -> io::Result<()> {
            self.0.store(volume, Ordering::Relaxed);
            Ok(())
        }
    }

    #[test]
    fn the_volume_comes_back() {
        let folder = std::env::temp_dir().join(format!("nimb-alerts-{}", std::process::id()));
        files::create_private_dir(&folder).unwrap();
        let file = folder.join("alert-volume");
        let level = Arc::new(AtomicU32::new(67));
        let state = || State::new(&file, Box::new(Sample(level.clone())));
        let is = |volume| assert_eq!(level.load(Ordering::Relaxed), volume);
        let first = state();
        first.follow().unwrap();
        is(67);
        first.muted.store(true, Ordering::Relaxed);
        first.follow().unwrap();
        is(0);
        first.follow().unwrap();
        assert_eq!(Alerts(Some(Arc::new(first))).volume_before(), Some(67));

        // It has crashed. The next one either goes on or brings the volume back.
        let second = state();
        second.muted.store(true, Ordering::Relaxed);
        second.follow().unwrap();
        is(0);
        second.muted.store(false, Ordering::Relaxed);
        second.follow().unwrap();
        is(67);
        assert!(!file.exists());
        assert_eq!(Alerts(Some(Arc::new(state()))).volume_before(), None);

        // The user moves the slider while it is off.
        second.muted.store(true, Ordering::Relaxed);
        second.follow().unwrap();
        level.store(40, Ordering::Relaxed);
        second.muted.store(false, Ordering::Relaxed);
        second.follow().unwrap();
        is(40);
        assert!(!file.exists());

        // It was off before, and it stays off.
        level.store(0, Ordering::Relaxed);
        second.muted.store(true, Ordering::Relaxed);
        second.follow().unwrap();
        second.muted.store(false, Ordering::Relaxed);
        second.follow().unwrap();
        is(0);
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn without_a_file_nothing_is_changed() {
        let alerts = Alerts::new(None);
        alerts.set_muted(true);
        alerts.restore();
        assert!(alerts.0.is_none());
    }
}
