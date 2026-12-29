//! The page about the presenter mode.

use std::rc::{Rc, Weak};

use nimb_core::{
    look::Colour,
    panel::Monitor,
    presenting::{Clicks, HoldKey, Keys, LaserKind, Look, On, Place, Presenting},
};
use nimb_ui::{PresentingOptions, PresentingPart, PresentingSwitch, PresentingTone};
use slint::{Color, ModelRc, SharedString};

use crate::{
    choices::{edit, number},
    colours::stored,
    controller::{Controller, colour, later},
    presenting::{SIGNS, caps, look, sample},
};

/// Names of the lists in the interface, in their order.
const DISPLAYS: [On; 3] = [On::Pointer, On::Main, On::All];
const KEYS: [Keys; 3] = [Keys::All, Keys::Shortcuts, Keys::Nothing];
const LOOKS: [Look; 3] = [Look::Glass, Look::Caps, Look::Plain];
const CLICKS: [Clicks; 4] = [Clicks::Ring, Clicks::Wave, Clicks::Dot, Clicks::Nothing];
const LASERS: [LaserKind; 3] = [LaserKind::Dot, LaserKind::Spotlight, LaserKind::Nothing];

fn at<T: Copy>(list: &[T], index: i32) -> Option<T> {
    list.get(usize::try_from(index).ok()?).copied()
}

/// Behind the end if it is none of them.
fn index_of<T: PartialEq>(list: &[T], wanted: &T) -> i32 {
    let at = list.iter().position(|known| known == wanted).unwrap_or(list.len());
    at.try_into().unwrap_or(i32::MAX)
}

fn change(rules: &mut Presenting, part: PresentingPart, value: i32, monitors: &[Monitor]) {
    let size = |now: u32| u32::try_from(value).unwrap_or(now);
    let laser = &mut rules.laser;
    match part {
        PresentingPart::Display => rules.display = at(&DISPLAYS, value).unwrap_or(rules.display),
        PresentingPart::Chosen => {
            let chosen = usize::try_from(value).ok().and_then(|index| monitors.get(index));
            if let Some(monitor) = chosen {
                rules.display = On::Chosen;
                rules.chosen = Some(monitor.id.clone());
            }
        }
        PresentingPart::Keys => rules.keys = at(&KEYS, value).unwrap_or(rules.keys),
        PresentingPart::Look => rules.look = at(&LOOKS, value).unwrap_or(rules.look),
        PresentingPart::Size => rules.size = size(rules.size),
        PresentingPart::Keep => rules.keep = size(rules.keep).clamp(1, Presenting::LONGEST),
        PresentingPart::Place => rules.place = at(&Place::READY, value).unwrap_or(rules.place),
        PresentingPart::Clicks => rules.clicks = at(&CLICKS, value).unwrap_or(rules.clicks),
        PresentingPart::ClickSize => rules.click_size = size(rules.click_size),
        PresentingPart::Laser => laser.kind = at(&LASERS, value).unwrap_or(laser.kind),
        PresentingPart::Hold => laser.hold = at(HoldKey::offered(), value).unwrap_or(laser.hold),
        PresentingPart::LaserSize => laser.size = size(laser.size),
    }
}

fn paint(rules: &mut Presenting, tone: PresentingTone, colour: Colour) {
    match tone {
        PresentingTone::Keys => rules.colour = colour,
        PresentingTone::Clicks => rules.click_colour = colour,
        PresentingTone::Laser => rules.laser.colour = colour,
    }
}

pub fn connect(controller: &Rc<Controller>, page: &PresentingOptions) {
    let weak = Rc::downgrade(controller);
    page.set_available(nimb_shell::SEES_INPUT);
    page.set_guesses_passwords(cfg!(windows));
    page.set_sample(caps(&sample()));
    page.set_tones(ModelRc::from(Presenting::COLOURS.map(colour).as_slice()));
    page.set_smallest(number(Presenting::SMALLEST));
    page.set_largest(number(Presenting::LARGEST));
    page.set_longest(number(Presenting::LONGEST));
    page.set_smallest_click(number(Presenting::SMALLEST_CLICK));
    page.set_largest_click(number(Presenting::LARGEST_CLICK));
    let holds: Vec<SharedString> =
        HoldKey::offered().iter().map(|key| hold_name(page, *key)).collect();
    page.set_holds(ModelRc::from(&*holds));
    page.on_pick({
        let weak = weak.clone();
        // Later, because rows come and go with a choice, and the pressed one may be among them.
        move |part, value| {
            later(&weak, move |controller| {
                let monitors = controller.monitors();
                if part == PresentingPart::Place {
                    controller.presenter().place_by_hand(controller, false);
                }
                controller.edit_settings(|settings| {
                    change(&mut settings.presenting, part, value, &monitors);
                });
            });
        }
    });
    page.on_slide({
        let weak = weak.clone();
        move |part, value| slide(&weak, |rules| change(rules, part, value, &[]))
    });
    page.on_move_tone({
        let weak = weak.clone();
        move |tone, colour: Color| slide(&weak, |rules| paint(rules, tone, stored(colour)))
    });
    page.on_type_tone({
        let weak = weak.clone();
        move |tone, text| {
            let Ok(colour) = text.parse() else { return false };
            edit(&weak, |settings| paint(&mut settings.presenting, tone, colour));
            true
        }
    });
    page.on_let_go({
        let weak = weak.clone();
        move || {
            if let Some(controller) = weak.upgrade() {
                controller.keep_presenting();
            }
        }
    });
    page.on_place_by_hand({
        let weak = weak.clone();
        move |on| later(&weak, move |it| it.presenter().place_by_hand(it, on))
    });
    // Later, because the window with the switch may go.
    page.on_set(move |switch, on| later(&weak, move |controller| set(controller, switch, on)));
}

fn set(controller: &Rc<Controller>, switch: PresentingSwitch, on: bool) {
    if switch == PresentingSwitch::On {
        controller.presenter().turn(controller, on);
        // It may have stayed off, and the switch has to tell so.
        return controller.show_presenting();
    }
    controller.edit_settings(|settings| {
        let rules = &mut settings.presenting;
        match switch {
            PresentingSwitch::On => {}
            PresentingSwitch::FromOthers => rules.from_others = on,
            PresentingSwitch::Halo => rules.halo = on,
            PresentingSwitch::Always => rules.laser.always = on,
        }
    });
    if switch == PresentingSwitch::Always && on && !nimb_shell::keys_allowed() {
        controller.open_settings(Some(nimb_ui::SettingsPage::Permissions));
    }
}

/// The hand is still on it. The file is written when it lets go.
fn slide(weak: &Weak<Controller>, change: impl FnOnce(&mut Presenting)) {
    if let Some(controller) = weak.upgrade() {
        controller.slide_presenting(change);
    }
}

fn hold_name(page: &PresentingOptions, key: HoldKey) -> SharedString {
    let (side, sign, word) = match key {
        HoldKey::Nothing => (0, "", ""),
        HoldKey::RightOption => (2, "⌥", "Alt"),
        HoldKey::RightCommand => (2, "⌘", "Win"),
        HoldKey::RightControl => (2, "⌃", "Ctrl"),
        HoldKey::RightShift => (2, "⇧", "Shift"),
        HoldKey::LeftOption => (1, "⌥", "Alt"),
        HoldKey::LeftCommand => (1, "⌘", "Win"),
        HoldKey::LeftControl => (1, "⌃", "Ctrl"),
        HoldKey::LeftShift => (1, "⇧", "Shift"),
        HoldKey::Fn => (3, "fn", "Fn"),
    };
    page.invoke_hold_name(side, if SIGNS { sign } else { word }.into())
}

/// Two displays of the same kind get a number.
fn names(monitors: &[Monitor]) -> Vec<SharedString> {
    let name = |(index, monitor): (usize, &Monitor)| {
        let same = |other: &&Monitor| other.name == monitor.name;
        if monitors.iter().filter(same).count() < 2 {
            return monitor.name.as_str().into();
        }
        let before = monitors.iter().take(index).filter(same).count();
        format!("{} {}", monitor.name, before + 1).into()
    };
    monitors.iter().enumerate().map(name).collect()
}

pub fn show(controller: &Controller, page: &PresentingOptions, rules: &Presenting) {
    let presenter = controller.presenter();
    page.set_on(presenter.is_on());
    page.set_placing(presenter.is_placing());
    let monitors = controller.monitors();
    page.set_display(index_of(&DISPLAYS, &rules.display));
    page.set_displays(ModelRc::from(&*names(&monitors)));
    let chosen = monitors.iter().position(|monitor| Some(&monitor.id) == rules.chosen.as_ref());
    page.set_chosen(chosen.and_then(|at| at.try_into().ok()).unwrap_or(-1));
    page.set_from_others(rules.from_others);
    page.set_keys(index_of(&KEYS, &rules.keys));
    page.set_look(look(rules.look));
    page.set_tone(colour(rules.colour));
    page.set_size(number(rules.size));
    page.set_keep(number(rules.keep));
    page.set_place(index_of(&Place::READY, &rules.place));
    if let Place::Free { x, y } = rules.place {
        page.set_place_x(f32::from(x) / f32::from(Place::WHOLE));
        page.set_place_y(f32::from(y) / f32::from(Place::WHOLE));
    }
    page.set_clicks(index_of(&CLICKS, &rules.clicks));
    page.set_click_tone(colour(rules.click_colour));
    page.set_click_size(number(rules.click_size));
    page.set_halo(rules.halo);
    page.set_laser(index_of(&LASERS, &rules.laser.kind));
    page.set_hold(index_of(HoldKey::offered(), &rules.laser.hold));
    page.set_laser_tone(colour(rules.laser.colour));
    page.set_laser_size(number(rules.laser.size));
    page.set_always(rules.laser.always);
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn monitor(id: &str, name: &str) -> Monitor {
        Monitor { id: id.into(), name: name.into(), size: (1920, 1080), primary: id == "a" }
    }

    #[test]
    fn every_choice_of_the_page_gets_into_the_settings() {
        let monitors = [monitor("a", "Built-in"), monitor("b", "DELL")];
        let mut rules = Presenting::default();
        let mut pick = |part, value| {
            change(&mut rules, part, value, &monitors);
            rules.clone()
        };
        assert_eq!(pick(PresentingPart::Display, 2).display, On::All);
        let chosen = pick(PresentingPart::Chosen, 1);
        assert_eq!((chosen.display, chosen.chosen.as_deref()), (On::Chosen, Some("b")));
        assert_eq!(pick(PresentingPart::Chosen, 7).chosen.as_deref(), Some("b"));
        assert_eq!(pick(PresentingPart::Keys, 1).keys, Keys::Shortcuts);
        assert_eq!(pick(PresentingPart::Look, 2).look, Look::Plain);
        assert_eq!(pick(PresentingPart::Size, 130).size, 130);
        assert_eq!(pick(PresentingPart::Keep, 0).keep, 1);
        assert_eq!(pick(PresentingPart::Place, 5).place, Place::BottomRight);
        assert_eq!(pick(PresentingPart::Clicks, 3).clicks, Clicks::Nothing);
        assert_eq!(pick(PresentingPart::ClickSize, 80).click_size, 80);
        assert_eq!(pick(PresentingPart::Laser, 1).laser.kind, LaserKind::Spotlight);
        let last = HoldKey::offered().len() as i32 - 1;
        assert_eq!(pick(PresentingPart::Hold, last).laser.hold, HoldKey::Nothing);
        assert_eq!(pick(PresentingPart::LaserSize, 200).laser.size, 200);
    }

    #[test]
    fn a_place_of_the_user_is_none_of_the_ready_ones() {
        assert_eq!(index_of(&Place::READY, &Place::Top), 1);
        assert_eq!(index_of(&Place::READY, &Place::Free { x: 1, y: 2 }), 6);
        assert_eq!(index_of(&DISPLAYS, &On::Chosen), 3);
    }

    #[test]
    fn two_displays_of_the_same_kind_can_be_told_apart() {
        let monitors = [monitor("a", "Built-in"), monitor("b", "DELL"), monitor("c", "DELL")];
        assert_eq!(names(&monitors), ["Built-in", "DELL 1", "DELL 2"]);
    }
}
