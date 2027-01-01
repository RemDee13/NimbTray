//! Calls back once at a moment of the wall clock.
//!
//! Ordinary timers stand still while the computer sleeps, so an hour that began before the sleep
//! would end too late. This one rings as soon as the computer wakes up after the moment.

use std::time::SystemTime;

use crate::Result;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
mod unsupported;
#[cfg(windows)]
mod windows;

#[cfg(target_os = "linux")]
use linux as backend;
#[cfg(target_os = "macos")]
use macos as backend;
#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
use unsupported as backend;
#[cfg(windows)]
use windows as backend;

/// Rings once, unless it is dropped before.
pub struct Alarm {
    _backend: backend::Backend,
}

impl Alarm {
    /// A moment in the past rings right away. See the crate documentation for the rules of `ring`.
    pub fn new(at: SystemTime, ring: impl Fn() + Send + Sync + 'static) -> Result<Self> {
        Ok(Self { _backend: backend::Backend::new(at, Box::new(ring))? })
    }
}

#[cfg(all(test, any(target_os = "linux", target_os = "macos", windows)))]
mod tests {
    use std::{sync::mpsc, time::Duration};

    use super::*;

    const WAIT: Duration = Duration::from_secs(5);
    /// Long enough to notice a ring that should not come.
    const QUIET: Duration = Duration::from_millis(400);

    fn alarm(at: SystemTime) -> (Alarm, mpsc::Receiver<SystemTime>) {
        let (sender, rings) = mpsc::channel();
        let ring = move || {
            let _ = sender.send(SystemTime::now());
        };
        (Alarm::new(at, ring).unwrap(), rings)
    }

    #[test]
    fn rings_once_at_the_moment() {
        let at = SystemTime::now() + Duration::from_millis(300);
        let (_alarm, rings) = alarm(at);
        let rang = rings.recv_timeout(WAIT).unwrap();
        assert!(rang + Duration::from_millis(50) > at, "too early");
        assert_eq!(rings.recv_timeout(QUIET), Err(mpsc::RecvTimeoutError::Timeout));
    }

    #[test]
    fn a_moment_in_the_past_rings_right_away() {
        let (_alarm, rings) = alarm(SystemTime::now() - Duration::from_secs(60));
        assert!(rings.recv_timeout(WAIT).is_ok());
    }

    #[test]
    fn a_later_alarm_does_not_wait_for_an_earlier_one() {
        let now = SystemTime::now();
        let (_later, later) = alarm(now + Duration::from_millis(600));
        let (_sooner, sooner) = alarm(now + Duration::from_millis(200));
        let first = sooner.recv_timeout(WAIT).unwrap();
        let second = later.recv_timeout(WAIT).unwrap();
        assert!(first < second);
        assert!(second + Duration::from_millis(50) > now + Duration::from_millis(600));
    }

    #[test]
    fn a_dropped_alarm_stays_silent() {
        let (alarm, rings) = alarm(SystemTime::now() + QUIET / 2);
        drop(alarm);
        // The sender is gone together with the callback, or at least nothing arrives.
        assert!(rings.recv_timeout(QUIET).is_err());
    }
}
