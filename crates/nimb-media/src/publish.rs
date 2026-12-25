//! Drops updates that would not change anything on screen.

use std::time::Duration;

use crate::MediaState;

/// Some players report the position every few seconds although it moves as expected. Smaller
/// differences than this are not worth waking the interface for.
const PLAYING_TOLERANCE: Duration = Duration::from_millis(750);

/// A paused player sends no such reports. What it sends corrects our estimate, and the number
/// stays on screen.
const PAUSED_TOLERANCE: Duration = Duration::from_millis(50);

pub(crate) struct Publisher<F> {
    on_change: F,
    last: Option<Option<MediaState>>,
}

impl<F: Fn(Option<MediaState>)> Publisher<F> {
    pub fn new(on_change: F) -> Self {
        Self { on_change, last: None }
    }

    pub fn publish(&mut self, next: Option<MediaState>) {
        let unchanged = match (&self.last, &next) {
            (Some(None), None) => true,
            (Some(Some(last)), Some(next)) => looks_same(last, next),
            _ => false,
        };
        if unchanged {
            // `last` stays as it is, so slow drift adds up until it is reported.
            return;
        }
        self.last = Some(next.clone());
        (self.on_change)(next);
    }

    /// Reports the end of the service even if nothing was playing, so that the interface looks at
    /// the new support value.
    pub fn give_up(&mut self) {
        self.last = None;
        self.publish(None);
    }
}

fn looks_same(last: &MediaState, next: &MediaState) -> bool {
    let tolerance = if next.playing { PLAYING_TOLERANCE } else { PAUSED_TOLERANCE };
    let position_matches = match (last.position_at(next.updated_at), next.position) {
        (Some(expected), Some(actual)) => expected.abs_diff(actual) <= tolerance,
        (None, None) => true,
        _ => false,
    };
    position_matches
        && last.playing == next.playing
        && last.rate == next.rate
        && last.duration == next.duration
        && last.title == next.title
        && last.artist == next.artist
        && last.album == next.album
        && last.source_app == next.source_app
        && last.artwork == next.artwork
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::time::Instant;

    use super::*;
    use crate::state::tests::sample;

    fn count(updates: impl IntoIterator<Item = Option<MediaState>>) -> usize {
        let seen = RefCell::new(0);
        let mut publisher = Publisher::new(|_| *seen.borrow_mut() += 1);
        updates.into_iter().for_each(|update| publisher.publish(update));
        drop(publisher);
        seen.into_inner()
    }

    fn at(start: Instant, after_ms: u64, position_ms: u64) -> Option<MediaState> {
        let mut state = sample(start + Duration::from_millis(after_ms));
        state.position = Some(Duration::from_millis(position_ms));
        Some(state)
    }

    #[test]
    fn the_first_empty_state_is_reported_once() {
        assert_eq!(count([None, None, None]), 1);
    }

    #[test]
    fn giving_up_is_always_reported() {
        let seen = RefCell::new(0);
        let mut publisher = Publisher::new(|_| *seen.borrow_mut() += 1);
        publisher.publish(None);
        publisher.give_up();
        drop(publisher);
        assert_eq!(seen.into_inner(), 2);
    }

    #[test]
    fn expected_progress_is_silent() {
        let start = Instant::now();
        assert_eq!(count([at(start, 0, 10_000), at(start, 5_000, 15_200)]), 1);
    }

    #[test]
    fn seeking_is_reported() {
        let start = Instant::now();
        assert_eq!(count([at(start, 0, 10_000), at(start, 5_000, 40_000)]), 2);
    }

    #[test]
    fn a_paused_position_is_corrected() {
        let start = Instant::now();
        let paused = |after_ms, position_ms| {
            let state = at(start, after_ms, position_ms)?;
            Some(MediaState { playing: false, rate: 0.0, ..state })
        };
        assert_eq!(count([paused(0, 1_500), paused(100, 1_510)]), 1);
        assert_eq!(count([paused(0, 1_500), paused(100, 2_100)]), 2);
    }

    #[test]
    fn slow_drift_is_reported_in_the_end() {
        let start = Instant::now();
        let updates = (0..5).map(|step| at(start, step * 1_000, 10_000 + step * 1_300));
        assert_eq!(count(updates), 2);
    }

    #[test]
    fn every_visible_field_counts() {
        let now = Instant::now();
        let changes: [fn(&mut MediaState); 7] = [
            |state| state.title = "Other".into(),
            |state| state.artist = "Other".into(),
            |state| state.album = "Other".into(),
            |state| state.source_app = "other".into(),
            |state| state.duration = None,
            |state| state.playing = false,
            |state| {
                state.artwork = crate::Artwork::new([0xFF, 0xD8, 0xFF].into(), None);
            },
        ];
        for change in changes {
            let mut next = sample(now);
            change(&mut next);
            assert_eq!(count([Some(sample(now)), Some(next)]), 2);
        }
    }
}
