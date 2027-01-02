//! The keys that do something from every application.

use std::{
    cell::{Cell, RefCell},
    env,
    path::PathBuf,
    rc::Rc,
};

use nimb_core::{
    settings::{KeyAction, Settings},
    shortcut::Shortcut,
};
use nimb_shell::{HotKey, KeyAnswer, Purpose};
use nimb_ui::{ShortcutOf, Shortcuts};
use slint::ComponentHandle;

use crate::{
    controller::{Controller, later},
    layouts,
    load::relieves,
};

struct Registered {
    action: KeyAction,
    keys: Shortcut,
    /// No other application gets them.
    alone: bool,
    /// `None` means that another application has the keys.
    held: Option<HotKey>,
}

#[derive(Default)]
pub struct HotKeys {
    registered: RefCell<Vec<Registered>>,
    paused: Cell<bool>,
}

impl HotKeys {
    pub fn apply(&self, controller: &Rc<Controller>, settings: &Settings) {
        if self.paused.get() {
            return;
        }
        let wanted = |action| {
            let runs = match action {
                KeyAction::Search => settings.modules.search,
                KeyAction::Wheel => settings.modules.wheel,
                KeyAction::ScreenText => settings.modules.screen_text && nimb_shell::READS_TEXT,
                KeyAction::Cleaning => nimb_shell::SHIELDS,
                KeyAction::Relief => relieves() && settings.modules.system,
                KeyAction::Presenting => nimb_shell::SEES_INPUT,
                KeyAction::Window(_) => layouts::are_on(settings),
                KeyAction::Laser => controller.presenter().can_point(&settings.presenting),
                _ => true,
            };
            settings.keys(action).filter(|_| runs)
        };
        // A copy for a picture must not take the keys away from the program that the user works with.
        let alone = |action| {
            action == KeyAction::Search && settings.search.alone && !controller.is_sample()
        };
        let mut registered = self.registered.borrow_mut();
        // The old ones go first, because one may want the keys that another had. Keys that another
        // application had can be free by now, so they are tried again.
        registered.retain(|now| {
            now.held.is_some()
                && wanted(now.action) == Some(now.keys)
                && now.alone == alone(now.action)
        });
        for action in settings.key_actions() {
            let Some(keys) = wanted(action) else { continue };
            if registered.iter().any(|now| now.action == action) {
                continue;
            }
            let weak = Rc::downgrade(controller);
            let press = move || later(&weak, move |controller| controller.act(action));
            let alone = alone(action);
            let text = controller.panel().global::<Shortcuts>().invoke_title(row(action)).into();
            let purpose = Purpose { id: action.name(), text };
            let held = HotKey::chosen(&keys, purpose, alone, press);
            registered.push(Registered { action, keys, alone, held });
        }
    }

    /// While new keys are chosen, the old ones have to arrive in the window that asks.
    pub fn pause(&self) {
        self.paused.set(true);
        self.registered.take();
    }

    /// Call [`Self::apply`] after it.
    pub fn resume(&self) {
        self.paused.set(false);
    }

    /// Another application has the keys.
    pub fn is_taken(&self, action: KeyAction) -> bool {
        // There the user decides, and nobody else knows.
        if nimb_shell::keys_by_command() {
            return false;
        }
        let registered = self.registered.borrow();
        let now = registered.iter().find(|now| now.action == action);
        now.is_some_and(|now| {
            now.held.as_ref().is_none_or(|held| held.answer() == KeyAnswer::Taken)
        })
    }

    /// Those that the user does not want the desktop to give.
    pub fn refused(&self) -> Vec<KeyAction> {
        let registered = self.registered.borrow();
        let is_refused = |now: &&Registered| {
            now.held.as_ref().is_some_and(|held| held.answer() == KeyAnswer::Refused)
        };
        registered.iter().filter(is_refused).map(|now| now.action).collect()
    }
}

/// Does in the running program what the command of [`command`] names. `None` for other arguments.
pub fn helper(mut arguments: impl Iterator<Item = String>) -> Option<bool> {
    if !cfg!(target_os = "linux") || arguments.next()? != ACT {
        return None;
    }
    let name = arguments.next().unwrap_or_default();
    if KeyAction::from_name(&name).is_none() {
        let names: Vec<_> = KeyAction::ALL.iter().map(|action| action.name()).collect();
        eprintln!("{ACT} needs one of these: {}", names.join(", "));
        return Some(false);
    }
    let done = nimb_shell::ask_running(&name);
    if !done {
        eprintln!("NimbTray is not running");
    }
    Some(done)
}

const ACT: &str = "--act";

/// What the user gives to a key in the settings of a desktop that tells no program about keys.
pub fn command(action: KeyAction) -> Option<String> {
    // The program inside of an AppImage has another place at every start.
    let program = env::var_os("APPIMAGE").map(PathBuf::from).or_else(|| env::current_exe().ok())?;
    Some(format!("{} {ACT} {}", quoted(program.to_str()?), action.name()))
}

/// As a shell wants it.
fn quoted(path: &str) -> String {
    let is_plain = |letter: char| letter.is_alphanumeric() || "/._-+".contains(letter);
    if path.chars().all(is_plain) {
        path.to_owned()
    } else {
        format!("'{}'", path.replace('\'', r"'\''"))
    }
}

/// The row of the settings for it.
pub fn row(action: KeyAction) -> ShortcutOf {
    match action {
        KeyAction::Panel => ShortcutOf::Panel,
        KeyAction::Search => ShortcutOf::Search,
        KeyAction::Wheel => ShortcutOf::Wheel,
        KeyAction::Picker => ShortcutOf::Picker,
        KeyAction::Awake => ShortcutOf::Awake,
        KeyAction::Timer => ShortcutOf::Timer,
        KeyAction::Clipboard => ShortcutOf::Clipboard,
        KeyAction::Note => ShortcutOf::Note,
        KeyAction::Microphone => ShortcutOf::Microphone,
        KeyAction::ScreenText => ShortcutOf::ScreenText,
        KeyAction::Cleaning => ShortcutOf::Cleaning,
        KeyAction::Relief => ShortcutOf::Relief,
        KeyAction::Presenting => ShortcutOf::Presenting,
        KeyAction::Laser => ShortcutOf::Laser,
        KeyAction::Window(_) => ShortcutOf::Place,
    }
}

/// What belongs to such a row. `None` for the places of windows, which share one.
pub fn action(row_of: ShortcutOf) -> Option<KeyAction> {
    KeyAction::ALL.into_iter().find(|action| row(*action) == row_of)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_command_works_from_every_folder() {
        assert_eq!(quoted("/usr/bin/nimbtray"), "/usr/bin/nimbtray");
        assert_eq!(quoted("/home/me/My apps/it's"), r"'/home/me/My apps/it'\''s'");
        let command = command(KeyAction::ScreenText).unwrap_or_default();
        assert!(command.ends_with(" --act screen-text"), "{command}");
    }

    #[test]
    fn every_action_has_its_row() {
        for one in KeyAction::ALL {
            assert_eq!(action(row(one)), Some(one));
        }
        assert_eq!(action(ShortcutOf::Item), None);
        assert_eq!(action(ShortcutOf::Place), None);
    }
}
