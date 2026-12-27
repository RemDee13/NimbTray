//! Invented calendars, for tests and for pictures of the interface. They live only in memory.

use std::sync::{
    Arc, Mutex, PoisonError,
    atomic::{AtomicBool, Ordering},
};

use nimb_core::calendar::{
    date::{Date, Moment},
    event::{Event, Repeat, Source, Span},
};

use crate::{Access, Problem, Store, System};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    /// An ordinary week.
    Full,
    /// More events today than fit.
    Crowded,
    /// Access, but no events.
    Empty,
    /// The user was not asked yet. "Allow" leads to [`State::Full`].
    NotAsked,
    Denied,
}

impl State {
    pub const ALL: [(&str, Self); 5] = [
        ("full", Self::Full),
        ("crowded", Self::Crowded),
        ("empty", Self::Empty),
        ("ask", Self::NotAsked),
        ("denied", Self::Denied),
    ];
}

pub struct Samples {
    state: State,
    asked: AtomicBool,
    events: Arc<Mutex<Vec<Event>>>,
}

impl Samples {
    pub fn new(state: State, now: Moment) -> Self {
        let events = match state {
            State::Empty => Vec::new(),
            State::Crowded => crowded(now.date),
            _ => ordinary(now.date),
        };
        Self { state, asked: AtomicBool::new(false), events: Arc::new(Mutex::new(events)) }
    }
}

impl System for Samples {
    fn access(&self) -> Access {
        match self.state {
            State::NotAsked if !self.asked.load(Ordering::Relaxed) => Access::NotAsked,
            State::Denied => Access::Denied,
            _ => Access::Full,
        }
    }

    fn ask(&self, done: Box<dyn Fn() + Send + Sync>) {
        self.asked.store(true, Ordering::Relaxed);
        done();
    }

    fn open(&self, changed: Box<dyn Fn() + Send + Sync>) -> Box<dyn Store> {
        Box::new(Open { events: Arc::clone(&self.events), changed })
    }
}

struct Open {
    events: Arc<Mutex<Vec<Event>>>,
    changed: Box<dyn Fn() + Send + Sync>,
}

/// Every time of an event that repeats has the key of the event and its own day.
fn times(event: &Event, from: Date, to: Date) -> Vec<Event> {
    let length = event.end.since(event.start);
    let fits = |day: Date| match event.repeat {
        Repeat::Never | Repeat::Other => day == event.start.date,
        Repeat::Daily => true,
        Repeat::Workdays => day.weekday() < 5,
        Repeat::Weekly => day.weekday() == event.start.date.weekday(),
        Repeat::Monthly => day.day() == event.start.date.day(),
        Repeat::Yearly => {
            (day.month(), day.day()) == (event.start.date.month(), event.start.date.day())
        }
    };
    // One that began before the range can still reach into it.
    let first = i64::from(from.days()) - length.max(0) / (24 * 60) - 1;
    (first..=i64::from(to.days()))
        .map(Date::from_days)
        .filter(|day| *day >= event.start.date && fits(*day))
        .map(|day| {
            let start = Moment { date: day, ..event.start };
            Event {
                key: format!("{}@{}", event.key, day.days()),
                start,
                end: start.plus(length),
                ..event.clone()
            }
        })
        .filter(|event| event.last_day() >= from)
        .collect()
}

fn split(key: &str) -> Option<(&str, Date)> {
    let (key, day) = key.split_once('@')?;
    Some((key, Date::from_days(day.parse().ok()?)))
}

impl Store for Open {
    fn sources(&mut self) -> Vec<Source> {
        let source = |id: &str, name: &str, account: &str, colour, writable, usual| Source {
            id: id.to_owned(),
            name: name.to_owned(),
            account: account.to_owned(),
            colour,
            writable,
            usual,
        };
        vec![
            source("work", "Work", "Google", 0x3b_9e_ff, true, true),
            source("home", "Home", "iCloud", 0x4c_c3_6a, true, false),
            source("team", "Team", "Google", 0xb3_6a_f0, false, false),
        ]
    }

    fn events(&mut self, from: Date, to: Date, hidden: &[String]) -> Vec<Event> {
        let events = self.events.lock().unwrap_or_else(PoisonError::into_inner);
        let shown = events.iter().filter(|event| !hidden.contains(&event.calendar));
        shown.flat_map(|event| times(event, from, to)).collect()
    }

    fn save(&mut self, event: &Event, span: Span) -> Result<(), Problem> {
        let mut events = self.events.lock().unwrap_or_else(PoisonError::into_inner);
        let number = events.iter().filter_map(|event| event.key.parse::<u32>().ok()).max();
        let new = (number.unwrap_or(0) + 1).to_string();
        if event.key.is_empty() {
            events.push(Event { key: new, ..event.clone() });
        } else {
            let (key, day) = split(&event.key).ok_or(Problem::Gone)?;
            let old = events.iter_mut().find(|old| old.key == key).ok_or(Problem::Gone)?;
            if old.repeat == Repeat::Never || span == Span::All {
                // The first time moves as far as this one did.
                let moved = i64::from(event.start.date.days() - day.days());
                let start = Moment { date: old.start.date.plus(moved), ..event.start };
                let end = start.plus(event.end.since(event.start));
                *old = Event { key: key.to_owned(), start, end, ..event.clone() };
            } else {
                // The invented calendar cannot take one day out of a row. Nobody looks for it here.
                events.push(Event { key: new, repeat: Repeat::Never, ..event.clone() });
            }
        }
        drop(events);
        (self.changed)();
        Ok(())
    }

    fn remove(&mut self, key: &str, _span: Span) -> Result<(), Problem> {
        let (key, _) = split(key).ok_or(Problem::Gone)?;
        let mut events = self.events.lock().unwrap_or_else(PoisonError::into_inner);
        let at = events.iter().position(|event| event.key == key).ok_or(Problem::Gone)?;
        events.remove(at);
        drop(events);
        (self.changed)();
        Ok(())
    }
}

struct Line<'a> {
    title: &'a str,
    place: &'a str,
    calendar: &'a str,
    /// Days from today, hour and minute, and how many minutes.
    at: (i64, u16, u16, i64),
}

fn event(number: usize, today: Date, line: &Line) -> Event {
    let (days, hour, minute, length) = line.at;
    let start = Moment::new(today.plus(days), hour * 60 + minute);
    Event {
        key: (number + 1).to_string(),
        title: line.title.to_owned(),
        place: line.place.to_owned(),
        notes: String::new(),
        address: String::new(),
        calendar: line.calendar.to_owned(),
        start,
        end: start.plus(length),
        all_day: length % (24 * 60) == 0 && hour == 0,
        repeat: Repeat::Never,
        alarm: None,
        editable: line.calendar != "team",
    }
}

const fn line<'a>(
    title: &'a str,
    place: &'a str,
    calendar: &'a str,
    at: (i64, u16, u16, i64),
) -> Line<'a> {
    Line { title, place, calendar, at }
}

fn ordinary(today: Date) -> Vec<Event> {
    let lines = [
        line("Call with the team", "", "work", (0, 10, 0, 30)),
        line("Lunch with Anna", "the café on the corner", "home", (0, 13, 0, 60)),
        line("Training", "", "work", (0, 18, 30, 90)),
        line("Planning", "", "work", (1, 11, 0, 60)),
        line("Presents", "", "home", (3, 18, 0, 60)),
        line("Packing", "", "home", (3, 12, 0, 30)),
        line("Trip to the mountains", "Chiang Mai", "home", (4, 0, 0, 3 * 24 * 60)),
        line("Monthly report", "", "work", (-4, 9, 0, 60)),
        line("Dinner", "", "home", (-4, 20, 0, 60)),
        line("Dentist", "", "home", (-6, 15, 0, 60)),
        line("Retrospective", "", "team", (-11, 16, 0, 60)),
        line("Meeting", "", "work", (-11, 12, 0, 60)),
        line("Haircut", "", "home", (-11, 19, 0, 60)),
        line("Call", "", "work", (-13, 12, 0, 60)),
        line("Tickets", "", "home", (-20, 12, 0, 60)),
        line("Call", "", "work", (-20, 15, 0, 60)),
        line("Invoice", "", "work", (-25, 12, 0, 60)),
    ];
    let mut events: Vec<_> =
        lines.iter().enumerate().map(|(number, line)| event(number, today, line)).collect();
    events[0].address = "https://us02web.zoom.us/j/1234567890".to_owned();
    events[2].repeat = Repeat::Weekly;
    events[2].alarm = Some(30);
    events
}

fn crowded(today: Date) -> Vec<Event> {
    let mut events = ordinary(today);
    let more = [
        line("A colleague is away", "", "team", (0, 0, 0, 24 * 60)),
        line("Conference of the developers of Southeast Asia", "Bangkok", "work", (-1, 0, 0, 2880)),
        line("Breakfast", "", "home", (0, 8, 0, 30)),
        line("Interview for the position of a leading engineer", "", "work", (0, 11, 0, 60)),
        line("Review of the drafts", "", "team", (0, 12, 0, 30)),
        line("Call the bank", "", "home", (0, 14, 30, 15)),
        line("Demo for the customer", "meeting room 4", "work", (0, 15, 0, 60)),
        line("Triage", "", "team", (0, 16, 30, 45)),
        line("Night train", "Central station", "home", (0, 22, 15, 9 * 60)),
    ];
    let count = events.len();
    events.extend(more.iter().enumerate().map(|(n, line)| event(count + n, today, line)));
    events
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn a_repeated_event_moves_as_a_row_or_alone() {
        let today = Date::new(2026, 12, 28).unwrap();
        let samples = Samples::new(State::Full, Moment::new(today, 0));
        let mut store = samples.open(Box::new(|| {}));
        let week = today.plus(7);
        let find = |store: &mut Box<dyn Store>, day: Date| {
            let found = store.events(day, day, &[]);
            found.into_iter().find(|event| event.title == "Training")
        };
        let mut event = find(&mut store, week).unwrap();
        assert_eq!((event.start.date, event.repeat), (week, Repeat::Weekly));
        event.start = event.start.plus(24 * 60);
        event.end = event.end.plus(24 * 60);
        store.save(&event, Span::All).unwrap();
        assert!(find(&mut store, today).is_none());
        assert!(find(&mut store, today.plus(1)).is_some());
        assert!(find(&mut store, week.plus(1)).is_some());
        assert!(
            store.events(today, today, &["home".to_owned()]).iter().all(|e| e.calendar != "home")
        );
    }

    #[test]
    fn only_the_question_opens_the_calendars() {
        let now = Moment::new(Date::new(2026, 12, 28).unwrap(), 0);
        let samples = Samples::new(State::NotAsked, now);
        assert_eq!(samples.access(), Access::NotAsked);
        samples.ask(Box::new(|| {}));
        assert_eq!(samples.access(), Access::Full);
        assert_eq!(Samples::new(State::Denied, now).access(), Access::Denied);
    }
}
