//! The clipboard history page and the watcher behind it.
//!
//! While the module is off, the store is closed and nothing looks at the clipboard.

use std::{
    any::Any,
    cell::{Cell, OnceCell, RefCell},
    collections::HashMap,
    path::PathBuf,
    rc::Rc,
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, SystemTime},
};

use nimb_clipboard::{
    Board, Content, Kind, SourceApp,
    history::{Clear, HistoryStore, Limits, Query, Ready, Summary},
    paste,
    privacy::{ExcludedApps, normalize},
    shelf::Item,
    watcher::{self, Access, Event, Options, Watcher},
};
use nimb_core::{link, settings::Clipboard};
use nimb_ui::{Clip, Clips as Page, ItemKind, Panel};
use slint::{ComponentHandle, Image, Model, ModelNotify, ModelRc, ModelTracker, Timer, TimerMode};

use crate::{
    modules::{report, tell},
    pause::Pause,
    work_options::app_of,
};

/// Pictures are shown at 36 points, on displays with up to 2 pixels per point.
const PICTURE_SIDE: u32 = 72;
/// More does not fit into one line of the widest panel.
const TITLE_CHARS: usize = 160;
const COPIED_FOR: Duration = Duration::from_millis(1200);
const DAY: u64 = 24 * 60 * 60;

type Store = Arc<Mutex<HistoryStore>>;

pub struct Clips {
    panel: slint::Weak<Panel>,
    folder: Option<PathBuf>,
    board: Board,
    enabled: Cell<bool>,
    /// The rules that were applied last.
    rules: RefCell<Option<Clipboard>>,
    running: RefCell<Option<Running>>,
    list: RefCell<Rc<List>>,
    shown: Cell<bool>,
    /// The number of entries, until something changes.
    counted: Cell<Option<usize>>,
    /// And how many of them came from each application, while somebody wants to know it.
    sources: RefCell<Option<HashMap<String, usize>>>,
    copied: Timer,
    /// Pictures that come now belong to nobody's history.
    foreign: Arc<AtomicBool>,
    /// Nothing new is stored while it lasts.
    pause: Rc<Pause>,
}

struct Running {
    store: Store,
    /// Missing during a pause and on systems without a clipboard implementation.
    _watcher: Option<Watcher>,
}

impl Clips {
    pub fn new(panel: &Panel, folder: Option<PathBuf>, board: Board, pause: Rc<Pause>) -> Rc<Self> {
        let this = Rc::new(Self {
            panel: panel.as_weak(),
            folder,
            board,
            enabled: Cell::new(false),
            rules: RefCell::default(),
            running: RefCell::default(),
            list: RefCell::default(),
            shown: Cell::new(false),
            counted: Cell::new(None),
            sources: RefCell::default(),
            copied: Timer::default(),
            foreign: Arc::default(),
            pause,
        });
        let weak = Rc::downgrade(&this);
        this.pause.on_change(move || {
            if let Some(this) = weak.upgrade() {
                this.follow_pause();
            }
        });
        let page = panel.global::<Page>();
        let weak = Rc::downgrade(&this);
        page.on_search(move |_| {
            if let Some(this) = weak.upgrade() {
                this.refresh();
            }
        });
        let weak = Rc::downgrade(&this);
        page.on_outdated(move || {
            if let Some(this) = weak.upgrade() {
                this.refresh();
            }
        });
        let weak = Rc::downgrade(&this);
        page.on_pin(move |index, pinned| {
            if let Some(this) = weak.upgrade() {
                this.change(index, "pin the entry", |store, entry| {
                    store.set_pinned(entry.id, pinned)
                });
            }
        });
        let weak = Rc::downgrade(&this);
        page.on_remove(move |index| {
            if let Some(this) = weak.upgrade() {
                this.change(index, "delete the entry", |store, entry| store.delete(entry.id));
            }
        });
        this
    }

    /// Opens or closes the store and the watcher.
    pub fn apply(&self, enabled: bool, rules: &Clipboard) {
        let changed = self.rules.borrow().as_ref() != Some(rules);
        if changed {
            self.rules.replace(Some(rules.clone()));
        }
        if enabled != self.running.borrow().is_some() || (enabled && changed) {
            // The old watcher stops first, or both would store the same copy.
            self.running.take();
            self.running.replace(if enabled { self.start() } else { None });
            self.refresh();
        }
        if !enabled
            && changed
            && let Some(folder) = &self.folder
        {
            // Entries get no older than promised, also when the module stays off. Looked at once
            // after every start, which needs no timer.
            report("shorten the clipboard history", HistoryStore::trim(folder, limits(rules)));
            self.counted.take();
            self.sources.take();
        }
        if !enabled {
            // Without a history there is nothing to pause.
            self.pause.forget();
        }
        self.enabled.set(enabled);
        if let Some(panel) = self.panel.upgrade() {
            panel.global::<Page>().set_enabled(enabled);
        }
    }

    fn start(&self) -> Option<Running> {
        let folder = self.folder.as_deref()?;
        let rules = self.rules.borrow().clone().unwrap_or_default();
        let store =
            report("open the clipboard history", HistoryStore::open(folder, limits(&rules)))?;
        let store = Arc::new(Mutex::new(store));
        let options = Options {
            board: self.board.clone(),
            excluded: ExcludedApps::new(&rules.excluded_apps),
            app_of: cfg!(target_os = "linux").then_some(app_of),
            pictures: rules.pictures,
            files: rules.files,
            ..Options::default()
        };
        let watcher = (!self.pause.is_quiet()).then(|| self.watch(&store, options));
        Some(Running { store, _watcher: watcher.flatten() })
    }

    /// What lies on the clipboard at this moment is not new, so it stays out.
    fn watch(&self, store: &Store, options: Options) -> Option<Watcher> {
        let watcher = Watcher::start(options, {
            let (store, panel) = (store.clone(), self.panel.clone());
            let foreign = self.foreign.clone();
            // Storing happens here, on the background thread.
            move |event| {
                if let Event::Copied { content, source } = event
                    && !(foreign.load(Ordering::Relaxed) && content.kind() == Kind::Image)
                {
                    // A small picture of a large one is made first, while the page can be opened.
                    let added = Ready::new(&content)
                        .and_then(|ready| lock(&store).add_ready(ready, source.as_ref()));
                    report("store a copy", added);
                }
                // Fails only when the event loop has ended.
                let _ = panel.upgrade_in_event_loop(move |panel| {
                    panel.global::<Page>().invoke_outdated();
                });
            }
        });
        report("follow the clipboard", watcher)
    }

    /// The history stays open during a pause, but nothing looks at the clipboard.
    fn follow_pause(&self) {
        if self.running.take().is_some() {
            self.running.replace(self.start());
            self.refresh();
        }
    }

    /// The list exists only while it can be seen.
    pub fn set_shown(&self, shown: bool) {
        if self.shown.replace(shown) != shown {
            if let Some(panel) = self.panel.upgrade().filter(|_| !shown) {
                panel.global::<Page>().set_query("".into());
            }
            self.refresh();
        }
    }

    /// The permission may have been given or taken away since the last look.
    pub fn check_access(&self) {
        if let Some(panel) = self.panel.upgrade() {
            panel.global::<Page>().set_access_needed(self.needs_access());
        }
    }

    fn needs_access(&self) -> bool {
        let blocked = || watcher::access() == Access::Blocked;
        self.running.borrow().is_some() && self.board == Board::System && blocked()
    }

    fn refresh(&self) {
        self.counted.take();
        self.sources.take();
        let Some(panel) = self.panel.upgrade() else { return };
        let page = panel.global::<Page>();
        page.set_copied(-1);
        page.set_access_needed(self.needs_access());
        let running = self.running.borrow();
        let list = running.as_ref().filter(|_| self.shown.get()).and_then(|running| {
            let query = Query { text: page.get_query().into(), ..Query::default() };
            let entries = report("list the history", lock(&running.store).list(&query))?;
            Some(List::new(running.store.clone(), entries))
        });
        let list = Rc::new(list.unwrap_or_default());
        self.list.replace(list.clone());
        page.set_items(ModelRc::from(list));
        tell(&panel);
    }

    fn change(
        &self,
        index: i32,
        action: &str,
        change: impl FnOnce(&mut HistoryStore, &Summary) -> nimb_clipboard::Result<()>,
    ) {
        if let Some(running) = &*self.running.borrow()
            && let Some(row) = self.list.borrow().row(index)
        {
            report(action, change(&mut lock(&running.store), &row.entry));
        }
        self.refresh();
    }

    fn load(&self, index: i32) -> Option<Content> {
        let running = self.running.borrow();
        let list = self.list.borrow();
        let content = lock(&running.as_ref()?.store).load(list.row(index)?.entry.id);
        report("read the entry", content)
    }

    /// Puts an entry back on the clipboard. The list keeps its order until it is opened again,
    /// because rows must not move under the pointer.
    pub fn copy(self: &Rc<Self>, index: i32) -> bool {
        let Some(content) = self.load(index) else { return false };
        if report("copy the entry", paste::put(&self.board, &content)).is_none() {
            return false;
        }
        if let Some(running) = &*self.running.borrow()
            && let Some(row) = self.list.borrow().row(index)
        {
            report("move the entry up", lock(&running.store).mark_used(row.entry.id));
        }
        let Some(panel) = self.panel.upgrade() else { return true };
        panel.global::<Page>().set_copied(index);
        tell(&panel);
        let weak = self.panel.clone();
        self.copied.start(TimerMode::SingleShot, COPIED_FOR, move || {
            if let Some(panel) = weak.upgrade() {
                panel.global::<Page>().set_copied(-1);
                tell(&panel);
            }
        });
        true
    }

    /// Puts a text on the clipboard and into the history, because the user has asked for it.
    pub fn copy_text(&self, text: &str) -> bool {
        let content = Content::text(text);
        if report("copy the text", paste::put(&self.board, &content)).is_none() {
            return false;
        }
        self.remember(&content);
        true
    }

    /// What the app itself has copied. The watcher leaves it out.
    fn remember(&self, content: &Content) {
        if let Some(running) = &*self.running.borrow()
            && !self.pause.is_quiet()
        {
            report("store a copy", lock(&running.store).add(content, None));
        }
        self.refresh();
    }

    pub fn board(&self) -> &Board {
        &self.board
    }

    /// Pictures that arrive now are only there to be read, so the history does not take them.
    pub fn skip_pictures(&self, skip: bool) {
        self.foreign.store(skip, Ordering::Relaxed);
    }

    /// `None` if the entry is no picture.
    pub fn picture(&self, index: i32) -> Option<Vec<u8>> {
        match self.load(index)? {
            Content::Image(png) => Some(png),
            Content::Text(_) | Content::Files(_) => None,
        }
    }

    /// The entry in the form the shelf takes. Pictures have none.
    pub fn shelf_items(&self, index: i32) -> Vec<Item> {
        match self.load(index) {
            Some(Content::Text(text)) if is_link(&text.plain) => {
                vec![Item::Link(text.plain.trim().into())]
            }
            Some(Content::Text(text)) => vec![Item::Text(text.plain)],
            Some(Content::Files(paths)) => paths.into_iter().map(Item::File).collect(),
            Some(Content::Image(_)) | None => Vec::new(),
        }
    }

    /// Number of stored entries, also while the module is off.
    pub fn count(&self) -> usize {
        if let Some(counted) = self.counted.get() {
            return counted;
        }
        let count = self.count_now();
        self.counted.set(Some(count));
        count
    }

    fn count_now(&self) -> usize {
        let Some(totals) = self.with_store(|store| store.totals()) else { return 0 };
        // A damaged history has something to delete too.
        report("read the history", totals).map_or(1, |totals| totals.entries)
    }

    /// Nothing if there is no history. It is opened for this moment while the module is off.
    fn with_store<T>(
        &self,
        action: impl FnOnce(&mut HistoryStore) -> nimb_clipboard::Result<T>,
    ) -> Option<nimb_clipboard::Result<T>> {
        if let Some(running) = &*self.running.borrow() {
            return Some(action(&mut lock(&running.store)));
        }
        let folder = self.folder.as_deref().filter(|folder| HistoryStore::exists(folder))?;
        let rules = self.rules.borrow().clone().unwrap_or_default();
        Some(HistoryStore::open(folder, limits(&rules)).and_then(|mut store| action(&mut store)))
    }

    /// Number of stored entries of this application, without the pinned ones.
    pub fn count_from(&self, app: &str) -> usize {
        let mut sources = self.sources.borrow_mut();
        let sources = sources.get_or_insert_with(|| {
            let sources = self.with_store(|store| store.sources());
            sources.and_then(|sources| report("read the history", sources)).unwrap_or_default()
        });
        sources.get(&normalize(app)).copied().unwrap_or_default()
    }

    /// Forgets what came from this application, except for what is pinned.
    pub fn delete_from(&self, app: &str) {
        let app = SourceApp { id: app.to_owned() };
        if let Some(deleted) = self.with_store(|store| store.delete_from(&app)) {
            report("delete the entries", deleted);
        }
        self.refresh();
    }

    pub fn clear(&self) {
        let cleared = match (&*self.running.borrow(), &self.folder) {
            (Some(running), _) => lock(&running.store).clear(Clear::Everything),
            (None, Some(folder)) => HistoryStore::erase(folder),
            (None, None) => Ok(()),
        };
        report("clear the history", cleared);
        // It could not be opened before.
        if self.enabled.get() && self.running.borrow().is_none() {
            self.running.replace(self.start());
        }
        self.refresh();
    }
}

fn limits(rules: &Clipboard) -> Limits {
    let max_age = Duration::from_secs(u64::from(rules.keep_days.max(1)) * DAY);
    let max_entries = rules.max_entries.max(1).try_into().unwrap_or(usize::MAX);
    Limits { max_age, max_entries, ..Limits::default() }
}

fn lock(store: &Store) -> MutexGuard<'_, HistoryStore> {
    store.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Rows are described only when they come into view.
#[derive(Default)]
struct List {
    store: Option<Store>,
    rows: Vec<Row>,
    /// Asking the system for the name of an application takes a while.
    apps: RefCell<HashMap<String, String>>,
    notify: ModelNotify,
}

struct Row {
    entry: Summary,
    picture: OnceCell<Image>,
}

impl List {
    fn new(store: Store, entries: Vec<Summary>) -> Self {
        let rows = entries.into_iter().map(|entry| Row { entry, picture: OnceCell::new() });
        Self { store: Some(store), rows: rows.collect(), ..Self::default() }
    }

    fn row(&self, index: i32) -> Option<&Row> {
        self.rows.get(usize::try_from(index).ok()?)
    }

    fn picture(&self, row: &Row) -> Image {
        let load = || {
            let store = self.store.as_ref().filter(|_| row.entry.kind == Kind::Image)?;
            let encoded = lock(store).thumbnail(row.entry.id).ok()??;
            nimb_shell::thumbnail(&encoded, PICTURE_SIDE).map(Image::from_rgba8_premultiplied)
        };
        row.picture.get_or_init(|| load().unwrap_or_default()).clone()
    }

    fn app_name(&self, id: &str) -> String {
        let mut apps = self.apps.borrow_mut();
        let find =
            || nimb_shell::app_name(id).unwrap_or_else(|| id.trim_end_matches(".exe").to_owned());
        apps.entry(id.to_owned()).or_insert_with(find).clone()
    }
}

impl Model for List {
    type Data = Clip;

    fn row_count(&self) -> usize {
        self.rows.len()
    }

    fn row_data(&self, index: usize) -> Option<Clip> {
        let row = self.rows.get(index)?;
        let entry = &row.entry;
        let (width, height) = entry.dimensions.unwrap_or_default();
        let (age_unit, age) = age(entry.used_at);
        let kind = match entry.kind {
            Kind::Text if is_link(&entry.preview) => ItemKind::Link,
            Kind::Text => ItemKind::Text,
            Kind::Image => ItemKind::Picture,
            Kind::Files => ItemKind::File,
        };
        Some(Clip {
            kind,
            title: match entry.kind {
                Kind::Files => file_names(&entry.preview, entry.items),
                _ => one_line(&entry.preview),
            }
            .into(),
            source: entry
                .source
                .as_ref()
                .map(|app| self.app_name(&app.id))
                .unwrap_or_default()
                .into(),
            picture: self.picture(row),
            width: width.try_into().unwrap_or(i32::MAX),
            height: height.try_into().unwrap_or(i32::MAX),
            age_unit,
            age,
            pinned: entry.pinned,
        })
    }

    fn model_tracker(&self) -> &dyn ModelTracker {
        &self.notify
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// The unit and the number that `Clip` in pages.slint describes.
fn age(time: SystemTime) -> (i32, i32) {
    let minutes = time.elapsed().unwrap_or_default().as_secs() / 60;
    let (unit, number) = match minutes {
        0 => (0, 0),
        1..60 => (1, minutes),
        60..1440 => (2, minutes / 60),
        _ => (3, minutes / 1440),
    };
    (unit, number.try_into().unwrap_or(i32::MAX))
}

/// Text on one line, without the space around it.
pub fn one_line(text: &str) -> String {
    let mut line = String::new();
    for word in text.split_whitespace() {
        if line.chars().count() > TITLE_CHARS {
            break;
        }
        if !line.is_empty() {
            line.push(' ');
        }
        line.push_str(word);
    }
    // One endless word is possible too.
    line.chars().take(TITLE_CHARS).collect()
}

/// The preview holds one name per line and may leave some out.
fn file_names(preview: &str, count: usize) -> String {
    let names: Vec<_> = preview.lines().collect();
    let left = count.saturating_sub(names.len());
    let names = names.join(", ");
    if left > 0 { format!("{names} +{left}") } else { names }
}

pub fn is_link(text: &str) -> bool {
    link::is_web(text.trim())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    #[cfg(target_os = "macos")]
    use nimb_ui::PauseKind;

    use super::*;
    #[cfg(target_os = "macos")]
    use crate::{awake::Session, notices::testing::TestPlatform};

    #[test]
    fn only_single_web_addresses_are_links() {
        assert!(is_link(" https://example.com/a?b=1\n"));
        assert!(!is_link("see https://example.com"));
        assert!(!is_link("https://example.com and more"));
        assert!(!is_link("file:///etc/hosts"));
    }

    #[test]
    fn titles_fit_on_one_line() {
        assert_eq!(one_line("  one\n\ttwo  "), "one two");
        assert_eq!(one_line(&"я".repeat(500)).chars().count(), TITLE_CHARS);
        assert_eq!(file_names("One.txt\nTwo.txt", 5), "One.txt, Two.txt +3");
    }

    #[test]
    fn ages_use_the_largest_unit() {
        let ago = |seconds| age(SystemTime::now() - Duration::from_secs(seconds));
        assert_eq!(ago(5), (0, 0));
        assert_eq!(ago(61), (1, 1));
        assert_eq!(ago(3 * 3600), (2, 3));
        assert_eq!(ago(50 * 3600), (3, 2));
        assert_eq!(age(SystemTime::now() + Duration::from_secs(60)), (0, 0));
    }

    /// With a history of its own, and far away from what the user copies.
    #[cfg(target_os = "macos")]
    fn clips(name: &str) -> (Panel, PathBuf, Rc<Pause>, Rc<Clips>) {
        // Another test on this thread may have done it already.
        let _ = slint::platform::set_platform(Box::new(TestPlatform));
        let panel = Panel::new().unwrap();
        let folder = std::env::temp_dir().join(format!("nimbtray-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let pause = Pause::new(&panel, None, PauseKind::Clipboard, None);
        let board = Board::Private(format!("nimb-{name}"));
        let clips = Clips::new(&panel, Some(folder.clone()), board, pause.clone());
        (panel, folder, pause, clips)
    }

    /// The watcher itself needs the main thread, which a test does not have.
    #[test]
    #[cfg(target_os = "macos")]
    fn nothing_new_is_stored_during_a_pause() {
        let (_panel, folder, pause, clips) = clips("clips-pause");
        let copy = |text: &str| {
            clips.remember(&Content::text(text));
            clips.count()
        };
        clips.apply(true, &Clipboard::default());
        assert_eq!(copy("before"), 1);
        pause.run(Session::new(0, SystemTime::now()));
        assert_eq!(copy("during"), 1, "the history stays open and as it was");
        pause.stop();
        assert_eq!(copy("after"), 2);

        // Without a history nobody would know why there is a pause later.
        pause.run(Session::new(0, SystemTime::now()));
        clips.apply(false, &Clipboard::default());
        assert!(!pause.is_quiet());
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    #[cfg(target_os = "macos")]
    fn entries_of_an_application_can_go_also_while_the_history_is_off() {
        let (_panel, folder, _, clips) = clips("clips-sources");
        let rules = Clipboard::default();
        let fill = || {
            let mut store = HistoryStore::open(&folder, limits(&rules)).unwrap();
            let chat = SourceApp { id: "com.example.Chat".into() };
            store.add(&Content::text("one"), Some(&chat)).unwrap();
            store.add(&Content::text("two"), Some(&chat)).unwrap();
            store.add(&Content::text("three"), None).unwrap();
        };
        assert_eq!(clips.count_from("com.example.Chat"), 0, "there is no history");
        for on in [false, true] {
            clips.apply(false, &rules);
            fill();
            clips.apply(on, &rules);
            clips.refresh();
            assert_eq!(clips.count_from("com.example.chat"), 2, "{on}");
            assert_eq!(clips.count_from("com.example.Mail"), 0);
            clips.delete_from("com.example.Chat");
            assert_eq!((clips.count_from("com.example.Chat"), clips.count()), (0, 1), "{on}");
        }
        std::fs::remove_dir_all(folder).unwrap();
    }
}
