//! The calculator page: what was typed, the converter, the exchange rates and the history.
//!
//! The tables, the rates and the history are in memory only while the page is in front. The rates
//! are downloaded when somebody calculates with a currency and the stored ones have had their day.

use std::{
    cell::{Cell, OnceCell, RefCell},
    fs, io,
    path::{Path, PathBuf},
    rc::Rc,
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use nimb_clipboard::{Board, Content, paste};
use nimb_core::{
    calc::{
        Amount, Answer, Book, Calculator, Choices, History, Kind, Number, Outcome, Rates, Style,
        Unit, UnitId,
    },
    files,
};
use nimb_ui::{Calculator as Page, Exchange, Panel, PastSum, Side, UnitChoice};
use slint::{ComponentHandle, Model, ModelRc, SharedString, Timer, TimerMode};

use crate::modules::{report, tell};

/// Free and without a key. It has the rates of every currency for one day and asks for a link,
/// which is on the settings page. Nobody learns there what is calculated.
const RATES_ADDRESS: &str = "https://open.er-api.com/v6/latest/USD";
/// The answer has 3 KB.
const LONGEST_ANSWER: u64 = 64 * 1024;
const RATES_FILE: &str = "rates.json";
const HISTORY_FILE: &str = "calculations.txt";
/// Nobody has typed so much.
const LONGEST_HISTORY: u64 = 256 * 1024;
/// Without a connection the next try waits so long.
const AFTER_FAILURE: Duration = Duration::from_secs(60);
/// The server can be late with new rates, or the clock of this computer is wrong.
const AFTER_SUCCESS: Duration = Duration::from_secs(3600);
/// Seconds after which the date of the rates stands out.
const OLD: u64 = 3 * 86_400;
const COPIED_FOR: Duration = Duration::from_millis(1200);
/// Other currencies beside an answer in the search window.
const MOST_OTHERS: usize = 3;

/// What the search window calculates with, and what it does with new rates.
type Guest = (Rc<Desk>, Rc<dyn Fn()>);

pub struct Sums {
    panel: slint::Weak<Panel>,
    folder: Option<PathBuf>,
    board: Board,
    enabled: Cell<bool>,
    shown: Cell<bool>,
    /// The page has been in front once, so the converter has its units.
    begun: Cell<bool>,
    russian: Cell<bool>,
    choices: RefCell<Choices>,
    /// Everything that is there only while the page is in front.
    desk: RefCell<Option<Rc<Desk>>>,
    /// The same for the search window.
    guest: RefCell<Option<Guest>>,
    history: RefCell<History>,
    answer: Cell<Option<Answer>>,
    converter: RefCell<Converter>,
    /// The converter shows what is typed above, until somebody uses it.
    follows: Cell<bool>,
    loading: Cell<bool>,
    not_before: Cell<Option<Instant>>,
    copied: Timer,
}

struct Desk {
    book: Book,
    /// Read when the first currency comes.
    rates: OnceCell<Option<Rates>>,
}

impl Desk {
    fn new() -> Rc<Self> {
        Rc::new(Self { book: Book::new(), rates: OnceCell::new() })
    }
}

/// What the search window gets for a text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reply {
    /// As it goes to the clipboard.
    Answer(String),
    /// The rates are missing.
    Waits,
}

/// The two fields below. Units are kept by their codes.
struct Converter {
    kind: Kind,
    units: [&'static str; 2],
    /// The number that the user has typed or that was converted, and its place.
    number: Number,
    typed: usize,
    /// The units in the list that is open.
    listed: Vec<&'static str>,
}

impl Converter {
    fn new(kind: Kind) -> Self {
        let units = kind.first_pair();
        Self { kind, units, number: Number::ONE, typed: 0, listed: Vec::new() }
    }
}

impl Sums {
    pub fn new(panel: &Panel, folder: Option<PathBuf>, board: Board) -> Rc<Self> {
        let this = Rc::new(Self {
            panel: panel.as_weak(),
            folder,
            board,
            enabled: Cell::new(false),
            shown: Cell::new(false),
            begun: Cell::new(false),
            russian: Cell::new(false),
            choices: RefCell::default(),
            desk: RefCell::default(),
            guest: RefCell::default(),
            history: RefCell::default(),
            answer: Cell::default(),
            converter: RefCell::new(Converter::new(Kind::Currency)),
            follows: Cell::new(true),
            loading: Cell::new(false),
            not_before: Cell::default(),
            copied: Timer::default(),
        });
        this.connect(&panel.global());
        this
    }

    fn connect(self: &Rc<Self>, page: &Page) {
        let on = |action: fn(&Self)| {
            let weak = Rc::downgrade(self);
            move || {
                if let Some(this) = weak.upgrade() {
                    action(&this);
                }
            }
        };
        page.on_copy(on(Self::copy));
        page.on_swap(on(Self::swap));
        let on = |action: fn(&Self, SharedString)| {
            let weak = Rc::downgrade(self);
            move |text| {
                if let Some(this) = weak.upgrade() {
                    action(&this, text);
                }
            }
        };
        page.on_typed(on(|this, _| {
            this.follows.set(true);
            this.calculate();
        }));
        page.on_search(on(|this, query| this.list_units(&query)));
        let on = |action: fn(&Self, usize)| {
            let weak = Rc::downgrade(self);
            move |index: i32| {
                if let (Some(this), Ok(index)) = (weak.upgrade(), usize::try_from(index)) {
                    action(&this, index);
                }
            }
        };
        page.on_recall(on(Self::recall));
        page.on_pick_kind(on(Self::pick_kind));
        page.on_pick_unit(on(Self::pick_unit));
        let on = |action: fn(&Self, usize)| {
            let weak = Rc::downgrade(self);
            move |side: Side| {
                if let Some(this) = weak.upgrade() {
                    action(&this, place(side));
                }
            }
        };
        page.on_begin(on(Self::begin));
        page.on_choose_unit(on(Self::choose_unit));
        let weak = Rc::downgrade(self);
        page.on_converted(move |side, text| {
            if let Some(this) = weak.upgrade() {
                this.type_number(place(side), &text);
            }
        });
        let weak = Rc::downgrade(self);
        page.on_arrived(move |fine| {
            if let Some(this) = weak.upgrade() {
                this.arrive(fine);
            }
        });
    }

    pub fn apply(&self, enabled: bool, choices: &Choices, russian: bool) {
        self.enabled.set(enabled);
        let changed =
            self.russian.replace(russian) != russian || *self.choices.borrow() != *choices;
        if changed {
            self.choices.replace(choices.clone());
        }
        if let Some(panel) = self.panel.upgrade() {
            panel.global::<Page>().set_enabled(enabled);
        }
        let stays = self.desk.borrow().is_some();
        self.follow();
        if changed && stays && enabled {
            self.calculate();
            self.show_converter(None);
            self.show_history();
        }
    }

    pub fn set_shown(&self, shown: bool) {
        self.shown.set(shown);
        self.follow();
    }

    /// The page can be in front before the module is switched on, and the other way round.
    fn follow(&self) {
        let works = self.shown.get() && self.enabled.get();
        if self.desk.borrow().is_some() == works {
            return;
        }
        if works {
            self.desk.replace(Some(Desk::new()));
            self.history.replace(self.stored_history());
            self.show_history();
            if !self.begun.replace(true) {
                self.convert(Kind::Currency);
            }
            self.calculate();
            self.show_converter(None);
        } else {
            self.remember();
            self.desk.replace(None);
            self.history.take();
            if let Some(panel) = self.panel.upgrade() {
                let page = panel.global::<Page>();
                page.set_choosing(Side::None);
                page.set_choices(ModelRc::default());
            }
        }
    }

    /// Runs with everything a calculation needs. Without the page there is nothing.
    fn with<T>(&self, action: impl FnOnce(&Page, &Desk, &Choices, Calculator) -> T) -> Option<T> {
        let panel = self.panel.upgrade()?;
        let desk = self.desk.borrow().clone()?;
        Some(
            self.at(&desk, |choices, calculator| {
                action(&panel.global(), &desk, choices, calculator)
            }),
        )
    }

    fn at<T>(&self, desk: &Desk, action: impl FnOnce(&Choices, Calculator) -> T) -> T {
        let choices = self.choices.borrow().clone();
        let calculator = Calculator {
            book: &desk.book,
            rates: desk.rates.get().and_then(Option::as_ref),
            favourites: &choices.currencies,
            russian: self.russian.get(),
        };
        action(&choices, calculator)
    }

    /// The search window is open and wants answers. `on_rates` runs when there are new rates, or
    /// when they have not come.
    pub fn welcome(&self, on_rates: impl Fn() + 'static) {
        if self.enabled.get() {
            self.guest.replace(Some((Desk::new(), Rc::new(on_rates))));
        }
    }

    pub fn dismiss(&self) {
        self.guest.take();
    }

    /// Writes the answer into the `page` of the search window. `None` if this is no calculation,
    /// as with a number alone.
    pub fn answer(&self, page: &Page, text: &str) -> Option<Reply> {
        let (desk, _) = self.guest.borrow().clone()?;
        let outcome = self.ask(&desk, text);
        let reply = match outcome {
            Outcome::Answer(answer) if !answer.trivial => {
                let copied = |choices: &Choices, calculator: Calculator| {
                    choices.style(calculator.russian).copied(answer.amount, &desk.book)
                };
                Reply::Answer(self.at(&desk, copied))
            }
            Outcome::NoRates => Reply::Waits,
            _ => return None,
        };
        self.describe(page, &desk, outcome);
        let others: Vec<_> = page.get_others().iter().take(MOST_OTHERS).collect();
        page.set_others(ModelRc::from(&*others));
        Some(reply)
    }

    /// The answer of the search window was used, so the calculation is worth keeping.
    pub fn keep(&self, text: &str) {
        let Some((desk, _)) = self.guest.borrow().clone() else { return };
        if let Outcome::Answer(answer) = self.ask(&desk, text) {
            if self.desk.borrow().is_none() {
                self.history.replace(self.stored_history());
            }
            self.remember_as(&desk, text, answer);
            if self.desk.borrow().is_none() {
                self.history.take();
            } else {
                self.show_history();
            }
        }
    }

    /// Calculates, and gets the rates if there is a currency in it.
    fn ask(&self, desk: &Desk, text: &str) -> Outcome {
        let ask = || self.at(desk, |_, calculator| calculator.calculate(text));
        let outcome = ask();
        let money = match outcome {
            Outcome::NoRates => true,
            Outcome::Answer(answer) => answer.money,
            Outcome::Nothing | Outcome::Impossible => false,
        };
        if !money {
            return outcome;
        }
        self.need_rates(desk);
        ask()
    }

    /// Reads the stored rates and asks for new ones, if these have had their day.
    fn need_rates(&self, desk: &Desk) {
        let rates = desk.rates.get_or_init(|| read_rates(self.folder.as_deref()?));
        let outdated = rates.as_ref().is_none_or(|rates| rates.is_outdated(now()));
        let waits = self.not_before.get().is_some_and(|time| Instant::now() < time);
        if outdated && !waits && !self.loading.get() {
            self.load_rates();
        }
    }

    fn load_rates(&self) {
        let Some(folder) = self.folder.clone() else { return };
        let panel = self.panel.clone();
        let load = move || {
            let fine = report("load the exchange rates", fetch_rates(&folder)).is_some();
            // Fails only when the event loop has ended.
            let _ = panel.upgrade_in_event_loop(move |panel| {
                panel.global::<Page>().invoke_arrived(fine);
            });
        };
        let started = thread::Builder::new().name("rates".into()).spawn(load);
        self.loading.set(report("load the exchange rates", started).is_some());
    }

    fn arrive(&self, fine: bool) {
        self.loading.set(false);
        let pause = if fine { AFTER_SUCCESS } else { AFTER_FAILURE };
        self.not_before.set(Instant::now().checked_add(pause));
        if fine && self.desk.borrow().is_some() {
            self.desk.replace(Some(Desk::new()));
        }
        let guest = self.guest.borrow().clone();
        if let Some((_, on_rates)) = guest {
            if fine {
                self.guest.replace(Some((Desk::new(), on_rates.clone())));
            }
            on_rates();
        }
        self.calculate();
        // Somebody may be typing below, and that field stays as it is.
        let typed = self.converter.borrow().typed;
        self.show_converter((!self.follows.get()).then_some(typed));
    }

    /// Shows the answer to the upper field, and the same conversion below.
    fn calculate(&self) {
        let Some(panel) = self.panel.upgrade() else { return };
        let Some(desk) = self.desk.borrow().clone() else { return };
        let page = panel.global::<Page>();
        let outcome = self.ask(&desk, &page.get_text());
        let answer = if let Outcome::Answer(answer) = outcome { Some(answer) } else { None };
        self.answer.set(answer);
        self.describe(&page, &desk, outcome);

        if self.follows.get()
            && let Some((from, to)) =
                answer.and_then(|answer| Some((answer.source?, answer.amount)))
            && let (Some(one), Some(other)) = (from.unit, to.unit)
        {
            self.with(|_, desk, _, _| {
                let mut converter = self.converter.borrow_mut();
                converter.kind = desk.book.unit(one).kind;
                converter.units = [desk.book.unit(one).code, desk.book.unit(other).code];
                converter.number = from.number;
                converter.typed = 0;
            });
            self.show_converter(None);
        }
    }

    /// Writes the answer and what belongs to it.
    fn describe(&self, page: &Page, desk: &Desk, outcome: Outcome) {
        let answer = if let Outcome::Answer(answer) = outcome { Some(answer) } else { None };
        self.at(desk, |choices, calculator| {
            let style = choices.style(calculator.russian);
            let shown = |amount| SharedString::from(style.amount(amount, &desk.book));
            page.set_copied(false);
            page.set_result(answer.map(|answer| shown(answer.amount)).unwrap_or_default());
            page.set_impossible(matches!(outcome, Outcome::Impossible));
            page.set_waiting(matches!(outcome, Outcome::NoRates));
            page.set_loading(self.loading.get());

            let rates = desk.rates.get().and_then(Option::as_ref);
            let conversion = answer.and_then(|answer| Some((answer.source?, answer.amount)));
            let money = |amount: Amount| {
                amount.unit.filter(|unit| desk.book.unit(*unit).kind == Kind::Currency)
            };
            let rate = conversion.and_then(|(from, to)| {
                let (from, to) = (money(from)?, money(to)?);
                let one = calculator.convert(Number::ONE, from, to)?;
                let one = Amount::of(one, to);
                Some(format!("{} = {}", whole_one(desk, from, calculator.russian), shown(one)))
            });
            page.set_rate(rate.unwrap_or_default().into());
            if let Some(rates) = rates {
                let (month, day) = rates.date();
                page.set_month(month.cast_signed());
                page.set_day(day.cast_signed());
                page.set_old(now() > rates.updated() + OLD);
            }

            // The answer itself and what was typed are there already.
            let answered = answer.and_then(|answer| Some((money(answer.amount)?, answer)));
            let others = answered.into_iter().flat_map(|(unit, answer)| {
                let source = answer.source.and_then(money);
                let favourites = choices
                    .currencies
                    .iter()
                    .filter_map(|code| desk.book.find(Kind::Currency, code));
                favourites.filter(move |other| *other != unit && Some(*other) != source).filter_map(
                    move |other| {
                        Some((other, calculator.convert(answer.amount.number, unit, other)?))
                    },
                )
            });
            let others: Vec<_> = others
                .map(|(unit, number)| Exchange {
                    name: capital(desk.book.unit(unit).short(calculator.russian)),
                    amount: shown(Amount::of(number, unit)),
                })
                .collect();
            page.set_others(ModelRc::from(&*others));
        });
    }

    /// Writes both fields, or only the one that nobody is typing into.
    fn show_converter(&self, typing: Option<usize>) {
        // Rates that are stored are shown, but only a calculation asks for new ones.
        if self.converter.borrow().kind == Kind::Currency
            && let Some(desk) = self.desk.borrow().clone()
        {
            desk.rates.get_or_init(|| read_rates(self.folder.as_deref()?));
        }
        self.with(|page, desk, choices, calculator| {
            let converter = self.converter.borrow();
            let style = choices.style(calculator.russian);
            let units = converter.units.map(|code| desk.book.find(converter.kind, code));
            let [Some(left), Some(right)] = units else { return };
            let units = [left, right];
            let (from, to) = (converter.typed, 1 - converter.typed);
            let other = calculator.convert(converter.number, units[from], units[to]);
            for (place, number) in [(from, Some(converter.number)), (to, other)] {
                if typing == Some(place) {
                    continue;
                }
                // A typed number stays as it is, and only a result has the places of money.
                let amount = |number| {
                    if place == from { plain(number) } else { Amount::of(number, units[place]) }
                };
                let text = number.map(|number| style.number(amount(number), &desk.book));
                let text = text.unwrap_or_default();
                set_field(page, place, text.into());
            }
            page.set_kind(place_of(converter.kind));
            let label = |unit| -> SharedString {
                let unit = desk.book.unit(unit);
                if unit.kind == Kind::Currency {
                    format!("{}, {}", unit.code, unit.short(calculator.russian)).into()
                } else {
                    unit.name(calculator.russian).into()
                }
            };
            page.set_left_unit(label(left));
            page.set_right_unit(label(right));
            page.set_left_sign(sign_of(desk.book.unit(left), calculator.russian));
            page.set_right_sign(sign_of(desk.book.unit(right), calculator.russian));
        });
    }

    /// The field gets its number without spaces, so that a digit more does not break the groups.
    fn begin(&self, place: usize) {
        self.with(|page, desk, choices, calculator| {
            let converter = self.converter.borrow();
            let Some(unit) = desk.book.find(converter.kind, converter.units[place]) else { return };
            let amount = if place == converter.typed {
                Some(plain(converter.number))
            } else {
                let from = desk.book.find(converter.kind, converter.units[converter.typed]);
                let number = from.and_then(|from| calculator.convert(converter.number, from, unit));
                number.map(|number| Amount::of(number, unit))
            };
            if let Some(amount) = amount {
                let text = choices.style(calculator.russian).copied(amount, &desk.book);
                set_field(page, place, text.into());
            }
        });
    }

    fn type_number(&self, place: usize, text: &str) {
        self.follows.set(false);
        let number = self.with(|_, _, _, calculator| calculator.number(text)).flatten();
        let Some(number) = number else {
            // The other field has nothing to say about it.
            self.with(|page, _, _, _| set_field(page, 1 - place, SharedString::default()));
            return;
        };
        {
            let mut converter = self.converter.borrow_mut();
            converter.number = number;
            converter.typed = place;
        }
        self.use_converter();
        self.show_converter(Some(place));
    }

    /// Somebody calculates below, and with a currency this needs rates of today.
    fn use_converter(&self) {
        if self.converter.borrow().kind == Kind::Currency
            && let Some(desk) = self.desk.borrow().clone()
        {
            self.need_rates(&desk);
        }
    }

    fn swap(&self) {
        self.follows.set(false);
        self.converter.borrow_mut().units.reverse();
        self.use_converter();
        self.show_converter(None);
    }

    fn pick_kind(&self, index: usize) {
        let Some(kind) = Kind::ALL.get(index).copied() else { return };
        if self.converter.borrow().kind != kind {
            self.follows.set(false);
            self.convert(kind);
            self.use_converter();
            self.show_converter(None);
        }
    }

    /// Begins with the two units that belong to this kind.
    fn convert(&self, kind: Kind) {
        let mut converter = Converter::new(kind);
        if let (Kind::Currency, Some((first, second))) = (kind, self.favourite_pair()) {
            converter.units = [first, second];
        }
        self.converter.replace(converter);
    }

    fn favourite_pair(&self) -> Option<(&'static str, &'static str)> {
        self.with(|_, desk, choices, _| {
            let mut codes = choices.currencies.iter().filter_map(|code| {
                Some(desk.book.unit(desk.book.find(Kind::Currency, code)?).code)
            });
            Some((codes.next()?, codes.next()?))
        })?
    }

    fn choose_unit(&self, place: usize) {
        self.with(|page, _, _, _| {
            page.set_choosing(if place == 0 { Side::Left } else { Side::Right });
        });
        self.list_units("");
    }

    fn list_units(&self, query: &str) {
        self.with(|page, desk, choices, calculator| {
            let mut converter = self.converter.borrow_mut();
            let side = place(page.get_choosing());
            let found = desk.book.search(converter.kind, query);
            let mut units: Vec<_> = found.into_iter().map(|id| desk.book.unit(id)).collect();
            if converter.kind == Kind::Currency {
                let rank = |code: &str| {
                    choices.currencies.iter().position(|own| own == code).unwrap_or(usize::MAX)
                };
                units.sort_by_key(|unit| rank(unit.code));
            }
            let lines: Vec<_> = units
                .iter()
                .map(|unit| UnitChoice {
                    name: capital(unit.name(calculator.russian)),
                    sign: sign_of(unit, calculator.russian),
                    chosen: unit.code == converter.units[side],
                })
                .collect();
            converter.listed = units.iter().map(|unit| unit.code).collect();
            page.set_choices(ModelRc::from(&*lines));
        });
    }

    fn pick_unit(&self, index: usize) {
        let chosen = self.with(|page, _, _, _| {
            let mut converter = self.converter.borrow_mut();
            let code = converter.listed.get(index).copied()?;
            let side = page.get_choosing();
            let own = place(side);
            // The same unit on both sides converts nothing.
            if converter.units[1 - own] == code {
                converter.units.reverse();
            } else {
                converter.units[own] = code;
            }
            page.set_chosen(side);
            page.set_choosing(Side::None);
            Some(())
        });
        if chosen.flatten().is_some() {
            self.follows.set(false);
            self.use_converter();
            self.show_converter(None);
        }
    }

    fn copy(&self) {
        let Some(answer) = self.answer.get() else { return };
        let text = self.with(|_, desk, choices, calculator| {
            choices.style(calculator.russian).copied(answer.amount, &desk.book)
        });
        let Some(text) = text else { return };
        if report("copy the result", paste::put(&self.board, &Content::text(text))).is_none() {
            return;
        }
        self.follow_copy();
    }

    /// A calculation that was copied is worth keeping.
    fn follow_copy(&self) {
        self.remember();
        self.show_history();
        let Some(panel) = self.panel.upgrade() else { return };
        panel.global::<Page>().set_copied(true);
        tell(&panel);
        let weak = self.panel.clone();
        self.copied.start(TimerMode::SingleShot, COPIED_FOR, move || {
            if let Some(panel) = weak.upgrade() {
                panel.global::<Page>().set_copied(false);
                tell(&panel);
            }
        });
    }

    fn recall(&self, index: usize) {
        let text = self.history.borrow().entries().get(index).map(|entry| entry.text.clone());
        let (Some(text), Some(panel)) = (text, self.panel.upgrade()) else { return };
        self.remember();
        panel.global::<Page>().set_text(text.into());
        self.follows.set(true);
        self.calculate();
        self.show_history();
    }

    /// Keeps the calculation that is on the page, unless it is only a number.
    fn remember(&self) {
        let (Some(answer), Some(panel)) = (self.answer.get(), self.panel.upgrade()) else { return };
        if let Some(desk) = self.desk.borrow().clone() {
            self.remember_as(&desk, &panel.global::<Page>().get_text(), answer);
        }
    }

    fn remember_as(&self, desk: &Desk, text: &str, answer: Answer) {
        if answer.trivial || !self.choices.borrow().history {
            return;
        }
        let result = self.at(desk, |choices, calculator| {
            choices.style(calculator.russian).amount(answer.amount, &desk.book)
        });
        let mut history = self.history.borrow_mut();
        if history.add(text, &result)
            && let Some(folder) = &self.folder
        {
            let stored = store(folder, HISTORY_FILE, history.stored().as_bytes());
            report("store the calculation", stored);
        }
    }

    fn show_history(&self) {
        let Some(panel) = self.panel.upgrade() else { return };
        let history = self.history.borrow();
        let kept = if self.choices.borrow().history { history.entries() } else { &[] };
        let lines: Vec<_> = kept
            .iter()
            .map(|entry| PastSum { text: (&entry.text).into(), result: (&entry.result).into() })
            .collect();
        panel.global::<Page>().set_history(ModelRc::from(&*lines));
    }

    fn stored_history(&self) -> History {
        let stored = self
            .folder
            .as_ref()
            .and_then(|folder| read_short(&folder.join(HISTORY_FILE), LONGEST_HISTORY));
        stored.map(|stored| History::read(&stored)).unwrap_or_default()
    }

    /// How many calculations are kept.
    pub fn count(&self) -> usize {
        self.stored_history().entries().len()
    }

    pub fn clear(&self) {
        self.history.take();
        // What is on the page would come back as soon as it is left.
        self.answer.set(None);
        if let Some(panel) = self.panel.upgrade() {
            panel.global::<Page>().set_text(SharedString::default());
        }
        self.calculate();
        self.show_history();
        if let Some(folder) = &self.folder {
            report("clear the calculations", files::remove_if_exists(&folder.join(HISTORY_FILE)));
        }
        if let Some(panel) = self.panel.upgrade() {
            tell(&panel);
        }
    }
}

fn place(side: Side) -> usize {
    usize::from(side == Side::Right)
}

fn place_of(kind: Kind) -> i32 {
    let place = Kind::ALL.iter().position(|other| *other == kind).unwrap_or(0);
    i32::try_from(place).unwrap_or(0)
}

fn set_field(page: &Page, place: usize, text: SharedString) {
    if place == 0 {
        page.set_left(text);
    } else {
        page.set_right(text);
    }
}

/// Without a unit, so it keeps the places that it has.
fn plain(number: Number) -> Amount {
    Amount { number, unit: None, percent: false }
}

/// What stands beside a name: the code of a currency, or what is written behind an amount.
fn sign_of(unit: &Unit, russian: bool) -> SharedString {
    match unit.kind {
        Kind::Currency => unit.code.into(),
        _ => unit.sign(russian).into(),
    }
}

/// "1 ฿", without the places after the point that amounts have.
fn whole_one(desk: &Desk, unit: UnitId, russian: bool) -> String {
    let style = Style { russian, decimals: 0 };
    style.amount(Amount::of(Number::ONE, unit), &desk.book)
}

pub fn capital(name: &str) -> SharedString {
    let mut letters = name.chars();
    let first = letters.next().into_iter().flat_map(char::to_uppercase);
    first.chain(letters).collect::<String>().into()
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs()
}

fn fetch_rates(folder: &Path) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let answer = nimb_pictures::download(RATES_ADDRESS, LONGEST_ANSWER)?;
    let answer = String::from_utf8(answer)?;
    // The old rates are better than an answer that nobody can read.
    Rates::read(&answer).ok_or("the answer has no rates")?;
    Ok(store(folder, RATES_FILE, answer.as_bytes())?)
}

fn read_rates(folder: &Path) -> Option<Rates> {
    Rates::read(&read_short(&folder.join(RATES_FILE), LONGEST_ANSWER)?)
}

/// `None` also for a file that somebody else has made much longer.
fn read_short(path: &Path, longest: u64) -> Option<String> {
    let length = fs::metadata(path).ok()?.len();
    if length > longest {
        return None;
    }
    fs::read_to_string(path).ok()
}

fn store(folder: &Path, name: &str, contents: &[u8]) -> io::Result<()> {
    files::create_private_dir(folder)?;
    files::write_atomic(&folder.join(name), contents)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::notices::testing::wait;

    /// Good until 2100, so no test asks for new ones.
    const RATES: &str = r#"{"result":"success","time_last_update_unix":4102358400,
        "time_next_update_unix":4102444800,"base_code":"USD",
        "rates":{"USD":1,"EUR":0.934427,"RUB":82.174129,"CNY":6.690327,"THB":33.931489}}"#;

    struct Desktop {
        panel: Panel,
        sums: Rc<Sums>,
        folder: PathBuf,
    }

    impl Desktop {
        fn new(name: &str, rates: Option<&str>) -> Self {
            wait(0);
            let folder = std::env::temp_dir().join(format!("nimb-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&folder);
            if let Some(rates) = rates {
                store(&folder, RATES_FILE, rates.as_bytes()).unwrap();
            }
            let panel = Panel::new().unwrap();
            let board = Board::Private(name.into());
            let sums = Sums::new(&panel, Some(folder.clone()), board);
            // Nothing goes out in a test.
            sums.not_before.set(Instant::now().checked_add(Duration::from_secs(3600)));
            sums.apply(true, &Choices::default(), true);
            sums.set_shown(true);
            Self { panel, sums, folder }
        }

        fn page(&self) -> Page<'_> {
            self.panel.global()
        }

        fn type_text(&self, text: &str) {
            self.page().set_text(text.into());
            self.page().invoke_typed(text.into());
        }

        fn fields(&self) -> (String, String) {
            (spaced(&self.page().get_left()), spaced(&self.page().get_right()))
        }
    }

    impl Drop for Desktop {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.folder);
        }
    }

    fn spaced(text: &str) -> String {
        text.replace('\u{a0}', " ")
    }

    #[test]
    fn the_search_window_gets_answers_of_its_own() {
        let desktop = Desktop::new("sums-guest", Some(RATES));
        let window = nimb_ui::SearchWindow::new().unwrap();
        let page = window.global::<Page>();
        let ask = |text| desktop.sums.answer(&page, text);
        assert_eq!(ask("2+2"), None, "nobody has opened it");

        desktop.sums.welcome(|| ());
        assert_eq!(ask("2+2"), Some(Reply::Answer("4".into())));
        assert_eq!(page.get_result(), "4");
        assert_eq!(page.get_others().row_count(), 0);
        assert_eq!(ask("Safari"), None);
        assert_eq!(ask("42"), None, "a number alone is no question");

        let Some(Reply::Answer(copied)) = ask("100 usd in eur") else { panic!("no answer") };
        assert!(copied.starts_with("93"), "{copied}");
        // The sign in the number is that of the region.
        let rate = page.get_rate().replace(',', ".");
        assert!(rate.contains("0.93"), "{rate}");
        assert!((1..=MOST_OTHERS).contains(&page.get_others().row_count()));
        assert_eq!(desktop.page().get_text(), "", "the page of the panel stays as it is");

        // Only a used answer goes to the history.
        assert!(desktop.sums.stored_history().is_empty());
        desktop.sums.keep("2+2");
        assert_eq!(desktop.sums.stored_history().entries().len(), 1);
        desktop.sums.dismiss();
        assert_eq!(ask("2+2"), None);
    }

    #[test]
    fn without_rates_the_search_window_waits() {
        let desktop = Desktop::new("sums-waits", None);
        let window = nimb_ui::SearchWindow::new().unwrap();
        desktop.sums.welcome(|| ());
        let ask = |text| desktop.sums.answer(&window.global::<Page>(), text);
        assert_eq!(ask("100 usd in eur"), Some(Reply::Waits));
        assert_eq!(ask("2 km in m"), Some(Reply::Answer("2000".into())));
    }

    #[test]
    fn a_currency_fills_the_whole_page() {
        let desktop = Desktop::new("sums-money", Some(RATES));
        let page = desktop.page();
        desktop.type_text("100 тысяч бат в долларах");
        assert_eq!(spaced(&page.get_result()), "2 947,11 $");
        assert_eq!(spaced(&page.get_rate()), "1 ฿ = 0,0295 $");
        assert_eq!((page.get_month(), page.get_day(), page.get_old()), (12, 31, false));
        let others: Vec<_> = page
            .get_others()
            .iter()
            .map(|other| (other.name.to_string(), spaced(&other.amount)))
            .collect();
        let expected = [("Евро", "2 753,86 €"), ("Рубль", "242 176,61 ₽"), ("Юань", "19 717,16 ¥")];
        assert_eq!(others, expected.map(|(name, amount)| (name.to_owned(), amount.to_owned())));
        assert_eq!(desktop.fields(), ("100 000".into(), "2 947,11".into()));
        assert_eq!((page.get_left_unit().as_str(), page.get_kind()), ("THB, бат", 0));
        assert_eq!(page.get_right_sign(), "USD");

        desktop.type_text("5 миль");
        assert_eq!(spaced(&page.get_result()), "8,05 км");
        assert_eq!((page.get_rate().as_str(), page.get_others().row_count()), ("", 0));
        assert_eq!(page.get_kind(), 1);

        desktop.type_text("5 миль в абв");
        assert_eq!(page.get_result(), "");
        assert_eq!(page.get_text(), "5 миль в абв");
        desktop.type_text("5 / 0");
        assert!(page.get_impossible());
    }

    #[test]
    fn both_fields_convert_into_the_other_one() {
        let desktop = Desktop::new("sums-fields", Some(RATES));
        let page = desktop.page();
        assert_eq!(desktop.fields(), ("1".into(), "0,93".into()));
        page.invoke_pick_kind(1);
        assert_eq!(desktop.fields(), ("1".into(), "1,61".into()));
        page.set_left("1000".into());
        page.invoke_converted(Side::Left, "1000".into());
        assert_eq!(desktop.fields(), ("1000".into(), "1 609,34".into()));
        page.set_right("5".into());
        page.invoke_converted(Side::Right, "5".into());
        assert_eq!(desktop.fields(), ("3,11".into(), "5".into()));
        page.invoke_converted(Side::Right, "5 +* 7".into());
        assert_eq!(desktop.fields().0, "");
        page.invoke_converted(Side::Right, "5".into());
        page.invoke_swap();
        assert_eq!(page.get_left_unit(), "километр");
        assert_eq!(desktop.fields(), ("8,05".into(), "5".into()));

        // The cursor finds a number that can be changed.
        page.invoke_converted(Side::Left, "1234567".into());
        page.invoke_begin(Side::Left);
        assert_eq!(page.get_left(), "1234567");

        page.invoke_choose_unit(Side::Left);
        assert_eq!(page.get_choosing(), Side::Left);
        page.invoke_search("морск".into());
        assert_eq!(page.get_choices().row_count(), 1);
        page.invoke_pick_unit(0);
        assert_eq!((page.get_choosing(), page.get_chosen()), (Side::None, Side::Left));
        assert_eq!(page.get_left_unit(), "морская миля");
        page.invoke_pick_unit(99);
    }

    /// The clipboard belongs to the first thread, which is not the one of a test.
    #[test]
    fn a_calculation_comes_back_from_the_history() {
        let desktop = Desktop::new("sums-history", None);
        let page = desktop.page();
        let texts =
            || -> Vec<_> { page.get_history().iter().map(|sum| sum.text.to_string()).collect() };
        desktop.type_text("48 × 12");
        desktop.sums.follow_copy();
        assert!(page.get_copied());
        desktop.type_text("125");
        desktop.sums.follow_copy();
        assert_eq!(texts(), ["48 × 12"], "a number alone is no calculation");
        desktop.type_text("5 миль");
        desktop.sums.set_shown(false);
        assert!(desktop.sums.desk.borrow().is_none());
        assert_eq!(desktop.sums.count(), 2);

        desktop.sums.set_shown(true);
        assert_eq!(texts(), ["5 миль", "48 × 12"]);
        page.invoke_recall(1);
        assert_eq!((page.get_text().as_str(), page.get_result().as_str()), ("48 × 12", "576"));

        let without = Choices { history: false, ..Choices::default() };
        desktop.sums.apply(true, &without, true);
        assert!(texts().is_empty());
        desktop.type_text("2 + 2");
        desktop.sums.follow_copy();
        assert_eq!(desktop.sums.count(), 2, "nothing new is kept");
        desktop.sums.clear();
        assert_eq!((desktop.sums.count(), page.get_text().as_str()), (0, ""));
    }

    #[test]
    fn old_rates_are_used_with_their_date() {
        let old = RATES.replace("4102358400", "1798329751").replace("4102444800", "1798417821");
        let desktop = Desktop::new("sums-old", Some(&old));
        let page = desktop.page();
        desktop.type_text("100 бат в долларах");
        assert_eq!(spaced(&page.get_result()), "2,95 $");
        assert_eq!((page.get_month(), page.get_day()), (12, 27));
        assert!(!page.get_waiting());
    }

    #[test]
    fn without_any_rates_the_amount_waits_for_them() {
        let desktop = Desktop::new("sums-none", None);
        let page = desktop.page();
        desktop.type_text("100 бат в долларах");
        assert_eq!((page.get_result().as_str(), page.get_waiting()), ("", true));
        // They come while the page is open.
        store(&desktop.folder, RATES_FILE, RATES.as_bytes()).unwrap();
        page.invoke_arrived(true);
        assert_eq!(spaced(&page.get_result()), "2,95 $");
        assert!(!page.get_waiting());
        assert_eq!(desktop.fields(), ("100".into(), "2,95".into()));
    }

    #[test]
    fn a_page_that_is_there_first_calculates_too() {
        let desktop = Desktop::new("sums-first", Some(RATES));
        desktop.sums.apply(false, &Choices::default(), true);
        assert!(desktop.sums.desk.borrow().is_none());
        desktop.page().set_text("2 + 2".into());
        desktop.sums.apply(true, &Choices::default(), true);
        assert_eq!(desktop.page().get_result(), "4");
        assert_eq!(desktop.page().get_left_sign(), "USD");
    }

    #[test]
    fn a_page_that_is_off_does_nothing() {
        let desktop = Desktop::new("sums-off", Some(RATES));
        desktop.sums.set_shown(false);
        desktop.sums.apply(false, &Choices::default(), true);
        desktop.sums.set_shown(true);
        desktop.type_text("2 + 2");
        assert!(desktop.sums.desk.borrow().is_none());
        assert_eq!(desktop.page().get_result(), "");
        assert!(!desktop.page().get_enabled());
    }
}
