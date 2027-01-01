//! Writes into the application in front, as if the user had typed it.

use std::{
    collections::VecDeque,
    mem,
    sync::{Mutex, PoisonError},
    thread,
    time::Duration,
};

use nimb_core::shortcut::Shortcut;
use objc2_core_foundation::CFRetained;
use objc2_core_graphics::{CGEvent, CGEventFlags, CGEventTapLocation};

use super::keys::keys_allowed;

/// Some applications lose letters that arrive all at once.
const PAUSE: Duration = Duration::from_millis(3);

const RETURN: u16 = 36;

pub const TYPES: bool = true;

/// The longest text that one press of a key can carry, in units of UTF-16.
const LONGEST_PART: usize = 20;

type Job = Box<dyn FnOnce() + Send>;

/// What is written one after another, aside from the interface, which would stand still during a
/// long text. The thread is there only while there is something to write.
struct Line {
    waiting: Mutex<Waiting>,
}

struct Waiting {
    jobs: VecDeque<Job>,
    works: bool,
}

static LINE: Line = Line::new();

impl Line {
    const fn new() -> Self {
        Self { waiting: Mutex::new(Waiting { jobs: VecDeque::new(), works: false }) }
    }

    /// Runs it after everything that was added before. False if there is no thread for it.
    fn add(&'static self, job: Job) -> bool {
        let mut waiting = self.waiting.lock().unwrap_or_else(PoisonError::into_inner);
        waiting.jobs.push_back(job);
        if mem::replace(&mut waiting.works, true) {
            return true;
        }
        let started = thread::Builder::new().name("typing".into()).spawn(|| self.work());
        if started.is_err() {
            waiting.works = false;
            waiting.jobs.clear();
        }
        started.is_ok()
    }

    fn work(&self) {
        loop {
            let mut waiting = self.waiting.lock().unwrap_or_else(PoisonError::into_inner);
            let Some(job) = waiting.jobs.pop_front() else {
                waiting.works = false;
                return;
            };
            drop(waiting);
            job();
        }
    }
}

/// Cuts a text into pieces that fit into one press, never inside a character.
fn parts(text: &str) -> impl Iterator<Item = &str> {
    let mut rest = text;
    std::iter::from_fn(move || {
        let mut units = 0;
        let end = rest.char_indices().find_map(|(index, letter)| {
            units += letter.len_utf16();
            (units > LONGEST_PART).then_some(index)
        });
        let (part, after) = rest.split_at(end.unwrap_or(rest.len()));
        rest = after;
        (!part.is_empty()).then_some(part)
    })
}

fn event(key: u16, down: bool, flags: CGEventFlags) -> Option<CFRetained<CGEvent>> {
    let event = CGEvent::new_keyboard_event(None, key, down)?;
    // Otherwise the keys that the user still holds would belong to it.
    CGEvent::set_flags(Some(&event), flags);
    Some(event)
}

fn post(event: &CGEvent) {
    CGEvent::post(CGEventTapLocation::SessionEventTap, Some(event));
}

/// The clipboard is not touched. False without [`crate::Permission::Keys`]. Otherwise it is written
/// after what is being written already.
pub fn type_text(text: &str) -> bool {
    let text = text.to_owned();
    keys_allowed() && LINE.add(Box::new(move || write(&text)))
}

fn write(text: &str) {
    // Stops at the first part that cannot be written, because a text with a hole is worse.
    let _ = text.lines().enumerate().all(|(index, line)| {
        // Return alone would send the message in many applications.
        (index == 0 || press(RETURN, CGEventFlags::MaskShift)) && type_line(line)
    });
}

fn type_line(text: &str) -> bool {
    parts(text).all(|part| {
        let letters: Vec<u16> = part.encode_utf16().collect();
        let typed = [true, false].into_iter().all(|down| {
            let Some(event) = event(0, down, CGEventFlags::empty()) else { return false };
            // SAFETY: the pointer and the length belong to the same list, which is copied.
            unsafe {
                CGEvent::keyboard_set_unicode_string(
                    Some(&event),
                    letters.len() as _,
                    letters.as_ptr(),
                );
            }
            post(&event);
            true
        });
        thread::sleep(PAUSE);
        typed
    })
}

pub(super) fn press(key: u16, flags: CGEventFlags) -> bool {
    let pressed = [true, false].into_iter().all(|down| {
        let event = event(key, down, flags);
        event.as_deref().map(post).is_some()
    });
    thread::sleep(PAUSE);
    pressed
}

/// Keys that are sent say themselves what is held with them, so nothing has to be waited for.
pub fn holds_keys() -> bool {
    false
}

/// False without [`crate::Permission::Keys`]. The keys do not overtake a text that is being written.
pub fn press_keys(shortcut: &Shortcut) -> bool {
    let held = [
        (shortcut.control, CGEventFlags::MaskControl),
        (shortcut.option, CGEventFlags::MaskAlternate),
        (shortcut.shift, CGEventFlags::MaskShift),
        (shortcut.command, CGEventFlags::MaskCommand),
    ];
    let flags = held.iter().filter(|(on, _)| *on).map(|(_, flag)| *flag).collect();
    let key = shortcut.key.mac;
    keys_allowed()
        && LINE.add(Box::new(move || {
            press(key, flags);
        }))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::sync::mpsc;

    use super::*;

    #[test]
    fn two_texts_do_not_mix() {
        static LINE: Line = Line::new();
        let (sender, written) = mpsc::channel();
        for text in ["first", "second", "third"] {
            let sender = sender.clone();
            assert!(LINE.add(Box::new(move || {
                for letter in text.chars() {
                    sender.send(letter).unwrap();
                    thread::sleep(Duration::from_millis(1));
                }
            })));
        }
        drop(sender);
        assert_eq!(written.iter().collect::<String>(), "firstsecondthird");
        // The thread is gone afterwards, and another text brings a new one.
        while LINE.waiting.lock().unwrap().works {
            thread::sleep(Duration::from_millis(1));
        }
        let (sender, written) = mpsc::channel();
        assert!(LINE.add(Box::new(move || sender.send(()).unwrap())));
        assert!(written.recv().is_ok());
    }

    #[test]
    fn a_text_is_cut_between_characters() {
        let text = "Привет, это длинное сообщение 👋🏽 с эмодзи";
        let all: Vec<_> = parts(text).collect();
        assert_eq!(all.concat(), text);
        assert!(
            all.len() > 1 && all.iter().all(|part| part.encode_utf16().count() <= LONGEST_PART)
        );
        assert_eq!(parts("").count(), 0);
        assert_eq!(parts(&"a".repeat(LONGEST_PART)).count(), 1);
    }
}
