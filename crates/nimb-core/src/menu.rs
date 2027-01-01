//! The menu under the icon in the menu bar.

use serde::{Deserialize, Serialize};

use crate::panel::{complete, moved};

/// A row of the menu that leads to a function. The settings and the way out are always there.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum MenuPart {
    Awake,
    Notices,
    Timer,
    Limits,
    Sound,
    Capsule,
    Presenting,
    Wheel,
    Clipboard,
}

impl MenuPart {
    /// The order of a new installation.
    pub const ALL: [Self; 9] = [
        Self::Awake,
        Self::Notices,
        Self::Timer,
        Self::Limits,
        Self::Sound,
        Self::Capsule,
        Self::Presenting,
        Self::Wheel,
        Self::Clipboard,
    ];
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Menu {
    /// From top to bottom, see [`Self::order`].
    pub rows: Vec<MenuPart>,
    /// Those of them that are not shown. What they lead to goes on as before.
    pub hidden: Vec<MenuPart>,
}

impl Default for Menu {
    fn default() -> Self {
        Self { rows: MenuPart::ALL.to_vec(), hidden: Vec::new() }
    }
}

impl Menu {
    /// Every row once, also when the file repeats one or comes from a version that had fewer.
    pub fn order(&self) -> Vec<MenuPart> {
        complete(&self.rows, &MenuPart::ALL)
    }

    pub fn shows(&self, part: MenuPart) -> bool {
        !self.hidden.contains(&part)
    }

    pub fn show(&mut self, part: MenuPart, shown: bool) {
        self.hidden.retain(|hidden| *hidden != part);
        if !shown {
            self.hidden.push(part);
        }
    }

    /// Puts a row where another one is now. Places would not do, because a system without some of
    /// the functions offers fewer rows.
    pub fn move_row(&mut self, row: MenuPart, to: MenuPart) {
        let order = self.order();
        let place = |part| order.iter().position(|other| *other == part);
        if let (Some(from), Some(to)) = (place(row), place(to))
            && let Some(order) = moved(order, from, to)
        {
            self.rows = order;
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use MenuPart::{Awake, Capsule, Clipboard, Limits, Notices, Presenting, Sound, Timer, Wheel};

    use super::*;

    #[test]
    fn every_row_is_there_once() {
        let mut menu = Menu { rows: vec![Timer, Notices, Timer], ..Menu::default() };
        let order = [Timer, Notices, Awake, Limits, Sound, Capsule, Presenting, Wheel, Clipboard];
        assert_eq!(menu.order(), order);
        menu.move_row(Clipboard, Awake);
        let order = [Timer, Notices, Clipboard, Awake, Limits, Sound, Capsule, Presenting, Wheel];
        assert_eq!(menu.order(), order);
        menu.move_row(Timer, Awake);
        let order = [Notices, Clipboard, Awake, Timer, Limits, Sound, Capsule, Presenting, Wheel];
        assert_eq!(menu.order(), order);
        assert_eq!(Menu::default().order(), MenuPart::ALL);
    }

    #[test]
    fn a_hidden_row_keeps_its_place() {
        let mut menu = Menu::default();
        menu.show(Timer, false);
        menu.show(Timer, false);
        assert!(!menu.shows(Timer) && menu.shows(Awake));
        assert_eq!(menu.hidden, [Timer]);
        menu.show(Timer, true);
        assert_eq!(menu, Menu::default());
    }

    #[test]
    fn the_file_can_be_read_again() {
        let mut menu = Menu::default();
        menu.move_row(Wheel, Awake);
        menu.show(Capsule, false);
        let text = toml::to_string(&menu).unwrap();
        assert_eq!(toml::from_str::<Menu>(&text).unwrap(), menu);
        assert_eq!(toml::from_str::<Menu>("").unwrap(), Menu::default());
    }
}
