//! How the panel opens and closes, and what its home page holds.

use serde::{Deserialize, Serialize};

/// Which display the island and the panel are on.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum OnDisplay {
    /// The one with the camera, or else the one with the menu bar.
    #[default]
    Main,
    /// The one where the user works.
    Pointer,
}

/// The page that is in front when the panel opens.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum FirstPage {
    Home,
    /// The one from the last time.
    #[default]
    Last,
}

/// A line of the home page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum HomePart {
    /// Battery, processor and memory.
    Readings,
    Music,
    /// Volume and brightness.
    Levels,
    Awake,
    Timer,
    Limits,
}

impl HomePart {
    /// The order of a new installation.
    pub const ALL: [Self; 6] =
        [Self::Readings, Self::Music, Self::Levels, Self::Awake, Self::Timer, Self::Limits];
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct PanelRules {
    /// How long the pointer has to rest on the upper edge, in tenths of a second.
    pub open_after: u32,
    pub display: OnDisplay,
    pub first_page: FirstPage,
    /// Whether the panel goes when the pointer has left it. Without a choice only a panel that the
    /// pointer has opened does.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub close_on_leave: Option<bool>,
    /// The lines of the home page from top to bottom, see [`Self::order`].
    pub home: Vec<HomePart>,
    /// Those of them that are not shown.
    pub hidden: Vec<HomePart>,
}

impl Default for PanelRules {
    fn default() -> Self {
        Self {
            open_after: 1,
            display: OnDisplay::default(),
            first_page: FirstPage::default(),
            close_on_leave: None,
            home: HomePart::ALL.to_vec(),
            hidden: Vec::new(),
        }
    }
}

impl PanelRules {
    /// Every line once, also when the file repeats one or comes from a version that had fewer.
    pub fn order(&self) -> Vec<HomePart> {
        let mut order = Vec::with_capacity(HomePart::ALL.len());
        for part in self.home.iter().chain(&HomePart::ALL) {
            if !order.contains(part) {
                order.push(*part);
            }
        }
        order
    }

    pub fn shows(&self, part: HomePart) -> bool {
        !self.hidden.contains(&part)
    }

    pub fn show(&mut self, part: HomePart, shown: bool) {
        self.hidden.retain(|hidden| *hidden != part);
        if !shown {
            self.hidden.push(part);
        }
    }

    /// Takes a line to another place, and the ones in between move up or down.
    pub fn move_part(&mut self, from: usize, to: usize) {
        let mut order = self.order();
        if from < order.len() && to < order.len() {
            let part = order.remove(from);
            order.insert(to, part);
            self.home = order;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_line_is_there_once() {
        use HomePart::{Awake, Levels, Limits, Music, Readings, Timer};

        let mut rules = PanelRules { home: vec![Timer, Music, Timer], ..PanelRules::default() };
        assert_eq!(rules.order(), [Timer, Music, Readings, Levels, Awake, Limits]);
        rules.move_part(0, 5);
        assert_eq!(rules.order(), [Music, Readings, Levels, Awake, Limits, Timer]);
        rules.move_part(5, 1);
        assert_eq!(rules.order(), [Music, Timer, Readings, Levels, Awake, Limits]);
        rules.move_part(1, 6);
        assert_eq!(rules.order(), [Music, Timer, Readings, Levels, Awake, Limits], "no such place");
    }

    #[test]
    fn a_hidden_line_keeps_its_place() {
        let mut rules = PanelRules::default();
        rules.show(HomePart::Music, false);
        rules.show(HomePart::Music, false);
        assert_eq!(rules.hidden, [HomePart::Music]);
        assert_eq!(rules.order(), HomePart::ALL);
        assert!(!rules.shows(HomePart::Music) && rules.shows(HomePart::Timer));
        rules.show(HomePart::Music, true);
        assert!(rules.shows(HomePart::Music));
    }
}
