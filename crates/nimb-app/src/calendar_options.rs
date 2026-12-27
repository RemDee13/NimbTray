//! What the user can choose about the calendar.

use std::{
    cell::RefCell,
    rc::{Rc, Weak},
};

use nimb_calendar::Access;
use nimb_core::{
    calendar::{
        ChosenCountry,
        countries::{self, Country},
        holidays::OwnDay,
        month::FirstDay,
        phrase,
    },
    settings::Settings as Stored,
};
use nimb_ui::{CalendarAccess, CalendarOptions, CalendarSource, CountryLine, OwnDayLine, Settings};
use slint::{ComponentHandle, ModelRc, SharedString};

use crate::{
    calendar::{now, paint, usual},
    choices::{edit, number},
    controller::{Controller, later},
};

/// More would push the rest of the page away, and another letter finds the right one.
const MOST_FOUND: usize = 6;

pub fn connect(controller: &Rc<Controller>, window: &Settings) {
    let page = window.global::<CalendarOptions>();
    let weak = Rc::downgrade(controller);
    page.on_look({
        let weak = weak.clone();
        move |shown| {
            later(&weak, move |controller| controller.modules().calendar.set_watched(shown));
        }
    });
    page.on_allow({
        let weak = weak.clone();
        // Later, because the question waits for an answer in the middle of a click.
        move || later(&weak, |controller| controller.modules().calendar.ask())
    });
    page.on_pick_first_day({
        let weak = weak.clone();
        move |index| {
            let day = usize::try_from(index).ok().and_then(|index| FirstDay::ALL.get(index));
            if let Some(day) = day.copied() {
                edit(&weak, |settings| settings.calendar.first_day = day);
            }
        }
    });
    page.on_pick_before({
        let weak = weak.clone();
        move |minutes| {
            if let Ok(minutes) = minutes.try_into() {
                edit(&weak, |settings| settings.calendar.remind_before = minutes);
            }
        }
    });
    page.on_set_observances({
        let weak = weak.clone();
        move |on| edit(&weak, |settings| settings.calendar.observances = on)
    });
    connect_sources(&page, &weak);
    connect_countries(&page, window, &weak);
    connect_days(&page, &weak);
}

fn connect_sources(page: &CalendarOptions, weak: &Weak<Controller>) {
    let id = |weak: &Weak<Controller>, index: i32| {
        let sources = weak.upgrade()?.modules().calendar.sources();
        Some(sources.get(usize::try_from(index).ok()?)?.id.clone())
    };
    page.on_show_source({
        let weak = weak.clone();
        move |index, shown| {
            let Some(id) = id(&weak, index) else { return };
            edit(&weak, |settings| {
                let hidden = &mut settings.calendar.hidden;
                hidden.retain(|other| *other != id);
                if !shown {
                    hidden.push(id);
                }
            });
        }
    });
    let weak = weak.clone();
    page.on_pick_usual(move |index| {
        if let Some(id) = id(&weak, index) {
            edit(&weak, |settings| settings.calendar.usual = id);
        }
    });
}

fn connect_countries(page: &CalendarOptions, window: &Settings, weak: &Weak<Controller>) {
    let found: Rc<RefCell<Vec<&'static Country>>> = Rc::default();
    page.on_search({
        let (weak, window, found) = (weak.clone(), window.as_weak(), found.clone());
        move |text| {
            let (Some(controller), Some(window)) = (weak.upgrade(), window.upgrade()) else {
                return;
            };
            let russian = controller.speaks_russian();
            let chosen = &controller.settings().calendar.countries;
            let mut countries = countries::search(&text, russian);
            countries.retain(|country| !chosen.iter().any(|other| other.code == country.code));
            countries.truncate(MOST_FOUND);
            let names: Vec<SharedString> =
                countries.iter().map(|country| country.name(russian).into()).collect();
            window.global::<CalendarOptions>().set_found(ModelRc::from(&*names));
            found.replace(countries);
        }
    });
    page.on_add_country({
        let (weak, window) = (weak.clone(), window.as_weak());
        move |index| {
            let country = usize::try_from(index)
                .ok()
                .and_then(|index| found.borrow().get(index).map(|country| country.code));
            let window = window.clone();
            let Some(code) = country else { return };
            // Later, because the line that goes is still handling the press.
            later(&weak, move |controller| {
                if let Some(window) = window.upgrade() {
                    window.global::<CalendarOptions>().set_found(ModelRc::default());
                }
                controller.edit_settings(|settings| {
                    let countries = &mut settings.calendar.countries;
                    if !countries.iter().any(|other| other.code == code) {
                        countries.push(ChosenCountry { code: code.to_owned(), shown: true });
                    }
                });
            });
        }
    });
    page.on_show_country({
        let weak = weak.clone();
        move |index, shown| {
            edit(&weak, |settings| {
                let index = usize::try_from(index).ok();
                let countries = &mut settings.calendar.countries;
                if let Some(country) = index.and_then(|index| countries.get_mut(index)) {
                    country.shown = shown;
                }
            });
        }
    });
    let weak = weak.clone();
    page.on_remove_country(move |index| {
        later(&weak, move |controller| {
            controller.edit_settings(|settings| remove(&mut settings.calendar.countries, index));
        });
    });
}

fn connect_days(page: &CalendarOptions, weak: &Weak<Controller>) {
    page.on_add_day({
        let weak = weak.clone();
        move |name, day, yearly| {
            let Some(date) = phrase::day(&day, now().date, false) else { return false };
            let name = name.trim().to_owned();
            if name.is_empty() {
                return false;
            }
            later(&weak, move |controller| {
                controller.edit_settings(|settings| {
                    settings.calendar.days.push(OwnDay { name, date, yearly });
                });
            });
            true
        }
    });
    let weak = weak.clone();
    page.on_remove_day(move |index| {
        later(&weak, move |controller| {
            controller.edit_settings(|settings| remove(&mut settings.calendar.days, index));
        });
    });
}

fn remove<T>(list: &mut Vec<T>, index: i32) {
    if let Some(index) = usize::try_from(index).ok().filter(|index| *index < list.len()) {
        list.remove(index);
    }
}

/// What changes without a choice of the user.
pub fn show_state(controller: &Controller, window: &Settings) {
    let page = window.global::<CalendarOptions>();
    let (calendar, settings) = (&controller.modules().calendar, controller.settings());
    page.set_access(match calendar.access() {
        Access::NotAsked => CalendarAccess::Ask,
        Access::Denied => CalendarAccess::Denied,
        Access::Full => CalendarAccess::Full,
        Access::Missing => CalendarAccess::Missing,
    });
    let sources = calendar.sources();
    let chosen = usual(&sources, &settings.calendar.usual).map(|source| source.id.clone());
    let sources: Vec<_> = sources
        .iter()
        .map(|source| CalendarSource {
            name: (&source.name).into(),
            account: (&source.account).into(),
            tone: paint(source.colour),
            writable: source.writable,
            shown: !settings.calendar.hidden.contains(&source.id),
            usual: chosen.as_ref() == Some(&source.id),
        })
        .collect();
    page.set_sources(ModelRc::from(&*sources));
    let russian = controller.speaks_russian();
    let countries: Vec<_> = settings
        .calendar
        .countries
        .iter()
        .map(|chosen| CountryLine {
            name: countries::find(&chosen.code)
                .map_or(chosen.code.as_str(), |country| country.name(russian))
                .into(),
            shown: chosen.shown,
            missing: chosen.shown && calendar.is_missing(&chosen.code),
        })
        .collect();
    page.set_countries(ModelRc::from(&*countries));
}

pub fn show(window: &Settings, settings: &Stored) {
    let page = window.global::<CalendarOptions>();
    let calendar = &settings.calendar;
    let first = FirstDay::ALL.iter().position(|day| *day == calendar.first_day);
    page.set_first_day(first.and_then(|index| index.try_into().ok()).unwrap_or(0));
    page.set_before(number(calendar.reminder()));
    page.set_observances(calendar.observances);
    let days: Vec<_> = calendar
        .days
        .iter()
        .map(|own| OwnDayLine {
            name: (&own.name).into(),
            day: own.date.day().into(),
            month: own.date.month().into(),
            year: own.date.year(),
            yearly: own.yearly,
        })
        .collect();
    page.set_days(ModelRc::from(&*days));
}
