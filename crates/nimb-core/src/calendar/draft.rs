//! An event while it is written: what was typed in one line, and what was corrected by hand.

use super::{
    call,
    date::{Date, Moment, clock},
    event::{Event, Repeat},
    phrase,
};

const DAY: i64 = 24 * 60;
/// How long an event is that gets a time only now.
const USUAL: i64 = 60;
/// When it begins then, on another day than today.
const MORNING: u16 = 9 * 60;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Draft {
    pub event: Event,
    /// The event as it was found. Nothing for a new one.
    before: Option<Event>,
    /// Used while the line names no day.
    day: Date,
    fixed: Fixed,
}

/// What the user has corrected. The line does not change it any more.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Fixed {
    day: bool,
    start: bool,
    end: bool,
    whole: bool,
    repeat: bool,
    alarm: bool,
}

impl Draft {
    /// An empty one for this day, in this calendar.
    pub fn new(day: Date, now: Moment, calendar: String) -> Self {
        let event = Event {
            key: String::new(),
            title: String::new(),
            place: String::new(),
            notes: String::new(),
            address: String::new(),
            calendar,
            start: first_start(day, now),
            end: first_start(day, now).plus(USUAL),
            all_day: false,
            repeat: Repeat::Never,
            alarm: None,
            editable: true,
        };
        Self { event, before: None, day, fixed: Fixed::default() }
    }

    pub fn edit(event: Event) -> Self {
        let day = event.start.date;
        Self { before: Some(event.clone()), event, day, fixed: Fixed::default() }
    }

    pub fn is_new(&self) -> bool {
        self.before.is_none()
    }

    /// Changing it asks which times are meant. A new rule always belongs to all of them.
    pub fn is_row(&self) -> bool {
        let rule = |event: &Event| event.repeat;
        self.before.as_ref().map(rule).is_some_and(|before| before != Repeat::Never)
    }

    /// The first line of a new event. Of an old one it is only the title.
    pub fn read(&mut self, text: &str, now: Moment, month_first: bool) {
        if !self.is_new() {
            self.event.title = text.trim().to_owned();
            return;
        }
        let empty = text.trim().is_empty();
        let phrase = phrase::read(text, now, self.day, month_first);
        self.event.title = phrase.title;
        self.event.address = phrase.address;
        if !self.fixed.repeat {
            self.event.repeat = phrase.repeat;
        }
        if !self.fixed.alarm {
            self.event.alarm = phrase.alarm;
        }
        // Without a word about it, the event has the time that a new one begins with.
        let (start, end, all_day) = if empty {
            let start = first_start(self.day, now);
            (start, start.plus(USUAL), false)
        } else {
            (phrase.start, phrase.end, phrase.all_day)
        };
        let whole = if self.fixed.whole { self.event.all_day } else { all_day };
        let date = if self.fixed.day { self.event.start.date } else { start.date };
        if whole {
            let length = if all_day { end.since(start) } else { DAY };
            self.event.start = Moment::new(date, 0);
            self.event.end = self.event.start.plus(length.max(DAY));
        } else {
            let old = self.event.clone();
            let begins = match (self.fixed.start && !old.all_day, all_day) {
                (true, _) => old.start.minute,
                (false, true) => first_start(date, now).minute,
                (false, false) => start.minute,
            };
            let length = if all_day { USUAL } else { end.since(start) };
            self.event.start = Moment::new(date, begins);
            self.event.end = self.event.start.plus(length);
            if self.fixed.end && !old.all_day {
                self.end_at(old.end.minute);
            }
        }
        self.event.all_day = whole;
    }

    /// Moves it to another day, as long as it was.
    pub fn set_day(&mut self, day: Date) {
        self.move_to(Moment { date: day, ..self.event.start });
        self.fixed.day = true;
    }

    /// Moves it to another time of the day, as long as it was.
    pub fn set_start(&mut self, minute: u16) {
        self.move_to(Moment { minute, ..self.event.start });
        self.fixed.start = true;
    }

    fn move_to(&mut self, start: Moment) {
        let length = self.event.end.since(self.event.start);
        self.event.start = start;
        self.event.end = start.plus(length);
    }

    /// The first time of this kind after the start.
    pub fn set_end(&mut self, minute: u16) {
        self.end_at(minute);
        self.fixed.end = true;
    }

    fn end_at(&mut self, minute: u16) {
        let start = self.event.start;
        let end = Moment { minute, ..start };
        self.event.end = if end > start { end } else { end.plus(DAY) };
    }

    /// The last day, which is not before the first one.
    pub fn set_last_day(&mut self, day: Date) {
        let start = self.event.start;
        let day = day.max(start.date);
        if self.event.all_day {
            self.event.end = Moment::new(day.plus(1), 0);
        } else {
            let end = Moment { date: day, ..self.event.end };
            self.event.end = if end > start { end } else { end.plus(DAY) };
        }
        self.fixed.end = true;
    }

    /// Understands a time, a day or both: `16:00`, `31 Dec`, `31 Dec 16:00`.
    pub fn type_end(&mut self, text: &str, today: Date, month_first: bool) -> bool {
        let text = text.trim();
        if !self.event.all_day
            && let Some(minute) = phrase::time(text)
        {
            let last = self.event.end.date;
            self.set_end(minute);
            // The day that was there before stays.
            if last > self.event.end.date {
                self.set_last_day(last);
            }
            return true;
        }
        if let Some(day) = phrase::day(text, today, month_first) {
            self.set_last_day(day);
            return true;
        }
        let both = text.rsplit_once(' ').and_then(|(day, time)| {
            let day = phrase::day(day.trim_end_matches(','), today, month_first)?;
            Some((day, phrase::time(time)?))
        });
        let Some((day, minute)) = both.filter(|_| !self.event.all_day) else { return false };
        self.event.end = Moment { minute, ..self.event.end };
        self.set_last_day(day);
        true
    }

    pub fn set_whole(&mut self, whole: bool, now: Moment) {
        if whole == self.event.all_day {
            return;
        }
        let (first, last) = (self.event.start.date, self.event.last_day());
        self.event.all_day = whole;
        if whole {
            self.event.start = Moment::new(first, 0);
            self.event.end = Moment::new(last.plus(1), 0);
        } else {
            // What it was before, if it had a time.
            let timed = self.before.as_ref().filter(|before| !before.all_day);
            let (minute, length) = timed.map_or_else(
                || (first_start(first, now).minute, USUAL),
                |before| (before.start.minute, before.end.since(before.start)),
            );
            self.event.start = Moment::new(first, minute);
            self.event.end = self.event.start.plus(length);
        }
        self.fixed.whole = true;
    }

    pub fn set_repeat(&mut self, repeat: Repeat) {
        self.event.repeat = repeat;
        self.fixed.repeat = true;
    }

    pub fn set_alarm(&mut self, alarm: Option<u32>) {
        self.event.alarm = alarm;
        self.fixed.alarm = true;
    }

    pub fn set_place(&mut self, place: &str) {
        self.event.place = place.trim().to_owned();
    }

    /// Whether there is anything to save.
    pub fn is_changed(&self) -> bool {
        self.before.as_ref() != Some(&self.event)
    }

    /// The service that a call goes over, and its address.
    pub fn call(&self) -> Option<call::Call> {
        self.event.call()
    }

    /// The last day if it is worth a word: another one than the first, or whole days.
    pub fn last_day(&self) -> Option<Date> {
        let last = self.event.last_day();
        (self.event.all_day || last != self.event.start.date).then_some(last)
    }

    /// The times as they are shown.
    pub fn times(&self) -> (String, String) {
        (clock(self.event.start.minute), clock(self.event.end.minute))
    }
}

/// The next full hour of today, and otherwise the morning.
fn first_start(day: Date, now: Moment) -> Moment {
    let next = (now.minute / 60 + 1) * 60;
    if day == now.date && next < 24 * 60 {
        Moment::new(day, next)
    } else {
        Moment::new(day, MORNING)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn moment(day: u8, hour: u16, minute: u16) -> Moment {
        Moment::new(Date::new(2026, 12, day).unwrap(), hour * 60 + minute)
    }

    fn draft() -> Draft {
        Draft::new(moment(28, 0, 0).date, moment(28, 9, 20), "work".to_owned())
    }

    fn type_line(draft: &mut Draft, text: &str) {
        draft.read(text, moment(28, 9, 20), false);
    }

    #[test]
    fn a_line_fills_the_draft_on_every_key() {
        let mut draft = draft();
        assert_eq!((draft.event.start, draft.event.end), (moment(28, 10, 0), moment(28, 11, 0)));
        for length in 0..="Созвон завтра в 15:00 на час".chars().count() {
            let text: String = "Созвон завтра в 15:00 на час".chars().take(length).collect();
            type_line(&mut draft, &text);
        }
        assert_eq!(draft.event.title, "Созвон");
        assert_eq!((draft.event.start, draft.event.end), (moment(29, 15, 0), moment(29, 16, 0)));
        assert!(!draft.event.all_day && draft.is_new() && !draft.is_row());
        type_line(&mut draft, "");
        assert_eq!(draft.event.start, moment(28, 10, 0));
    }

    #[test]
    fn what_was_corrected_stays_while_the_line_goes_on() {
        let mut draft = draft();
        type_line(&mut draft, "Созвон завтра в 15:00 на час");
        draft.set_start(16 * 60);
        assert_eq!(draft.event.end, moment(29, 17, 0));
        draft.set_day(moment(30, 0, 0).date);
        draft.set_repeat(Repeat::Weekly);
        type_line(&mut draft, "Созвон с командой завтра в 15:00 на два часа");
        assert_eq!(draft.event.title, "Созвон с командой");
        assert_eq!((draft.event.start, draft.event.end), (moment(30, 16, 0), moment(30, 18, 0)));
        assert_eq!(draft.event.repeat, Repeat::Weekly);
        draft.set_end(17 * 60 + 30);
        type_line(&mut draft, "Созвон завтра в 15:00 на три часа");
        assert_eq!(draft.event.end, moment(30, 17, 30));
        draft.set_whole(true, moment(28, 9, 20));
        type_line(&mut draft, "Созвон завтра в 15:00");
        assert!(draft.event.all_day);
        assert_eq!((draft.event.start, draft.event.end), (moment(30, 0, 0), moment(31, 0, 0)));
    }

    #[test]
    fn ends_can_be_typed() {
        let mut draft = draft();
        let today = moment(28, 0, 0).date;
        let type_end = |draft: &mut Draft, text: &str| draft.type_end(text, today, false);
        assert!(type_end(&mut draft, "12:30"));
        assert_eq!(draft.event.end, moment(28, 12, 30));
        // Before the start is the next morning.
        assert!(type_end(&mut draft, "9"));
        assert_eq!(
            (draft.event.end, draft.last_day()),
            (moment(29, 9, 0), Some(moment(29, 0, 0).date))
        );
        assert!(type_end(&mut draft, "30 дек 14:00"));
        assert_eq!(draft.event.end, moment(30, 14, 0));
        assert!(type_end(&mut draft, "15:00"));
        assert_eq!(draft.event.end, moment(30, 15, 0));
        assert!(type_end(&mut draft, "сегодня"));
        assert_eq!((draft.event.end, draft.last_day()), (moment(28, 15, 0), None));
        for text in ["", "скоро", "99:99", "31 дек вечером или нет"] {
            assert!(!type_end(&mut draft, text), "{text}");
        }
        draft.set_whole(true, moment(28, 9, 20));
        assert_eq!(draft.last_day(), Some(today));
        assert!(!type_end(&mut draft, "15:00") && type_end(&mut draft, "30 дек"));
        assert_eq!(draft.event.end, moment(31, 0, 0));
        // Never before it begins.
        assert!(type_end(&mut draft, "20.12.2026"));
        assert_eq!(draft.event.end, moment(29, 0, 0));
    }

    #[test]
    fn an_old_event_keeps_what_is_not_touched() {
        let mut event = draft().event;
        event.key = "1".to_owned();
        event.title = "Обед в пятницу".to_owned();
        event.repeat = Repeat::Other;
        let mut draft = Draft::edit(event.clone());
        assert!(draft.is_row() && !draft.is_new() && !draft.is_changed());
        // The title is not read as a line.
        type_line(&mut draft, "Ужин завтра в 19:00 ");
        assert_eq!(draft.event.title, "Ужин завтра в 19:00");
        assert_eq!((draft.event.start, draft.event.repeat), (event.start, Repeat::Other));
        assert!(draft.is_changed());
        draft.set_whole(true, moment(28, 9, 20));
        draft.set_whole(false, moment(28, 9, 20));
        assert_eq!((draft.event.start, draft.event.end), (event.start, event.end));
    }

    #[test]
    fn late_in_the_evening_a_new_event_begins_in_the_morning() {
        let now = moment(28, 23, 10);
        assert_eq!(Draft::new(now.date, now, String::new()).event.start, moment(28, 9, 0));
        let other = Draft::new(moment(29, 0, 0).date, now, String::new());
        assert_eq!(other.event.start, moment(29, 9, 0));
    }
}
