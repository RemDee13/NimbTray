//! What stands in a calendar, and what is shown of it.

use super::{
    call::{self, Call},
    date::{Date, Moment},
};

/// A reminder that could not come in time still comes if the event begins in so many minutes.
const LATE: i64 = 15;

/// A calendar that the user has in the system.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Source {
    /// Stays the same as long as the calendar exists.
    pub id: String,
    pub name: String,
    /// The account it belongs to, such as `iCloud`.
    pub account: String,
    /// Red, green and blue.
    pub colour: u32,
    /// Whether events can be added to it.
    pub writable: bool,
    /// Where the system puts new events.
    pub usual: bool,
}

/// One event at one time. An event that repeats is here once for every time.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Event {
    /// Finds it again, only for the one who made it.
    pub key: String,
    pub title: String,
    pub place: String,
    pub notes: String,
    /// The field for an address.
    pub address: String,
    /// The [`Source::id`].
    pub calendar: String,
    pub start: Moment,
    /// The first minute after it. An event for whole days ends at midnight after its last day.
    pub end: Moment,
    pub all_day: bool,
    pub repeat: Repeat,
    /// How many minutes before the start the system reminds of it.
    pub alarm: Option<u32>,
    pub editable: bool,
}

/// How an event comes again.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Repeat {
    #[default]
    Never,
    Daily,
    Workdays,
    Weekly,
    Monthly,
    Yearly,
    /// A rule that can be made only elsewhere. It is kept as it is.
    Other,
}

impl Repeat {
    /// Those that can be chosen here.
    pub const CHOICES: [Self; 6] =
        [Self::Never, Self::Daily, Self::Workdays, Self::Weekly, Self::Monthly, Self::Yearly];
}

/// Which times of an event that repeats are meant.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Span {
    /// Only this time.
    One,
    /// The whole row, also those before.
    All,
}

impl Event {
    pub fn call(&self) -> Option<Call> {
        call::find([self.address.as_str(), &self.place, &self.notes])
    }

    /// The last day that it touches. One that ends at midnight does not touch the day after it.
    pub fn last_day(&self) -> Date {
        if self.end <= self.start { self.start.date } else { self.end.plus(-1).date }
    }

    pub fn touches(&self, day: Date) -> bool {
        (self.start.date..=self.last_day()).contains(&day)
    }

    /// How many days it takes, and which of them this one is, from 1.
    pub fn day_of(&self, day: Date) -> (i32, i32) {
        let days = self.last_day().days() - self.start.date.days() + 1;
        ((day.days() - self.start.date.days() + 1).clamp(1, days), days)
    }

    /// Whether it fills this day, even if it has times of its own at its ends.
    pub fn fills(&self, day: Date) -> bool {
        let next = Moment::new(day.plus(1), 0);
        self.all_day || (self.start < Moment::new(day, 0) && self.end >= next)
    }
}

/// The events of a day in the order in which they are shown: whole days first, then by the clock.
pub fn of_day(events: &[Event], day: Date) -> Vec<&Event> {
    let mut found: Vec<_> = events.iter().filter(|event| event.touches(day)).collect();
    found.sort_by(|a, b| {
        (!a.fills(day), a.start, a.end, &a.title).cmp(&(!b.fills(day), b.start, b.end, &b.title))
    });
    found
}

/// What begins after a day, the nearest first and at most `limit`.
pub fn after_day(events: &[Event], day: Date, until: Date, limit: usize) -> Vec<&Event> {
    let mut found: Vec<_> =
        events.iter().filter(|event| event.start.date > day && event.start.date <= until).collect();
    found.sort_by(|a, b| {
        (a.start.date, !a.all_day, a.start, a.end, &a.title).cmp(&(
            b.start.date,
            !b.all_day,
            b.start,
            b.end,
            &b.title,
        ))
    });
    found.truncate(limit);
    found
}

/// The events that a reminder comes for next, those with the nearest start. Whole days have no
/// minute to remind before.
///
/// An event whose time for the reminder is over still gets one if it begins in a moment: the
/// program may have started just before a call, or the invitation came late. Without a limit, a
/// reminder a day ahead would bring everything of that day after every start.
///
/// Only events that begin after `after` are looked at. That is for the ones behind those that have
/// had their reminder, see [`Reminded`].
pub fn next_reminder(
    events: &[Event],
    now: Moment,
    before: u32,
    after: Option<Moment>,
) -> Option<(Moment, Vec<&Event>)> {
    let ahead = |event: &&Event| {
        let new = after.is_none_or(|after| event.start > after);
        let is_late = event.start > now && event.start <= now.plus(LATE);
        !event.all_day && new && (event.start.plus(-i64::from(before)) > now || is_late)
    };
    let start = events.iter().filter(ahead).map(|event| event.start).min()?;
    let mut found: Vec<_> =
        events.iter().filter(ahead).filter(|event| event.start == start).collect();
    // One with a call comes first: there is a button for it.
    found.sort_by_key(|event| (event.call().is_none(), event.title.clone()));
    Some((start, found))
}

/// The events that have had their reminder. An invitation can come late and begin before them or
/// together with them, so the last start alone does not tell which ones are new.
#[derive(Debug, Default)]
pub struct Reminded(Vec<(Moment, String, String)>);

impl Reminded {
    pub fn add(&mut self, events: &[Event], now: Moment) {
        // The clock can go back an hour, so they are kept a little longer than they are ahead.
        self.0.retain(|(start, ..)| start.plus(24 * 60) > now);
        let known = |event: &Event| (event.start, event.key.clone(), event.title.clone());
        self.0.extend(events.iter().map(known));
    }

    /// The key can change with a synchronisation and the title by hand, but hardly both at once.
    pub fn has(&self, event: &Event) -> bool {
        self.0.iter().any(|(start, key, title)| {
            let same_key = !key.is_empty() && *key == event.key;
            *start == event.start && (same_key || *title == event.title)
        })
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
pub(super) mod tests {
    use super::*;

    fn moment(day: u8, hour: u16, minute: u16) -> Moment {
        Moment::new(Date::new(2026, 12, day).unwrap(), hour * 60 + minute)
    }

    fn event(title: &str, start: Moment, end: Moment) -> Event {
        Event {
            key: title.to_owned(),
            title: title.to_owned(),
            place: String::new(),
            notes: String::new(),
            address: String::new(),
            calendar: "work".to_owned(),
            start,
            end,
            all_day: false,
            repeat: Repeat::Never,
            alarm: None,
            editable: true,
        }
    }

    fn whole(title: &str, first: u8, last: u8) -> Event {
        let mut event = event(title, moment(first, 0, 0), moment(last, 0, 0).plus(24 * 60));
        event.all_day = true;
        event
    }

    fn titles(events: &[&Event]) -> Vec<String> {
        events.iter().map(|event| event.title.clone()).collect()
    }

    #[test]
    fn a_day_shows_what_touches_it() {
        let events = [
            event("Dinner", moment(28, 19, 0), moment(28, 21, 0)),
            event("Night train", moment(27, 22, 0), moment(28, 7, 0)),
            whole("Trip", 27, 29),
            event("Party", moment(27, 20, 0), moment(28, 0, 0)),
            event("Reminder", moment(28, 9, 0), moment(28, 9, 0)),
            event("Move", moment(27, 12, 0), moment(30, 12, 0)),
        ];
        let day = moment(28, 0, 0).date;
        let expected = ["Trip", "Move", "Night train", "Reminder", "Dinner"];
        assert_eq!(titles(&of_day(&events, day)), expected);
        assert_eq!((events[2].day_of(day), events[5].day_of(day)), ((2, 3), (2, 4)));
        assert_eq!(events[4].last_day(), day);
        assert!(!events[3].touches(day));
        // One that ends before it begins comes from a broken calendar.
        assert!(event("Broken", moment(28, 9, 0), moment(27, 9, 0)).touches(day));
    }

    #[test]
    fn what_follows_is_in_the_order_of_days() {
        let events = [
            event("Second", moment(29, 9, 0), moment(29, 10, 0)),
            whole("First", 29, 29),
            event("Today", moment(28, 9, 0), moment(28, 10, 0)),
            event("Too late", moment(31, 9, 0), moment(31, 10, 0)),
            event("Third", moment(30, 8, 0), moment(30, 10, 0)),
        ];
        let (day, until) = (moment(28, 0, 0).date, moment(30, 0, 0).date);
        assert_eq!(titles(&after_day(&events, day, until, 9)), ["First", "Second", "Third"]);
        assert_eq!(titles(&after_day(&events, day, until, 1)), ["First"]);
    }

    #[test]
    fn the_nearest_events_are_reminded_of_together() {
        let mut call = event("Z call", moment(28, 10, 0), moment(28, 11, 0));
        call.address = "https://zoom.us/j/1".to_owned();
        let events = [
            event("A walk", moment(28, 10, 0), moment(28, 11, 0)),
            call,
            whole("Birthday", 28, 28),
            event("Later", moment(28, 12, 0), moment(28, 13, 0)),
        ];
        let next = |now, before, after| {
            next_reminder(&events, now, before, after)
                .map(|(start, events)| (start.minute / 60, titles(&events)))
        };
        let both = Some((10, vec!["Z call".to_owned(), "A walk".to_owned()]));
        let later = Some((12, vec!["Later".to_owned()]));
        assert_eq!(next(moment(28, 9, 0), 5, None), both);
        // The moment for it is over, but the call has not begun yet.
        assert_eq!(next(moment(28, 9, 57), 5, None), both);
        assert_eq!(next(moment(28, 10, 0), 5, None), later);
        // A reminder two hours ahead is too late for the first, and it comes for the second.
        assert_eq!(next(moment(28, 9, 0), 120, None), later);
        // It has come already.
        assert_eq!(next(moment(28, 9, 57), 5, Some(moment(28, 10, 0))), later);
        assert_eq!(next(moment(28, 12, 0), 5, None), None);
        assert_eq!(next(moment(28, 9, 0), 0, None), both);
    }

    /// The titles that come now, and what is still ahead, asked for as the program does it.
    fn new_ones(
        events: &[Event],
        reminded: &Reminded,
        now: Moment,
        before: u32,
    ) -> Option<(Moment, Vec<String>)> {
        let mut after = None;
        loop {
            let (start, found) = next_reminder(events, now, before, after)?;
            let new: Vec<_> = found.into_iter().filter(|event| !reminded.has(event)).collect();
            if !new.is_empty() {
                return Some((start, titles(&new)));
            }
            after = Some(start);
        }
    }

    #[test]
    fn a_late_invitation_is_not_lost_behind_a_reminder() {
        let mut events = vec![
            event("Review", moment(28, 10, 0), moment(28, 11, 0)),
            event("Later", moment(28, 12, 0), moment(28, 13, 0)),
        ];
        let mut reminded = Reminded::default();
        let later = Some((moment(28, 12, 0), vec!["Later".to_owned()]));
        reminded.add(&events[..1], moment(28, 9, 0));
        assert_eq!(new_ones(&events, &reminded, moment(28, 9, 5), 60), later);
        // It begins before the one that was reminded of an hour ahead.
        events.push(event("Invitation", moment(28, 9, 15), moment(28, 9, 30)));
        let invitation = Some((moment(28, 9, 15), vec!["Invitation".to_owned()]));
        assert_eq!(new_ones(&events, &reminded, moment(28, 9, 5), 60), invitation);
        reminded.add(&events[2..], moment(28, 9, 5));
        assert_eq!(new_ones(&events, &reminded, moment(28, 9, 6), 60), later);
        // Another one begins together with it.
        events.push(event("Same time", moment(28, 10, 0), moment(28, 10, 30)));
        let same_time = Some((moment(28, 10, 0), vec!["Same time".to_owned()]));
        assert_eq!(new_ones(&events, &reminded, moment(28, 9, 50), 60), same_time);
        reminded.add(&events[3..], moment(28, 9, 50));
        assert_eq!(new_ones(&events, &reminded, moment(28, 9, 51), 60), later);
    }

    #[test]
    fn an_event_is_known_again_by_its_start_and_its_key_or_title() {
        let call = event("Call", moment(28, 10, 0), moment(28, 11, 0));
        let mut reminded = Reminded::default();
        assert!(!reminded.has(&call));
        reminded.add(std::slice::from_ref(&call), moment(28, 9, 55));
        let renamed = Event { title: "Call with Bob".to_owned(), ..call.clone() };
        let synchronised = Event { key: "other".to_owned(), ..call.clone() };
        assert!(reminded.has(&call) && reminded.has(&renamed) && reminded.has(&synchronised));
        // Moved, or the next time of a row.
        let moved = Event { start: moment(28, 10, 30), ..call.clone() };
        let other = Event { title: "Lunch".to_owned(), ..synchronised };
        assert!(!reminded.has(&moved) && !reminded.has(&other));
        // What is long over is forgotten.
        reminded.add(&[], moment(28, 23, 0));
        assert!(reminded.has(&call));
        reminded.add(&[], moment(29, 10, 0));
        assert!(!reminded.has(&call));
    }
}
