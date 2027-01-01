//! Which notification is on the screen, and which ones wait.
//!
//! There is at most one of each source, or of each conversation in another application, so the
//! queue is short and the user never has to click away a pile.

use std::{collections::VecDeque, time::Duration};

use nimb_ui::ServiceKind;

use super::{Notice, Rules, Source};

/// How long a banner stays at most while others wait.
const CROWDED: Duration = Duration::from_secs(3);
/// Somebody may be calling, and the others can wait for as long as it rings.
const RINGS: Duration = Duration::from_secs(20);
/// All of them are in the list of the island anyway.
const MOST_MESSAGES: usize = 4;

/// Who may still come.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Quiet {
    No,
    /// A Focus mode of the system is on. Only the notices of NimbTray wait for its end.
    Focus,
    /// An application is in full screen. Whoever waits for an answer comes even then.
    FullScreen,
    Always,
}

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
        if let Some(shown) = self.shown.as_mut().filter(|shown| shown.is_about(&notice)) {
            *shown = notice;
            return Added::Replaced;
        }
        match self.waiting.iter_mut().find(|waiting| waiting.is_about(&notice)) {
            Some(waiting) => *waiting = notice,
            None => self.waiting.push_back(notice),
        }
        let is_message = |notice: &Notice| notice.source == Source::Message;
        if self.waiting.iter().filter(|notice| is_message(notice)).count() > MOST_MESSAGES
            && let Some(oldest) = self.waiting.iter().position(is_message)
        {
            self.waiting.remove(oldest);
        }
        Added::Waits
    }

    /// Whether the same one, perhaps with other words, is there already.
    pub fn has(&self, notice: &Notice) -> bool {
        self.shown.iter().chain(&self.waiting).any(|known| known.is_about(notice))
    }

    /// Takes the place of the one on the screen, which comes back afterwards. Older answers to keys
    /// say what is not true any more.
    pub fn interrupt(&mut self, notice: Notice) -> Added {
        if notice.source.answers_keys() {
            self.waiting.retain(|waiting| !waiting.source.answers_keys());
        }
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

    /// Whether one of those waits that a Focus mode would hold back.
    pub fn has_own(&self) -> bool {
        self.waiting.iter().any(|notice| !may_come(notice, Quiet::Focus))
    }

    /// Whether another one could come now. Those who wait for an answer do not take turns.
    pub fn has_next(&self, quiet: Quiet) -> bool {
        self.next(quiet).is_some()
    }

    fn next(&self, quiet: Quiet) -> Option<usize> {
        let asks = |notice: &Notice| notice.source == Source::Alert;
        let stays = self.shown.as_ref().is_some_and(asks);
        self.waiting.iter().position(|notice| may_come(notice, quiet) && !(stays && asks(notice)))
    }

    /// The time of this one is up. It comes back after the others if it still waits for an answer.
    pub fn take_turns(&mut self, quiet: Quiet) -> bool {
        let next = self.next(quiet).and_then(|index| self.waiting.remove(index));
        let before = std::mem::replace(&mut self.shown, next);
        if let Some(before) = before.filter(|before| before.source == Source::Alert)
            && self.shown.is_some()
        {
            self.waiting.push_back(before);
        }
        self.shown.is_some()
    }

    /// Goes on to the next one. Without one, nothing is shown and the answer is false.
    pub fn go_on(&mut self, quiet: Quiet) -> bool {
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

    /// Forgets what is not wanted any more. Returns whether one of them is on the screen.
    pub fn keep_only(&mut self, wanted: impl Fn(&Notice) -> bool) -> bool {
        self.waiting.retain(&wanted);
        self.shown.as_ref().is_some_and(|shown| !wanted(shown))
    }

    /// The service in the notice of this source, if there is one.
    pub fn about(&self, source: Source) -> Option<ServiceKind> {
        let mut all = self.shown.iter().chain(&self.waiting);
        all.find(|notice| notice.source == source).map(|notice| notice.service)
    }

    pub fn clear(&mut self) {
        self.shown = None;
        self.waiting.clear();
    }
}

pub fn may_come(notice: &Notice, quiet: Quiet) -> bool {
    notice.urgent
        || notice.source.breaks_quiet()
        || match quiet {
            Quiet::No => true,
            Quiet::Focus => {
                matches!(notice.source, Source::Message | Source::Alert | Source::Focus)
            }
            Quiet::FullScreen => notice.source == Source::Alert,
            Quiet::Always => false,
        }
}

/// `None` means until it is pressed. That never holds up others.
pub fn stay(source: Source, seconds: u32, others_wait: bool) -> Option<Duration> {
    let most = if source == Source::Alert { RINGS } else { CROWDED };
    let chosen = (seconds > 0).then(|| Duration::from_secs(seconds.into()));
    if others_wait { Some(chosen.map_or(most, |chosen| chosen.min(most))) } else { chosen }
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
        assert!(!queue.go_on(Quiet::No));
        for (source, title) in [(Source::AiFinished, "a"), (Source::BatteryLow, "b")] {
            assert_eq!(queue.add(named(source, title)), Added::Waits);
        }
        assert!(queue.has_next(Quiet::No) && queue.go_on(Quiet::No));
        assert_eq!(shown(&queue), "a");
        assert!(queue.go_on(Quiet::No));
        assert_eq!(shown(&queue), "b");
        assert!(!queue.go_on(Quiet::No));
        assert!(queue.shown().is_none());
    }

    #[test]
    fn a_newer_one_replaces_the_older_one_of_its_source() {
        let mut queue = Queue::default();
        queue.add(named(Source::AiFinished, "first"));
        queue.go_on(Quiet::No);
        assert_eq!(queue.add(named(Source::AiFinished, "second")), Added::Replaced);
        assert_eq!(shown(&queue), "second");
        queue.add(named(Source::BatteryLow, "20%"));
        queue.add(named(Source::Timer, "tea"));
        assert_eq!(queue.add(named(Source::BatteryLow, "10%")), Added::Waits);
        queue.go_on(Quiet::No);
        assert_eq!(shown(&queue), "10%", "it keeps its place");
        queue.go_on(Quiet::No);
        assert_eq!(shown(&queue), "tea");
        assert!(!queue.is_waiting());
    }

    #[test]
    fn an_answer_to_keys_goes_first() {
        let mut queue = Queue::default();
        queue.add(named(Source::BatteryLow, "20%"));
        assert_eq!(queue.interrupt(named(Source::TimerSwitched, "goes")), Added::Waits);
        queue.go_on(Quiet::Always);
        assert_eq!(shown(&queue), "goes");
        assert_eq!(queue.interrupt(named(Source::Microphone, "off")), Added::Replaced);
        assert_eq!(shown(&queue), "off");
        queue.go_on(Quiet::No);
        assert_eq!(shown(&queue), "20%", "the answer before it is not true any more");
        assert_eq!(queue.interrupt(named(Source::Microphone, "on")), Added::Replaced);
        queue.go_on(Quiet::No);
        assert_eq!(shown(&queue), "20%");
        assert!(!queue.go_on(Quiet::No));
    }

    #[test]
    fn quiet_holds_everything_but_the_timer() {
        let mut queue = Queue::default();
        queue.add(named(Source::AiFinished, "a"));
        assert!(!queue.has_next(Quiet::Always) && !queue.go_on(Quiet::Always));
        assert!(queue.is_waiting());
        queue.add(named(Source::Timer, "tea"));
        assert!(queue.go_on(Quiet::Always));
        assert_eq!(shown(&queue), "tea");
        assert!(!queue.has_next(Quiet::Always), "the other one does not hurry the timer");
        assert!(queue.go_on(Quiet::No));
        assert_eq!(shown(&queue), "a");
    }

    #[test]
    fn a_focus_mode_holds_only_what_is_ours() {
        let mut queue = Queue::default();
        queue.add(named(Source::AiFinished, "a"));
        assert!(queue.has_own());
        assert!(!queue.go_on(Quiet::Focus));
        // The system has let this one through.
        queue.add(named(Source::Message, "mother"));
        queue.add(named(Source::Focus, "Work"));
        queue.add(named(Source::Timer, "tea"));
        for title in ["mother", "Work", "tea"] {
            assert!(queue.go_on(Quiet::Focus));
            assert_eq!(shown(&queue), title);
        }
        assert!(!queue.go_on(Quiet::Focus) && queue.is_waiting());
        assert!(queue.go_on(Quiet::No));
        assert_eq!(shown(&queue), "a");
        assert!(!queue.has_own());
    }

    #[test]
    fn one_gesture_sends_a_pile_away() {
        let mut queue = Queue::default();
        for source in ALL {
            queue.add(Notice::new(source));
        }
        queue.go_on(Quiet::No);
        queue.send_away();
        let mut left = Vec::new();
        while queue.go_on(Quiet::No) {
            left.push(queue.shown().unwrap().source);
        }
        assert_eq!(left, [Source::LimitAlmostUsed, Source::BatteryLow]);
    }

    #[test]
    fn a_timer_that_rings_is_never_lost() {
        let mut queue = Queue::default();
        let ringing = || Notice { lasting: true, ..Notice::new(Source::Timer) };
        queue.add(Notice::new(Source::AiFinished));
        queue.go_on(Quiet::No);
        queue.add(ringing());
        queue.send_away();
        assert!(queue.go_on(Quiet::No));
        assert_eq!(queue.shown().unwrap().source, Source::Timer);
        // An example comes in between.
        queue.add(Notice::new(Source::BatteryLow));
        queue.force(Notice::new(Source::App));
        assert_eq!(queue.shown().unwrap().source, Source::App);
        assert!(queue.go_on(Quiet::No));
        assert_eq!(queue.shown().unwrap().source, Source::Timer);
        assert!(!queue.keep_only(|notice| notice.lasting));
        assert!(!queue.is_waiting(), "the battery is switched off");
        // Its own cross ends it.
        queue.send_away();
        assert!(!queue.go_on(Quiet::No));
    }

    #[test]
    fn what_is_switched_off_leaves_the_queue() {
        let mut queue = Queue::default();
        for source in [Source::AiFinished, Source::BatteryLow, Source::LimitReset] {
            queue.add(Notice::new(source));
        }
        queue.go_on(Quiet::No);
        assert!(!queue.keep_only(|notice| notice.source != Source::BatteryLow));
        assert!(
            queue.keep_only(|notice| notice.source != Source::AiFinished),
            "the banner has to go"
        );
        queue.go_on(Quiet::No);
        assert_eq!(queue.shown().unwrap().source, Source::LimitReset);
        assert!(!queue.is_waiting());
    }

    fn written(key: &str, title: &str) -> Notice {
        Notice { key: key.into(), ..named(Source::Message, title) }
    }

    #[test]
    fn every_conversation_has_a_place_of_its_own() {
        let mut queue = Queue::default();
        queue.add(written("Anna", "a1"));
        queue.go_on(Quiet::No);
        queue.add(written("Ben", "b1"));
        assert_eq!(queue.add(written("Anna", "a2")), Added::Replaced);
        assert_eq!(shown(&queue), "a2");
        for key in ["c", "d", "e", "f"] {
            queue.add(written(key, key));
        }
        let mut left = Vec::new();
        while queue.go_on(Quiet::No) {
            left.push(shown(&queue).to_owned());
        }
        assert_eq!(left, ["c", "d", "e", "f"], "the oldest is only in the list");
    }

    #[test]
    fn a_call_waits_for_its_answer_and_lets_others_through() {
        let mut queue = Queue::default();
        let call = |key: &str| Notice { key: key.into(), ..named(Source::Alert, key) };
        queue.add(named(Source::AiFinished, "done"));
        queue.go_on(Quiet::No);
        assert_eq!(queue.interrupt(call("one")), Added::Replaced);
        assert_eq!(queue.interrupt(call("two")), Added::Replaced);
        assert_eq!(shown(&queue), "two");
        assert!(queue.has_next(Quiet::No) && queue.take_turns(Quiet::No));
        assert_eq!(shown(&queue), "done");
        assert!(queue.take_turns(Quiet::No));
        assert_eq!(shown(&queue), "one");
        assert!(!queue.has_next(Quiet::No), "two calls do not take turns for ever");
        assert!(queue.go_on(Quiet::No), "the first one is answered");
        assert_eq!(shown(&queue), "two");
        assert!(!queue.go_on(Quiet::No));

        queue.add(call("three"));
        queue.add(written("Anna", "a"));
        assert!(!queue.has_next(Quiet::Always));
        assert!(queue.go_on(Quiet::FullScreen));
        assert_eq!(shown(&queue), "three");
        assert!(!queue.has_next(Quiet::FullScreen));
        queue.add(Notice { urgent: true, ..written("Ben", "b") });
        assert!(queue.has_next(Quiet::Always));
        queue.send_away();
        assert!(!queue.is_waiting());
    }

    #[test]
    fn nobody_waits_long_for_a_banner_that_stays() {
        let of = |seconds, crowded| stay(Source::Message, seconds, crowded);
        assert_eq!(of(5, false), Some(Duration::from_secs(5)));
        assert_eq!(of(10, true), Some(CROWDED));
        assert_eq!(of(0, false), None);
        assert_eq!(of(0, true), Some(CROWDED));
        assert_eq!(stay(Source::Alert, 0, false), None);
        assert_eq!(stay(Source::Alert, 0, true), Some(RINGS));
    }
}
