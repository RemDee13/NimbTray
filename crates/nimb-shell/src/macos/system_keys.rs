//! What the user can reach with keys of the system: pictures of the screen, "Do Not Disturb" and the
//! lock. Needs the permission for accessibility.
//!
//! The user can change those keys and turn them off, so they are looked up every time.

use std::{thread, time::Duration};

use nimb_core::{
    quick::Shot,
    shortcut::{Key, Shortcut},
};
use objc2_core_foundation::{
    CFArray, CFBoolean, CFDictionary, CFNumber, CFPreferencesAppSynchronize,
    CFPreferencesCopyAppValue, CFRetained, CFString, CFType,
};
use objc2_core_graphics::CGEventFlags;

use super::{
    ax::Element,
    keys::keys_allowed,
    messages::process,
    open_address,
    typing::{press, press_keys},
};
use crate::SystemAction;

pub const LOCKS: bool = true;

const STORE: &str = "com.apple.symbolichotkeys";
const LIST: &str = "AppleSymbolicHotKeys";
/// In the place of a key, for an entry without one.
const NO_KEY: i64 = 65_535;

const FINDER: &str = "com.apple.finder";
/// The entry in the menu of the apple, in every language.
const LOCK: &str = "_lockScreenRequested:";
const PRESS: &str = "AXPress";

/// Draws the cross and the frames for a picture.
const PICTURES: &str = "com.apple.screencaptureui";
const SPACE: u16 = 49;
/// How often, and how many times, it is looked for.
const LOOK: Duration = Duration::from_millis(50);
const LOOKS: usize = 30;
/// It listens a moment after it has started.
const READY: Duration = Duration::from_millis(250);

/// The number of the entry, and its keys as long as nobody has touched it.
fn entry(action: SystemAction) -> (u16, Option<&'static str>) {
    match action {
        SystemAction::Picture { shot: Shot::Screen, to_file: true } => (28, Some("shift+cmd+3")),
        SystemAction::Picture { shot: Shot::Screen, to_file: false } => {
            (29, Some("ctrl+shift+cmd+3"))
        }
        SystemAction::Picture { to_file: true, .. } => (30, Some("shift+cmd+4")),
        SystemAction::Picture { to_file: false, .. } => (31, Some("ctrl+shift+cmd+4")),
        SystemAction::DoNotDisturb => (175, None),
    }
}

/// `None` where the user has turned them off or has never chosen any.
pub fn system_keys(action: SystemAction) -> Option<Shortcut> {
    let (number, usual) = entry(action);
    let store = CFString::from_static_str(STORE);
    CFPreferencesAppSynchronize(&store);
    let list = CFPreferencesCopyAppValue(&CFString::from_static_str(LIST), &store);
    match list.as_deref().and_then(|list| value(list, &number.to_string())) {
        Some(entry) => {
            let (on, numbers) = read(&entry)?;
            if on { chosen(numbers) } else { None }
        }
        None => usual?.parse().ok(),
    }
}

/// From a dictionary with names.
fn value(dictionary: &CFType, name: &str) -> Option<CFRetained<CFType>> {
    let dictionary = dictionary.downcast_ref::<CFDictionary>()?;
    // SAFETY: a file of settings has only strings as names, and objects as values.
    let dictionary = unsafe { dictionary.cast_unchecked::<CFString, CFType>() };
    dictionary.get(&CFString::from_str(name))
}

/// Whether it is on, and its three numbers: the character, the key and what is held.
fn read(entry: &CFType) -> Option<(bool, [i64; 3])> {
    let on = value(entry, "enabled")?;
    let on = on.downcast_ref::<CFBoolean>().map_or_else(
        || on.downcast_ref::<CFNumber>().and_then(CFNumber::as_i64) == Some(1),
        CFBoolean::as_bool,
    );
    let keys = value(entry, "value")?;
    let numbers = value(&keys, "parameters")?;
    let numbers = numbers.downcast_ref::<CFArray>()?;
    // SAFETY: a file of settings has only objects in its lists.
    let numbers = unsafe { numbers.cast_unchecked::<CFType>() };
    let number = |index| numbers.get(index)?.downcast_ref::<CFNumber>()?.as_i64();
    Some((on, [number(0)?, number(1)?, number(2)?]))
}

fn chosen([_, key, held]: [i64; 3]) -> Option<Shortcut> {
    if key == NO_KEY {
        return None;
    }
    let key = Key::from_mac(key.try_into().ok()?)?;
    let held = CGEventFlags(held.try_into().ok()?);
    Some(Shortcut {
        control: held.contains(CGEventFlags::MaskControl),
        option: held.contains(CGEventFlags::MaskAlternate),
        shift: held.contains(CGEventFlags::MaskShift),
        command: held.contains(CGEventFlags::MaskCommand),
        key,
    })
}

/// False without the permission or without keys.
pub fn press_system_keys(action: SystemAction) -> bool {
    let done = system_keys(action).is_some_and(|keys| press_keys(&keys));
    if done && matches!(action, SystemAction::Picture { shot: Shot::Window, .. }) {
        choose_window();
    }
    done
}

/// The space bar changes from an area to a window. It must not end up in a text, so it is pressed
/// only when the system has begun with the picture.
fn choose_window() {
    let wait = || {
        let begun = (0..LOOKS).any(|_| {
            thread::sleep(LOOK);
            process(PICTURES).is_some()
        });
        if begun {
            thread::sleep(READY);
            press(SPACE, CGEventFlags::empty());
        }
    };
    // Without a thread the user presses it.
    let _ = thread::Builder::new().name("picture".into()).spawn(wait);
}

/// Where the user turns those keys on.
pub fn open_system_keys() -> bool {
    open_address("x-apple.systempreferences:com.apple.Keyboard-Settings.extension?Shortcuts")
}

/// Chooses the entry in the menu of the apple, so it does not matter which keys it has. False
/// without the permission.
pub fn lock_screen() -> bool {
    // The answer of another program can take a while.
    let lock = || {
        if !lock_entry().is_some_and(|entry| entry.perform(PRESS)) {
            nimb_core::log_error!("cannot lock the screen");
        }
    };
    keys_allowed() && thread::Builder::new().name("lock".into()).spawn(lock).is_ok()
}

/// The Finder always runs, and the menu of the apple is the same everywhere.
fn lock_entry() -> Option<Element> {
    let inside = |element: &Element| element.values(&["AXChildren"]).elements(0);
    let finder = Element::program(process(FINDER)?)?;
    let is_bar = |part: &Element| part.values(&["AXRole"]).text(0) == "AXMenuBar";
    let bar = inside(&finder).into_iter().find(is_bar)?;
    let menu = inside(inside(&bar).first()?).into_iter().next()?;
    inside(&menu).into_iter().find(|entry| entry.values(&["AXIdentifier"]).text(0) == LOCK)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    const SHOTS: [Shot; 3] = [Shot::Area, Shot::Window, Shot::Screen];

    #[test]
    fn the_numbers_of_the_system_are_keys() {
        // As macOS writes them for a picture of an area into the clipboard.
        let keys = chosen([52, 21, 1_441_792]).unwrap();
        assert_eq!(keys, "ctrl+shift+cmd+4".parse().unwrap());
        assert_eq!(chosen([NO_KEY, NO_KEY, 0]), None, "on, but without a key");
        assert_eq!(chosen([0, -1, 0]), None);
        assert_eq!(chosen([0, 21, -1]), None);
    }

    #[test]
    fn every_picture_has_usual_keys() {
        for shot in SHOTS {
            for to_file in [true, false] {
                let (_, keys) = entry(SystemAction::Picture { shot, to_file });
                let keys: Shortcut = keys.unwrap().parse().unwrap();
                assert_eq!(keys.control, !to_file, "with Control it goes into the clipboard");
            }
        }
    }

    #[test]
    #[ignore = "reads the keys of this computer, and the menu of the Finder with the permission"]
    fn what_this_computer_has() {
        for shot in SHOTS {
            for to_file in [true, false] {
                let keys = system_keys(SystemAction::Picture { shot, to_file });
                println!("{shot:?}, file {to_file}: {:?}", keys.map(|keys| keys.symbols()));
            }
        }
        println!("Do Not Disturb: {:?}", system_keys(SystemAction::DoNotDisturb));
        let start = std::time::Instant::now();
        println!("lock: {}, {:?}", lock_entry().is_some(), start.elapsed());
    }
}
