//! The sets of stickers in the window for emoji.

use std::{
    fs,
    path::{Path, PathBuf},
};

use nimb_clipboard::{Content, from_premultiplied};
use nimb_core::{
    stickers::{Set, Stickers, is_moving},
    tiles::Tiles,
};
use nimb_shell::DragItem;
use nimb_ui::{Picker as Window, PickerState};
use slint::{ComponentHandle, ModelRc, SharedString};

use crate::{
    gallery::{Entry, Gallery, Painter, number},
    modules::report,
    picker::{Pick, Tab, arrives},
    recent::Recent,
};

/// Four rows.
pub const MOST_RECENT: usize = 16;
const COLUMNS: usize = 4;
const TILE: f32 = 81.0;
/// Points of the picture in a tile.
const PICTURE: f32 = 63.0;
/// About 10 MB.
const MOST_PICTURES: usize = 160;
/// Pixels of a sticker in a message, as messengers have them.
const SENT_SIDE: u32 = 512;

/// Words that come from the window, because the translations are there.
pub struct Words {
    pub recent: SharedString,
    /// The name of the first set.
    pub mine: SharedString,
}

pub struct StickerSets {
    stickers: Stickers,
    words: Words,
    used: Recent,
    /// Stickers that are gone are not in it.
    recent: Vec<String>,
    sets: Vec<Set>,
    /// The name of the set that is shown, or nothing for those that were used last.
    shown: Option<String>,
    gallery: Gallery,
    painter: Painter,
    /// The one whose menu is open.
    held: Option<String>,
}

impl StickerSets {
    /// `shown` is the set that was shown the last time.
    pub fn new(
        window: &Window,
        stickers: Stickers,
        used: Recent,
        words: Words,
        shown: Option<String>,
    ) -> Self {
        let side = (PICTURE * window.window().scale_factor()).round() as u32;
        let own = stickers.clone();
        let painter = Painter::new(arrives(window), move || {
            Some(move |key: &str| {
                let bytes = report("read the sticker", fs::read(own.path(key)?))?;
                nimb_shell::thumbnail(&bytes, side)
            })
        });
        let gallery = Gallery::new(MOST_PICTURES);
        let mut this = Self {
            stickers,
            words,
            used,
            recent: Vec::new(),
            sets: Vec::new(),
            shown,
            gallery,
            painter,
            held: None,
        };
        this.read();
        if this.shown.is_none() && this.recent.is_empty() {
            let full = this.sets.iter().find(|set| !set.files.is_empty());
            this.shown = full.or(this.sets.first()).map(|set| set.name.clone());
        }
        this
    }

    fn read(&mut self) {
        self.sets = self.stickers.sets();
        self.recent = self.used.read();
        self.recent.retain(|key| self.stickers.path(key).is_some());
        let is_there = |name: &String| self.sets.iter().any(|set| set.name == *name);
        self.shown = self.shown.take().filter(is_there);
    }

    /// The set that is open, or the first one. There may be none yet.
    fn goal(&self) -> Option<&str> {
        self.shown.as_deref().or_else(|| self.sets.first().map(|set| &*set.name))
    }

    fn put(&mut self, window: &Window, files: &[PathBuf]) {
        let set = match self.goal() {
            Some(set) => Some(set.to_owned()),
            None => report("make a set", self.stickers.add_set(&self.words.mine)),
        };
        let Some(set) = set else { return };
        for file in files {
            // A whole folder becomes a set of its own.
            let own = file.file_name().filter(|_| file.is_dir()).map(|name| name.to_string_lossy());
            let set = match own {
                Some(name) => report("make a set", self.stickers.add_set(&name)),
                None => Some(set.clone()),
            };
            let Some(set) = set else { continue };
            report("add the sticker", self.stickers.add(&set, file));
            self.shown = Some(set);
        }
        self.renew(window);
    }

    fn renew(&mut self, window: &Window) {
        self.read();
        self.search(window);
        self.present(window);
    }

    /// The new list from its beginning.
    fn present(&mut self, window: &Window) {
        window.set_content_height(self.gallery.tiles().height);
        window.set_hot(-1);
        window.invoke_scroll_to(0.0);
        self.fill(window);
    }

    fn others(&self) -> impl Iterator<Item = &str> {
        let own = self.held.as_ref().and_then(|key| key.split_once('/')).map(|(set, _)| set);
        self.sets.iter().map(|set| &*set.name).filter(move |name| Some(*name) != own)
    }
}

impl Tab for StickerSets {
    fn gallery(&self) -> &Gallery {
        &self.gallery
    }

    fn search(&mut self, window: &Window) {
        let recent = !self.recent.is_empty();
        let names = recent.then(|| self.words.recent.clone()).into_iter();
        let names = names.chain(self.sets.iter().map(|set| SharedString::from(&*set.name)));
        window.set_sets(ModelRc::from(&*names.collect::<Vec<_>>()));
        let shown = self.shown.as_ref();
        let at = shown.and_then(|name| self.sets.iter().position(|set| set.name == *name));
        window.set_set(at.map_or(0, |at| number(at + usize::from(recent))));
        let keys = match at {
            Some(at) => {
                let set = &self.sets[at];
                set.files.iter().map(|file| format!("{}/{file}", set.name)).collect()
            }
            None => self.recent.clone(),
        };
        let entry = |key: String| {
            let name = Path::new(&key).file_stem().unwrap_or_default().to_string_lossy();
            Entry { label: (&*name).into(), more: true, key, ..Entry::default() }
        };
        let entries: Vec<_> = keys.into_iter().map(entry).collect();
        let empty = entries.is_empty();
        window.set_state(if empty { PickerState::Empty } else { PickerState::List });
        let tiles = Tiles::grid(&[entries.len()], COLUMNS, (TILE, TILE), 0.0);
        self.gallery.show(entries, tiles);
    }

    fn fill(&mut self, window: &Window) {
        let (top, height) = (window.get_top(), window.get_visible_height());
        let missing = self.gallery.fill(top, height.max(TILE));
        self.painter.ask(missing);
    }

    fn take(&mut self, window: &Window) -> Option<Pick> {
        if self.gallery.take(&self.painter) {
            self.fill(window);
        }
        None
    }

    fn pick(&mut self, _: &Window, index: usize) -> Option<Pick> {
        let key = self.gallery.key(index)?;
        let content = content(&self.stickers.path(&key)?, SENT_SIDE)?;
        self.used.add(&key);
        Some(Pick::Content(content))
    }

    /// Another set, the file itself, or the trash.
    fn offer(&mut self, window: &Window, index: usize) -> bool {
        self.held = self.gallery.key(index);
        let others: Vec<_> = self.others().map(SharedString::from).collect();
        window.set_other_sets(ModelRc::from(&*others));
        self.held.is_some()
    }

    fn pick_offered(&mut self, window: &Window, index: usize) -> Option<Pick> {
        let set = self.others().nth(index)?.to_owned();
        let key = self.held.take()?;
        report("move the sticker", self.stickers.move_to(&key, &set));
        self.renew(window);
        None
    }

    fn show_file(&mut self) -> bool {
        let path = self.held.take().and_then(|key| self.stickers.path(&key));
        path.is_some_and(|path| nimb_shell::show_file(&path))
    }

    fn remove(&mut self, window: &Window) {
        let path = self.held.take().and_then(|key| self.stickers.path(&key));
        if path.is_some_and(|path| !nimb_shell::throw_away(&path)) {
            nimb_core::log_error!("cannot move the sticker to the trash");
        }
        self.renew(window);
    }

    fn go_to_set(&mut self, window: &Window, at: usize) {
        let at = at.checked_sub(usize::from(!self.recent.is_empty()));
        self.shown = at.and_then(|at| self.sets.get(at)).map(|set| set.name.clone());
        self.search(window);
        self.present(window);
    }

    fn shown_set(&self) -> Option<String> {
        self.shown.clone()
    }

    fn hold_over(&mut self, window: &Window, over: bool) -> bool {
        window.set_dropping_set(self.goal().map_or(self.words.mine.clone(), Into::into));
        over
    }

    fn drop_in(&mut self, window: &Window, items: Vec<DragItem>) {
        let file = |item| match item {
            DragItem::File(path) => Some(path),
            _ => None,
        };
        let files: Vec<_> = items.into_iter().filter_map(file).collect();
        if !files.is_empty() {
            self.put(window, &files);
        }
    }
}

/// A picture as other applications take it. One that moves goes as a file, because the clipboard
/// has no other way that keeps the movement.
pub fn content(path: &Path, side: u32) -> Option<Content> {
    if is_moving(path) {
        return Some(Content::Files(vec![path.to_owned()]));
    }
    let bytes = report("read the picture", fs::read(path))?;
    picture(&bytes, side)
}

pub fn picture(bytes: &[u8], side: u32) -> Option<Content> {
    let Some(picture) = nimb_shell::thumbnail(bytes, side) else {
        nimb_core::log_error!("cannot understand the picture");
        return None;
    };
    let png = from_premultiplied(picture.width(), picture.height(), picture.as_bytes())?;
    Some(Content::Image(png))
}
