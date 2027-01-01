//! What the user can choose about the program itself: its look, the order in the capsule, the file
//! with the settings and what the system allows.

use std::{
    fs,
    path::Path,
    rc::{Rc, Weak},
};

use nimb_core::{
    look::{Colour, Look, Motion},
    settings::{Happening as Stage, Settings as Stored, Work},
    theme::Theme,
};
use nimb_ui::{
    Awake, FileNote, Happening, HappeningLine, ProgramOptions, ProgramSwitch as Switch, Settings,
};
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};

use crate::{
    choices::{edit, number},
    colours::{self, stored},
    controller::{Controller, colour, later},
    modules::report,
};

const FILE: &str = "NimbTray settings.toml";
/// The order in the interface.
const MOTIONS: [Motion; 3] = [Motion::System, Motion::Fast, Motion::None];

pub fn connect(controller: &Rc<Controller>, window: &Settings) {
    let page = window.global::<ProgramOptions>();
    page.set_follows_appearance(nimb_shell::follows_appearance());
    page.set_sees_full_screen(nimb_shell::SEES_FULL_SCREEN);
    page.set_has_files(nimb_shell::chooses_files());
    page.set_has_lid(controller.modules().awake.has_lid());
    page.set_usual_transparency(number(Theme::TRANSPARENCY));
    page.set_most_transparency(number(Theme::MOST_TRANSPARENCY));
    page.set_smallest(number(*Look::SIZES.start()));
    page.set_largest(number(*Look::SIZES.end()));
    page.set_accents(ModelRc::from(Colour::ALL.map(colour)));
    page.set_lines(ModelRc::new(VecModel::<HappeningLine>::default()));
    let weak = Rc::downgrade(controller);
    page.on_set({
        let weak = weak.clone();
        move |switch, on| {
            let Some(controller) = weak.upgrade() else { return };
            let dark = nimb_shell::is_dark(controller.rest().window());
            controller.edit_settings(|settings| match switch {
                Switch::FollowSystem => settings.follow_system(on, dark),
                Switch::HideIdle => settings.island.hide_idle = on,
                Switch::HideFullScreen => settings.island.hide_full_screen = on,
            });
        }
    });
    colours::connect(window);
    connect_look(&page, &weak);
    connect_lines(&page, &weak);
    connect_file(&page, &weak, window);
    page.on_allow_lid({
        let weak = weak.clone();
        move || {
            if let Some(controller) = weak.upgrade() {
                controller.panel().global::<Awake>().invoke_allow_lid();
            }
        }
    });
    page.on_forget_lid(move || {
        if let Some(controller) = weak.upgrade() {
            controller.modules().awake.forget_lid();
        }
    });
}

fn connect_look(page: &ProgramOptions, weak: &Weak<Controller>) {
    page.on_pick_accent({
        let weak = weak.clone();
        move |index| {
            let colour = usize::try_from(index).ok().and_then(|index| Colour::ALL.get(index));
            if let Some(colour) = colour {
                edit(&weak, |settings| settings.look.pick_accent(*colour));
            }
        }
    });
    page.on_type_accent({
        let weak = weak.clone();
        move |text| {
            let Ok(colour) = text.parse() else { return false };
            edit(&weak, |settings| settings.look.pick_accent(colour));
            true
        }
    });
    page.on_pick_motion({
        let weak = weak.clone();
        move |index| {
            let motion = usize::try_from(index).ok().and_then(|index| MOTIONS.get(index));
            edit(&weak, |settings| settings.look.motion = motion.copied().unwrap_or_default());
        }
    });
    let slide = |field: fn(&mut Look) -> &mut u32| {
        let weak = weak.clone();
        move |value: i32| {
            if let (Some(controller), Ok(value)) = (weak.upgrade(), value.try_into()) {
                controller.slide_look(|look| *field(look) = value);
            }
        }
    };
    page.on_move_transparency(slide(|look| &mut look.transparency));
    page.on_move_size(slide(|look| &mut look.size));
    page.on_move_accent({
        let weak = weak.clone();
        move |colour| {
            if let Some(controller) = weak.upgrade() {
                controller.try_accent(stored(colour));
            }
        }
    });
    page.on_keep_accent({
        let weak = weak.clone();
        move || {
            if let Some(controller) = weak.upgrade() {
                controller.store_look();
            }
        }
    });
    let weak = weak.clone();
    page.on_keep_look(move || {
        if let Some(controller) = weak.upgrade() {
            controller.keep_look();
        }
    });
}

fn connect_lines(page: &ProgramOptions, weak: &Weak<Controller>) {
    page.on_move_line({
        let weak = weak.clone();
        move |from, to| {
            if let (Ok(from), Ok(to)) = (from.try_into(), to.try_into()) {
                edit(&weak, |settings| settings.island.order.move_line(from, to));
            }
        }
    });
    let weak = weak.clone();
    page.on_show_line(move |what, on| {
        edit(&weak, |settings| match what {
            Happening::Levels => settings.island.levels = on,
            Happening::Charger => settings.island.charger = on,
            Happening::Timer => settings.timer.on_island = on,
            // Off, or the time as at first. The line itself offers more.
            Happening::Work => settings.island.work = if on { Work::Time } else { Work::Nothing },
            Happening::Messages => settings.messages.count = on,
            Happening::Music => settings.island.music = on,
            Happening::Awake => settings.awake.on_island = on,
        });
    });
}

fn connect_file(page: &ProgramOptions, weak: &Weak<Controller>, window: &Settings) {
    let note = |window: &slint::Weak<Settings>, note| {
        if let Some(window) = window.upgrade() {
            window.global::<ProgramOptions>().set_file_note(note);
        }
    };
    page.on_save_file({
        let (weak, window) = (weak.clone(), window.as_weak());
        move || {
            let (weak, window) = (weak.clone(), window.clone());
            nimb_shell::save_file(FILE, move |path| {
                let Some(controller) = weak.upgrade() else { return };
                let saved =
                    controller.settings().export().and_then(|settings| fs::write(path, settings));
                let saved = report("save the settings to a file", saved).is_some();
                note(&window, if saved { FileNote::Saved } else { FileNote::NotSaved });
            });
        }
    });
    page.on_load_file({
        let (weak, window) = (weak.clone(), window.as_weak());
        move || {
            let (weak, window) = (weak.clone(), window.clone());
            let folder = std::env::home_dir().unwrap_or_default();
            nimb_shell::choose_file(Path::new(&folder), move |path| {
                let Some(controller) = weak.upgrade() else { return };
                let loaded = controller.load_settings(&path);
                let loaded = report("load the settings from a file", loaded).is_some();
                note(&window, if loaded { FileNote::Loaded } else { FileNote::NotLoaded });
            });
        }
    });
    let weak = weak.clone();
    // Later, because the row is still handling the press.
    page.on_reset(move || {
        later(&weak, |controller| controller.edit_settings(Stored::reset));
    });
}

fn line(settings: &Stored, what: Stage) -> HappeningLine {
    let island = &settings.island;
    let (what, shown) = match what {
        Stage::Levels => (Happening::Levels, island.levels),
        Stage::Charger => (Happening::Charger, island.charger),
        Stage::Timer => (Happening::Timer, settings.timer.on_island),
        Stage::Work => (Happening::Work, island.work != Work::Nothing),
        Stage::Messages => (Happening::Messages, settings.messages.count),
        Stage::Music => (Happening::Music, island.music),
        Stage::Awake => (Happening::Awake, settings.awake.on_island),
    };
    HappeningLine { what, shown }
}

/// What changes without a choice of the user.
pub fn show_state(window: &Settings) {
    let page = window.global::<ProgramOptions>();
    page.set_lid_allowed(nimb_controls::lid::is_allowed());
}

/// What a slider changes while it moves.
pub fn show_look(window: &Settings, settings: &Stored) {
    let (page, look) = (window.global::<ProgramOptions>(), &settings.look);
    let fill = |theme: Theme| theme.glass_fill(look.transparency).unwrap_or(1.0);
    page.set_night_fill(fill(Theme::NightGlass));
    page.set_day_fill(fill(Theme::DayGlass));
    page.set_transparency(number(look.transparency));
    page.set_size(number(look.size));
    let accent = look.accent.unwrap_or(Colour::ALL[0]);
    page.set_accent(SharedString::from(accent.to_string()));
    page.set_accent_tone(colour(accent));
    page.set_accent_index(index_of(&Colour::ALL, &accent));
}

pub fn show(window: &Settings, settings: &Stored) {
    show_look(window, settings);
    let (page, look) = (window.global::<ProgramOptions>(), &settings.look);
    page.set_follow_system(look.follow_system);
    let themes = [Theme::NightGlass, Theme::DayGlass, Theme::Ink, Theme::Paper];
    let themes = themes.map(|theme| settings.has_theme(theme));
    page.set_themes(ModelRc::from(themes));
    page.set_glass(themes[0] || themes[1]);
    page.set_motion(index_of(&MOTIONS, &look.motion));
    page.set_hide_idle(settings.island.hide_idle);
    page.set_hide_full_screen(settings.island.hide_full_screen);
    let lines = settings.island.order.iter().map(|what| line(settings, what));
    // In place, because a new list would drop the row that the user is moving.
    let model = page.get_lines();
    if let Some(model) = model.as_any().downcast_ref::<VecModel<HappeningLine>>() {
        for (index, line) in lines.enumerate() {
            match model.row_data(index) {
                Some(shown) if shown == line => {}
                Some(_) => model.set_row_data(index, line),
                None => model.push(line),
            }
        }
    }
}

/// -1 without one, and then no choice is marked.
fn index_of<T: PartialEq>(all: &[T], one: &T) -> i32 {
    let index = all.iter().position(|known| known == one);
    index.and_then(|index| index.try_into().ok()).unwrap_or(-1)
}
