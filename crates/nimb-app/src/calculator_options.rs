//! What the user can choose about the calculator.

use std::{
    rc::{Rc, Weak},
    time::Duration,
};

use nimb_core::{
    calc::{Book, Kind, MOST_DECIMALS, UnitId},
    settings::Settings as Stored,
};
use nimb_ui::{CalculatorOptions, CurrencyLine, Settings};
use slint::{ComponentHandle, Model, ModelRc, Timer};

use crate::{
    calculator::capital,
    choices::{edit, number},
    controller::{Controller, speaks_russian},
};

/// Those who publish the rates ask for this link.
const SOURCE: &str = "https://www.exchangerate-api.com";
/// More names are no help, and one more letter shortens the list.
const FOUND: usize = 5;

pub fn connect(controller: &Rc<Controller>, window: &Settings) {
    let page = window.global::<CalculatorOptions>();
    page.set_most_decimals(number(MOST_DECIMALS));
    let weak = Rc::downgrade(controller);
    let change = |field: fn(&mut Stored) -> &mut bool| {
        let weak = weak.clone();
        move |on| edit(&weak, |settings| *field(settings) = on)
    };
    page.on_set_enabled(change(|settings| &mut settings.modules.calculator));
    page.on_set_history(change(|settings| &mut settings.calculator.history));
    page.on_pick_decimals({
        let weak = weak.clone();
        move |number| {
            if let Ok(number) = u32::try_from(number) {
                edit(&weak, |settings| settings.calculator.decimals = number.min(MOST_DECIMALS));
            }
        }
    });
    page.on_open_source(|| {
        nimb_shell::open_link(SOURCE);
    });

    let settings = window.as_weak();
    page.on_search({
        let (weak, settings) = (weak.clone(), settings.clone());
        move |query| {
            if let (Some(controller), Some(window)) = (weak.upgrade(), settings.upgrade()) {
                let settings = controller.settings();
                let (own, russian) =
                    (&settings.calculator.currencies, speaks_russian(settings.language));
                let found = find(&Book::new(), &query, own, russian);
                window.global::<CalculatorOptions>().set_found(ModelRc::from(&*found));
            }
        }
    });
    page.on_add({
        let weak = weak.clone();
        move |index| {
            let Some(window) = settings.upgrade() else { return };
            let page = window.global::<CalculatorOptions>();
            let found = page.get_found();
            let line = usize::try_from(index).ok().and_then(|index| found.row_data(index));
            let Some(code) = line.map(|line| line.code) else { return };
            // Later, because the line that was pressed goes away.
            let (weak, window) = (weak.clone(), window.as_weak());
            Timer::single_shot(Duration::ZERO, move || {
                if let Some(window) = window.upgrade() {
                    window.global::<CalculatorOptions>().set_found(ModelRc::default());
                }
                edit(&weak, |settings| {
                    let currencies = &mut settings.calculator.currencies;
                    if !currencies.iter().any(|own| *own == code.as_str()) {
                        currencies.push(code.to_string());
                    }
                });
            });
        }
    });
    let settings = window.as_weak();
    page.on_remove({
        let weak = weak.clone();
        move |index| {
            // By its code, because a code in the file that nobody knows has no line here.
            let Some(window) = settings.upgrade() else { return };
            let own = window.global::<CalculatorOptions>().get_currencies();
            let line = usize::try_from(index).ok().and_then(|index| own.row_data(index));
            let Some(code) = line.map(|line| line.code) else { return };
            let weak = weak.clone();
            Timer::single_shot(Duration::ZERO, move || {
                edit(&weak, |settings| {
                    settings.calculator.currencies.retain(|own| *own != code.as_str());
                });
            });
        }
    });
    page.on_clear_history(move || {
        let weak: Weak<Controller> = weak.clone();
        Timer::single_shot(Duration::ZERO, move || {
            if let Some(controller) = weak.upgrade() {
                controller.modules().calculator.clear();
            }
        });
    });
}

pub fn show(window: &Settings, settings: &Stored) {
    let page = window.global::<CalculatorOptions>();
    page.set_enabled(settings.modules.calculator);
    page.set_history(settings.calculator.history);
    page.set_decimals(number(settings.calculator.decimals.min(MOST_DECIMALS)));
    let book = Book::new();
    let own = settings.calculator.currencies.iter();
    let own = own.filter_map(|code| book.find(Kind::Currency, code));
    let russian = speaks_russian(settings.language);
    let own: Vec<_> = own.map(|unit| line(&book, unit, russian)).collect();
    page.set_currencies(ModelRc::from(&*own));
}

pub fn show_state(controller: &Controller, window: &Settings) {
    let count = controller.modules().calculator.count();
    window.global::<CalculatorOptions>().set_past_length(i32::try_from(count).unwrap_or(i32::MAX));
}

/// The currencies that fit this search and are not on the list yet.
fn find(book: &Book, query: &str, own: &[String], russian: bool) -> Vec<CurrencyLine> {
    if query.trim().is_empty() {
        return Vec::new();
    }
    let found = book.search(Kind::Currency, query).into_iter();
    let new = found.filter(|unit| !own.iter().any(|code| code == book.unit(*unit).code));
    new.take(FOUND).map(|unit| line(book, unit, russian)).collect()
}

fn line(book: &Book, unit: UnitId, russian: bool) -> CurrencyLine {
    let unit = book.unit(unit);
    CurrencyLine { code: unit.code.into(), name: capital(unit.name(russian)) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_search_leaves_out_what_is_chosen() {
        let book = Book::new();
        let own = ["USD".to_owned()];
        let codes = |query| -> Vec<_> {
            find(&book, query, &own, true).iter().map(|line| line.code.to_string()).collect()
        };
        assert_eq!(codes("бат"), ["THB"]);
        assert_eq!(codes("thb"), ["THB"]);
        assert!(codes(" ").is_empty());
        let dollars = codes("доллар");
        assert_eq!(dollars.len(), FOUND);
        assert!(!dollars.contains(&own[0]));
        assert_eq!(find(&book, "thb", &own, true)[0].name, "Тайский бат");
        assert_eq!(find(&book, "thb", &own, false)[0].name, "Thai baht");
    }
}
