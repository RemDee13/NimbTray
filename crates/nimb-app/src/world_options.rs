//! What the user can choose about the time in other places.

use std::{
    cell::RefCell,
    rc::{Rc, Weak},
    time::Duration,
};

use nimb_core::{
    settings::Settings as Stored,
    world::{
        places::{self, Places},
        search::{self, Hit},
    },
};
use nimb_system::zones;
use nimb_ui::{Settings, WorldOptions};
use slint::{ComponentHandle, ModelRc, SharedString, Timer};

use crate::{
    choices::{edit, number},
    controller::Controller,
    world,
};

/// So many places under a field are enough, since another letter makes them fewer.
const SHOWN: usize = 6;

pub fn connect(controller: &Rc<Controller>, window: &Settings) {
    let page = window.global::<WorldOptions>();
    page.set_available(zones::support().is_available());
    let weak = Rc::downgrade(controller);
    let found: Rc<RefCell<Vec<usize>>> = Rc::default();
    page.on_search({
        let (weak, found, window) = (weak.clone(), found.clone(), window.as_weak());
        move |text| {
            let (Some(controller), Some(window)) = (weak.upgrade(), window.upgrade()) else {
                return;
            };
            let cities = find(&text);
            let russian = controller.speaks_russian();
            let names: Vec<SharedString> =
                cities.iter().map(|city| full_name(*city, russian).into()).collect();
            window.global::<WorldOptions>().set_found(ModelRc::from(&*names));
            found.replace(cities);
        }
    });
    page.on_choose({
        let weak = weak.clone();
        move |own, index| {
            let city =
                usize::try_from(index).ok().and_then(|index| found.borrow().get(index).copied());
            let Some(key) = city.map(|city| Places::get().key(city)) else { return };
            later(&weak, move |settings| {
                let world = &mut settings.world;
                if own {
                    world.home = key;
                } else if !world.favourites.contains(&key) {
                    world.favourites.push(key);
                }
            });
        }
    });
    page.on_follow_system({
        let weak = weak.clone();
        move || edit(&weak, |settings| settings.world.home.clear())
    });
    page.on_remove({
        let weak = weak.clone();
        move |index| {
            later(&weak, move |settings| {
                // A place that the list does not know any more has no line.
                let known = settings.world.favourites.iter().enumerate();
                let mut known = known.filter(|(_, key)| Places::get().find(key).is_some());
                let place = usize::try_from(index).ok().and_then(|index| known.nth(index));
                if let Some(place) = place.map(|(place, _)| place) {
                    settings.world.favourites.remove(place);
                }
            });
        }
    });
    page.on_pick_hours(move |from, to| {
        if let (Ok(from), Ok(to)) = (from.try_into(), to.try_into()) {
            edit(&weak, |settings| {
                settings.world.work_from = from;
                settings.world.work_to = to;
            });
        }
    });
}

/// Later, because the line that was pressed goes away with it.
fn later(controller: &Weak<Controller>, change: impl FnOnce(&mut Stored) + 'static) {
    let weak = controller.clone();
    Timer::single_shot(Duration::ZERO, move || edit(&weak, change));
}

fn find(text: &str) -> Vec<usize> {
    let now = std::time::UNIX_EPOCH.elapsed().unwrap_or_default().as_secs();
    let offset =
        |zone: &str| world::read(zone).map(|zone| zone.offset(now.try_into().unwrap_or_default()));
    let hits = search::search(text, &|zone| offset(zone).unwrap_or_default());
    hits.iter().filter_map(Hit::city).take(SHOWN).collect()
}

fn full_name(city: usize, russian: bool) -> String {
    let places = Places::get();
    let (name, country) = (places.cities[city].name(russian), places.country(city).name(russian));
    if name == country { name.to_owned() } else { format!("{name}, {country}") }
}

pub fn show(controller: &Controller, window: &Settings, settings: &Stored) {
    let page = window.global::<WorldOptions>();
    let (places, russian) = (Places::get(), controller.speaks_russian());
    let world = &settings.world;
    let chosen = places.find(&world.home);
    let home = chosen.map(|city| full_name(city, russian)).or_else(|| {
        let zone = zones::local()?;
        let city = places.of_zone(&zone);
        Some(city.map_or_else(|| places::city_of(&zone), |city| full_name(city, russian)))
    });
    page.set_home(home.unwrap_or_default().into());
    page.set_follows_system(chosen.is_none());
    let favourites = world.favourites.iter().filter_map(|key| places.find(key));
    let names: Vec<SharedString> = favourites.map(|city| full_name(city, russian).into()).collect();
    page.set_favourites(ModelRc::from(&*names));
    page.set_work_from(number(world.work_from));
    page.set_work_to(number(world.work_to));
}
