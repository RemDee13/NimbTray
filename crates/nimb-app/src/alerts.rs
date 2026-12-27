//! What happens to the AI tools while nobody looks: an answer that took a while, a limit that is
//! nearly used up, and one that is full again.

use std::{
    cell::{Cell, RefCell},
    rc::{Rc, Weak},
    time::{Duration, SystemTime},
};

use nimb_controls::alarm::Alarm;
use nimb_limits::{Finished, Service, Status, Window};
use nimb_ui::{Limits as Page, Panel};
use slint::ComponentHandle;

use crate::{
    limits::{self, Limits},
    modules::report,
    notices::{Notice, Notices, Source},
};

/// The user still looks at the tool after a shorter one.
const WORTH_TELLING: Duration = Duration::from_secs(60);
pub struct Alerts {
    panel: slint::Weak<Panel>,
    limits: Rc<Limits>,
    notices: RefCell<Weak<Notices>>,
    told: RefCell<Vec<Told>>,
    /// Rings when the first of them is full again.
    alarm: RefCell<Option<Alarm>>,
    rings_at: Cell<Option<SystemTime>>,
}

/// A limit that the user knows to be nearly used up.
#[derive(Debug, Clone, PartialEq)]
struct Told {
    service: Service,
    scope: Option<String>,
    length: Option<Duration>,
    resets_at: Option<SystemTime>,
}

impl Told {
    fn is_about(&self, service: Service, window: &Window) -> bool {
        (self.service, &self.scope, self.length) == (service, &window.scope, window.length)
    }
}

impl Alerts {
    pub fn new(panel: &Panel, limits: Rc<Limits>) -> Rc<Self> {
        Rc::new(Self {
            panel: panel.as_weak(),
            limits,
            notices: RefCell::default(),
            told: RefCell::default(),
            alarm: RefCell::default(),
            rings_at: Cell::default(),
        })
    }

    pub fn connect(&self, notices: &Rc<Notices>) {
        self.notices.replace(Rc::downgrade(notices));
    }

    /// Questions were answered.
    pub fn finished(&self, answers: &[Finished]) {
        let Some(notices) = self.notices.borrow().upgrade() else { return };
        for answer in answers.iter().filter(|answer| answer.took >= WORTH_TELLING) {
            notices.show(Notice {
                service: limits::kind(answer.task.service),
                text: answer.task.project.to_string(),
                minutes: Some(minutes(answer.took)),
                ..Notice::new(Source::AiFinished)
            });
        }
        // The only moment when a closed panel asks: work was done, so the numbers have changed.
        if notices.wants(Source::LimitAlmostUsed) {
            let services: Vec<_> = answers.iter().map(|answer| answer.task.service).collect();
            self.limits.ask_after_work(&services);
        }
    }

    /// There is a new reading, or a limit is full again.
    pub fn limits_changed(&self) {
        let (statuses, now) = (self.limits.statuses(), SystemTime::now());
        let (full, used) = {
            let mut told = self.told.borrow_mut();
            // The module was switched off.
            told.retain(|told| statuses.iter().any(|status| status.service == told.service));
            let used = take_used(&mut told, &statuses, self.limits.almost_used(), now);
            (take_full(&mut told, now), used)
        };
        self.follow();
        let Some(notices) = self.notices.borrow().upgrade() else { return };
        if let Some(told) = full.first() {
            let service = limits::kind(told.service);
            notices.withdraw_about(Source::LimitAlmostUsed, service);
            notices.show(Notice { service, ..Notice::new(Source::LimitReset) });
        }
        // Whoever has the panel open sees it there.
        if let Some((service, window)) = used
            && !self.limits.is_open()
        {
            let left = window.resets_at.and_then(|resets_at| resets_at.duration_since(now).ok());
            notices.show(Notice {
                service: limits::kind(service),
                share: Some((window.used_percent / 100.0) as f32),
                minutes: left.map(minutes),
                ..Notice::new(Source::LimitAlmostUsed)
            });
        }
    }

    fn follow(&self) {
        let next = self.told.borrow().iter().filter_map(|told| told.resets_at).min();
        if self.rings_at.replace(next) == next {
            return;
        }
        let panel = self.panel.clone();
        let ring = move || {
            // Fails only when the event loop has ended.
            let _ = panel.upgrade_in_event_loop(|panel| panel.global::<Page>().invoke_updated());
        };
        let alarm = next.map(|at| Alarm::new(at + Duration::from_secs(1), ring));
        self.alarm.replace(alarm.and_then(|alarm| report("wait for a limit", alarm)));
    }
}

/// Those that have started over.
fn take_full(told: &mut Vec<Told>, now: SystemTime) -> Vec<Told> {
    told.extract_if(.., |told| told.resets_at.is_some_and(|resets_at| resets_at <= now)).collect()
}

/// The fullest of the limits that the user does not know about yet.
fn take_used(
    told: &mut Vec<Told>,
    statuses: &[Status],
    almost_used: f64,
    now: SystemTime,
) -> Option<(Service, Window)> {
    let mut fullest: Option<(Service, Window)> = None;
    for status in statuses {
        let Some(reading) = limits::recent(status, now) else { continue };
        for window in
            reading.windows.iter().filter(|window| window.is_current(reading.read_at, now))
        {
            let known = told.iter_mut().find(|told| told.is_about(status.service, window));
            match known {
                // The tools round this time, so it moves a little from reading to reading.
                Some(known) if window.used_percent >= almost_used => {
                    known.resets_at = window.resets_at;
                }
                Some(_) => told.retain(|told| !told.is_about(status.service, window)),
                None if window.used_percent >= almost_used => {
                    told.push(Told {
                        service: status.service,
                        scope: window.scope.clone(),
                        length: window.length,
                        resets_at: window.resets_at,
                    });
                    let more = |(_, other): &(_, Window)| other.used_percent < window.used_percent;
                    if fullest.as_ref().is_none_or(more) {
                        fullest = Some((status.service, window.clone()));
                    }
                }
                None => {}
            }
        }
    }
    fullest
}

/// Rounded, because "0 min" would look like a mistake.
fn minutes(time: Duration) -> u32 {
    (time.as_secs().saturating_add(30) / 60).max(1).try_into().unwrap_or(u32::MAX)
}

#[cfg(test)]
mod tests {
    use nimb_limits::{Reading, Source as From};

    use super::*;

    const HOUR: Duration = Duration::from_secs(3600);

    fn now() -> SystemTime {
        SystemTime::UNIX_EPOCH + 500_000 * HOUR
    }

    fn window(used_percent: f64, hours: u32, left: u32) -> Window {
        Window {
            length: Some(hours * HOUR),
            resets_at: Some(now() + left * HOUR),
            ..Window::new(used_percent)
        }
    }

    fn status(service: Service, windows: Vec<Window>) -> Status {
        let reading = Reading { plan: None, windows, read_at: now(), source: From::Tool };
        Status { service, reading: Some(reading), problem: None, busy: false }
    }

    #[test]
    fn a_limit_is_told_once_until_it_starts_over() {
        let mut told = Vec::new();
        let mut used = |statuses: &[Status], now| {
            take_used(&mut told, statuses, 90.0, now)
                .map(|(service, window)| (service, window.used_percent))
        };
        let claude = |percent| status(Service::Claude, vec![window(percent, 5, 2)]);
        assert_eq!(used(&[claude(89.0)], now()), None);
        assert_eq!(used(&[claude(90.0)], now()), Some((Service::Claude, 90.0)));
        assert_eq!(used(&[claude(97.0)], now()), None, "known already");
        let week = window(95.0, 168, 100);
        let both = [claude(97.0), status(Service::ChatGpt, vec![window(92.0, 5, 1), week])];
        assert_eq!(used(&both, now()), Some((Service::ChatGpt, 95.0)), "the fullest new one");
        assert_eq!(told.len(), 3);
        assert_eq!(take_full(&mut told, now()), []);
        let full = take_full(&mut told, now() + 2 * HOUR);
        let services: Vec<_> = full.iter().map(|told| told.service).collect();
        assert_eq!(services, [Service::Claude, Service::ChatGpt]);
        assert_eq!(told.len(), 1, "the week goes on");
    }

    #[test]
    fn a_limit_that_was_raised_can_be_told_again() {
        let mut told = Vec::new();
        let claude = |percent| [status(Service::Claude, vec![window(percent, 5, 2)])];
        assert!(take_used(&mut told, &claude(95.0), 90.0, now()).is_some());
        assert!(take_used(&mut told, &claude(40.0), 90.0, now()).is_none());
        assert_eq!(told, []);
        assert!(take_used(&mut told, &claude(95.0), 90.0, now()).is_some());
    }

    #[test]
    fn an_old_reading_is_no_news() {
        let mut told = Vec::new();
        let statuses = [status(Service::Claude, vec![window(95.0, 168, 100)])];
        assert!(take_used(&mut told, &statuses, 90.0, now() + 2 * HOUR).is_none());
    }

    #[test]
    fn the_user_says_what_is_nearly_used_up() {
        let mut told = Vec::new();
        let statuses = [status(Service::Claude, vec![window(75.0, 5, 2)])];
        assert!(take_used(&mut told, &statuses, 80.0, now()).is_none());
        assert!(take_used(&mut told, &statuses, 70.0, now()).is_some());
    }

    #[test]
    fn a_short_time_is_a_minute() {
        let of = |seconds| minutes(Duration::from_secs(seconds));
        assert_eq!([of(10), of(60), of(89), of(90), of(3600)], [1, 1, 1, 2, 60]);
    }
}
