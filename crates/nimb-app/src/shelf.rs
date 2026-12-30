//! The shelf page. It keeps references and never touches the files themselves.

use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    fs,
    path::PathBuf,
    rc::Rc,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    thread,
    time::Duration,
};

use nimb_clipboard::{
    Board, Content,
    paste::{self, Taken},
    shelf::{Item, ItemId, Shelf as Store, ShelfEntry},
};
use nimb_core::{link, settings::Shelf as Rules, stickers};
use nimb_shell::DragItem;
use nimb_ui::{ItemKind, Panel, PasteProblem, Shelf as Page, ShelfItem, ShelfPart};
use slint::{
    Color, ComponentHandle, Image, ModelRc, Rgba8Pixel, SharedPixelBuffer, Timer, TimerMode,
};

use crate::{
    clips::one_line,
    modules::{report, tell},
};

/// Icons are shown at 44 points, on displays with up to 2 pixels per point.
const ICON_SIDE: u32 = 88;
const COPIED_FOR: Duration = Duration::from_millis(1200);
const DAY: Duration = Duration::from_secs(24 * 60 * 60);
const BLINK: Duration = Duration::from_millis(500);
const PROBLEM_FOR: Duration = Duration::from_millis(2500);
/// An application that has just got a picture may still be reading it.
const STILL_READ: Duration = Duration::from_secs(10 * 60);
/// Dark enough for a white letter.
const TONES: [u32; 9] = [
    0x8a_4b2a, 0xd3_3f31, 0x2c_5cb0, 0x2e_7d4f, 0x7a_4bb5, 0xb3_541e, 0x0f_7c8a, 0xa8_3a6c,
    0x5b_6472,
];

/// What the disk says about a file.
#[derive(Clone)]
struct Look {
    missing: bool,
    folder: bool,
    icon: Option<SharedPixelBuffer<Rgba8Pixel>>,
}

type Looks = Arc<Mutex<HashMap<PathBuf, Look>>>;

pub struct Shelf {
    panel: slint::Weak<Panel>,
    folder: Option<PathBuf>,
    board: Board,
    store: RefCell<Option<Store>>,
    rules: Cell<Rules>,
    /// The text of a picture can be copied.
    reads: Cell<bool>,
    /// What the user is dragging to another application.
    dragged: Cell<Option<ItemId>>,
    looks: Looks,
    shown: Cell<bool>,
    /// What the page shows, in this order.
    visible: RefCell<Vec<ItemId>>,
    /// The last one that was added.
    newest: Cell<Option<ItemId>>,
    copied: Timer,
    blink: Timer,
    problem: Timer,
}

impl Shelf {
    pub fn new(panel: &Panel, folder: Option<PathBuf>, board: Board) -> Rc<Self> {
        let this = Rc::new(Self {
            panel: panel.as_weak(),
            folder,
            board,
            store: RefCell::default(),
            rules: Cell::default(),
            reads: Cell::default(),
            dragged: Cell::default(),
            looks: Looks::default(),
            shown: Cell::new(false),
            visible: RefCell::default(),
            newest: Cell::default(),
            copied: Timer::default(),
            blink: Timer::default(),
            problem: Timer::default(),
        });
        let page = panel.global::<Page>();
        let on = |action: fn(&Rc<Self>, i32)| {
            let weak = Rc::downgrade(&this);
            move |index| {
                if let Some(this) = weak.upgrade() {
                    action(&this, index);
                }
            }
        };
        page.on_open(on(|this, index| this.open(index)));
        page.on_drag(on(|this, index| this.drag(index)));
        page.on_remove(on(|this, index| {
            if let Some(id) = this.id(index) {
                this.change("take the item off the shelf", |store| store.discard(id));
            }
        }));
        page.set_pastes(nimb_clipboard::watcher::support().is_available());
        if nimb_shell::HAS_SHORTCUTS {
            page.set_paste_keys(if cfg!(target_os = "macos") { "⌘V" } else { "Ctrl+V" }.into());
        }
        let weak = Rc::downgrade(&this);
        page.on_paste(move || {
            if let Some(this) = weak.upgrade() {
                this.paste();
            }
        });
        let weak = Rc::downgrade(&this);
        page.on_put(move |text| {
            if let Some(this) = weak.upgrade() {
                this.put(&text);
            }
        });
        let weak = Rc::downgrade(&this);
        page.on_rename(move |index, name| {
            if let Some(this) = weak.upgrade()
                && let Some(id) = this.id(index)
            {
                this.change("rename the item", |store| store.rename(id, &name));
            }
        });
        let weak = Rc::downgrade(&this);
        page.on_pick(move |part| {
            if let Some(this) = weak.upgrade()
                && let Some(panel) = this.panel.upgrade()
            {
                panel.global::<Page>().set_part(part);
                this.show();
            }
        });
        let weak = Rc::downgrade(&this);
        page.on_clear(move || {
            if let Some(this) = weak.upgrade() {
                this.clear();
            }
        });
        let weak = Rc::downgrade(&this);
        page.on_looked_up(move || {
            if let Some(this) = weak.upgrade() {
                this.show();
            }
        });
        this
    }

    pub fn apply(&self, enabled: bool, rules: &Rules) {
        let opened = enabled != self.store.borrow().is_some();
        if opened {
            let folder = self.folder.as_deref().filter(|_| enabled);
            let store =
                folder.and_then(|folder| report("open the shelf", Store::open_anew(folder)));
            self.store.replace(store);
        }
        // The page can be on the screen before the shelf is open.
        if self.rules.replace(*rules).keep_days != rules.keep_days || opened {
            self.forget();
            self.refresh();
        }
        if let Some(panel) = self.panel.upgrade() {
            let page = panel.global::<Page>();
            page.set_enabled(enabled);
            page.set_ask_first(rules.ask_before_clearing);
        }
    }

    /// Looked at when somebody opens the shelf or changes something, which needs no timer.
    fn forget(&self) {
        let days = self.rules.get().keep_days;
        if let Some(store) = &mut *self.store.borrow_mut() {
            if days > 0 {
                report("take old items off the shelf", store.forget(DAY.saturating_mul(days)));
            }
            report("clean the folder of the shelf", store.sweep(STILL_READ));
        }
    }

    pub fn count(&self) -> usize {
        self.store.borrow().as_ref().map_or(0, |store| store.entries().len())
    }

    pub fn clear(&self) {
        self.change("clear the shelf", Store::clear);
    }

    pub fn set_shown(&self, shown: bool) {
        if self.shown.replace(shown) != shown {
            if shown {
                self.forget();
            }
            // Files may move while nobody looks, so everything is asked again next time.
            lock(&self.looks).clear();
            self.refresh();
        }
    }

    /// Returns whether everything is there now. The page tells about the rest.
    pub fn add(&self, items: impl IntoIterator<Item = Item>) -> bool {
        self.add_named(items.into_iter().map(|item| (item, None)))
    }

    pub fn add_named(&self, items: impl IntoIterator<Item = (Item, Option<String>)>) -> bool {
        let mut again = None;
        let done = self.change("put the item on the shelf", |store| {
            let before = store.entries().len();
            // One that does not fit must not keep the others away.
            let mut added = Vec::new();
            for (item, name) in items {
                let known = store.entries().len();
                let id = store.add(item);
                // A name that the user has given stays.
                if let (Ok(id), Some(name)) = (&id, name)
                    && store.entries().len() > known
                {
                    store.rename(*id, &name)?;
                }
                added.push(id);
            }
            if store.entries().len() == before {
                again = added.iter().find_map(|added| added.as_ref().ok().copied());
            }
            added.into_iter().try_for_each(|added| added.map(|_| ()))
        });
        if let Some(id) = again {
            self.show_again(id);
        }
        if !done {
            self.tell_problem(PasteProblem::Refused);
        }
        done
    }

    /// What is typed becomes the address of a page, if it looks like one.
    fn put(&self, text: &str) {
        let Some(panel) = self.panel.upgrade() else { return };
        let item = link::typed(text).map_or_else(|| Item::Text(text.trim().into()), Item::Link);
        // What the shelf does not take stays in the field.
        if text.trim().is_empty() || self.add([item]) {
            panel.global::<Page>().set_typed("".into());
        }
    }

    /// Puts on the shelf whatever is on the clipboard.
    pub fn paste(&self) {
        let Some(panel) = self.panel.upgrade() else { return };
        let page = panel.global::<Page>();
        page.set_problem(PasteProblem::None);
        let insert = || page.set_insertions(page.get_insertions().wrapping_add(1));
        if page.get_naming() {
            return insert();
        }
        match report("read the clipboard", paste::take(&self.board)) {
            Some(Taken::Content(Content::Text(_))) if !page.get_typed().is_empty() => insert(),
            Some(Taken::Content(Content::Text(text))) if text.plain.trim().is_empty() => {
                self.tell_problem(PasteProblem::Empty);
            }
            Some(Taken::Content(Content::Text(text))) => _ = self.add(from_text(&text.plain)),
            Some(Taken::Content(Content::Files(paths))) => {
                self.add(paths.into_iter().map(Item::File));
            }
            Some(Taken::Content(Content::Image(png))) => {
                let name = page.get_picture_name();
                let done = self.change("put the picture on the shelf", |store| {
                    store.add_picture(&png, &name).map(|_| ())
                });
                if !done {
                    self.tell_problem(PasteProblem::Refused);
                }
            }
            Some(Taken::Nothing) => self.tell_problem(PasteProblem::Empty),
            Some(Taken::Refused) | None => self.tell_problem(PasteProblem::Refused),
            Some(Taken::Denied) => self.tell_problem(PasteProblem::Denied),
        }
    }

    fn tell_problem(&self, problem: PasteProblem) {
        let Some(panel) = self.panel.upgrade() else { return };
        panel.global::<Page>().set_problem(problem);
        let weak = self.panel.clone();
        // The button for the permission stays, because it is still needed.
        if problem == PasteProblem::Denied {
            return self.problem.stop();
        }
        self.problem.start(TimerMode::SingleShot, PROBLEM_FOR, move || {
            if let Some(panel) = weak.upgrade() {
                panel.global::<Page>().set_problem(PasteProblem::None);
            }
        });
    }

    /// Nothing is there twice, so the first one tells where it is.
    fn show_again(&self, id: ItemId) {
        let Some(panel) = self.panel.upgrade() else { return };
        let page = panel.global::<Page>();
        let find = || self.visible.borrow().iter().position(|visible| *visible == id);
        if find().is_none() {
            page.set_part(ShelfPart::All);
            self.show();
        }
        page.set_blinking(find().and_then(|at| at.try_into().ok()).unwrap_or(-1));
        let weak = self.panel.clone();
        self.blink.start(TimerMode::SingleShot, BLINK, move || {
            if let Some(panel) = weak.upgrade() {
                panel.global::<Page>().set_blinking(-1);
            }
        });
    }

    /// Returns whether it is done and saved.
    fn change(
        &self,
        action: &str,
        change: impl FnOnce(&mut Store) -> nimb_clipboard::Result<()>,
    ) -> bool {
        let done = self.store.borrow_mut().as_mut().and_then(|store| report(action, change(store)));
        self.refresh();
        if let Some(panel) = self.panel.upgrade() {
            tell(&panel);
        }
        done.is_some()
    }

    fn refresh(&self) {
        self.show();
        if self.shown.get() {
            self.look_up();
        }
    }

    fn show(&self) {
        let Some(panel) = self.panel.upgrade() else { return };
        let page = panel.global::<Page>();
        let store = self.store.borrow();
        let entries = store.as_ref().filter(|_| self.shown.get()).map_or(&[][..], Store::entries);
        let first = entries.first().map(part);
        page.set_mixed(entries.iter().any(|entry| Some(part(entry)) != first));
        // The last one of its kind is gone, or a new one belongs to another part.
        let mut wanted = page.get_part();
        let fits = |entry: &&ShelfEntry| wanted == ShelfPart::All || wanted == part(entry);
        let mut visible: Vec<_> = entries.iter().filter(fits).collect();
        let newest = entries.iter().map(|entry| entry.id).max();
        let grown = newest > self.newest.replace(newest);
        let hidden = grown && !visible.iter().any(|entry| Some(entry.id) == newest);
        if visible.is_empty() || !page.get_mixed() || hidden {
            wanted = ShelfPart::All;
            visible = entries.iter().collect();
        }
        page.set_part(wanted);
        let looks = lock(&self.looks);
        let reads = self.reads.get();
        let items: Vec<_> = visible.iter().map(|entry| describe(entry, &looks, reads)).collect();
        self.visible.replace(visible.iter().map(|entry| entry.id).collect());
        page.set_items(ModelRc::from(items.as_slice()));
    }

    fn id(&self, index: i32) -> Option<ItemId> {
        self.visible.borrow().get(usize::try_from(index).ok()?).copied()
    }

    /// Asks the disk on a short-lived thread, because a disconnected drive can take seconds.
    fn look_up(&self) {
        let store = self.store.borrow();
        let entries = store.as_ref().map_or(&[][..], Store::entries);
        let known = lock(&self.looks);
        let new: Vec<_> = entries
            .iter()
            .filter(|entry| matches!(&entry.item, Item::File(path) if !known.contains_key(path)))
            .map(|entry| {
                // Looking into files of the user could need a permission.
                let own = |store: &Store| matches!(&entry.item, Item::File(it) if store.is_own(it));
                (entry.clone(), store.as_ref().is_some_and(own))
            })
            .collect();
        drop(known);
        if new.is_empty() {
            return;
        }
        let (looks, panel) = (self.looks.clone(), self.panel.clone());
        thread::spawn(move || {
            for (entry, own) in new {
                let missing = entry.is_missing();
                let Item::File(path) = entry.item else { continue };
                let picture = || nimb_shell::thumbnail(&fs::read(&path).ok()?, ICON_SIDE);
                let icon = own.then(picture).flatten();
                let icon = icon.or_else(|| nimb_shell::file_icon(&path, ICON_SIDE));
                let look = Look { missing, folder: path.is_dir(), icon };
                lock(&looks).insert(path, look);
            }
            // Fails only when the event loop has ended.
            let _ = panel.upgrade_in_event_loop(|panel| {
                panel.global::<Page>().invoke_looked_up();
            });
        });
    }

    fn item(&self, index: i32) -> Option<Item> {
        let store = self.store.borrow();
        let id = self.id(index)?;
        let entry = store.as_ref()?.entries().iter().find(|entry| entry.id == id)?;
        Some(entry.item.clone())
    }

    pub fn set_reads(&self, reads: bool) {
        if self.reads.replace(reads) != reads {
            self.show();
        }
    }

    pub fn file(&self, index: i32) -> Option<PathBuf> {
        match self.item(index)? {
            Item::File(path) => Some(path),
            Item::Link(_) | Item::Text(_) => None,
        }
    }

    fn open(&self, index: i32) {
        let opened = match self.item(index) {
            Some(Item::File(path)) => nimb_shell::open_file(&path),
            Some(Item::Link(link)) if self.rules.get().copy_links => {
                self.copy(index, &Content::text(link));
                true
            }
            Some(Item::Link(link)) => nimb_shell::open_link(&link),
            Some(Item::Text(text)) => {
                self.copy(index, &Content::text(text));
                true
            }
            None => true,
        };
        if !opened {
            nimb_core::log_error!("cannot open an item from the shelf");
        }
    }

    fn copy(&self, index: i32, content: &Content) {
        let Some(panel) = self.panel.upgrade() else { return };
        if report("copy the text", paste::put(&self.board, content)).is_none() {
            return;
        }
        panel.global::<Page>().set_copied(index);
        let weak = self.panel.clone();
        self.copied.start(TimerMode::SingleShot, COPIED_FOR, move || {
            if let Some(panel) = weak.upgrade() {
                panel.global::<Page>().set_copied(-1);
            }
        });
    }

    fn drag(&self, index: i32) {
        let Some(item) = self.item(index) else { return };
        self.dragged.set(self.id(index));
        if let Some(panel) = self.panel.upgrade() {
            let item = match item {
                Item::File(path) => DragItem::File(path),
                Item::Link(link) => DragItem::Link(link, None),
                Item::Text(text) => DragItem::Text(text),
            };
            nimb_shell::start_drag(panel.window(), &item);
        }
    }

    /// The user has let go of an item, somewhere that took it or not.
    pub fn dragged_out(&self, taken: bool) {
        if let Some(id) = self.dragged.take()
            && taken
            && self.rules.get().remove_dragged
        {
            self.change("take the item off the shelf", |store| {
                report("keep the picture for a while", store.hand_over(id));
                store.remove(id)
            });
        }
    }
}

fn describe(entry: &ShelfEntry, looks: &HashMap<PathBuf, Look>, reads: bool) -> ShelfItem {
    let (kind, title) = match &entry.item {
        Item::File(path) => {
            let name = path.file_name().unwrap_or(path.as_os_str()).to_string_lossy().into_owned();
            let look = looks.get(path);
            let icon = look.and_then(|look| look.icon.clone());
            return ShelfItem {
                kind: match look {
                    Some(Look { folder: true, .. }) => ItemKind::Folder,
                    _ => ItemKind::File,
                },
                title: name.into(),
                picture: icon.map(Image::from_rgba8_premultiplied).unwrap_or_default(),
                missing: look.is_some_and(|look| look.missing),
                readable: reads && stickers::is_picture(path),
                ..ShelfItem::default()
            };
        }
        Item::Link(link) => (ItemKind::Link, short_link(link)),
        Item::Text(text) => (ItemKind::Text, one_line(text)),
    };
    let title = entry.name.clone().unwrap_or(title);
    let (letter, tone) = match &entry.item {
        Item::Link(link) => (first_letter(&title), tone(link::host(link))),
        _ => (String::new(), Color::default()),
    };
    ShelfItem { kind, title: title.into(), letter: letter.into(), tone, ..ShelfItem::default() }
}

fn part(entry: &ShelfEntry) -> ShelfPart {
    match entry.item {
        Item::File(_) => ShelfPart::Files,
        Item::Link(_) => ShelfPart::Links,
        Item::Text(_) => ShelfPart::Texts,
    }
}

/// Several addresses, each on its own line, are several items.
fn from_text(text: &str) -> Vec<Item> {
    let lines: Vec<_> = text.lines().map(str::trim).filter(|line| !line.is_empty()).collect();
    if lines.iter().all(|line| link::is_web(line)) {
        lines.into_iter().map(|line| Item::Link(line.into())).collect()
    } else {
        vec![Item::Text(text.into())]
    }
}

fn first_letter(title: &str) -> String {
    let letter = title.chars().find(|letter| letter.is_alphanumeric());
    letter.into_iter().flat_map(char::to_uppercase).collect()
}

/// Every site keeps its colour.
fn tone(host: &str) -> Color {
    let sum = host.bytes().fold(7_u32, |sum, byte| sum.wrapping_mul(31).wrapping_add(byte.into()));
    let tone = TONES.get(sum as usize % TONES.len()).copied().unwrap_or_default();
    Color::from_argb_encoded(0xff00_0000 | tone)
}

/// The part of an address that people recognise.
fn short_link(link: &str) -> String {
    let rest = link.split_once("://").map_or(link, |(_, rest)| rest);
    let rest = rest.strip_prefix("www.").unwrap_or(rest);
    one_line(rest.trim_end_matches('/'))
}

fn lock(looks: &Looks) -> MutexGuard<'_, HashMap<PathBuf, Look>> {
    looks.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use slint::Model;

    use super::*;
    use crate::notices::testing::wait;

    #[test]
    fn a_page_that_is_there_first_shows_the_shelf_too() {
        wait(0);
        let folder = std::env::temp_dir().join(format!("nimb-shelf-page-{}", std::process::id()));
        Store::open(&folder).unwrap().add(Item::Text("Milk".into())).unwrap();
        let panel = Panel::new().unwrap();
        let page = panel.global::<Page>();
        let board = Board::Private("nimb-shelf-page".into());
        let shelf = Shelf::new(&panel, Some(folder.clone()), board);
        shelf.set_shown(true);
        assert_eq!(page.get_items().row_count(), 0);
        shelf.apply(true, &Rules::default());
        assert_eq!(page.get_items().row_count(), 1);
        shelf.apply(false, &Rules::default());
        assert_eq!(page.get_items().row_count(), 0);
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn what_is_typed_gets_its_part_and_is_there_only_once() {
        wait(0);
        let folder = std::env::temp_dir().join(format!("nimb-shelf-put-{}", std::process::id()));
        let panel = Panel::new().unwrap();
        let page = panel.global::<Page>();
        let shelf = Shelf::new(&panel, Some(folder.clone()), Board::Private("nimb-put".into()));
        shelf.apply(true, &Rules::default());
        shelf.set_shown(true);
        let titles = || page.get_items().iter().map(|item| item.title).collect::<Vec<_>>();

        page.set_typed("rust-lang.org/learn".into());
        page.invoke_put(page.get_typed());
        assert!(page.get_typed().is_empty());
        assert_eq!(titles(), ["rust-lang.org/learn"]);
        assert_eq!(page.get_items().row_data(0).unwrap().letter, "R");
        assert!(!page.get_mixed());
        page.invoke_put("Milk and bread.".into());
        assert_eq!(titles().len(), 2);
        assert!(page.get_mixed());

        page.invoke_rename(0, "Learn Rust".into());
        page.invoke_pick(ShelfPart::Texts);
        assert_eq!(titles(), ["Milk and bread."]);
        // The same address again: it is shown, not added.
        page.invoke_put("https://rust-lang.org/learn".into());
        assert_eq!(titles(), ["Learn Rust", "Milk and bread."]);
        assert_eq!(page.get_blinking(), 0);
        page.invoke_pick(ShelfPart::Links);
        page.invoke_remove(0);
        assert_eq!(titles(), ["Milk and bread."], "an empty part shows everything");
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn what_the_shelf_does_not_take_stays_in_the_field() {
        wait(0);
        let folder = std::env::temp_dir().join(format!("nimb-shelf-full-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        // One that nobody can read is no reason to have no shelf at all.
        std::fs::write(folder.join("shelf.txt"), "damaged").unwrap();
        let panel = Panel::new().unwrap();
        let page = panel.global::<Page>();
        let shelf = Shelf::new(&panel, Some(folder.clone()), Board::Private("nimb-full".into()));
        shelf.apply(true, &Rules::default());
        shelf.set_shown(true);
        let long = "long ".repeat(60_000);
        page.set_typed((&long).into());
        page.invoke_put(page.get_typed());
        assert_eq!(page.get_items().row_count(), 0);
        assert_eq!(page.get_problem(), PasteProblem::Refused);
        assert_eq!(page.get_typed(), long);
        page.set_typed("short".into());
        page.invoke_put(page.get_typed());
        assert_eq!(page.get_items().row_count(), 1);
        assert!(page.get_typed().is_empty());
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_text_of_addresses_is_several_links() {
        let link = |text: &str| Item::Link(text.into());
        assert!(
            from_text(" https://a.example\n\nhttps://b.example/x\n")
                == [link("https://a.example"), link("https://b.example/x")]
        );
        let text = "See https://a.example\nfor more";
        assert!(from_text(text) == [Item::Text(text.into())]);
    }

    #[test]
    fn links_lose_their_technical_part() {
        assert_eq!(short_link("https://www.example.com/"), "example.com");
        assert_eq!(short_link("http://example.com/a/b"), "example.com/a/b");
        assert_eq!(short_link("mailto:someone"), "mailto:someone");
    }
}
