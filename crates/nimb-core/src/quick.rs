//! The buttons on the home page that do one thing each: which there are, in which order, and how
//! many stand beside each other.

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::wheel::{self, Button, Item};

/// How many buttons are on without a choice of the user.
const FIRST: usize = 6;
/// More than the ready ones together with a few dozen programs is not a list any more.
const MOST: usize = 64;

/// What a press on "Screenshot" takes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Shot {
    #[default]
    Area,
    Window,
    Screen,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct QuickButtons {
    /// In the order of the user, see [`Self::order`].
    #[serde(deserialize_with = "known_buttons")]
    pub items: Vec<Button>,
    /// Those that are on. Without a choice the first ones that work on this computer.
    #[serde(
        serialize_with = "write_items",
        deserialize_with = "read_items",
        skip_serializing_if = "Option::is_none"
    )]
    pub shown: Option<Vec<Item>>,
    /// How many are beside each other. The others go into the next row.
    pub in_row: u32,
    pub captions: bool,
    pub shot: Shot,
    /// The picture goes to the desktop and not to the clipboard.
    pub shot_to_file: bool,
    /// The length of the timer that a press starts, in minutes.
    pub minutes: u32,
}

impl Default for QuickButtons {
    fn default() -> Self {
        Self {
            items: Self::READY.map(Button::from).to_vec(),
            shown: None,
            in_row: 6,
            captions: true,
            shot: Shot::default(),
            shot_to_file: false,
            minutes: 25,
        }
    }
}

impl QuickButtons {
    /// The buttons of a new installation, in their order.
    pub const READY: [Item; 20] = [
        Item::Microphone,
        Item::KeysLight,
        Item::Focus,
        Item::Dark,
        Item::ScreenOff,
        Item::Screenshot,
        Item::ScreenText,
        Item::Lock,
        Item::NightShift,
        Item::Timer,
        Item::Awake,
        Item::SoundOutput,
        Item::Emoji,
        Item::Phrases,
        Item::Cleaning,
        Item::Presenting,
        Item::Relief,
        Item::PlayPause,
        Item::PreviousTrack,
        Item::NextTrack,
    ];
    pub const FEWEST_IN_ROW: u32 = 2;
    pub const MOST_IN_ROW: u32 = 12;
    pub const LONGEST: u32 = 180;

    /// Every button once, also when the file repeats one or comes from a version that had fewer.
    pub fn order(&self) -> Vec<Button> {
        let mut order: Vec<Button> = Vec::with_capacity(self.items.len().max(Self::READY.len()));
        let ready = Self::READY.map(Button::from);
        for button in self.items.iter().chain(&ready) {
            if !order.iter().any(|known| known.item == button.item) {
                order.push(button.clone());
            }
        }
        order
    }

    /// The ones that are on. `works` tells what this computer can do.
    pub fn row(&self, works: impl Fn(&Item) -> bool) -> Vec<Button> {
        let wanted = |item: &Item| self.shown.as_ref().is_none_or(|shown| shown.contains(item));
        // The answer of the computer can take a moment, so nobody asks about what is off.
        let order = self.order().into_iter();
        let order = order.filter(|button| wanted(&button.item) && works(&button.item));
        order.take(if self.shown.is_some() { MOST } else { FIRST }).collect()
    }

    pub fn show(&mut self, item: &Item, on: bool, works: impl Fn(&Item) -> bool) {
        let mut shown = self.chosen(works);
        shown.retain(|known| known != item);
        if on {
            shown.push(item.clone());
        }
        self.shown = Some(shown);
    }

    /// Takes a button to another place. Both places count only what works here, as the user sees
    /// it.
    pub fn move_button(&mut self, from: usize, to: usize, works: impl Fn(&Item) -> bool) {
        let mut order = self.order();
        let places: Vec<_> = (0..order.len()).filter(|index| works(&order[*index].item)).collect();
        let (Some(from), Some(to)) = (places.get(from), places.get(to)) else { return };
        // Without a choice the first ones are on, and moving one is no wish to change that.
        self.shown = Some(self.chosen(&works));
        let button = order.remove(*from);
        order.insert(*to, button);
        self.items = order;
    }

    /// A program, a page or keys of the user's own. It is on at once.
    pub fn add(&mut self, button: Button, works: impl Fn(&Item) -> bool) {
        let mut order = self.order();
        if order.len() >= MOST {
            return;
        }
        let item = button.item.clone();
        if !order.iter().any(|known| known.item == item) {
            order.push(button);
            self.items = order;
        }
        self.show(&item, true, works);
    }

    /// Only what the user has added can go. A ready button is switched off instead.
    pub fn remove(&mut self, item: &Item) {
        if !Self::READY.contains(item) {
            self.items.retain(|button| button.item != *item);
            if let Some(shown) = &mut self.shown {
                shown.retain(|known| known != item);
            }
        }
    }

    pub fn columns(&self) -> u32 {
        self.in_row.clamp(Self::FEWEST_IN_ROW, Self::MOST_IN_ROW)
    }

    pub fn timer_minutes(&self) -> u32 {
        self.minutes.clamp(1, Self::LONGEST)
    }

    fn chosen(&self, works: impl Fn(&Item) -> bool) -> Vec<Item> {
        match &self.shown {
            Some(shown) => shown.clone(),
            None => self.row(works).into_iter().map(|button| button.item).collect(),
        }
    }
}

fn known_buttons<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<Button>, D::Error> {
    wheel::plain_buttons(deserializer, MOST)
}

fn read_items<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<Vec<Item>>, D::Error> {
    known_buttons(deserializer)
        .map(|buttons| Some(buttons.into_iter().map(|button| button.item).collect()))
}

fn write_items<S: Serializer>(items: &Option<Vec<Item>>, serializer: S) -> Result<S::Ok, S::Error> {
    serializer.collect_seq(items.iter().flatten().map(ToString::to_string))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn all(_: &Item) -> bool {
        true
    }

    /// As long as nobody has allowed what needs more than open functions of the system.
    fn few(item: &Item) -> bool {
        use Item::{Dark, Focus, KeysLight, Lock, NightShift, ScreenText, Screenshot};
        ![KeysLight, Focus, Dark, Screenshot, ScreenText, Lock, NightShift].contains(item)
    }

    fn items(buttons: &[Button]) -> Vec<Item> {
        buttons.iter().map(|button| button.item.clone()).collect()
    }

    #[test]
    fn the_first_six_that_work_are_on() {
        let buttons = QuickButtons::default();
        assert_eq!(items(&buttons.row(all)), QuickButtons::READY[..6]);
        use Item::{Awake, Emoji, Microphone, ScreenOff, SoundOutput, Timer};
        let here = [Microphone, ScreenOff, Timer, Awake, SoundOutput, Emoji];
        assert_eq!(items(&buttons.row(few)), here);
    }

    #[test]
    fn a_switch_changes_only_its_own_button() {
        let mut buttons = QuickButtons::default();
        buttons.show(&Item::Microphone, false, all);
        assert_eq!(items(&buttons.row(all)), QuickButtons::READY[1..6]);
        buttons.show(&Item::Timer, true, all);
        assert_eq!(buttons.row(all).len(), 6);
        buttons.show(&Item::Microphone, true, all);
        assert_eq!(buttons.row(all)[0].item, Item::Microphone, "its place is still the first");
        for item in QuickButtons::READY {
            buttons.show(&item, false, all);
        }
        assert!(buttons.row(all).is_empty(), "all of them may go");
    }

    #[test]
    fn moving_counts_only_what_the_user_sees() {
        let mut buttons = QuickButtons::default();
        let before = items(&buttons.row(few));
        buttons.move_button(1, 0, few);
        let after = items(&buttons.row(few));
        assert_eq!(after[..2], [Item::ScreenOff, Item::Microphone]);
        assert_eq!(after[2..], before[2..], "the same ones are on");
        let order = buttons.order();
        buttons.move_button(0, 99, few);
        assert_eq!(buttons.order(), order, "no such place");
        assert_eq!(order.len(), QuickButtons::READY.len());
    }

    #[test]
    fn own_buttons_come_and_go_and_ready_ones_stay() {
        let mut buttons = QuickButtons::default();
        let link = Item::Link("https://example.com".into());
        buttons.add(link.clone().into(), all);
        buttons.add(link.clone().into(), all);
        assert_eq!(buttons.order().len(), QuickButtons::READY.len() + 1);
        assert_eq!(buttons.row(all).last().map(|button| &button.item), Some(&link));
        buttons.remove(&link);
        buttons.remove(&Item::Microphone);
        assert_eq!(items(&buttons.order()), QuickButtons::READY);
        assert!(!buttons.shown.unwrap().contains(&link));
    }

    #[test]
    fn a_file_keeps_everything_and_loses_what_nobody_knows() {
        let mut buttons = QuickButtons { in_row: 4, captions: false, ..Default::default() };
        buttons.add(Item::Open("/Applications/Example.app".into()).into(), all);
        let text = toml::to_string(&buttons).unwrap();
        assert_eq!(toml::from_str::<QuickButtons>(&text).unwrap(), buttons);
        let later = "items = [\"teleport\", \"timer\", \"folder\", \"timer\"]\n\
                     shown = [\"teleport\", \"timer\"]\n";
        let buttons: QuickButtons = toml::from_str(later).unwrap();
        assert_eq!(items(&buttons.items), [Item::Timer, Item::Timer]);
        assert_eq!(items(&buttons.row(all)), [Item::Timer]);
        assert_eq!(buttons.order().len(), QuickButtons::READY.len());
    }

    #[test]
    fn numbers_stay_in_their_range() {
        let of = |in_row, minutes| {
            let buttons = QuickButtons { in_row, minutes, ..Default::default() };
            (buttons.columns(), buttons.timer_minutes())
        };
        assert_eq!(of(0, 0), (2, 1));
        assert_eq!(of(8, 40), (8, 40));
        assert_eq!(of(900, 900), (12, 180));
    }
}
