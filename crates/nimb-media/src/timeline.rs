//! Arithmetic for the Windows media timeline, kept free of system calls so it is tested anywhere.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::state::advance;

/// Windows counts time in steps of 100 ns.
const TICKS_PER_SECOND: u64 = 10_000_000;

/// Start of 1970 on the Windows clock, which begins in 1601.
const UNIX_EPOCH_TICKS: i64 = 116_444_736_000_000_000;

/// Raw values of the session's timeline, all in ticks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Timeline {
    pub start: i64,
    pub end: i64,
    /// The position that was true at `updated`.
    pub position: i64,
    pub updated: i64,
}

impl Timeline {
    /// `None` for live streams and players that do not report it.
    pub fn duration(&self) -> Option<Duration> {
        from_ticks(self.end.checked_sub(self.start)?).filter(|duration| !duration.is_zero())
    }

    pub fn position(&self, now: SystemTime, rate: f64) -> Option<Duration> {
        // A player that never sets the timeline leaves the update time at zero.
        let updated = from_ticks(self.updated.checked_sub(UNIX_EPOCH_TICKS)?)?;
        let position = from_ticks(self.position.checked_sub(self.start)?)?;
        let age = now.duration_since(UNIX_EPOCH + updated).unwrap_or_default();
        Some(advance(position, age, rate, self.duration()))
    }

    /// Converts a position counted from the start of the track to the player's own scale.
    pub fn seek_target(&self, position: Duration) -> i64 {
        let ticks = i64::try_from(position.as_nanos() / 100).unwrap_or(i64::MAX);
        let target = self.start.saturating_add(ticks);
        if self.end > self.start { target.min(self.end) } else { target }
    }
}

fn from_ticks(ticks: i64) -> Option<Duration> {
    let ticks = u64::try_from(ticks).ok()?;
    let nanos = u32::try_from(ticks % TICKS_PER_SECOND * 100).ok()?;
    Some(Duration::new(ticks / TICKS_PER_SECOND, nanos))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SECOND: i64 = 10_000_000;

    /// A 200 s track at 30 s, reported at 2026-01-01 00:00:00 UTC.
    const TRACK: Timeline = Timeline {
        start: 0,
        end: 200 * SECOND,
        position: 30 * SECOND,
        updated: UNIX_EPOCH_TICKS + 1_767_225_600 * SECOND,
    };

    fn reported_at() -> SystemTime {
        UNIX_EPOCH + Duration::from_secs(1_767_225_600)
    }

    #[test]
    fn position_continues_from_the_last_report() {
        let later = reported_at() + Duration::from_millis(2_500);
        assert_eq!(TRACK.duration(), Some(Duration::from_secs(200)));
        assert_eq!(TRACK.position(later, 1.0), Some(Duration::from_millis(32_500)));
        assert_eq!(TRACK.position(later, 0.0), Some(Duration::from_secs(30)));
        // The clock was set back after the report.
        let earlier = reported_at() - Duration::from_secs(5);
        assert_eq!(TRACK.position(earlier, 1.0), Some(Duration::from_secs(30)));
        let much_later = reported_at() + Duration::from_secs(9_000);
        assert_eq!(TRACK.position(much_later, 1.0), TRACK.duration());
    }

    #[test]
    fn a_missing_timeline_is_not_position_zero() {
        let empty = Timeline { start: 0, end: 0, position: 0, updated: 0 };
        assert_eq!(empty.duration(), None);
        assert_eq!(empty.position(reported_at(), 1.0), None);
        let reversed = Timeline { start: 5, end: 1, ..empty };
        assert_eq!(reversed.duration(), None);
    }

    #[test]
    fn a_timeline_may_start_after_zero() {
        let shifted =
            Timeline { start: 10 * SECOND, end: 70 * SECOND, position: 15 * SECOND, ..TRACK };
        assert_eq!(shifted.duration(), Some(Duration::from_secs(60)));
        assert_eq!(shifted.position(reported_at(), 1.0), Some(Duration::from_secs(5)));
        assert_eq!(shifted.seek_target(Duration::from_secs(20)), 30 * SECOND);
        assert_eq!(shifted.seek_target(Duration::from_secs(999)), 70 * SECOND);
    }

    #[test]
    fn seeking_works_without_a_known_end() {
        let live = Timeline { end: 0, ..TRACK };
        assert_eq!(live.seek_target(Duration::from_millis(1_500)), 15_000_000);
        assert_eq!(live.seek_target(Duration::MAX), i64::MAX);
    }
}
