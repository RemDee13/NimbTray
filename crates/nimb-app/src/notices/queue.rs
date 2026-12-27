//! Which notification is on the screen, and which ones wait.
//!
//! There is at most one of each source, so the queue is short and the user never has to click
//! away a pile.

use std::{collections::VecDeque, time::Duration};

use nimb_ui::ServiceKind;

use super::{Notice, Rules, Source};

/// How long a banner stays at most while others wait.
const CROWDED: Duration = Duration::from_secs(3);

#[derive(Default)]
pub struct Queue {
    shown: Option<Notice>,
    waiting: VecDeque<Notice>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Added {
    /// The banner on the screen has new content.
    Replaced,
    Waits,
}

impl Queue {
    /// A newer notice takes the place of the older one from the same source.
    pub fn add(&mut self, notice: Notice) -> Added {
        if let Some(shown) = self.shown.as_mut().filter(|shown| shown.source == notice.source) {
            *shown = notice;
            return Added::Replaced;
        }
        match self.waiting.iter_mut().find(|waiting| waiting.source == notice.source) {
            Some(waiting) => *waiting = notice,
            None => self.waiting.push_back(notice),
        }
        Added::Waits
    }

    /// Takes the place of the one on the screen, which comes back afterwards. Older answers to keys
    /// say what is not true any more.
    pub fn interrupt(&mut self, notice: Notice) -> Added {
        self.waiting.retain(|waiting| !waiting.source.answers_keys());
        let Some(shown) = self.shown.as_mut() else {
            self.waiting.push_front(notice);
            return Added::Waits;
        };
        let before = std::mem::replace(shown, notice);
        if !before.source.answers_keys() {
            self.waiting.push_front(before);
        }
        Added::Replaced
    }

    pub fn shown(&self) -> Option<&Notice> {
        self.shown.as_ref()
    }

    pub fn is_waiting(&self) -> bool {
        !self.waiting.is_empty()
    }

    /// Whether another one could come now.
    pub fn has_next(&self, quiet: bool) -> bool {
        self.waiting.iter().any(|notice| may_come(notice, quiet))
    }

    /// Goes on to the next one. Without one, nothing is shown and the answer is false.
    pub fn go_on(&mut self, quiet: bool) -> bool {
        let next = self.waiting.iter().position(|notice| may_come(notice, quiet));
        self.shown = next.and_then(|index| self.waiting.remove(index));
        self.shown.is_some()
    }

    /// Shows this one at once, whatever else there is. One that rings comes back after it, because
    /// it is the place to silence it.
    pub fn force(&mut self, notice: Notice) {
        if let Some(shown) = self.shown.replace(notice).filter(|shown| shown.lasting) {
            self.waiting.push_front(shown);
        }
    }

    /// The user does not want to be disturbed, so only what needs attention still comes.
    pub fn send_away(&mut self) {
        self.shown = None;
        self.waiting.retain(|notice| notice.lasting || notice.source.needs_attention());
    }

    /// Forgets what the settings do not want any more. One that rings stays until it is silenced.
    /// Returns whether one of them is on the screen.
    pub fn keep_only(&mut self, wanted: impl Fn(Source) -> bool) -> bool {
        let stays = |notice: &Notice| notice.lasting || wanted(notice.source);
        self.waiting.retain(stays);
        self.shown.as_ref().is_some_and(|shown| !stays(shown))
    }

    /// The service in the notice of this source, if there is one.
    pub fn about(&self, source: Source) -> Option<ServiceKind> {
        let mut all = self.shown.iter().chain(&self.waiting);
        all.find(|notice| notice.source == source).map(|notice| notice.service)
    }

    /// It is not true any more. Returns whether it was on the screen.
    pub fn withdraw(&mut self, source: Source) -> bool {
        self.waiting.retain(|notice| notice.source != source);
        self.shown.as_ref().is_some_and(|shown| shown.source == source)
    }

    pub fn clear(&mut self) {
        self.shown = None;
        self.waiting.clear();
    }
}

fn may_come(notice: &Notice, quiet: bool) -> bool {
    !quiet || notice.source.breaks_quiet()
}

/// `None` means until it is pressed. That never holds up others.
pub fn stay(seconds: u32, others_wait: bool) -> Option<Duration> {
    let chosen = (seconds > 0).then(|| Duration::from_secs(seconds.into()));
    if others_wait { Some(chosen.map_or(CROWDED, |chosen| chosen.min(CROWDED))) } else { chosen }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    const ALL: [Source; 9] = [
        Source::AiFinished,
        Source::LimitAlmostUsed,
        Source::LimitReset,
        Source::Timer,
        Source::KeepAwakeEnded,
        Source::BatteryLow,
        Source::BatteryFull,
        Source::Keys,
        Source::App,
    ];

    fn named(source: Source, title: &str) -> Notice {
        Notice { title: title.into(), ..Notice::new(source) }
    }

    fn shown(queue: &Queue) -> &str {
        &queue.shown().unwrap().title
    }

    #[test]
    fn they_come_one_after_another() {
        let mut queue = Queue::default();
        assert!(!queue.go_on(false));
        for (source, title) in [(Source::AiFinished, "a"), (Source::BatteryLow, "b")] {
            assert_eq!(queue.add(named(source, title)), Added::Waits);
        }
        assert!(queue.has_next(false) && queue.go_on(false));
        assert_eq!(shown(&queue), "a");
        assert!(queue.go_on(false));
        assert_eq!(shown(&queue), "b");
        assert!(!queue.go_on(false));
        assert!(queue.shown().is_none());
    }

    #[test]
    fn a_newer_one_replaces_the_older_one_of_its_source() {
        let mut queue = Queue::default();
        queue.add(named(Source::AiFinished, "first"));
        queue.go_on(false);
        assert_eq!(queue.add(named(Source::AiFinished, "second")), Added::Replaced);
        assert_eq!(shown(&queue), "second");
        queue.add(named(Source::BatteryLow, "20%"));
        queue.add(named(Source::Timer, "tea"));
        assert_eq!(queue.add(named(Source::BatteryLow, "10%")), Added::Waits);
        queue.go_on(false);
        assert_eq!(shown(&queue), "10%", "it keeps its place");
        queue.go_on(false);
        assert_eq!(shown(&queue), "tea");
        assert!(!queue.is_waiting());
    }

    #[test]
    fn an_answer_to_keys_goes_first() {
        let mut queue = Queue::default();
        queue.add(named(Source::BatteryLow, "20%"));
        assert_eq!(queue.interrupt(named(Source::TimerSwitched, "goes")), Added::Waits);
        queue.go_on(true);
        assert_eq!(shown(&queue), "goes");
        assert_eq!(queue.interrupt(named(Source::Microphone, "off")), Added::Replaced);
        assert_eq!(shown(&queue), "off");
        queue.go_on(false);
        assert_eq!(shown(&queue), "20%", "the answer before it is not true any more");
        assert_eq!(queue.interrupt(named(Source::Microphone, "on")), Added::Replaced);
        queue.go_on(false);
        assert_eq!(shown(&queue), "20%");
        assert!(!queue.go_on(false));
    }

    #[test]
    fn quiet_holds_everything_but_the_timer() {
        let mut queue = Queue::default();
        queue.add(named(Source::AiFinished, "a"));
        assert!(!queue.has_next(true) && !queue.go_on(true));
        assert!(queue.is_waiting());
        queue.add(named(Source::Timer, "tea"));
        assert!(queue.go_on(true));
        assert_eq!(shown(&queue), "tea");
        assert!(!queue.has_next(true), "the other one does not hurry the timer");
        assert!(queue.go_on(false));
        assert_eq!(shown(&queue), "a");
    }

    #[test]
    fn one_gesture_sends_a_pile_away() {
        let mut queue = Queue::default();
        for source in ALL {
            queue.add(Notice::new(source));
        }
        queue.go_on(false);
        queue.send_away();
        let mut left = Vec::new();
        while queue.go_on(false) {
            left.push(queue.shown().unwrap().source);
        }
        assert_eq!(left, [Source::LimitAlmostUsed, Source::BatteryLow]);
    }

    #[test]
    fn a_timer_that_rings_is_never_lost() {
        let mut queue = Queue::default();
        let ringing = || Notice { lasting: true, ..Notice::new(Source::Timer) };
        queue.add(Notice::new(Source::AiFinished));
        queue.go_on(false);
        queue.add(ringing());
        queue.send_away();
        assert!(queue.go_on(false));
        assert_eq!(queue.shown().unwrap().source, Source::Timer);
        // An example comes in between.
        queue.add(Notice::new(Source::BatteryLow));
        queue.force(Notice::new(Source::App));
        assert_eq!(queue.shown().unwrap().source, Source::App);
        assert!(queue.go_on(false));
        assert_eq!(queue.shown().unwrap().source, Source::Timer);
        assert!(!queue.keep_only(|_| false));
        assert!(!queue.is_waiting(), "the battery is switched off");
        // Its own cross ends it.
        queue.send_away();
        assert!(!queue.go_on(false));
    }

    #[test]
    fn what_is_switched_off_leaves_the_queue() {
        let mut queue = Queue::default();
        for source in [Source::AiFinished, Source::BatteryLow, Source::LimitReset] {
            queue.add(Notice::new(source));
        }
        queue.go_on(false);
        assert!(!queue.keep_only(|source| source != Source::BatteryLow));
        assert!(queue.keep_only(|source| source != Source::AiFinished), "the banner has to go");
        queue.go_on(false);
        assert_eq!(queue.shown().unwrap().source, Source::LimitReset);
        assert!(!queue.is_waiting());
    }

    #[test]
    fn what_is_not_true_any_more_does_not_come() {
        let mut queue = Queue::default();
        queue.add(Notice::new(Source::BatteryLow));
        assert!(!queue.withdraw(Source::BatteryLow));
        assert!(!queue.is_waiting());
        queue.add(Notice::new(Source::BatteryLow));
        queue.go_on(false);
        assert!(queue.withdraw(Source::BatteryLow), "the banner has to go");
        assert!(!queue.withdraw(Source::Timer));
    }

    #[test]
    fn nobody_waits_long_for_a_banner_that_stays() {
        assert_eq!(stay(5, false), Some(Duration::from_secs(5)));
        assert_eq!(stay(10, true), Some(CROWDED));
        assert_eq!(stay(0, false), None);
        assert_eq!(stay(0, true), Some(CROWDED));
    }
}
