//! The emoji in their window.

use std::rc::Rc;

use nimb_core::{
    emoji::{self, List, Tone},
    tiles::Tiles,
};
use nimb_shell::EmojiFont;
use nimb_ui::{Heading, Picker as Window, PickerState};
use slint::{ComponentHandle, ModelRc};

use crate::{
    choices::edit,
    controller::Controller,
    gallery::{Entry, Gallery, Painter, number},
    picker::{Pick, Tab, arrives},
    recent::Recent,
};

/// Two rows.
pub const MOST_RECENT: usize = 16;
const COLUMNS: usize = 8;
const TILE: f32 = 40.0;
/// Points of the picture in a tile.
const PICTURE: f32 = 26.0;
const HEADING: f32 = 24.0;
/// About 7 MB. The list has three times as many.
const MOST_PICTURES: usize = 640;

pub struct Emoji {
    controller: std::rc::Weak<Controller>,
    list: List,
    russian: bool,
    tone: Tone,
    used: Recent,
    recent: Vec<String>,
    /// The place of each tile in the list, if it is there. The gallery has the texts.
    shown: Vec<Option<usize>>,
    gallery: Gallery,
    painter: Painter,
    /// The one that waits for a skin tone.
    toned: Option<usize>,
}

impl Emoji {
    /// `version` is what [`newest`] has found.
    pub fn new(controller: &Rc<Controller>, window: &Window, used: Recent, version: u16) -> Self {
        let side = (PICTURE * window.window().scale_factor()).round() as u32;
        Self {
            controller: Rc::downgrade(controller),
            list: List::read(version),
            russian: controller.speaks_russian(),
            tone: controller.settings().picker.tone,
            recent: used.read(),
            used,
            shown: Vec::new(),
            gallery: Gallery::new(MOST_PICTURES),
            painter: Painter::of_emoji(side, arrives(window)),
            toned: None,
        }
    }

    fn entry(&self, text: String, at: Option<usize>) -> (Option<usize>, Entry) {
        let emoji = at.map(|at| &self.list.emoji[at]);
        let label = emoji.map_or(&*text, |emoji| emoji.name(self.russian)).into();
        let more = emoji.is_some_and(emoji::Emoji::has_tones);
        (at, Entry { key: text, label, more, ..Entry::default() })
    }

    /// Returns those without a picture.
    fn show_tones(&self, window: &Window, at: usize) -> Vec<String> {
        let texts = Tone::ALL.map(|tone| self.list.emoji[at].with(tone));
        let pictures: Vec<_> =
            texts.iter().map(|text| self.gallery.picture(text).unwrap_or_default()).collect();
        window.set_tones(ModelRc::from(&*pictures));
        texts.into_iter().filter(|text| self.gallery.picture(text).is_none()).collect()
    }
}

impl Tab for Emoji {
    fn gallery(&self) -> &Gallery {
        &self.gallery
    }

    fn search(&mut self, window: &Window) {
        let query = window.get_query();
        let toned = |at: usize| self.entry(self.list.emoji[at].with(self.tone), Some(at));
        let (entries, sections) = if query.trim().is_empty() {
            let known = |text: &String| self.entry(text.clone(), self.list.find(text));
            let recent = self.recent.iter().map(known);
            let entries: Vec<_> = recent.chain((0..self.list.emoji.len()).map(toned)).collect();
            let groups = self.list.groups.iter().map(ExactSizeIterator::len);
            (entries, std::iter::once(self.recent.len()).chain(groups).collect())
        } else {
            let found: Vec<_> = self.list.search(&query).into_iter().map(toned).collect();
            let count = found.len();
            (found, vec![count])
        };
        let heading = if sections.len() > 1 { HEADING } else { 0.0 };
        let tiles = Tiles::grid(&sections, COLUMNS, (TILE, TILE), heading);
        let headings = tiles.sections.iter().zip(&sections).enumerate();
        let headings = headings.filter(|(_, (_, count))| heading > 0.0 && **count > 0);
        let headings = headings.map(|(name, (y, _))| Heading { name: number(name), y: *y });
        window.set_headings(ModelRc::from(&*headings.collect::<Vec<_>>()));
        let empty = entries.is_empty();
        window.set_state(if empty { PickerState::Nothing } else { PickerState::List });
        let (shown, entries) = entries.into_iter().unzip();
        self.shown = shown;
        self.gallery.show(entries, tiles);
    }

    fn fill(&mut self, window: &Window) {
        let (top, height) = (window.get_top(), window.get_visible_height());
        let mut missing = self.gallery.fill(top, height.max(TILE));
        if let Some(at) = self.toned {
            missing.extend(self.show_tones(window, at));
        }
        window.set_group(number(self.gallery.tiles().section(top + HEADING / 2.0)));
        self.painter.ask(missing);
    }

    fn take(&mut self, window: &Window) -> Option<Pick> {
        if self.gallery.take(&self.painter) {
            self.fill(window);
        }
        None
    }

    fn pick(&mut self, _: &Window, index: usize) -> Option<Pick> {
        let text = self.gallery.key(index)?;
        self.used.add(&text);
        Some(Pick::Text(text))
    }

    /// Skin tones.
    fn offer(&mut self, _: &Window, index: usize) -> bool {
        self.toned = self.shown.get(index).copied().flatten();
        self.toned.is_some()
    }

    fn pick_offered(&mut self, window: &Window, index: usize) -> Option<Pick> {
        let (tone, at) = (*Tone::ALL.get(index)?, self.toned.take()?);
        self.tone = tone;
        edit(&self.controller, |settings| settings.picker.tone = tone);
        // Without moving anything.
        for (at, entry) in self.shown.iter().zip(self.gallery.entries()).skip(self.recent.len()) {
            if let Some(at) = at {
                entry.key = self.list.emoji[*at].with(tone);
            }
        }
        self.fill(window);
        let text = self.list.emoji[at].with(tone);
        self.used.add(&text);
        Some(Pick::Text(text))
    }

    /// The first row brings its heading with it.
    fn heading(&self) -> f32 {
        HEADING
    }

    fn go_to(&mut self, window: &Window, group: usize) {
        if let Some(top) = self.gallery.tiles().sections.get(group) {
            window.invoke_scroll_to(*top);
            self.fill(window);
        }
    }
}

/// The newest version of which the system has the emoji.
pub fn newest() -> Option<u16> {
    let font = EmojiFont::open()?;
    emoji::newest(|text| font.knows(text))
}
