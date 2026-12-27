//! The shelf page. It keeps references and never touches the files themselves.

use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    path::PathBuf,
    rc::Rc,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    thread,
    time::Duration,
};

use nimb_clipboard::{
    Board, Content, paste,
    shelf::{Item, ItemId, Shelf as Store, ShelfEntry},
};
use nimb_core::settings::Shelf as Rules;
use nimb_shell::DragItem;
use nimb_ui::{ItemKind, Panel, Shelf as Page, ShelfItem};
use slint::{ComponentHandle, Image, ModelRc, Rgba8Pixel, SharedPixelBuffer, Timer, TimerMode};

use crate::{
    clips::one_line,
    modules::{report, tell},
};

/// Icons are shown at 44 points, on displays with up to 2 pixels per point.
const ICON_SIDE: u32 = 88;
const COPIED_FOR: Duration = Duration::from_millis(1200);
const DAY: Duration = Duration::from_secs(24 * 60 * 60);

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
    /// What the user is dragging to another application.
    dragged: Cell<Option<ItemId>>,
    looks: Looks,
    shown: Cell<bool>,
    copied: Timer,
}

impl Shelf {
    pub fn new(panel: &Panel, folder: Option<PathBuf>, board: Board) -> Rc<Self> {
        let this = Rc::new(Self {
            panel: panel.as_weak(),
            folder,
            board,
            store: RefCell::default(),
            rules: Cell::default(),
            dragged: Cell::default(),
            looks: Looks::default(),
            shown: Cell::new(false),
            copied: Timer::default(),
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
            this.change("take the item off the shelf", |store| {
                let entry = usize::try_from(index).ok().and_then(|at| store.entries().get(at));
                entry.map(|entry| entry.id).map_or(Ok(()), |id| store.remove(id))
            });
        }));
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
            let store = folder.and_then(|folder| report("open the shelf", Store::open(folder)));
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
        if let Some(store) = &mut *self.store.borrow_mut()
            && days > 0
        {
            report("take old items off the shelf", store.forget(DAY.saturating_mul(days)));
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

    pub fn add(&self, items: impl IntoIterator<Item = Item>) {
        self.change("put the item on the shelf", |store| {
            // One that does not fit must not keep the others away.
            let added: Vec<_> = items.into_iter().map(|item| store.add(item).map(|_| ())).collect();
            added.into_iter().collect()
        });
    }

    fn change(&self, action: &str, change: impl FnOnce(&mut Store) -> nimb_clipboard::Result<()>) {
        if let Some(store) = &mut *self.store.borrow_mut() {
            report(action, change(store));
        }
        self.refresh();
        if let Some(panel) = self.panel.upgrade() {
            tell(&panel);
        }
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
        let looks = lock(&self.looks);
        let items: Vec<_> = entries.iter().map(|entry| describe(entry, &looks)).collect();
        page.set_items(ModelRc::from(items.as_slice()));
    }

    /// Asks the disk on a short-lived thread, because a disconnected drive can take seconds.
    fn look_up(&self) {
        let store = self.store.borrow();
        let entries = store.as_ref().map_or(&[][..], Store::entries);
        let known = lock(&self.looks);
        let new: Vec<_> = entries
            .iter()
            .filter(|entry| matches!(&entry.item, Item::File(path) if !known.contains_key(path)))
            .cloned()
            .collect();
        drop(known);
        if new.is_empty() {
            return;
        }
        let (looks, panel) = (self.looks.clone(), self.panel.clone());
        thread::spawn(move || {
            for entry in new {
                let missing = entry.is_missing();
                let Item::File(path) = entry.item else { continue };
                let icon = if missing { None } else { nimb_shell::file_icon(&path, ICON_SIDE) };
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
        let entry = store.as_ref()?.entries().get(usize::try_from(index).ok()?)?;
        Some(entry.item.clone())
    }

    fn open(&self, index: i32) {
        let opened = match self.item(index) {
            Some(Item::File(path)) => nimb_shell::open_file(&path),
            Some(Item::Link(link)) => nimb_shell::open_link(&link),
            Some(Item::Text(text)) => {
                self.copy(index, &Content::text(text));
                true
            }
            None => true,
        };
        if !opened {
            eprintln!("cannot open an item from the shelf");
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
        let entry = |store: &Store| Some(store.entries().get(usize::try_from(index).ok()?)?.id);
        self.dragged.set(self.store.borrow().as_ref().and_then(entry));
        if let Some(panel) = self.panel.upgrade() {
            let item = match item {
                Item::File(path) => DragItem::File(path),
                Item::Link(link) => DragItem::Link(link),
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
            self.change("take the item off the shelf", |store| store.remove(id));
        }
    }
}

fn describe(entry: &ShelfEntry, looks: &HashMap<PathBuf, Look>) -> ShelfItem {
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
            };
        }
        Item::Link(link) => (ItemKind::Link, short_link(link)),
        Item::Text(text) => (ItemKind::Text, one_line(text)),
    };
    ShelfItem { kind, title: title.into(), ..ShelfItem::default() }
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
    fn links_lose_their_technical_part() {
        assert_eq!(short_link("https://www.example.com/"), "example.com");
        assert_eq!(short_link("http://example.com/a/b"), "example.com/a/b");
        assert_eq!(short_link("mailto:someone"), "mailto:someone");
    }
}
