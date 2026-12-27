//! Everything that a quick button can switch on this computer, whoever carries it out.

use nimb_controls::switches::{Function, Switches, System};
use nimb_core::quick::{QuickButtons, Shot};
use nimb_shell::SystemAction;

/// This computer, with what the user has chosen about its buttons.
#[derive(Debug, Clone, Copy, Default)]
pub struct Computer {
    pub shot: Shot,
    pub shot_to_file: bool,
}

impl From<&QuickButtons> for Computer {
    fn from(quick: &QuickButtons) -> Self {
        Self { shot: quick.shot, shot_to_file: quick.shot_to_file }
    }
}

impl Computer {
    /// What the keys of the system do. Without the permission they cannot be pressed.
    pub fn keys_for(self, function: Function) -> Option<SystemAction> {
        match function {
            Function::Screenshot => {
                Some(SystemAction::Picture { shot: self.shot, to_file: self.shot_to_file })
            }
            Function::Focus => Some(SystemAction::DoNotDisturb),
            _ => None,
        }
    }
}

/// Whether it does something only with the permission for accessibility.
pub fn needs_permission(function: Function) -> bool {
    matches!(function, Function::Lock | Function::Screenshot | Function::Focus)
}

impl Switches for Computer {
    fn has(&self, function: Function) -> bool {
        match function {
            Function::Lock => nimb_shell::LOCKS,
            // With one kind of picture there is something to press, and the others can be chosen.
            Function::Screenshot => [Shot::Area, Shot::Screen].into_iter().any(|shot| {
                [true, false].into_iter().any(|to_file| {
                    nimb_shell::system_keys(SystemAction::Picture { shot, to_file }).is_some()
                })
            }),
            // macOS has an entry for it, but no keys until the user gives it some.
            Function::Focus => nimb_shell::system_keys(SystemAction::DoNotDisturb).is_some(),
            _ => System.has(function),
        }
    }

    fn is_on(&self, function: Function) -> Option<bool> {
        match function {
            Function::Focus => nimb_shell::focus_is_on(),
            _ => System.is_on(function),
        }
    }

    fn press(&self, function: Function) -> bool {
        match (function, self.keys_for(function)) {
            (Function::Lock, _) => nimb_shell::lock_screen(),
            (_, Some(action)) => nimb_shell::press_system_keys(action),
            _ => System.press(function),
        }
    }

    fn level(&self, function: Function) -> Option<f32> {
        System.level(function)
    }

    fn set_level(&self, function: Function, level: f32) -> bool {
        System.set_level(function, level)
    }

    fn is_automatic(&self, function: Function) -> Option<bool> {
        System.is_automatic(function)
    }

    fn set_automatic(&self, function: Function, on: bool) -> bool {
        System.set_automatic(function, on)
    }
}
