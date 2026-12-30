//! The calendars of macOS, over EventKit.

use std::ptr::NonNull;

use block2::RcBlock;
use nimb_core::calendar::{
    date::{Date, Moment, Offset},
    event::{Event, Repeat, Source, Span},
};
use objc2::{
    AllocAnyThread, msg_send,
    rc::{Retained, autoreleasepool},
    runtime::{Bool, NSObjectProtocol, ProtocolObject},
};
use objc2_core_graphics::{CGColor, CGColorSpace, CGColorSpaceModel};
use objc2_event_kit::{
    EKAlarm, EKAuthorizationStatus, EKCalendar, EKCalendarType, EKEntityType, EKEvent,
    EKEventStatus, EKEventStore, EKEventStoreChangedNotification, EKParticipantStatus,
    EKRecurrenceDayOfWeek, EKRecurrenceFrequency, EKRecurrenceRule, EKSpan, EKWeekday,
};
use objc2_foundation::{
    NSArray, NSDate, NSError, NSNotification, NSNotificationCenter, NSString, NSURL,
};

use crate::{Access, Problem, Store, System};

/// Grey, for a calendar without a colour.
const NO_COLOUR: u32 = 0x8e_8e_93;

pub struct Calendars {
    offset: Offset,
}

impl Calendars {
    pub fn new(offset: Offset) -> Self {
        Self { offset }
    }
}

impl System for Calendars {
    fn access(&self) -> Access {
        // SAFETY: only reads the decision of the user.
        match unsafe { EKEventStore::authorizationStatusForEntityType(EKEntityType::Event) } {
            EKAuthorizationStatus::NotDetermined => Access::NotAsked,
            EKAuthorizationStatus::FullAccess => Access::Full,
            // Who may only add events cannot see any.
            _ => Access::Denied,
        }
    }

    fn ask(&self, done: Box<dyn Fn() + Send + Sync>) {
        // SAFETY: a plain initialiser.
        let store = unsafe { EKEventStore::init(EKEventStore::alloc()) };
        let kept = store.clone();
        let answered = RcBlock::new(move |_granted: Bool, error: *mut NSError| {
            // The store has to live until the answer.
            let _ = &kept;
            // SAFETY: the system passes a valid error or nothing.
            if let Some(error) = unsafe { error.as_ref() } {
                report("ask for the calendars", error);
            }
            done();
        });
        // SAFETY: the system copies the block, and what it holds can go to another thread.
        unsafe { store.requestFullAccessToEventsWithCompletion(RcBlock::as_ptr(&answered)) };
    }

    fn open(&self, changed: Box<dyn Fn() + Send + Sync>) -> Box<dyn Store> {
        // SAFETY: a plain initialiser.
        let store = unsafe { EKEventStore::init(EKEventStore::alloc()) };
        let heard = RcBlock::new(move |_: NonNull<NSNotification>| changed());
        // SAFETY: the name is a constant of the system, the object is a store, and the block may
        // run on any thread.
        let observer = unsafe {
            NSNotificationCenter::defaultCenter().addObserverForName_object_queue_usingBlock(
                Some(EKEventStoreChangedNotification),
                Some(&store),
                None,
                &heard,
            )
        };
        Box::new(Open { store, observer, offset: self.offset })
    }
}

struct Open {
    store: Retained<EKEventStore>,
    observer: Retained<ProtocolObject<dyn NSObjectProtocol>>,
    offset: Offset,
}

impl Drop for Open {
    fn drop(&mut self) {
        // SAFETY: this is the observer that the same center has given out.
        unsafe { NSNotificationCenter::defaultCenter().removeObserver(self.observer.as_ref()) };
    }
}

/// An event that repeats has one identifier for all its times, so the start belongs to the key.
fn key(identifier: &str, start: i64) -> String {
    format!("{start} {identifier}")
}

fn split(key: &str) -> Option<(i64, &str)> {
    let (start, identifier) = key.split_once(' ')?;
    Some((start.parse().ok()?, identifier))
}

/// The library says that every event has a beginning, an end and a title. Some that come from a
/// server have none, and then the getters of the library would end the program.
fn starts(event: &EKEvent) -> Option<Retained<NSDate>> {
    // SAFETY: a plain getter for a date or nothing.
    unsafe { msg_send![event, startDate] }
}

fn seconds(date: &NSDate) -> i64 {
    date.timeIntervalSince1970().floor() as i64
}

fn date(seconds: i64) -> Retained<NSDate> {
    NSDate::dateWithTimeIntervalSince1970(seconds as f64)
}

impl Open {
    fn moment(&self, date: &NSDate) -> Moment {
        Moment::at(seconds(date), self.offset)
    }

    fn date(&self, moment: Moment) -> Retained<NSDate> {
        date(moment.seconds(self.offset))
    }

    fn calendars(&self) -> Retained<NSArray<EKCalendar>> {
        // SAFETY: a plain getter.
        unsafe { self.store.calendarsForEntityType(EKEntityType::Event) }
    }

    /// The events between two moments. An empty list of calendars would mean all of them, so it is
    /// caught before.
    fn between(
        &self,
        from: &NSDate,
        to: &NSDate,
        calendars: Option<&NSArray<EKCalendar>>,
    ) -> Vec<Retained<EKEvent>> {
        if calendars.is_some_and(|calendars| calendars.is_empty()) {
            return Vec::new();
        }
        // SAFETY: the dates and the calendars are valid, and the calendars are of this store.
        let found = unsafe {
            let wanted =
                self.store.predicateForEventsWithStartDate_endDate_calendars(from, to, calendars);
            self.store.eventsMatchingPredicate(&wanted)
        };
        found.to_vec()
    }

    fn find(&self, key: &str) -> Option<Retained<EKEvent>> {
        let (start, identifier) = split(key)?;
        // One without a length has to be found as well.
        self.between(&date(start - 1), &date(start + 1), None).into_iter().find(|event| {
            // SAFETY: plain getters.
            let name = unsafe { event.eventIdentifier() };
            starts(event).is_some_and(|begins| seconds(&begins) == start)
                && name.is_some_and(|name| name.to_string() == identifier)
        })
    }

    fn read(&self, event: &EKEvent) -> Option<Event> {
        // SAFETY: plain getters on a valid event, here and in the functions below.
        unsafe {
            if event.status() == EKEventStatus::Canceled || declined(event) {
                return None;
            }
            let calendar = event.calendar()?;
            let identifier = event.eventIdentifier().map(|name| name.to_string());
            let begins = starts(event)?;
            let ends: Option<Retained<NSDate>> = msg_send![event, endDate];
            let ends = ends.unwrap_or_else(|| begins.clone());
            let title: Option<Retained<NSString>> = msg_send![event, title];
            let (start, all_day) = (self.moment(&begins), event.isAllDay());
            let end = if all_day {
                // It ends with the last second of its last day.
                let last = Moment::at(seconds(&ends) - 1, self.offset).date.max(start.date);
                Moment::new(last.plus(1), 0)
            } else {
                self.moment(&ends).max(start)
            };
            let start = if all_day { Moment::new(start.date, 0) } else { start };
            let own = event.organizer().is_none_or(|organizer| organizer.isCurrentUser());
            let text = |text: Option<Retained<NSString>>| {
                text.map(|text| text.to_string()).unwrap_or_default()
            };
            Some(Event {
                editable: own
                    && identifier.is_some()
                    && calendar.allowsContentModifications()
                    && event.birthdayContactIdentifier().is_none(),
                key: identifier.map(|name| key(&name, seconds(&begins))).unwrap_or_default(),
                title: text(title),
                place: text(event.location()),
                notes: text(event.notes()),
                address: text(event.URL().and_then(|address| address.absoluteString())),
                calendar: calendar.calendarIdentifier().to_string(),
                start,
                end,
                all_day,
                repeat: repeat(event, start.date),
                alarm: alarm(event),
            })
        }
    }

    /// Writes what is different from before.
    fn write(&self, to: &EKEvent, old: Option<&Event>, new: &Event) -> Result<(), Problem> {
        let text = |text: &str| (!text.is_empty()).then(|| NSString::from_str(text));
        let differs = |field: fn(&Event) -> &str| old.is_none_or(|old| field(old) != field(new));
        // SAFETY: plain setters on a valid event, with values of the right kind.
        unsafe {
            if old.is_none_or(|old| old.calendar != new.calendar) {
                let calendar = if new.calendar.is_empty() {
                    self.store.defaultCalendarForNewEvents()
                } else {
                    self.store.calendarWithIdentifier(&NSString::from_str(&new.calendar))
                };
                let writable = calendar.filter(|calendar| calendar.allowsContentModifications());
                to.setCalendar(Some(&*writable.ok_or(Problem::ReadOnly)?));
            }
            if differs(|event| &event.title) {
                to.setTitle(Some(&NSString::from_str(&new.title)));
            }
            if differs(|event| &event.place) {
                to.setLocation(text(&new.place).as_deref());
            }
            if differs(|event| &event.notes) {
                to.setNotes(text(&new.notes).as_deref());
            }
            if differs(|event| &event.address) {
                let address = text(&new.address).and_then(|text| NSURL::URLWithString(&text));
                to.setURL(address.as_deref());
            }
            if old.is_none_or(|old| old.repeat != new.repeat) && new.repeat != Repeat::Other {
                let rules = rule(new.repeat).map(|rule| NSArray::from_retained_slice(&[rule]));
                to.setRecurrenceRules(rules.as_deref());
            }
            if old.map(|old| old.alarm) != Some(new.alarm) {
                let alarm = |minutes| EKAlarm::alarmWithRelativeOffset(-60.0 * f64::from(minutes));
                let alarms =
                    new.alarm.map(|minutes| NSArray::from_retained_slice(&[alarm(minutes)]));
                to.setAlarms(alarms.as_deref());
            }
        }
        Ok(())
    }

    /// Moves an event. `first` is where its own start goes: for a whole row that is another day
    /// than the one that was changed.
    fn place(&self, to: &EKEvent, first: Moment, new: &Event) {
        // The system wants the last day of an event for whole days, not the one after it.
        let length = new.end.since(new.start) - if new.all_day { 1 } else { 0 };
        // SAFETY: plain setters on a valid event.
        unsafe {
            to.setAllDay(new.all_day);
            to.setStartDate(Some(&self.date(first)));
            to.setEndDate(Some(&self.date(first.plus(length.max(0)))));
        }
    }

    fn change(&mut self, new: &Event, span: Span) -> Result<(), Problem> {
        if new.key.is_empty() {
            // SAFETY: the store is valid.
            let event = unsafe { EKEvent::eventWithEventStore(&self.store) };
            self.write(&event, None, new)?;
            self.place(&event, new.start, new);
            return self.finish(&event, EKSpan::ThisEvent);
        }
        let found = self.find(&new.key).ok_or(Problem::Gone)?;
        let old = self.read(&found).ok_or(Problem::Gone)?;
        if !old.editable {
            return Err(Problem::ReadOnly);
        }
        let row = span == Span::All && old.repeat != Repeat::Never;
        let event = if row { self.first_of_row(&found)? } else { found };
        self.write(&event, Some(&old), new)?;
        if (old.start, old.end, old.all_day) != (new.start, new.end, new.all_day) {
            let start = starts(&event).ok_or(Problem::Gone)?;
            let start = self.moment(&start);
            self.place(&event, start.plus(new.start.since(old.start)), new);
        }
        // One that did not repeat before begins a row with itself.
        let row = row || (old.repeat == Repeat::Never && new.repeat != Repeat::Never);
        self.finish(&event, if row { EKSpan::FutureEvents } else { EKSpan::ThisEvent })
    }

    /// The system knows "this and all later ones", so the whole row begins with its first time.
    fn first_of_row(&self, event: &EKEvent) -> Result<Retained<EKEvent>, Problem> {
        // SAFETY: plain getters. The first time comes for the identifier of any of them.
        unsafe {
            let identifier = event.eventIdentifier().ok_or(Problem::Gone)?;
            self.store.eventWithIdentifier(&identifier).ok_or(Problem::Gone)
        }
    }

    fn finish(&self, event: &EKEvent, span: EKSpan) -> Result<(), Problem> {
        // SAFETY: the event belongs to this store.
        unsafe { self.store.saveEvent_span_commit_error(event, span, true) }
            .map_err(|error| report("save an event", &error))
    }
}

impl Store for Open {
    fn sources(&mut self) -> Vec<Source> {
        autoreleasepool(|_| {
            // SAFETY: plain getters on valid calendars.
            unsafe {
                let usual = self.store.defaultCalendarForNewEvents();
                let usual = usual.map(|calendar| calendar.calendarIdentifier());
                let source = |calendar: Retained<EKCalendar>| {
                    let id = calendar.calendarIdentifier();
                    Source {
                        usual: Some(&id) == usual.as_ref(),
                        id: id.to_string(),
                        name: calendar.title().to_string(),
                        account: calendar
                            .source()
                            .map(|source| source.title().to_string())
                            .unwrap_or_default(),
                        colour: calendar.CGColor().map_or(NO_COLOUR, |colour| rgb(&colour)),
                        writable: calendar.allowsContentModifications()
                            && calendar.r#type() != EKCalendarType::Birthday,
                    }
                };
                let mut sources: Vec<_> =
                    self.calendars().to_vec().into_iter().map(source).collect();
                sources.sort_by(|a, b| (&a.account, &a.name).cmp(&(&b.account, &b.name)));
                sources
            }
        })
    }

    fn events(&mut self, from: Date, to: Date, hidden: &[String]) -> Vec<Event> {
        autoreleasepool(|_| {
            let calendars = (!hidden.is_empty()).then(|| {
                let shown = |calendar: &Retained<EKCalendar>| {
                    // SAFETY: a plain getter.
                    let id = unsafe { calendar.calendarIdentifier() }.to_string();
                    !hidden.contains(&id)
                };
                let shown: Vec<_> = self.calendars().to_vec().into_iter().filter(shown).collect();
                NSArray::from_retained_slice(&shown)
            });
            let begin = self.date(Moment::new(from, 0));
            let end = self.date(Moment::new(to.plus(1), 0));
            let found = self.between(&begin, &end, calendars.as_deref());
            let events = found.iter().filter_map(|event| self.read(event));
            // The system also names what ends exactly where the range begins.
            events.filter(|event| event.last_day() >= from && event.start.date <= to).collect()
        })
    }

    fn save(&mut self, event: &Event, span: Span) -> Result<(), Problem> {
        autoreleasepool(|_| self.change(event, span))
    }

    fn remove(&mut self, key: &str, span: Span) -> Result<(), Problem> {
        autoreleasepool(|_| {
            let found = self.find(key).ok_or(Problem::Gone)?;
            let old = self.read(&found).ok_or(Problem::Gone)?;
            if !old.editable {
                return Err(Problem::ReadOnly);
            }
            let row = span == Span::All && old.repeat != Repeat::Never;
            let event = if row { self.first_of_row(&found)? } else { found };
            let span = if row { EKSpan::FutureEvents } else { EKSpan::ThisEvent };
            // SAFETY: the event belongs to this store.
            unsafe { self.store.removeEvent_span_commit_error(&event, span, true) }
                .map_err(|error| report("remove an event", &error))
        })
    }
}

/// Whether the user said no to this invitation. The calendar of the system hides these as well.
unsafe fn declined(event: &EKEvent) -> bool {
    // SAFETY: plain getters on a valid event.
    unsafe {
        event.hasAttendees()
            && event.attendees().is_some_and(|people| {
                people.iter().any(|one| {
                    one.isCurrentUser() && one.participantStatus() == EKParticipantStatus::Declined
                })
            })
    }
}

/// The reminder of the system, if it is before the start.
unsafe fn alarm(event: &EKEvent) -> Option<u32> {
    // SAFETY: plain getters on a valid event.
    let alarms = unsafe { if event.hasAlarms() { event.alarms() } else { None } }?;
    alarms.iter().find_map(|alarm| {
        // SAFETY: as above.
        let (fixed, offset) = unsafe { (alarm.absoluteDate(), alarm.relativeOffset()) };
        (fixed.is_none() && offset <= 0.0).then_some((-offset / 60.0) as u32)
    })
}

/// How an event repeats, if it is one of the ways that can be chosen here.
unsafe fn repeat(event: &EKEvent, start: Date) -> Repeat {
    // SAFETY: plain getters on a valid event.
    unsafe {
        if !event.hasRecurrenceRules() {
            return Repeat::Never;
        }
        let rules = event.recurrenceRules().map(|rules| rules.to_vec()).unwrap_or_default();
        let [rule] = &rules[..] else {
            return if rules.is_empty() { Repeat::Never } else { Repeat::Other };
        };
        let days: Vec<_> = rule
            .daysOfTheWeek()
            .map(|days| days.iter().map(|day| (day.dayOfTheWeek().0, day.weekNumber())).collect())
            .unwrap_or_default();
        let numbers = |list: Option<Retained<NSArray<objc2_foundation::NSNumber>>>| -> Vec<i64> {
            list.map(|list| list.iter().map(|one| one.as_i64()).collect()).unwrap_or_default()
        };
        let own = |list: Vec<i64>, own: u8| list.is_empty() || list == [i64::from(own)];
        let simple = rule.interval() == 1
            && rule.recurrenceEnd().is_none()
            && own(numbers(rule.daysOfTheMonth()), start.day())
            && own(numbers(rule.monthsOfTheYear()), start.month())
            && numbers(rule.setPositions()).is_empty()
            && numbers(rule.weeksOfTheYear()).is_empty()
            && numbers(rule.daysOfTheYear()).is_empty();
        // Sunday is 1 there.
        let same = [(isize::from(start.weekday() + 1) % 7 + 1, 0)];
        let mut workdays = days.clone();
        workdays.sort_unstable();
        match rule.frequency() {
            _ if !simple => Repeat::Other,
            EKRecurrenceFrequency::Daily if days.is_empty() => Repeat::Daily,
            EKRecurrenceFrequency::Weekly if days.is_empty() || days == same => Repeat::Weekly,
            EKRecurrenceFrequency::Weekly
                if workdays.iter().map(|day| day.0).eq(2..=6)
                    && workdays.iter().all(|day| day.1 == 0) =>
            {
                Repeat::Workdays
            }
            EKRecurrenceFrequency::Monthly if days.is_empty() => Repeat::Monthly,
            EKRecurrenceFrequency::Yearly if days.is_empty() => Repeat::Yearly,
            _ => Repeat::Other,
        }
    }
}

fn rule(repeat: Repeat) -> Option<Retained<EKRecurrenceRule>> {
    let frequency = match repeat {
        Repeat::Never | Repeat::Other => return None,
        Repeat::Daily => EKRecurrenceFrequency::Daily,
        Repeat::Workdays | Repeat::Weekly => EKRecurrenceFrequency::Weekly,
        Repeat::Monthly => EKRecurrenceFrequency::Monthly,
        Repeat::Yearly => EKRecurrenceFrequency::Yearly,
    };
    let days = (repeat == Repeat::Workdays).then(|| {
        // SAFETY: Monday to Friday are valid days.
        let days = (2..=6).map(|day| unsafe { EKRecurrenceDayOfWeek::dayOfWeek(EKWeekday(day)) });
        NSArray::from_retained_slice(&days.collect::<Vec<_>>())
    });
    // SAFETY: the interval is not zero, and the days fit a rule for weeks.
    Some(unsafe {
        EKRecurrenceRule::initRecurrenceWithFrequency_interval_daysOfTheWeek_daysOfTheMonth_monthsOfTheYear_weeksOfTheYear_daysOfTheYear_setPositions_end(
            EKRecurrenceRule::alloc(),
            frequency,
            1,
            days.as_deref(),
            None,
            None,
            None,
            None,
            None,
            None,
        )
    })
}

/// Red, green and blue of a colour. Calendars use colours of simple kinds only.
fn rgb(colour: &CGColor) -> u32 {
    let count = CGColor::number_of_components(Some(colour));
    let parts = CGColor::components(Some(colour));
    if parts.is_null() {
        return NO_COLOUR;
    }
    // SAFETY: the system says how many numbers there are, and they live as long as the colour.
    let parts = unsafe { std::slice::from_raw_parts(parts, count) };
    let model = CGColorSpace::model(CGColor::color_space(Some(colour)).as_deref());
    let byte = |part: f64| (part.clamp(0.0, 1.0) * 255.0).round() as u32;
    match parts {
        [red, green, blue, ..] if model == CGColorSpaceModel::RGB => {
            byte(*red) << 16 | byte(*green) << 8 | byte(*blue)
        }
        [grey, ..] if model == CGColorSpaceModel::Monochrome => byte(*grey) * 0x01_01_01,
        _ => NO_COLOUR,
    }
}

/// Only the kind of the error. Its description can name an event.
fn report(action: &str, error: &NSError) -> Problem {
    nimb_core::log_error!("cannot {action}: {} {}", error.domain(), error.code());
    Problem::Failed
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The rules can be made and read without any access to the calendars.
    #[test]
    fn rules_are_written_as_they_are_read() {
        for (repeat, frequency, days) in [
            (Repeat::Daily, EKRecurrenceFrequency::Daily, 0),
            (Repeat::Workdays, EKRecurrenceFrequency::Weekly, 5),
            (Repeat::Weekly, EKRecurrenceFrequency::Weekly, 0),
            (Repeat::Monthly, EKRecurrenceFrequency::Monthly, 0),
            (Repeat::Yearly, EKRecurrenceFrequency::Yearly, 0),
        ] {
            let rule = rule(repeat);
            let rule = rule.as_ref().map(|rule| {
                // SAFETY: plain getters on a valid rule.
                unsafe {
                    let days = rule.daysOfTheWeek().map_or(0, |days| days.len());
                    (rule.frequency(), rule.interval(), days)
                }
            });
            assert_eq!(rule, Some((frequency, 1, days)), "{repeat:?}");
        }
        assert!(rule(Repeat::Never).is_none() && rule(Repeat::Other).is_none());
    }

    #[test]
    fn a_key_leads_back_to_its_event() {
        let name = "0A1B-22:some id/RID=1";
        assert_eq!(split(&key(name, -5)), Some((-5, name)));
        assert_eq!((split(""), split("a b")), (None, None));
    }
}
