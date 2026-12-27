//! A sound that the user has chosen for notifications.
//!
//! The system plays its own alerts at a volume of their own, and that is off while NimbTray plays
//! something else instead. So this one goes to the speakers directly.

use std::{
    cell::{Cell, RefCell},
    path::{Path, PathBuf},
    time::Duration,
};

use objc2::{AllocAnyThread, rc::Retained};
use objc2_app_kit::NSSound;
use objc2_foundation::{NSString, NSURL};
use slint::Timer;

const SYSTEM: &str = "/System/Library/Sounds";
/// Below the home folder.
const OWN: &str = "Library/Sounds";
/// A whole song is no signal.
const LONGEST: Duration = Duration::from_secs(10);
/// Until the last tone is really out.
const REST: Duration = Duration::from_millis(300);

thread_local! {
    static PLAYING: RefCell<Option<Retained<NSSound>>> = const { RefCell::new(None) };
    /// Which one it is, so that the end of an older one does not end it.
    static TURN: Cell<u32> = const { Cell::new(0) };
}

/// The names of the sounds that come with the system.
pub fn tunes() -> Vec<String> {
    let files = std::fs::read_dir(SYSTEM).into_iter().flatten().flatten();
    let name = |path: PathBuf| Some(path.file_stem()?.to_str()?.to_owned());
    let mut names: Vec<_> = files.filter_map(|file| name(file.path())).collect();
    names.sort_unstable();
    names
}

/// Plays a sound of the system by its name, or a file. False if there is no such sound.
pub fn play_tune(tune: &str, volume: f32) -> bool {
    let Some(file) = find(tune) else { return false };
    let url = NSURL::fileURLWithPath(&NSString::from_str(&file.to_string_lossy()));
    let sound = NSSound::initWithContentsOfURL_byReference(NSSound::alloc(), &url, true);
    let Some(sound) = sound else { return false };
    sound.setVolume(volume.clamp(0.0, 1.0));
    if !sound.play() {
        return false;
    }
    let length = Duration::try_from_secs_f64(sound.duration()).unwrap_or(LONGEST);
    if let Some(before) = PLAYING.replace(Some(sound)) {
        before.stop();
    }
    let turn = TURN.get().wrapping_add(1);
    TURN.set(turn);
    // It holds a part of the audio system for as long as it lives.
    Timer::single_shot(length.min(LONGEST) + REST, move || {
        if TURN.get() == turn
            && let Some(sound) = PLAYING.take()
        {
            sound.stop();
        }
    });
    true
}

fn find(tune: &str) -> Option<PathBuf> {
    let path = Path::new(tune);
    if path.is_absolute() {
        return path.is_file().then(|| path.to_owned());
    }
    // A name and not a way out of the folder.
    if tune.is_empty() || tune.contains('/') {
        return None;
    }
    let own = std::env::home_dir().map(|home| home.join(OWN));
    let folders = [Some(PathBuf::from(SYSTEM)), own];
    let file = |folder: PathBuf| folder.join(format!("{tune}.aiff"));
    folders.into_iter().flatten().map(file).find(|file| file.is_file())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sounds_of_the_system_are_found() {
        let names = tunes();
        assert!(names.iter().any(|name| name == "Glass"), "{names:?}");
        assert!(names.iter().all(|name| find(name).is_some()));
        assert_eq!(find("/System/Library/Sounds/Glass.aiff"), find("Glass"));
        for missing in ["", "No such sound", "../Sounds/Glass", "/nowhere/Glass.aiff"] {
            assert_eq!(find(missing), None, "{missing}");
        }
    }
}
