//! Reports what the user copies, after the privacy filter.
//!
//! | System | How a change is noticed | Cost while nothing changes |
//! |---|---|---|
//! | Windows | clipboard format listener | a sleeping thread |
//! | Linux | an event of X11 or of the compositor | a sleeping thread |
//! | macOS | change counter, about once a second, because there is no event | one counter read |
//!
//! Contents are read only after a change, and only if no app marked them as private. What was on
//! the clipboard before the start is not reported.

use crate::{Board, Content, Result, SourceApp, platform, privacy::ExcludedApps};
use nimb_core::support::Support;
use std::sync::{Mutex, MutexGuard, PoisonError};

#[derive(Debug, Clone)]
pub struct Options {
    pub board: Board,
    /// Copies made in these apps are ignored, as far as the source is known: the app in front on
    /// macOS, the owner of the clipboard on Windows and X11. Wayland does not tell it.
    pub excluded: ExcludedApps,
    /// Linux only: the application that an executable file belongs to. Without it a source has the
    /// name of the file.
    pub app_of: Option<fn(&str) -> Option<String>>,
    /// Copied pictures as well. Copied files that are pictures are files.
    pub pictures: bool,
    /// Copied files as well. Otherwise nothing is left of them, not even their names.
    pub files: bool,
    /// Larger contents are ignored.
    pub max_bytes: u64,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            board: Board::System,
            excluded: ExcludedApps::default(),
            app_of: None,
            pictures: true,
            files: true,
            max_bytes: crate::history::Limits::default().max_entry_bytes,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    Copied {
        content: Content,
        source: Option<SourceApp>,
    },
    /// The user copied something, but macOS would ask for permission on every read or has denied
    /// it. Nothing was read. Sent once, until access works again. Explain where to allow it:
    /// System Settings, Privacy & Security, Paste from Other Apps.
    AccessNeeded,
}

/// Watches from [`Watcher::start`] until it is dropped. To change the options, start a new one.
pub struct Watcher {
    _platform: platform::Watcher,
}

impl Watcher {
    /// Calls `on_event` on a background thread for every new content.
    ///
    /// On macOS this must be called on the main thread, and the main run loop must be running,
    /// as it is in any app with a window. After the watcher is dropped, `on_event` is not called
    /// again. Do not drop the watcher from inside `on_event`: it would wait for itself.
    pub fn start(options: Options, on_event: impl FnMut(Event) + Send + 'static) -> Result<Self> {
        Ok(Self { _platform: platform::Watcher::start(options, Sink::new(on_event))? })
    }
}

/// Whether the system lets this app read the clipboard in the background.
pub fn support() -> Support {
    platform::support()
}

/// Whether the system tells which app has copied something. Without that nobody can be left out.
pub fn knows_source() -> bool {
    !cfg!(target_os = "linux") || std::env::var_os("WAYLAND_DISPLAY").is_none_or(|it| it.is_empty())
}

/// What the user has allowed in the system settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Access {
    /// Also on systems that have no such permission.
    Allowed,
    /// The first read will make the system ask.
    NotAsked,
    /// Every read would ask, or reading is forbidden. The watcher reads nothing.
    Blocked,
}

/// On macOS this must be called on the main thread.
pub fn access() -> Access {
    platform::access()
}

/// Makes the system ask the user, unless it has asked before. Only after that is the app listed
/// in the system settings.
///
/// Reads the clipboard once and forgets the contents. Waits for the answer, so call it only
/// when the user has just asked for it. On macOS this must be the main thread.
pub fn request_access() {
    if access() == Access::NotAsked {
        platform::request_access();
    }
}

type Callback = Box<dyn FnMut(Event) + Send>;

/// The callback, until the watcher is dropped.
pub(crate) struct Sink(Mutex<Option<Callback>>);

impl Sink {
    fn new(callback: impl FnMut(Event) + Send + 'static) -> Self {
        Self(Mutex::new(Some(Box::new(callback))))
    }

    pub fn send(&self, event: Event) {
        if let Some(callback) = self.lock().as_mut() {
            callback(event);
        }
    }

    /// Waits for a running call and prevents further ones.
    pub fn close(&self) {
        *self.lock() = None;
    }

    pub fn is_closed(&self) -> bool {
        self.lock().is_none()
    }

    fn lock(&self) -> MutexGuard<'_, Option<Callback>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Keeps formatting only while it is small. Some apps attach megabytes of it to a few words.
#[cfg(any(target_os = "macos", target_os = "linux", windows))]
pub(crate) fn text_content(plain: String, rich: impl IntoIterator<Item = crate::Rich>) -> Content {
    const MAX_RICH_BYTES: usize = 1024 * 1024;
    let is_useful = |rich: &crate::Rich| (1..=MAX_RICH_BYTES).contains(&rich.data.len());
    Content::Text(crate::Text { plain, rich: rich.into_iter().filter(is_useful).collect() })
}

/// Decides when a polled clipboard is ready to be read.
#[cfg(any(target_os = "macos", test))]
pub(crate) mod tracker {
    use crate::SourceApp;
    use std::time::{Duration, Instant};

    /// Apps write in several steps, and the note that the contents are private can come last. So
    /// a change is read only after it has been left alone for this long.
    pub const SETTLE: Duration = Duration::from_millis(100);
    /// An app that cleared the clipboard may still be preparing the contents.
    const EMPTY_RETRY: Duration = Duration::from_millis(400);
    const EMPTY_TRIES: u8 = 3;

    pub struct Tracker {
        seen: isize,
        pending: Option<Pending>,
    }

    struct Pending {
        count: isize,
        source: Option<SourceApp>,
        since: Instant,
        empty_tries: u8,
    }

    #[derive(Debug, PartialEq, Eq)]
    pub enum Next {
        Nothing,
        /// Call [`Tracker::settle`] after this time.
        Wait(Duration),
        /// Read now, then report with [`Tracker::finish`].
        Read(Option<SourceApp>),
    }

    impl Tracker {
        /// `count` is the state that counts as already known.
        pub fn new(count: isize) -> Self {
            Self { seen: count, pending: None }
        }

        /// The regular check. `source` is the app that was in front since the last check.
        pub fn check(&mut self, count: isize, source: &Option<SourceApp>, now: Instant) -> Next {
            if let Some(pending) = &mut self.pending {
                // `settle` is already scheduled. Only remember who made the latest change.
                if pending.count != count {
                    *pending = Pending::new(count, source, now);
                }
                return Next::Nothing;
            }
            if count == self.seen {
                return Next::Nothing;
            }
            self.pending = Some(Pending::new(count, source, now));
            Next::Wait(SETTLE)
        }

        pub fn settle(&mut self, count: isize, source: &Option<SourceApp>, now: Instant) -> Next {
            let Some(pending) = &mut self.pending else { return Next::Nothing };
            if pending.count != count {
                *pending = Pending::new(count, source, now);
                return Next::Wait(SETTLE);
            }
            let left = SETTLE.saturating_sub(now.saturating_duration_since(pending.since));
            if left.is_zero() { Next::Read(pending.source.clone()) } else { Next::Wait(left) }
        }

        /// `count` is the counter after reading. Returns whether what was read may be used: a
        /// change during the read could have mixed new contents with an old privacy check.
        pub fn finish(
            &mut self,
            count: isize,
            source: &Option<SourceApp>,
            was_empty: bool,
            now: Instant,
        ) -> (bool, Next) {
            let Some(pending) = &mut self.pending else { return (false, Next::Nothing) };
            if pending.count != count {
                *pending = Pending::new(count, source, now);
                return (false, Next::Wait(SETTLE));
            }
            if was_empty {
                pending.empty_tries += 1;
                if pending.empty_tries < EMPTY_TRIES {
                    return (false, Next::Wait(EMPTY_RETRY));
                }
            }
            self.seen = count;
            self.pending = None;
            (!was_empty, Next::Nothing)
        }
    }

    impl Pending {
        fn new(count: isize, source: &Option<SourceApp>, now: Instant) -> Self {
            Self { count, source: source.clone(), since: now, empty_tries: 0 }
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        fn app(id: &str) -> Option<SourceApp> {
            Some(SourceApp { id: id.into() })
        }

        #[test]
        fn contents_from_before_the_start_are_ignored() {
            let now = Instant::now();
            let mut tracker = Tracker::new(5);
            assert_eq!(tracker.check(5, &None, now), Next::Nothing);
            assert_eq!(tracker.settle(5, &None, now), Next::Nothing);
        }

        #[test]
        fn change_is_read_once_after_it_settles() {
            let start = Instant::now();
            let mut tracker = Tracker::new(5);
            assert_eq!(tracker.check(6, &app("a"), start), Next::Wait(SETTLE));
            // The user has moved on to another app by now. The source stays.
            let later = start + SETTLE;
            assert_eq!(tracker.check(6, &app("b"), later), Next::Nothing);
            assert_eq!(tracker.settle(6, &app("b"), later), Next::Read(app("a")));
            assert_eq!(tracker.finish(6, &app("b"), false, later), (true, Next::Nothing));
            assert_eq!(tracker.check(6, &app("b"), later), Next::Nothing);
        }

        #[test]
        fn another_change_starts_the_wait_again() {
            let start = Instant::now();
            let mut tracker = Tracker::new(0);
            tracker.check(1, &app("a"), start);
            let later = start + SETTLE;
            assert_eq!(tracker.settle(2, &app("b"), later), Next::Wait(SETTLE));

            // Noticed by the regular check in between: the rest of the wait is made up for.
            let soon = later + SETTLE / 2;
            assert_eq!(tracker.check(3, &app("c"), soon), Next::Nothing);
            assert_eq!(tracker.settle(3, &app("d"), later + SETTLE), Next::Wait(SETTLE / 2));
            assert_eq!(tracker.settle(3, &app("d"), soon + SETTLE), Next::Read(app("c")));
        }

        #[test]
        fn change_during_the_read_discards_it() {
            let start = Instant::now();
            let mut tracker = Tracker::new(0);
            tracker.check(1, &app("a"), start);
            let later = start + SETTLE;
            assert_eq!(tracker.settle(1, &None, later), Next::Read(app("a")));
            assert_eq!(tracker.finish(2, &app("b"), false, later), (false, Next::Wait(SETTLE)));
            assert_eq!(tracker.settle(2, &None, later + SETTLE), Next::Read(app("b")));
        }

        #[test]
        fn cleared_clipboard_gets_a_few_more_chances() {
            let now = Instant::now();
            let mut tracker = Tracker::new(0);
            tracker.check(1, &None, now);
            for _ in 1..EMPTY_TRIES {
                assert_eq!(tracker.finish(1, &None, true, now), (false, Next::Wait(EMPTY_RETRY)));
            }
            assert_eq!(tracker.finish(1, &None, true, now), (false, Next::Nothing));
            assert_eq!(tracker.check(1, &None, now), Next::Nothing);
            assert_eq!(tracker.check(2, &None, now), Next::Wait(SETTLE));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    #[test]
    fn handles_can_move_to_the_background_thread() {
        fn assert_send<T: Send>() {}
        assert_send::<Watcher>();
        assert_send::<crate::history::HistoryStore>();
        assert_send::<crate::notes::NoteStore>();
        assert_send::<crate::shelf::Shelf>();
    }

    #[test]
    fn closed_sink_drops_events_and_the_callback() {
        let (sender, receiver) = mpsc::channel();
        let sink = Sink::new(move |event| sender.send(event).unwrap());
        sink.send(Event::AccessNeeded);
        assert!(!sink.is_closed());
        sink.close();
        sink.send(Event::AccessNeeded);
        assert!(sink.is_closed());
        assert_eq!(receiver.iter().count(), 1);
    }
}
