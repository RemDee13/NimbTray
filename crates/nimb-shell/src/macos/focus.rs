//! Whether a Focus mode is on. Needs the permission for accessibility.
//!
//! The menu bar has an item for it while one is on. Which one it is stays unknown: the item has the
//! same name for all of them. Only the names that the items have for programs are read. An observer
//! for the whole program behind the menu bar would also bring what happens in other applications,
//! and that is nobody's business here.

use std::{
    sync::mpsc::{self, RecvTimeoutError, Sender},
    thread,
    time::Duration,
};

use super::{
    ax::Element,
    keys::keys_allowed,
    messages::{CLOCK, CLOCK_OWNERS, process},
};

pub const SEES_FOCUS: bool = true;

const FOCUS: &str = "com.apple.menuextra.focusmode";
/// One question to the menu bar. A mode changes a few times a day, so nobody needs it sooner.
const EVERY: Duration = Duration::from_secs(1);
/// How far below its program the clock is.
const DEPTH: usize = 4;

/// Looks from a thread of its own, because a menu bar without an answer would hold up its caller.
pub struct FocusWatch {
    /// The thread ends when this is gone.
    _stop: Sender<()>,
}

impl FocusWatch {
    /// `on_change` comes from another thread, first with how it is now. `None` without the
    /// permission.
    pub fn new(on_change: impl Fn(bool) + Send + 'static) -> Option<Self> {
        if !keys_allowed() {
            return None;
        }
        let (stop, stopped) = mpsc::channel();
        let look = move || {
            let mut bar = Bar::default();
            let mut known = None;
            loop {
                let on = bar.look();
                if on.is_some() && on != known {
                    known = on;
                    on_change(on == Some(true));
                }
                if stopped.recv_timeout(EVERY) != Err(RecvTimeoutError::Timeout) {
                    return;
                }
            }
        };
        thread::Builder::new().name("focus".into()).spawn(look).ok()?;
        Some(Self { _stop: stop })
    }
}

/// One look, for whoever needs it only now. `None` without the permission.
pub fn focus_is_on() -> Option<bool> {
    if keys_allowed() { Bar::default().look() } else { None }
}

/// The part of the menu bar with the items of the system.
#[derive(Default)]
struct Bar {
    holder: Option<Element>,
    items: Vec<Element>,
    on: bool,
}

impl Bar {
    /// `None` while there is no menu bar to ask.
    fn look(&mut self) -> Option<bool> {
        let mut items = self.holder.as_ref().map(items).unwrap_or_default();
        if items.is_empty() {
            // The first time, or the program behind it has started again.
            self.holder = CLOCK_OWNERS
                .iter()
                .find_map(|owner| holder(&Element::program(process(owner)?)?, DEPTH));
            items = self.holder.as_ref().map(self::items)?;
        }
        if items != self.items {
            self.on = items.iter().any(|item| name(item) == FOCUS);
            self.items = items;
        }
        (!self.items.is_empty()).then_some(self.on)
    }
}

fn items(holder: &Element) -> Vec<Element> {
    holder.values(&["AXChildren"]).elements(0)
}

fn name(item: &Element) -> String {
    item.values(&["AXIdentifier"]).text(0)
}

/// Whatever has the clock in it, because the clock is always there.
fn holder(element: &Element, depth: usize) -> Option<Element> {
    let items = items(element);
    if items.iter().any(|item| name(item) == CLOCK) {
        return Some(element.clone());
    }
    if depth == 0 {
        return None;
    }
    items.iter().find_map(|item| holder(item, depth - 1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "reads the menu bar of this computer, needs the permission for accessibility"]
    fn the_menu_bar_tells_whether_a_mode_is_on() {
        let mut bar = Bar::default();
        let first = bar.look();
        assert!(first.is_some(), "no clock was found in the menu bar");
        let start = std::time::Instant::now();
        for _ in 0..100 {
            assert_eq!(bar.look(), first);
        }
        println!("on: {first:?}, one look takes {:?}", start.elapsed() / 100);
    }
}
