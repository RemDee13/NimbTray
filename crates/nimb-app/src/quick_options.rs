//! The settings of the quick buttons.

use std::{path::Path, rc::Rc};

use nimb_core::{
    panel::HomePart,
    quick::QuickButtons,
    settings::Settings as Stored,
    shortcut::Shortcut,
    tiling::Place,
    wheel::{Button, Item},
};
use nimb_ui::{OrderLine, PlaceWords, QuickOptions, Settings, WheelKind, WheelWords};
use slint::{ComponentHandle, ModelRc, VecModel};

use crate::{
    choices::{edit, number},
    controller::{Controller, later},
    layouts::{self, USUAL, all, drawn},
    quick::{follow, shot, shot_index, works},
    signs::Signs,
    wheel::{look, written},
    wheel_options::address,
};

const APPLICATIONS: &str = "/Applications";

/// What the list shows: every button that can do something here.
fn listed(settings: &Stored) -> Vec<Button> {
    let order = settings.quick.order().into_iter();
    order.filter(|button| works(&button.item, settings)).collect()
}

/// The places for windows that are no buttons yet.
fn offered(settings: &Stored) -> impl Iterator<Item = Place> + use<> {
    let buttons = settings.quick.order();
    let is_there = move |item: Item| buttons.iter().any(|button| button.item == item);
    let places = if layouts::are_on(settings) { all(&settings.layouts) } else { Vec::new() };
    places.into_iter().filter(move |place| !is_there(Item::Window(*place)))
}

pub fn connect(controller: &Rc<Controller>, window: &Settings) {
    let page = window.global::<QuickOptions>();
    page.set_lines(ModelRc::new(VecModel::<OrderLine>::default()));
    page.set_chooses_apps(nimb_shell::CHOOSES_FILES);
    let weak = Rc::downgrade(controller);
    // The buttons are kept while something else about them changes, and `works` needs the rest.
    let change = {
        let weak = weak.clone();
        move |apply: &dyn Fn(&mut QuickButtons, &Stored)| {
            edit(&weak, |settings| {
                let known = settings.clone();
                apply(&mut settings.quick, &known);
            });
        }
    };
    page.on_set_on({
        let weak = weak.clone();
        move |on| edit(&weak, |settings| settings.panel.show(HomePart::Quick, on))
    });
    page.on_move({
        let change = change.clone();
        move |from, to| {
            if let (Ok(from), Ok(to)) = (from.try_into(), to.try_into()) {
                change(&|quick, known| quick.move_button(from, to, |item| works(item, known)));
            }
        }
    });
    let at = |known: &Stored, index: i32| {
        usize::try_from(index).ok().and_then(|index| listed(known).into_iter().nth(index))
    };
    page.on_show({
        let change = change.clone();
        move |index, on| {
            change(&|quick, known| {
                if let Some(button) = at(known, index) {
                    quick.show(&button.item, on, |item| works(item, known));
                }
            });
        }
    });
    page.on_remove({
        let weak = weak.clone();
        // Later, because the row that goes is still handling the press.
        move |index| {
            later(&weak, move |controller| {
                controller.edit_settings(|settings| {
                    if let Some(button) = at(settings, index) {
                        settings.quick.remove(&button.item);
                    }
                });
            });
        }
    });
    let add = {
        let change = change.clone();
        move |item: Item| {
            change(&|quick, known| quick.add(item.clone().into(), |item| works(item, known)));
        }
    };
    page.on_type_app({
        let add = add.clone();
        move |text| address(&text).into_iter().for_each(&add)
    });
    page.on_choose_app(move || {
        let add = add.clone();
        nimb_shell::choose_file(Path::new(APPLICATIONS), move |path| add(Item::Open(path)));
    });
    page.on_add_place({
        let weak = weak.clone();
        move |index| {
            edit(&weak, |settings| {
                let place = usize::try_from(index).ok().and_then(|at| offered(settings).nth(at));
                if let Some(place) = place {
                    let known = settings.clone();
                    settings.quick.add(Item::Window(place).into(), |item| works(item, &known));
                }
            });
        }
    });
    page.on_set_captions({
        let weak = weak.clone();
        move |on| edit(&weak, |settings| settings.quick.captions = on)
    });
    page.on_set_shot_to_file({
        let weak = weak.clone();
        move |on| edit(&weak, |settings| settings.quick.shot_to_file = on)
    });
    page.on_pick_shot({
        let weak = weak.clone();
        move |index| edit(&weak, |settings| settings.quick.shot = shot(index))
    });
    let store = |field: fn(&mut QuickButtons) -> &mut u32| {
        let weak = weak.clone();
        move |number: i32| {
            if let Ok(number) = number.try_into() {
                edit(&weak, |settings| *field(&mut settings.quick) = number);
            }
        }
    };
    page.on_pick_in_row(store(|quick| &mut quick.in_row));
    page.on_pick_minutes(store(|quick| &mut quick.minutes));
}

/// What does the same from everywhere.
fn keys(item: &Item, settings: &Stored) -> Option<Shortcut> {
    match item {
        Item::Microphone => settings.shortcuts.microphone,
        Item::Awake => settings.shortcuts.awake,
        Item::Timer => settings.shortcuts.timer,
        Item::Window(place) => settings.layouts.keys.get(*place),
        _ => None,
    }
}

pub fn show(window: &Settings, settings: &Stored, signs: &Signs) {
    let (page, words) = (window.global::<QuickOptions>(), window.global::<WheelWords>());
    let quick = &settings.quick;
    let on = quick.row(|item| works(item, settings));
    let lines = listed(settings).into_iter().map(|button| {
        let face = look(&button, signs, &settings.layouts);
        OrderLine {
            icon: words.invoke_sign(face.kind),
            picture: face.picture.clone(),
            placed: face.kind == WheelKind::Window,
            place: face.place.clone(),
            title: words.invoke_name(face),
            note: keys(&button.item, settings)
                .map(|keys| written(&keys))
                .unwrap_or_default()
                .into(),
            checked: on.contains(&button),
            removable: !QuickButtons::READY.contains(&button.item),
            ..OrderLine::default()
        }
    });
    follow(&page.get_lines(), lines.collect());
    let names = window.global::<PlaceWords>();
    let name = |place| names.invoke_spoken(drawn(place, &settings.layouts, &USUAL));
    page.set_places(ModelRc::from(&*offered(settings).map(name).collect::<Vec<_>>()));
    page.set_on(settings.panel.shows(HomePart::Quick));
    page.set_captions(quick.captions);
    page.set_in_row(number(quick.columns()));
    page.set_has_timer(works(&Item::Timer, settings));
    page.set_minutes(number(quick.timer_minutes()));
    page.set_has_screenshot(works(&Item::Screenshot, settings));
    page.set_shot(shot_index(quick.shot));
    page.set_shot_to_file(quick.shot_to_file);
}
