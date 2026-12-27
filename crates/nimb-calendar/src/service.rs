//! One thread that owns the open calendars.

use std::{
    sync::{
        Arc,
        mpsc::{self, RecvTimeoutError},
    },
    thread,
    time::{Duration, Instant},
};

use nimb_core::calendar::{
    date::{Date, Moment},
    event::{Event, Source, Span, next_reminder},
};

use crate::{Problem, System};

/// A synchronisation changes many things one after the other. One note is enough for all of them.
const CALM: Duration = Duration::from_millis(400);
/// How far ahead the next event is looked for: near first, because that is nearly always enough.
const AHEAD: [i64; 3] = [2, 31, 366];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Order {
    Sources,
    /// The events of these days, both ends included.
    Show {
        from: Date,
        to: Date,
        hidden: Vec<String>,
    },
    /// The next events to remind of, so many minutes before. See [`next_reminder`].
    Next {
        now: Moment,
        before: u32,
        after: Option<Moment>,
        hidden: Vec<String>,
    },
    Save(Box<Event>, Span),
    Remove(String, Span),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Answer {
    Sources(Vec<Source>),
    Events {
        from: Date,
        to: Date,
        events: Vec<Event>,
    },
    /// The start and all events with it.
    Next(Option<(Moment, Vec<Event>)>),
    /// Of [`Order::Save`] and [`Order::Remove`].
    Done(Result<(), Problem>),
    /// Something changed, here or on another device.
    Changed,
}

enum Message {
    Order(Order),
    Changed,
    Stop,
}

/// Ends its thread when it is dropped, and closes the calendars with it.
pub struct Service {
    orders: mpsc::Sender<Message>,
}

impl Service {
    /// `answer` is called on the thread of the service.
    pub fn start(
        system: Arc<dyn System>,
        answer: impl Fn(Answer) + Send + 'static,
    ) -> std::io::Result<Self> {
        let (orders, inbox) = mpsc::channel();
        let sender = orders.clone();
        let work = move || {
            let changed = Box::new(move || {
                // Nobody listens any more if this fails.
                let _ = sender.send(Message::Changed);
            });
            serve(&*system, changed, &inbox, &answer);
        };
        thread::Builder::new().name("calendar".to_owned()).spawn(work)?;
        Ok(Self { orders })
    }

    pub fn order(&self, order: Order) {
        // The thread only ends with this handle.
        let _ = self.orders.send(Message::Order(order));
    }
}

impl Drop for Service {
    fn drop(&mut self) {
        let _ = self.orders.send(Message::Stop);
    }
}

fn serve(
    system: &dyn System,
    changed: Box<dyn Fn() + Send + Sync>,
    inbox: &mpsc::Receiver<Message>,
    answer: &dyn Fn(Answer),
) {
    let mut store = system.open(changed);
    // When the note about a change goes out.
    let mut calm: Option<Instant> = None;
    let mut waiting: Vec<Order> = Vec::new();
    loop {
        if waiting.is_empty() {
            let message = match calm {
                Some(at) => inbox.recv_timeout(at.saturating_duration_since(Instant::now())),
                None => inbox.recv().map_err(|_| RecvTimeoutError::Disconnected),
            };
            match message {
                Ok(Message::Order(order)) => waiting.push(order),
                Ok(Message::Changed) => {
                    calm.get_or_insert_with(|| Instant::now() + CALM);
                }
                Err(RecvTimeoutError::Timeout) => {
                    calm = None;
                    answer(Answer::Changed);
                }
                Ok(Message::Stop) | Err(RecvTimeoutError::Disconnected) => return,
            }
        }
        while let Ok(message) = inbox.try_recv() {
            match message {
                Message::Order(order) => waiting.push(order),
                Message::Changed => {
                    calm.get_or_insert_with(|| Instant::now() + CALM);
                }
                Message::Stop => return,
            }
        }
        // Who turns the months fast only wants to see the last one.
        let last = waiting.iter().rposition(|order| matches!(order, Order::Show { .. }));
        for (index, order) in waiting.drain(..).enumerate() {
            if matches!(order, Order::Show { .. }) && Some(index) != last {
                continue;
            }
            answer(match order {
                Order::Sources => Answer::Sources(store.sources()),
                Order::Show { from, to, hidden } => {
                    let events = store.events(from, to, &hidden);
                    Answer::Events { from, to, events }
                }
                Order::Next { now, before, after, hidden } => {
                    let found = AHEAD.iter().find_map(|days| {
                        let to = now.date.plus(*days + i64::from(before) / (24 * 60));
                        let events = store.events(now.date, to, &hidden);
                        let (start, events) = next_reminder(&events, now, before, after)?;
                        Some((start, events.into_iter().cloned().collect()))
                    });
                    Answer::Next(found)
                }
                Order::Save(event, span) => Answer::Done(store.save(&event, span)),
                Order::Remove(key, span) => Answer::Done(store.remove(&key, span)),
            });
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::samples::{Samples, State};

    const WAIT: Duration = Duration::from_secs(5);

    fn now() -> Moment {
        Moment::new(Date::new(2026, 12, 28).unwrap(), 9 * 60)
    }

    fn service(state: State) -> (Service, mpsc::Receiver<Answer>) {
        let (sender, answers) = mpsc::channel();
        let system = Arc::new(Samples::new(state, now()));
        let service = Service::start(system, move |answer| {
            let _ = sender.send(answer);
        });
        (service.unwrap(), answers)
    }

    fn show(day: Date) -> Order {
        Order::Show { from: day, to: day, hidden: Vec::new() }
    }

    #[test]
    fn a_new_event_is_there_and_the_change_is_told_once() {
        let (service, answers) = service(State::Empty);
        service.order(Order::Sources);
        let Answer::Sources(sources) = answers.recv_timeout(WAIT).unwrap() else { panic!() };
        let day = now().date;
        let event = Event {
            key: String::new(),
            title: "Lunch".to_owned(),
            place: String::new(),
            notes: String::new(),
            address: String::new(),
            calendar: sources[0].id.clone(),
            start: Moment::new(day, 13 * 60),
            end: Moment::new(day, 14 * 60),
            all_day: false,
            repeat: Default::default(),
            alarm: None,
            editable: true,
        };
        for _ in 0..3 {
            service.order(Order::Save(Box::new(event.clone()), Span::One));
        }
        for _ in 0..3 {
            assert_eq!(answers.recv_timeout(WAIT).unwrap(), Answer::Done(Ok(())));
        }
        assert_eq!(answers.recv_timeout(WAIT).unwrap(), Answer::Changed);
        service.order(show(day));
        let Answer::Events { events, .. } = answers.recv_timeout(WAIT).unwrap() else { panic!() };
        assert_eq!(events.len(), 3);
        assert!(events.iter().all(|event| event.title == "Lunch" && !event.key.is_empty()));

        service.order(Order::Remove(events[0].key.clone(), Span::One));
        assert_eq!(answers.recv_timeout(WAIT).unwrap(), Answer::Done(Ok(())));
        service.order(Order::Remove(events[0].key.clone(), Span::One));
        assert_eq!(answers.recv_timeout(WAIT).unwrap(), Answer::Done(Err(Problem::Gone)));
    }

    #[test]
    fn the_next_event_is_found_near_and_far() {
        let next = |state, now: Moment, after| {
            let (service, answers) = service(state);
            service.order(Order::Next { now, before: 5, after, hidden: Vec::new() });
            match answers.recv_timeout(WAIT).unwrap() {
                Answer::Next(found) => found.map(|(start, events)| (start, events.len())),
                _ => panic!(),
            }
        };
        let first = next(State::Full, now(), None).unwrap();
        assert_eq!(first, (Moment::new(now().date, 10 * 60), 1));
        let second = next(State::Full, now(), Some(first.0)).unwrap();
        assert!(second.0 > first.0);
        assert_eq!(next(State::Empty, now(), None), None);
    }

    #[test]
    fn a_dropped_service_ends_its_thread() {
        let (service, answers) = service(State::Full);
        drop(service);
        assert_eq!(answers.recv_timeout(WAIT), Err(RecvTimeoutError::Disconnected));
    }
}
