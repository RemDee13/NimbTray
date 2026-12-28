//! The notes page with autosave.

use std::{
    cell::{Cell, RefCell},
    fs,
    path::{Path, PathBuf},
    rc::Rc,
};

use nimb_clipboard::notes::{NoteId, NoteInfo, NoteStore};
use nimb_core::settings::Notes as Rules;
use nimb_ui::{Notes as Page, Panel};
use slint::{ComponentHandle, ModelRc, SharedString, Timer, TimerMode};

use crate::modules::report;

pub struct Notes {
    panel: slint::Weak<Panel>,
    folder: Option<PathBuf>,
    store: RefCell<Option<NoteStore>>,
    list: RefCell<Vec<NoteInfo>>,
    current: Cell<Option<NoteId>>,
    rules: Cell<Rules>,
    shown: Cell<bool>,
    /// Runs only while something is not saved yet.
    save: Timer,
}

impl Notes {
    pub fn new(panel: &Panel, folder: Option<PathBuf>) -> Rc<Self> {
        let this = Rc::new(Self {
            panel: panel.as_weak(),
            folder,
            store: RefCell::default(),
            list: RefCell::default(),
            current: Cell::new(None),
            rules: Cell::default(),
            shown: Cell::new(false),
            save: Timer::default(),
        });
        let page = panel.global::<Page>();
        let weak = Rc::downgrade(&this);
        page.on_create(move |name| {
            if let Some(this) = weak.upgrade() {
                this.create(&name);
            }
        });
        let weak = Rc::downgrade(&this);
        page.on_pick(move |index| {
            if let Some(this) = weak.upgrade() {
                this.pick(index);
            }
        });
        let weak = Rc::downgrade(&this);
        page.on_renamed(move |name| {
            if let Some(this) = weak.upgrade() {
                this.rename(&name);
            }
        });
        let weak = Rc::downgrade(&this);
        page.on_edited(move |text| {
            if let Some(this) = weak.upgrade() {
                this.edit(&text);
            }
        });
        let weak = Rc::downgrade(&this);
        page.on_remove(move || {
            if let Some(this) = weak.upgrade() {
                this.remove();
            }
        });
        this
    }

    pub fn apply(self: &Rc<Self>, enabled: bool, rules: &Rules) {
        self.rules.set(*rules);
        let opened = enabled != self.store.borrow().is_some();
        if opened {
            if self.shown.get() {
                self.keep_name();
            }
            self.flush();
            let folder = self.folder.as_deref().filter(|_| enabled);
            let store = folder.and_then(|folder| report("open the notes", NoteStore::open(folder)));
            self.store.replace(store);
        }
        // The page can be on the screen before the notes are open.
        if opened && self.shown.get() {
            self.refresh();
            self.load();
        }
        if let Some(panel) = self.panel.upgrade() {
            let page = panel.global::<Page>();
            page.set_enabled(enabled);
            page.set_large(rules.large_text);
        }
    }

    pub fn set_shown(self: &Rc<Self>, shown: bool) {
        if self.shown.replace(shown) == shown {
            return;
        }
        if shown {
            if self.rules.get().open_list {
                self.current.set(None);
            }
            self.refresh();
            self.load();
        } else {
            self.keep_name();
            self.flush();
        }
    }

    /// Stores a name that was typed and not confirmed. The field tells about its name only when it
    /// loses the keyboard, and a press on another note or page does not take the keyboard away.
    fn keep_name(&self) {
        if let Some(panel) = self.panel.upgrade() {
            self.rename(&panel.global::<Page>().get_name());
        }
    }

    /// Saves everything when the application ends, also a name that is not confirmed yet.
    pub fn finish(self: &Rc<Self>) {
        if self.shown.get() {
            self.keep_name();
        }
        self.flush();
    }

    /// Saves what is still waiting, because nothing may be lost when the panel goes away.
    pub fn flush(self: &Rc<Self>) {
        self.save.stop();
        if let Some(store) = &mut *self.store.borrow_mut() {
            report("save the notes", store.flush());
        }
        // What could not be written is tried again.
        self.save_later();
    }

    /// Everything in one file at a place that the user has chosen.
    pub fn save_all(&self, path: &Path) {
        if let Some(store) = &*self.store.borrow()
            && let Some(text) = report("read the notes", store.export())
        {
            report("save all notes", fs::write(path, text));
        }
    }

    pub fn open_folder(&self) {
        if let Some(store) = &*self.store.borrow() {
            nimb_shell::open_file(store.folder());
        }
    }

    pub fn count(&self) -> usize {
        let store = self.store.borrow();
        store.as_ref().and_then(|store| store.list().ok()).map_or(0, |list| list.len())
    }

    /// Reads the names again and keeps the current note, or picks the newest one unless the user
    /// wants to begin with the list.
    fn refresh(&self) {
        let list = self
            .store
            .borrow()
            .as_ref()
            .and_then(|store| report("list the notes", store.list()))
            .unwrap_or_default();
        let index = list.iter().position(|note| Some(note.id) == self.current.get());
        let newest = !list.is_empty() && !self.rules.get().open_list;
        let index = index.or(newest.then_some(0));
        self.current.set(index.map(|index| list[index].id));
        if let Some(panel) = self.panel.upgrade() {
            let page = panel.global::<Page>();
            let names: Vec<SharedString> = list.iter().map(|note| (&note.name).into()).collect();
            page.set_names(ModelRc::from(names.as_slice()));
            page.set_current(index.and_then(|index| index.try_into().ok()).unwrap_or(-1));
        }
        self.list.replace(list);
    }

    /// Shows the current note in the editor.
    fn load(&self) {
        let store = self.store.borrow();
        let note = self
            .current
            .get()
            .zip(store.as_ref())
            .and_then(|(id, store)| report("read the note", store.read(id)));
        if let Some(panel) = self.panel.upgrade() {
            let page = panel.global::<Page>();
            let (name, text) = note.map(|note| (note.name, note.text)).unwrap_or_default();
            page.set_name(name.into());
            page.set_text(text.into());
        }
    }

    /// A new note, unless the newest one is new and nobody has written in it.
    pub fn begin(&self, name: &str) {
        let newest =
            self.list.borrow().first().filter(|note| note.name == name).map(|note| note.id);
        let is_empty = |id: &NoteId| {
            let store = self.store.borrow();
            let note = store.as_ref().and_then(|store| store.read(*id).ok());
            note.is_some_and(|note| note.text.is_empty())
        };
        match newest.filter(is_empty) {
            Some(_) => self.pick(0),
            None => self.create(name),
        }
    }

    pub fn create(&self, name: &str) {
        self.keep_name();
        let created = match &mut *self.store.borrow_mut() {
            Some(store) => report("create a note", store.create(name)),
            None => None,
        };
        if created.is_some() {
            self.current.set(created);
            self.refresh();
            self.load();
        }
    }

    fn pick(&self, index: i32) {
        let id = usize::try_from(index)
            .ok()
            .and_then(|index| self.list.borrow().get(index).map(|note| note.id));
        if id.is_none() || id == self.current.get() {
            return;
        }
        // This may change the order of the list.
        self.keep_name();
        self.current.set(id);
        let index = self.list.borrow().iter().position(|note| Some(note.id) == id);
        if let Some(panel) = self.panel.upgrade() {
            let index = index.and_then(|index| index.try_into().ok()).unwrap_or(-1);
            panel.global::<Page>().set_current(index);
        }
        self.load();
    }

    fn rename(&self, name: &str) {
        let Some(id) = self.current.get() else { return };
        let name = name.trim();
        let known = self.list.borrow().iter().any(|note| note.id == id && note.name == name);
        if known || name.is_empty() {
            return;
        }
        if let Some(store) = &mut *self.store.borrow_mut() {
            report("rename the note", store.rename(id, name));
        }
        self.refresh();
    }

    fn edit(self: &Rc<Self>, text: &str) {
        let Some(id) = self.current.get() else { return };
        if let Some(store) = &mut *self.store.borrow_mut() {
            report("keep the note", store.edit(id, text));
        }
        self.save_later();
    }

    fn save_later(self: &Rc<Self>) {
        let delay = self.store.borrow().as_ref().and_then(NoteStore::next_save_in);
        let Some(delay) = delay else { return };
        let weak = Rc::downgrade(self);
        self.save.start(TimerMode::SingleShot, delay, move || {
            let Some(this) = weak.upgrade() else { return };
            if let Some(store) = &mut *this.store.borrow_mut() {
                report("save the notes", store.save_due());
            }
            this.save_later();
        });
    }

    fn remove(&self) {
        let Some(id) = self.current.take() else { return };
        if let Some(store) = &mut *self.store.borrow_mut() {
            report("delete the note", store.delete(id));
        }
        self.refresh();
        self.load();
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use slint::Model;

    use super::*;
    use crate::notices::testing::wait;

    #[test]
    fn a_page_that_is_there_first_shows_the_notes_too() {
        wait(0);
        let folder = std::env::temp_dir().join(format!("nimb-notes-page-{}", std::process::id()));
        NoteStore::open(&folder).unwrap().create("Milk").unwrap();
        let panel = Panel::new().unwrap();
        let page = panel.global::<Page>();
        let notes = Notes::new(&panel, Some(folder.clone()));
        notes.set_shown(true);
        assert_eq!(page.get_names().row_count(), 0);
        notes.apply(true, &Rules::default());
        assert_eq!((page.get_names().row_count(), page.get_name().as_str()), (1, "Milk"));
        // Nothing of it stays on the page without the module, and nothing is lost.
        notes.apply(false, &Rules::default());
        assert_eq!((page.get_names().row_count(), page.get_name().as_str()), (0, ""));
        notes.apply(true, &Rules::default());
        assert_eq!(page.get_name().as_str(), "Milk");
        fs::remove_dir_all(folder).unwrap();
    }
}
