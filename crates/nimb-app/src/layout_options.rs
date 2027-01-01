//! The page about the places for windows in the settings.

use std::rc::Rc;

use nimb_core::{
    settings::{KeyAction, Settings as Stored},
    tiling::{Again, MOST_OWN, Place, WIDEST_GAP},
};
use nimb_shell::MOVES_WINDOWS;
use nimb_ui::{LayoutOptions, PlaceLine, Settings};
use slint::{ComponentHandle, ModelRc, VecModel};

use crate::{
    choices::{edit, number},
    controller::{Controller, later},
    layouts::{self, Draft, Slot, USUAL, all, drawn},
    quick::follow,
    wheel::written,
};

/// The order in the interface.
const AGAIN: [Again; 3] = [Again::Size, Again::OtherDisplay, Again::Nothing];
const WINDOWS: bool = cfg!(windows);

pub fn connect(controller: &Rc<Controller>, window: &Settings) {
    let page = window.global::<LayoutOptions>();
    page.set_available(MOVES_WINDOWS);
    page.set_lines(ModelRc::new(VecModel::<PlaceLine>::default()));
    page.set_widest_gap(number(WIDEST_GAP));
    // What is held for the keys of the ready set.
    page.set_modifiers(if cfg!(target_os = "macos") { "⌃⌥" } else { "Ctrl+Alt+Shift" }.into());
    let weak = Rc::downgrade(controller);
    let switch = |apply: fn(&mut Stored, bool)| {
        let weak = weak.clone();
        move |on| edit(&weak, |settings| apply(settings, on))
    };
    page.on_set_enabled(switch(|settings, on| settings.modules.layouts = on));
    page.on_use_ready(switch(|settings, on| settings.use_ready_keys(on, WINDOWS)));
    page.on_set_edges(switch(|settings, on| settings.layouts.edges = on));
    page.on_set_keep_strip(switch(|settings, on| settings.layouts.keep_strip = on));
    let store = |field: fn(&mut Stored) -> &mut u32| {
        let weak = weak.clone();
        move |number: i32| {
            if let Ok(number) = number.try_into() {
                edit(&weak, |settings| *field(settings) = number);
            }
        }
    };
    page.on_pick_gap(store(|settings| &mut settings.layouts.gap));
    page.on_pick_second(store(|settings| &mut settings.layouts.second));
    page.on_pick_third(store(|settings| &mut settings.layouts.third));
    page.on_pick_again({
        let weak = weak.clone();
        move |index| {
            let again = usize::try_from(index).ok().and_then(|index| AGAIN.get(index));
            edit(&weak, |settings| settings.layouts.again = again.copied().unwrap_or_default());
        }
    });
    page.on_allow({
        let weak = weak.clone();
        move || weak.upgrade().iter().for_each(|controller| controller.allow_keys())
    });
    let slot = Slot::default();
    layouts::connect_draft(controller, window, slot.clone(), |_| {});
    let shown = window.as_weak();
    // Later, because the row that is pressed makes room for the form.
    page.on_open(move |index| {
        let (slot, shown) = (slot.clone(), shown.clone());
        later(&weak, move |controller| {
            let Some(window) = shown.upgrade() else { return };
            let known = {
                let choices = &controller.settings().layouts;
                let place =
                    usize::try_from(index).ok().and_then(|at| all(choices).get(at).copied());
                match place {
                    Some(Place::Own(id)) => choices.own(id).cloned(),
                    _ => None,
                }
            };
            let draft = Draft::new(controller, known.as_ref());
            window.global::<LayoutOptions>().set_opened(index);
            layouts::begin_draft(controller, &window, &slot, draft);
        });
    });
}

pub fn show(controller: &Controller, window: &Settings, settings: &Stored) {
    let (page, choices) = (window.global::<LayoutOptions>(), &settings.layouts);
    page.set_enabled(settings.modules.layouts);
    page.set_has_room(choices.own.len() < MOST_OWN);
    page.set_gap(number(choices.gap.min(WIDEST_GAP)));
    page.set_edges(choices.edges);
    let again = AGAIN.iter().position(|again| *again == choices.again);
    page.set_again(again.and_then(|at| at.try_into().ok()).unwrap_or_default());
    page.set_second(number(choices.second));
    page.set_third(number(choices.third));
    page.set_keep_strip(choices.keep_strip);
    page.set_lacks_ready(settings.lacks_ready_keys(WINDOWS));
    show_lines(controller, window, settings);
    show_access(window);
}

/// Every place with its keys. They can be taken by another application at any time.
pub fn show_lines(controller: &Controller, window: &Settings, settings: &Stored) {
    let (page, choices) = (window.global::<LayoutOptions>(), &settings.layouts);
    let lines = all(choices).into_iter().map(|place| {
        let action = KeyAction::Window(place);
        PlaceLine {
            place: drawn(place, choices, &USUAL),
            keys: settings.keys(action).map(|keys| written(&keys)).unwrap_or_default().into(),
            taken: controller.is_taken(action),
        }
    });
    follow(&page.get_lines(), lines.collect());
    page.set_count(choices.keys.count().try_into().unwrap_or(i32::MAX));
}

pub fn show_access(window: &Settings) {
    let page = window.global::<LayoutOptions>();
    page.set_allowed(nimb_shell::keys_allowed());
    page.set_has_strip(nimb_shell::has_strip());
}
