//! Turns counted tokens into what the page shows.

use std::{collections::HashMap, hash::Hash};

use super::{
    Tokens, local, prices,
    store::{DAY, SLOT, Store},
};
use crate::Service;

pub const WEEKS: usize = 13;
/// Work without a new answer for this long is not called current.
const LIVE_FOR: u32 = 5 * 60;
/// Rows that fit on the cards.
const ROWS: usize = 4;
const WORKS: usize = 2;

/// Everything about the last weeks. Money is what the same requests would cost through the API.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Report {
    /// Some logs are not read yet, so the numbers still grow.
    pub counting: bool,
    /// Today, 7 days and 30 days, all including today.
    pub periods: [Period; 3],
    pub works: Vec<Work>,
    pub activity: Activity,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Period {
    pub dollars: f64,
    pub tokens: u64,
    /// Share of the prompts that came from the cache.
    pub cached: f64,
    pub services: Vec<Part>,
    /// Hours of a day, or days.
    pub bars: Vec<Bar>,
    pub models: Vec<Part>,
    pub projects: Vec<Part>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Part {
    pub service: Option<Service>,
    pub name: String,
    /// `None` when no price is known.
    pub dollars: Option<f64>,
    pub tokens: u64,
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Bar {
    pub start: Start,
    /// Dollars of Claude and of ChatGPT.
    pub dollars: [f64; 2],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Start {
    Hour(u8),
    Day { month: u8, day: u8 },
}

impl Default for Start {
    fn default() -> Self {
        Self::Hour(0)
    }
}

/// What a tool is doing, or did last.
#[derive(Debug, Clone, PartialEq)]
pub struct Work {
    pub service: Service,
    pub project: String,
    pub model: String,
    pub live: bool,
    /// Moments in seconds since 1970.
    pub started: u32,
    pub last: u32,
    pub output: u64,
    pub dollars: f64,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Activity {
    pub dollars: f64,
    pub active_days: u32,
    /// Days in a row until now. Today counts only when there was work already.
    pub streak: u32,
    /// Days from the Monday that is 12 weeks before this one. The last ones can be ahead.
    pub days: Vec<Cell>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Cell {
    pub month: u8,
    pub day: u8,
    pub dollars: f64,
    pub active: bool,
    pub ahead: bool,
}

#[derive(Default, Clone, Copy)]
struct Sum {
    dollars: f64,
    priced: bool,
    tokens: Tokens,
}

impl Sum {
    fn add(&mut self, tokens: Tokens, dollars: Option<f64>) {
        self.dollars += dollars.unwrap_or(0.0);
        self.priced |= dollars.is_some();
        self.tokens += tokens;
    }
}

/// `offset` tells how far the local clock is ahead at a moment.
pub fn report(
    store: &Store,
    services: &[Service],
    now: u32,
    offset: impl Fn(u32) -> i64,
) -> Report {
    // The offset is the same for all slots of a day, except on two nights of a year.
    let mut offsets = HashMap::new();
    let mut local = |at: u32| {
        let quarter = at / (DAY / 4);
        i64::from(at) + *offsets.entry(quarter).or_insert_with(|| offset(at))
    };
    let day_length = i64::from(DAY);
    let now_there = local(now);
    let today = now_there.div_euclid(day_length);
    // 1970 began on a Thursday.
    let monday = today - (today + 3).rem_euclid(7);
    let first = monday - 7 * (WEEKS as i64 - 1);

    let mut periods = [Counted::new(24), Counted::new(7), Counted::new(30)];
    let mut days = vec![Sum::default(); WEEKS * 7];
    for (key, tokens) in store.buckets.iter().filter(|(key, _)| services.contains(&key.service)) {
        let there = local(key.slot * SLOT);
        let day = there.div_euclid(day_length);
        let ago = today - day;
        let dollars = prices::dollars(key.service, store.model(key.model), key.rate, tokens);
        if let Some(sum) = usize::try_from(day - first).ok().and_then(|day| days.get_mut(day)) {
            sum.add(*tokens, dollars);
        }
        let hour = there.rem_euclid(day_length) / 3600;
        for (period, bar) in periods.iter_mut().zip([hour, 6 - ago, 29 - ago]) {
            let inside = (0..=today).contains(&day) && ago >= 0 && ago < period.days();
            if let Some(bar) = usize::try_from(bar).ok().filter(|_| inside) {
                period.add(key.service, key.model, key.project, bar, *tokens, dollars);
            }
        }
    }

    let cells = days.iter().enumerate().map(|(index, sum)| {
        let number = first + index as i64;
        let (_, month, day) = local::date(number);
        let active = sum.tokens != Tokens::default();
        Cell { month, day, dollars: sum.dollars, active, ahead: number > today }
    });
    let cells: Vec<_> = cells.collect();
    let until_now = usize::try_from(today - first).unwrap_or(0);
    let mut back = cells[..=until_now.min(cells.len() - 1)].iter().rev().peekable();
    // The day is not over, so an empty one does not end the row yet.
    back.next_if(|today| !today.active);
    let activity = Activity {
        dollars: cells.iter().map(|cell| cell.dollars).sum(),
        active_days: cells.iter().filter(|cell| cell.active).count() as u32,
        streak: back.take_while(|cell| cell.active).count() as u32,
        days: cells,
    };
    let start = |period: usize, bar: usize| match period {
        0 => Start::Hour(bar as u8),
        _ => {
            let length = if period == 1 { 7 } else { 30 };
            let (_, month, day) = local::date(today - length + 1 + bar as i64);
            Start::Day { month, day }
        }
    };
    let mut index = 0..;
    let periods = periods.map(|period| {
        let number = index.next().unwrap_or(0);
        period.finish(store, |bar| start(number, bar))
    });
    Report { counting: false, periods, works: works(store, services, now), activity }
}

struct Counted {
    total: Sum,
    services: HashMap<Service, Sum>,
    models: HashMap<(Service, u16), Sum>,
    projects: HashMap<u16, Sum>,
    bars: Vec<[f64; 2]>,
}

impl Counted {
    fn new(bars: usize) -> Self {
        Self {
            total: Sum::default(),
            services: HashMap::new(),
            models: HashMap::new(),
            projects: HashMap::new(),
            bars: vec![[0.0; 2]; bars],
        }
    }

    fn days(&self) -> i64 {
        if self.bars.len() == 24 { 1 } else { self.bars.len() as i64 }
    }

    fn add(
        &mut self,
        service: Service,
        model: u16,
        project: u16,
        bar: usize,
        tokens: Tokens,
        dollars: Option<f64>,
    ) {
        self.total.add(tokens, dollars);
        self.services.entry(service).or_default().add(tokens, dollars);
        self.models.entry((service, model)).or_default().add(tokens, dollars);
        self.projects.entry(project).or_default().add(tokens, dollars);
        if let Some(bar) = self.bars.get_mut(bar) {
            bar[usize::from(service != Service::Claude)] += dollars.unwrap_or(0.0);
        }
    }

    fn finish(self, store: &Store, start: impl Fn(usize) -> Start) -> Period {
        let Tokens { input, write, read, .. } = self.total.tokens;
        let prompts = input + write[0] + write[1] + read;
        let bars = self.bars.iter().enumerate();
        Period {
            dollars: self.total.dollars,
            tokens: self.total.tokens.all(),
            cached: if prompts == 0 { 0.0 } else { read as f64 / prompts as f64 },
            services: parts(self.services, |service| (Some(service), String::new())),
            bars: bars.map(|(at, dollars)| Bar { start: start(at), dollars: *dollars }).collect(),
            models: parts(self.models, |(service, model)| {
                (Some(service), model_name(store.model(model)))
            }),
            projects: parts(self.projects, |project| (None, store.project(project).to_owned())),
        }
    }
}

/// The largest ones, by money and then by tokens.
fn parts<K: Eq + Hash>(
    sums: HashMap<K, Sum>,
    name: impl Fn(K) -> (Option<Service>, String),
) -> Vec<Part> {
    let mut parts: Vec<_> = sums
        .into_iter()
        .map(|(key, sum)| {
            let (service, name) = name(key);
            let dollars = sum.priced.then_some(sum.dollars);
            Part { service, name, dollars, tokens: sum.tokens.all() }
        })
        .collect();
    parts.sort_by(|a, b| {
        let money = |part: &Part| part.dollars.unwrap_or(0.0);
        money(b).total_cmp(&money(a)).then(b.tokens.cmp(&a.tokens)).then(a.name.cmp(&b.name))
    });
    parts.truncate(ROWS);
    parts
}

/// Current work by project, or the last work of every service.
fn works(store: &Store, services: &[Service], now: u32) -> Vec<Work> {
    let mut works: Vec<Work> = Vec::new();
    for mark in store.marks.values() {
        let run = mark.run;
        let Some(service) = run.service.filter(|service| services.contains(service)) else {
            continue;
        };
        let work = Work {
            service,
            project: store.project(mark.project).to_owned(),
            model: model_name(store.model(mark.model)),
            live: !run.over && now.saturating_sub(run.last) < LIVE_FOR,
            started: run.started,
            last: run.last,
            output: run.output,
            dollars: run.dollars,
        };
        // Helpers of one task write logs of their own.
        let same = works.iter_mut().find(|other| {
            other.service == service && other.live == work.live && other.project == work.project
        });
        match same {
            Some(other) if work.live => {
                if work.last > other.last {
                    other.model = work.model;
                }
                other.started = other.started.min(work.started);
                other.last = other.last.max(work.last);
                other.output += work.output;
                other.dollars += work.dollars;
            }
            Some(other) if work.last > other.last => *other = work,
            Some(_) => {}
            None => works.push(work),
        }
    }
    works.sort_by(|a, b| b.last.cmp(&a.last).then_with(|| a.project.cmp(&b.project)));
    if works.iter().any(|work| work.live) {
        works.retain(|work| work.live);
    } else {
        let mut known = Vec::new();
        works.retain(|work| {
            let new = !known.contains(&work.service);
            known.push(work.service);
            new
        });
    }
    works.truncate(WORKS);
    works
}

/// `claude-opus-5-6` becomes `Opus 5.6`, and `gpt-6.1-sol` becomes `GPT-6.1 Sol`.
fn model_name(model: &str) -> String {
    let capital = |word: &str| {
        let mut letters = word.chars();
        letters.next().map_or(String::new(), |first| first.to_uppercase().chain(letters).collect())
    };
    if let Some(rest) = model.strip_prefix("claude-") {
        let number = |word: &&str| word.bytes().all(|byte| byte.is_ascii_digit());
        let words: Vec<_> = rest.split('-').filter(|word| !number(word)).map(capital).collect();
        let version: Vec<_> = rest.split('-').filter(number).collect();
        return format!("{} {}", words.join(" "), version.join(".")).trim().to_owned();
    }
    if let Some(rest) = model.strip_prefix("gpt-") {
        let mut words = rest.split('-');
        let version = words.next().unwrap_or_default();
        return words.fold(format!("GPT-{version}"), |name, word| name + " " + &capital(word));
    }
    model.to_owned()
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::usage::{
        logs::{Answer, Event},
        prices::Rate,
        store::Mark,
    };

    /// Saturday, 2026-12-26, 10:00 UTC.
    const NOW: u32 = 1_798_279_200;
    const HOUR: u32 = 3600;

    struct Day(Store, u64);

    impl Day {
        fn work(&mut self, at: u32, folder: &str, model: &str, millions: u64, over: bool) {
            self.1 += 1;
            let service = if model.starts_with("gpt") { Service::ChatGpt } else { Service::Claude };
            let answer = Answer {
                id: self.1,
                at,
                model: Some(model.into()),
                rate: Rate::default(),
                tokens: Tokens {
                    read: 1_000_000,
                    output: millions * 1_000_000,
                    ..Tokens::default()
                },
                folder: Some(folder.into()),
                over,
            };
            let mut mark = Mark::default();
            self.0.take(service, &mut mark, Event::Answer(answer), 0);
            self.0.marks.insert(self.1, mark);
        }
    }

    fn sample() -> Store {
        let mut day = Day(Store::default(), 0);
        day.work(NOW - HOUR, "/a/Garden", "claude-opus-5-6", 1, true);
        day.work(NOW - 60, "/a/Garden", "claude-opus-5-6", 1, false);
        day.work(NOW - 30, "/a/Garden", "claude-haiku-5-5", 1, false);
        day.work(NOW - 40, "/a/Shop", "gpt-6.1-sol", 1, false);
        // 23:30 of the day before in London, 06:30 of this day in Bangkok.
        day.work(NOW - 10 * HOUR - HOUR / 2, "/a/Shop", "claude-opus-5-6", 2, true);
        day.work(NOW - 8 * DAY, "/a/Shop", "claude-opus-9", 3, true);
        day.0
    }

    #[test]
    fn days_begin_at_local_midnight() {
        let london = report(&sample(), &Service::ALL, NOW, |_| 0);
        let bangkok = report(&sample(), &Service::ALL, NOW, |_| 7 * 3600);
        let near = |a: f64, b: f64| assert!((a - b).abs() < 1e-9, "{a} is not {b}");
        // Opus twice, Haiku once and Sol once, each with a million tokens from the cache.
        near(london.periods[0].dollars, 2.0 * 20.2 + 0.51 + 10.1);
        near(bangkok.periods[0].dollars, 2.0 * 20.2 + 0.51 + 10.1 + 40.2);
        near(london.periods[1].dollars, bangkok.periods[0].dollars);
        near(bangkok.periods[0].bars[6].dollars[0], 40.2);
        near(london.periods[1].bars[5].dollars[0], 40.2);
        near(london.periods[1].bars[6].dollars[1], 10.1);
        assert_eq!(london.periods[1].bars[0].start, Start::Day { month: 12, day: 20 });
        assert_eq!(london.periods.map(|period| period.bars.len()), [24, 7, 30]);
    }

    #[test]
    fn the_largest_parts_come_first() {
        let report = report(&sample(), &Service::ALL, NOW, |_| 0);
        let [today, _, month] = &report.periods;
        let names = |parts: &[Part]| -> Vec<_> { parts.iter().map(|p| p.name.clone()).collect() };
        assert_eq!(names(&today.models), ["Opus 5.6", "GPT-6.1 Sol", "Haiku 5.5"]);
        assert_eq!(names(&month.projects), ["Shop", "Garden"]);
        // A model without a price is at the end, and only its tokens are known.
        let last = month.models.last().unwrap();
        assert_eq!((last.name.as_str(), last.dollars, last.tokens), ("Opus 9", None, 4_000_000));
        assert_eq!(today.tokens, 8_000_000);
        assert!((today.cached - 1.0).abs() < 1e-9);
    }

    #[test]
    fn work_of_one_project_is_one_row() {
        let works = report(&sample(), &Service::ALL, NOW, |_| 0).works;
        assert_eq!(works.len(), 2);
        assert_eq!((works[0].project.as_str(), works[0].model.as_str()), ("Garden", "Haiku 5.5"));
        assert_eq!((works[0].started, works[0].last), (NOW - 60, NOW - 30));
        assert_eq!((works[0].output, works[0].live), (2_000_000, true));
        assert_eq!((works[1].project.as_str(), works[1].service), ("Shop", Service::ChatGpt));
        // Later everything is over, and each service shows its last work.
        let works = report(&sample(), &Service::ALL, NOW + HOUR, |_| 0).works;
        let last: Vec<_> = works.iter().map(|w| (w.service, w.live, w.last)).collect();
        let expected = [(Service::Claude, false, NOW - 30), (Service::ChatGpt, false, NOW - 40)];
        assert_eq!(last, expected);
    }

    #[test]
    fn activity_covers_thirteen_weeks_from_a_monday() {
        let activity = report(&sample(), &Service::ALL, NOW, |_| 0).activity;
        assert_eq!(activity.days.len(), 91);
        assert_eq!((activity.days[0].month, activity.days[0].day), (9, 28));
        let ahead: Vec<_> = activity.days.iter().filter(|day| day.ahead).map(|d| d.day).collect();
        assert_eq!(ahead, [27]);
        assert_eq!((activity.active_days, activity.streak), (3, 2));
        // On the next morning the row still stands.
        assert_eq!(report(&sample(), &Service::ALL, NOW + DAY, |_| 0).activity.streak, 2);
        assert_eq!(report(&sample(), &Service::ALL, NOW + 2 * DAY, |_| 0).activity.streak, 0);
    }

    #[test]
    fn a_service_that_is_off_is_left_out() {
        let report = report(&sample(), &[Service::ChatGpt], NOW, |_| 0);
        assert_eq!(report.periods[2].models.len(), 1);
        assert!(report.works.iter().all(|work| work.service == Service::ChatGpt));
        assert_eq!(report.activity.active_days, 1);
    }

    #[test]
    fn nothing_is_a_report_too() {
        let empty = report(&Store::default(), &Service::ALL, NOW, |_| 0);
        assert!(empty.works.is_empty() && empty.periods[2].models.is_empty());
        assert_eq!((empty.activity.streak, empty.activity.active_days), (0, 0));
    }

    #[test]
    fn models_are_called_as_people_call_them() {
        assert_eq!(model_name("claude-opus-5-6"), "Opus 5.6");
        assert_eq!(model_name("claude-fable-5"), "Fable 5");
        assert_eq!(model_name("claude-3-7-sonnet"), "Sonnet 3.7");
        assert_eq!(model_name("gpt-6.1-sol"), "GPT-6.1 Sol");
        assert_eq!(model_name("gpt-5"), "GPT-5");
        assert_eq!(model_name("o9"), "o9");
        assert_eq!(model_name(""), "");
    }
}
