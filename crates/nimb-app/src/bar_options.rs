//! What the user can choose about the readings in the menu bar.

use std::rc::Rc;

use nimb_core::{
    bar::{BarLook, BatteryText, DiskText, Plan, Reading},
    menu::MenuPart as Part,
    settings::Settings as Stored,
};
use nimb_system::{Disks, Group, Sampler};
use nimb_ui::{
    AwakeOptions, BarOptions, BarReading, MenuPart, Options, OrderLine, PresentingOptions,
    Settings, WheelOptions,
};
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};

use crate::{
    awake::has_battery,
    bar::kind,
    choices::{edit, number},
    controller::Controller,
    island::update,
};

const LOOKS: [BarLook; 2] = [BarLook::Sign, BarLook::Lines];
/// In the order of the page.
const BATTERY: [BatteryText; 2] = [BatteryText::Left, BatteryText::Percent];
const DISK: [DiskText; 2] = [DiskText::Free, DiskText::Used];
const PLANS: [Plan; 3] = [Plan::Claude, Plan::ChatGpt, Plan::Gemini];

pub fn connect(controller: &Rc<Controller>, window: &Settings) {
    let page = window.global::<BarOptions>();
    page.set_available(nimb_shell::HOLDS_READINGS);
    if !nimb_shell::HOLDS_READINGS {
        return;
    }
    // Neither of them comes or goes while the window is open.
    let heat = Sampler::new().support(Group::CpuTemperature).is_available();
    let battery = has_battery();
    let offered = Reading::ALL.into_iter().filter(|reading| match reading {
        Reading::Temperature => heat,
        Reading::Battery => battery,
        _ => true,
    });
    // `show` puts them into the order of the user.
    let readings: Vec<_> = offered.map(kind).collect();
    page.set_readings(ModelRc::new(VecModel::from(readings)));
    page.set_faces(ModelRc::new(VecModel::<OrderLine>::default()));
    page.set_menu(ModelRc::new(VecModel::<MenuPart>::default()));
    page.set_menu_faces(ModelRc::new(VecModel::<OrderLine>::default()));

    let weak = Rc::downgrade(controller);
    page.on_set_on({
        let weak = weak.clone();
        move |on| {
            edit(&weak, |settings| {
                settings.bar.switch(on);
                // They stand beside the icon.
                settings.tray |= on;
            });
        }
    });
    page.on_move_line({
        let (weak, window) = (weak.clone(), window.as_weak());
        move |from, to| {
            let Some(window) = window.upgrade() else { return };
            let readings = window.global::<BarOptions>().get_readings();
            let at = |index: i32| reading(readings.row_data(index.try_into().ok()?)?);
            if let (Some(from), Some(to)) = (at(from), at(to)) {
                edit(&weak, |settings| settings.bar.move_reading(from, to));
            }
        }
    });
    page.on_show_line({
        let weak = weak.clone();
        move |line, on| {
            if let Some(reading) = reading(line) {
                edit(&weak, |settings| settings.show_in_bar(reading, on));
            }
        }
    });
    page.on_move_row({
        let (weak, window) = (weak.clone(), window.as_weak());
        move |from, to| {
            let Some(window) = window.upgrade() else { return };
            let rows = window.global::<BarOptions>().get_menu();
            let at = |index: i32| part(rows.row_data(index.try_into().ok()?)?);
            if let (Some(from), Some(to)) = (at(from), at(to)) {
                edit(&weak, |settings| settings.menu.move_row(from, to));
            }
        }
    });
    page.on_show_row({
        let weak = weak.clone();
        move |row, on| {
            if let Some(part) = part(row) {
                edit(&weak, |settings| settings.menu.show(part, on));
            }
        }
    });
    page.on_pick_option({
        let weak = weak.clone();
        move |line, option| {
            let Ok(option) = usize::try_from(option) else { return };
            edit(&weak, |settings| pick(settings, line, option));
        }
    });
    page.on_pick_disk({
        let weak = weak.clone();
        move |index| {
            // The first one is the disk of the system, whatever its name is.
            edit(&weak, |settings| {
                let name = usize::try_from(index).ok().filter(|index| *index > 0);
                let name = name.and_then(|index| disks(settings).into_iter().nth(index));
                settings.bar.disk_name = name.unwrap_or_default();
            });
        }
    });
    page.on_pick_look({
        let weak = weak.clone();
        move |index| {
            let look = usize::try_from(index).ok().and_then(|index| LOOKS.get(index));
            if let Some(look) = look {
                edit(&weak, |settings| settings.bar.look = *look);
            }
        }
    });
    let change = |field: fn(&mut Stored) -> &mut u32| {
        let weak = weak.clone();
        move |number: i32| {
            if let Ok(number) = number.try_into() {
                edit(&weak, |settings| *field(settings) = number);
            }
        }
    };
    page.on_pick_refresh(change(|settings| &mut settings.bar.refresh));
    page.on_pick_busy(change(|settings| &mut settings.bar.busy));
    page.on_pick_busy_for(change(|settings| &mut settings.bar.busy_for));
    page.on_pick_battery_low(change(|settings| &mut settings.bar.battery_low));
}

/// The names of what is plugged in, and the chosen one also while it is not.
fn disks(settings: &Stored) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    let chosen = Some(settings.bar.disk_name.clone()).filter(|name| !name.is_empty());
    let here = Disks::new().list(settings.disks.network).into_iter().map(|disk| disk.name);
    for name in here.chain(chosen) {
        if !names.contains(&name) {
            names.push(name);
        }
    }
    names
}

fn reading(line: BarReading) -> Option<Reading> {
    Reading::ALL.into_iter().find(|reading| kind(*reading) == line)
}

fn part(row: MenuPart) -> Option<Part> {
    Part::ALL.into_iter().find(|part| menu_part(*part) == row)
}

fn menu_part(part: Part) -> MenuPart {
    match part {
        Part::Awake => MenuPart::Awake,
        Part::Notices => MenuPart::Notices,
        Part::Timer => MenuPart::Timer,
        Part::Limits => MenuPart::Limits,
        Part::Sound => MenuPart::Sound,
        Part::Capsule => MenuPart::Capsule,
        Part::Presenting => MenuPart::Presenting,
        Part::Wheel => MenuPart::Wheel,
        Part::Clipboard => MenuPart::Clipboard,
    }
}

/// What the menu under the icon shows, from top to bottom.
pub fn menu_rows(settings: &Stored) -> Vec<MenuPart> {
    let menu = &settings.menu;
    menu.order().into_iter().filter(|part| menu.shows(*part)).map(menu_part).collect()
}

fn pick(settings: &mut Stored, line: BarReading, option: usize) {
    match line {
        BarReading::Battery => {
            settings.bar.battery = BATTERY.get(option).copied().unwrap_or_default();
        }
        BarReading::Disk => settings.bar.disk = DISK.get(option).copied().unwrap_or_default(),
        BarReading::Limits => {
            let plan = PLANS.get(option).copied().unwrap_or_default();
            if settings.bar.shows(Reading::Limits) {
                settings.follow_plan(plan);
            } else {
                settings.bar.plan = plan;
            }
        }
        _ => {}
    }
}

fn option(settings: &Stored, reading: Reading) -> usize {
    let bar = &settings.bar;
    let place = match reading {
        Reading::Battery => BATTERY.iter().position(|text| *text == bar.battery),
        Reading::Disk => DISK.iter().position(|text| *text == bar.disk),
        Reading::Limits => PLANS.iter().position(|plan| *plan == bar.plan),
        _ => None,
    };
    place.unwrap_or_default()
}

pub fn show(window: &Settings, settings: &Stored) {
    if !nimb_shell::HOLDS_READINGS {
        return;
    }
    let (page, bar) = (window.global::<BarOptions>(), &settings.bar);
    let shows = |reading| bar.shows(reading) && settings.can_read(reading);
    page.set_on(bar.on && settings.tray);
    page.set_look(i32::from(bar.look == BarLook::Lines));
    page.set_refresh(number(bar.refresh));
    page.set_busy(number(bar.busy));
    page.set_busy_for(number(bar.busy_for));
    page.set_battery_low(number(bar.battery_low));

    let readings = page.get_readings();
    let offered: Vec<_> = readings.iter().collect();
    let offers = |reading| offered.contains(&kind(reading));
    page.set_processor(shows(Reading::Processor));
    page.set_temperature(shows(Reading::Temperature) && offers(Reading::Temperature));
    page.set_battery(shows(Reading::Battery) && offers(Reading::Battery));
    page.set_disk(shows(Reading::Disk));
    page.set_limits(shows(Reading::Limits));
    let names = disks(settings);
    let chosen = names.iter().position(|name| *name == bar.disk_name).unwrap_or_default();
    let names: Vec<SharedString> = names.iter().map(SharedString::from).collect();
    if !page.get_disks().iter().eq(names.iter().cloned()) {
        page.set_disks(ModelRc::new(VecModel::from(names)));
    }
    page.set_disk_index(chosen.try_into().unwrap_or_default());

    // In place, because a new list would drop the row that the user is moving.
    let (order, faces) = (bar.order(), page.get_faces());
    let faces = faces.as_any().downcast_ref::<VecModel<OrderLine>>();
    for (index, reading) in order.into_iter().filter(|reading| offers(*reading)).enumerate() {
        let line = kind(reading);
        if readings.row_data(index) != Some(line) {
            readings.set_row_data(index, line);
        }
        let option = option(settings, reading).try_into().unwrap_or_default();
        let face = page.invoke_face(line, shows(reading), option);
        if let Some(faces) = faces {
            put(faces, index, face);
        }
    }
    show_menu(window, settings);
}

fn show_menu(window: &Settings, settings: &Stored) {
    let page = window.global::<BarOptions>();
    // The menu leaves them out as well.
    let offers = |part: &Part| match part {
        Part::Awake => !window.global::<AwakeOptions>().get_unavailable(),
        Part::Presenting => window.global::<PresentingOptions>().get_available(),
        Part::Wheel => window.global::<WheelOptions>().get_available(),
        Part::Clipboard => !window.global::<Options>().get_clipboard_unavailable(),
        _ => true,
    };
    let (rows, faces) = (page.get_menu(), page.get_menu_faces());
    let rows = rows.as_any().downcast_ref::<VecModel<MenuPart>>();
    let faces = faces.as_any().downcast_ref::<VecModel<OrderLine>>();
    let (Some(rows), Some(faces)) = (rows, faces) else { return };
    let offered: Vec<_> = settings.menu.order().into_iter().filter(offers).collect();
    update(rows, offered.iter().copied().map(menu_part).collect());
    for (index, part) in offered.into_iter().enumerate() {
        put(faces, index, page.invoke_menu_face(menu_part(part), settings.menu.shows(part)));
    }
}

/// Changes only what is different. Two lists with the same options are not the same for Slint, and
/// a new one would take the keyboard away from the choice that was just made with it.
fn put(faces: &VecModel<OrderLine>, index: usize, mut face: OrderLine) {
    let Some(shown) = faces.row_data(index) else {
        faces.push(face);
        return;
    };
    if shown.options.iter().eq(face.options.iter()) {
        face.options = shown.options.clone();
    }
    if shown != face {
        faces.set_row_data(index, face);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_menu_shows_its_rows_in_the_order_of_the_user() {
        for row in Part::ALL {
            assert_eq!(part(menu_part(row)), Some(row));
        }
        let mut settings = Stored::default();
        assert_eq!(menu_rows(&settings).len(), Part::ALL.len());
        settings.menu.move_row(Part::Clipboard, Part::Awake);
        settings.menu.show(Part::Notices, false);
        let rows = menu_rows(&settings);
        assert_eq!(rows[..3], [MenuPart::Clipboard, MenuPart::Awake, MenuPart::Timer]);
        assert!(!rows.contains(&MenuPart::Notices));
    }
}
