//! How the panel opens and closes, and what its home page holds.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::settings::Spot;

/// Which displays have the island.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum OnDisplay {
    /// Up to 0.1.2 the file said "main" for everybody who had not chosen the pointer, and the other
    /// displays stayed empty.
    #[default]
    #[serde(alias = "main")]
    All,
    /// Only the one where the user works.
    Pointer,
    /// Only the one with the menu bar.
    #[serde(rename = "primary")]
    Main,
    /// All but [`PanelRules::left_out`].
    Chosen,
}

/// A display that is connected now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Monitor {
    /// Stays the same when the display comes back.
    pub id: String,
    pub name: String,
    /// In pixels.
    pub size: (u32, u32),
    /// The one with the menu bar.
    pub primary: bool,
}

/// Where the island is. One of them is enough to work with, because the pointer is on one display
/// only. The other displays have a picture of it that changes places with it.
#[derive(Debug, PartialEq, Eq)]
pub struct Places<'a> {
    pub island: &'a Monitor,
    pub pictures: Vec<&'a Monitor>,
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
    /// The displays without an island, see [`OnDisplay::Chosen`]. A new one gets it.
    pub left_out: Vec<String>,
    /// Whether notifications come where the user works, and not on the main display.
    pub notices_at_pointer: bool,
    pub first_page: FirstPage,
    /// Whether the panel goes when the pointer has left it. Without a choice only a panel that the
    /// pointer has opened does.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub close_on_leave: Option<bool>,
    /// The lines of the home page from top to bottom, see [`Self::order`].
    pub home: Vec<HomePart>,
    /// Those of them that are not shown.
    pub hidden: Vec<HomePart>,
    /// Where the user has put the island on a display while there were several, by the name that
    /// the system has for the display.
    pub spots: BTreeMap<String, Spot>,
}

impl Default for PanelRules {
    fn default() -> Self {
        Self {
            open_after: 1,
            display: OnDisplay::default(),
            left_out: Vec::new(),
            notices_at_pointer: true,
            first_page: FirstPage::default(),
            close_on_leave: None,
            home: HomePart::ALL.to_vec(),
            hidden: Vec::new(),
            spots: BTreeMap::new(),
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

    /// `wanted` is the display that should have the island, if the user allows it there. Without
    /// one it stays where it is now.
    pub fn places<'a>(
        &self,
        monitors: &'a [Monitor],
        wanted: Option<&str>,
        now: Option<&str>,
    ) -> Option<Places<'a>> {
        let primary = monitors.iter().find(|monitor| monitor.primary).or(monitors.first())?;
        let mut allowed: Vec<_> = match self.display {
            OnDisplay::All | OnDisplay::Pointer => monitors.iter().collect(),
            OnDisplay::Main => vec![primary],
            OnDisplay::Chosen => {
                monitors.iter().filter(|monitor| !self.left_out.contains(&monitor.id)).collect()
            }
        };
        if allowed.is_empty() {
            // Those that the user has chosen are not connected.
            allowed.push(primary);
        }
        let find = |id: Option<&str>| allowed.iter().find(|monitor| Some(&*monitor.id) == id);
        let island = *find(wanted)
            .or_else(|| find(now))
            .or_else(|| find(Some(&primary.id)))
            .or(allowed.first())?;
        allowed.retain(|monitor| self.display != OnDisplay::Pointer && *monitor != island);
        Some(Places { island, pictures: allowed })
    }

    /// Gives a display its island or takes it away. The last one keeps it.
    pub fn allow(&mut self, monitors: &[Monitor], id: &str, on: bool) {
        self.left_out.retain(|left_out| left_out != id);
        let others =
            monitors.iter().any(|monitor| monitor.id != id && !self.left_out.contains(&monitor.id));
        if !on && others {
            self.left_out.push(id.to_owned());
        }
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
#[allow(clippy::unwrap_used)]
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

    fn monitors() -> Vec<Monitor> {
        ["built-in", "desk", "wall"]
            .map(|id| Monitor {
                id: id.to_owned(),
                name: id.to_owned(),
                size: (1920, 1080),
                primary: id == "built-in",
            })
            .to_vec()
    }

    fn placed(rules: &PanelRules, wanted: Option<&str>, now: Option<&str>) -> (String, String) {
        let monitors = monitors();
        let places = rules.places(&monitors, wanted, now).unwrap();
        let ids: Vec<_> = places.pictures.iter().map(|monitor| &*monitor.id).collect();
        (places.island.id.clone(), ids.join(" "))
    }

    fn on(display: OnDisplay, left_out: &[&str]) -> PanelRules {
        let left_out = left_out.iter().map(ToString::to_string).collect();
        PanelRules { display, left_out, ..PanelRules::default() }
    }

    #[test]
    fn every_display_has_the_island_at_first() {
        let rules = PanelRules::default();
        let is = |island: &str, pictures: &str| (island.to_owned(), pictures.to_owned());
        assert_eq!(placed(&rules, None, None), is("built-in", "desk wall"));
        assert_eq!(placed(&rules, Some("desk"), None), is("desk", "built-in wall"));
        assert_eq!(placed(&rules, None, Some("wall")), is("wall", "built-in desk"));
        assert_eq!(placed(&rules, Some("gone"), Some("desk")), is("desk", "built-in wall"));
        assert!(rules.places(&[], None, None).is_none());
        let one = &monitors()[1..2];
        let alone = rules.places(one, Some("built-in"), Some("built-in")).unwrap();
        assert_eq!((alone.island, alone.pictures), (&one[0], vec![]), "no one is the main one");
    }

    #[test]
    fn the_user_decides_which_displays_have_it() {
        let is = |island: &str, pictures: &str| (island.to_owned(), pictures.to_owned());
        assert_eq!(placed(&on(OnDisplay::Pointer, &[]), Some("desk"), None), is("desk", ""));
        assert_eq!(placed(&on(OnDisplay::Main, &[]), Some("desk"), None), is("built-in", ""));
        let chosen = on(OnDisplay::Chosen, &["built-in"]);
        assert_eq!(placed(&chosen, None, None), is("desk", "wall"));
        assert_eq!(placed(&chosen, Some("built-in"), Some("wall")), is("wall", "desk"));
        let away = on(OnDisplay::Chosen, &["built-in", "desk", "wall"]);
        assert_eq!(placed(&away, Some("desk"), None), is("built-in", ""), "better than nowhere");
    }

    #[test]
    fn one_display_keeps_the_island() {
        let (monitors, mut rules) = (monitors(), on(OnDisplay::Chosen, &[]));
        for id in ["built-in", "desk", "wall"] {
            rules.allow(&monitors, id, false);
        }
        assert_eq!(rules.left_out, ["built-in", "desk"]);
        rules.allow(&monitors, "desk", true);
        assert_eq!(rules.left_out, ["built-in"]);
    }

    #[test]
    fn the_only_choice_of_old_versions_means_all_displays() {
        let read = |text: &str| toml::from_str::<PanelRules>(text).unwrap().display;
        assert_eq!(read("display = \"main\""), OnDisplay::All);
        assert_eq!(read("display = \"pointer\""), OnDisplay::Pointer);
        for display in [OnDisplay::All, OnDisplay::Pointer, OnDisplay::Main, OnDisplay::Chosen] {
            assert_eq!(read(&toml::to_string(&on(display, &[])).unwrap()), display);
        }
    }
}
