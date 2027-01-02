//! A long list of tiles of which only those in sight exist, with pictures that come later.

use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
        mpsc::{self, Receiver, Sender},
    },
    thread,
};

use nimb_core::tiles::{Step, Tiles};
use nimb_shell::EmojiFont;
use nimb_ui::Tile;
use slint::{Image, Model, ModelRc, Rgba8Pixel, SharedPixelBuffer, SharedString, VecModel};

use crate::modules::report;

/// More tiles than ever fit into a window.
const SLOTS: usize = 96;
/// Points above and below the window whose pictures are there before they are seen.
const AHEAD: f32 = 40.0;
/// So many pictures come at once, because each arrival draws the window.
const BATCH: usize = 16;

/// One tile of the whole list.
#[derive(Debug, Clone, Default)]
pub struct Entry {
    /// What its picture is asked for with.
    pub key: String,
    pub label: SharedString,
    /// The outline of an icon, instead of a picture.
    pub sign: Option<&'static str>,
    /// Keeping it pressed offers more.
    pub more: bool,
    /// This is what counts now.
    pub chosen: bool,
}

pub struct Gallery {
    entries: Vec<Entry>,
    tiles: Tiles,
    slots: Rc<VecModel<Tile>>,
    pictures: HashMap<String, Image>,
    /// More pictures than this are not kept.
    most: usize,
    /// Tiles without a picture are visible.
    waits: bool,
    /// The tile that moves, and what it shows now.
    moving: Option<(usize, Image)>,
}

impl Gallery {
    pub fn new(most: usize) -> Self {
        let slots = vec![Tile { index: -1, ..Tile::default() }; SLOTS];
        let slots = Rc::new(VecModel::from(slots));
        let (entries, tiles, pictures) = (Vec::new(), Tiles::default(), HashMap::new());
        Self { entries, tiles, slots, pictures, most, waits: false, moving: None }
    }

    /// For pictures that take a while.
    pub fn waiting(most: usize) -> Self {
        Self { waits: true, ..Self::new(most) }
    }

    pub fn model(&self) -> ModelRc<Tile> {
        ModelRc::from(self.slots.clone())
    }

    pub fn show(&mut self, entries: Vec<Entry>, tiles: Tiles) {
        (self.entries, self.tiles, self.moving) = (entries, tiles, None);
    }

    /// Shows another picture in a tile until it is told otherwise. `None` ends that.
    pub fn set_moving(&mut self, moving: Option<(usize, Image)>) {
        let before = std::mem::replace(&mut self.moving, moving).map(|(index, _)| index);
        let now = self.moving.as_ref().map(|(index, _)| *index);
        for index in [before.filter(|_| before != now), now].into_iter().flatten() {
            let slot = index % SLOTS;
            let Some(mut tile) = self.slots.row_data(slot) else { continue };
            if tile.index == number(index) {
                tile.picture = self.shown(index).unwrap_or_default();
                self.slots.set_row_data(slot, tile);
            }
        }
    }

    fn shown(&self, index: usize) -> Option<Image> {
        match &self.moving {
            Some((moving, picture)) if *moving == index => Some(picture.clone()),
            _ => self.pictures.get(&self.entries.get(index)?.key).cloned(),
        }
    }

    pub fn entries(&mut self) -> &mut [Entry] {
        &mut self.entries
    }

    pub fn tiles(&self) -> &Tiles {
        &self.tiles
    }

    pub fn key(&self, index: usize) -> Option<String> {
        self.entries.get(index).map(|entry| entry.key.clone())
    }

    pub fn picture(&self, key: &str) -> Option<Image> {
        self.pictures.get(key).cloned()
    }

    /// Fills the tiles that are in sight. Returns what has no picture yet.
    pub fn fill(&mut self, top: f32, height: f32) -> Vec<String> {
        let visible = self.tiles.visible(top - AHEAD, top + height + AHEAD);
        let mut missing = Vec::new();
        let mut used = [false; SLOTS];
        for index in visible.clone().take(SLOTS) {
            let entry = &self.entries[index];
            let picture = self.shown(index);
            // An entry without a key has no picture yet and only holds the place.
            let is_missing = picture.is_none() && entry.sign.is_none();
            if is_missing && !entry.key.is_empty() {
                missing.push(entry.key.clone());
            }
            let place = self.tiles.places[index];
            let tile = Tile {
                index: number(index),
                x: place.x,
                y: place.y,
                width: place.width,
                height: place.height,
                label: entry.label.clone(),
                picture: picture.unwrap_or_default(),
                waits: is_missing && self.waits,
                sign: entry.sign.unwrap_or_default().into(),
                more: entry.more,
                chosen: entry.chosen,
            };
            used[index % SLOTS] = true;
            if self.slots.row_data(index % SLOTS).as_ref() != Some(&tile) {
                self.slots.set_row_data(index % SLOTS, tile);
            }
        }
        for slot in (0..SLOTS).filter(|slot| !used[*slot]) {
            if self.slots.row_data(slot).is_some_and(|tile| tile.index >= 0) {
                self.slots.set_row_data(slot, Tile { index: -1, ..Tile::default() });
            }
        }
        if self.pictures.len() > self.most {
            let seen: Vec<_> = visible.map(|index| &self.entries[index].key).collect();
            self.pictures.retain(|key, _| seen.contains(&key));
        }
        missing
    }

    /// Keeps the pictures that have arrived. True if there were any.
    pub fn take(&mut self, painter: &Painter) -> bool {
        let mut any = false;
        while let Ok(drawn) = painter.drawn.try_recv() {
            any = true;
            // One that cannot be drawn stays empty and is not asked for again.
            let image = |picture: Option<_>| picture.map(Image::from_rgba8_premultiplied);
            let mut under_way = painter.under_way.borrow_mut();
            drawn.iter().for_each(|(key, _)| {
                under_way.remove(key);
            });
            let drawn = drawn.into_iter();
            self.pictures.extend(drawn.map(|(key, one)| (key, image(one).unwrap_or_default())));
        }
        any
    }

    /// The tile that an arrow leads to. `None` is the text above the list, as is -1 in `hot`.
    pub fn step(&self, hot: i32, right: i32, down: i32) -> Option<usize> {
        let Ok(hot) = usize::try_from(hot) else {
            return (right + down > 0 && !self.entries.is_empty()).then_some(0);
        };
        let step = match (right, down) {
            (1.., _) => Step::Right,
            (..=-1, _) => Step::Left,
            (_, 1..) => Step::Down,
            _ => Step::Up,
        };
        let next = self.tiles.step(hot, step);
        (next != hot || step != Step::Up).then_some(next)
    }
}

pub fn number(index: usize) -> i32 {
    i32::try_from(index).unwrap_or(i32::MAX)
}

/// A key and its picture, or nothing if it cannot be drawn.
pub type Drawn = (String, Option<SharedPixelBuffer<Rgba8Pixel>>);

/// The thread that makes the pictures. It ends when this is gone.
pub struct Painter {
    wanted: Sender<Vec<String>>,
    drawn: Receiver<Vec<Drawn>>,
    /// What was asked for last and is not there yet.
    under_way: RefCell<HashSet<String>>,
    /// How often something was asked for.
    asked: Arc<AtomicUsize>,
}

impl Painter {
    /// Draws emoji, `side` pixels large. `arrived` says whether somebody still waits for them.
    pub fn of_emoji(side: u32, arrived: impl Fn() -> bool + Send + 'static) -> Self {
        Self::new(arrived, move || {
            let font = EmojiFont::open()?;
            Some(move |text: &str| font.draw(text, side))
        })
    }

    /// `open` runs on the thread and makes what draws there.
    pub fn new<Draw>(
        arrived: impl Fn() -> bool + Send + 'static,
        open: impl FnOnce() -> Option<Draw> + Send + 'static,
    ) -> Self
    where
        Draw: FnMut(&str) -> Option<SharedPixelBuffer<Rgba8Pixel>>,
    {
        Self::start(move |wishes, done, _| {
            let Some(mut draw) = open() else { return };
            let mut left = Vec::new();
            loop {
                if left.is_empty() {
                    let Ok(wish) = wishes.recv() else { return };
                    left = wish;
                }
                // Only the last wish counts: it names everything that is in sight and missing.
                if let Some(wish) = wishes.try_iter().last() {
                    left = wish;
                }
                let some = left.drain(..left.len().min(BATCH));
                let some = some.map(|key| {
                    let picture = draw(&key);
                    (key, picture)
                });
                // Both fail only when nobody waits any more.
                if done.send(some.collect()).is_err() || !arrived() {
                    return;
                }
            }
        })
    }

    /// For pictures from the internet. `load` gets all keys of a wish at once, and what takes each
    /// picture and says whether to go on.
    pub fn of_many(
        arrived: impl Fn() -> bool + Send + Sync + 'static,
        load: impl Fn(&[String], &(dyn Fn(Drawn) -> bool + Sync)) + Send + 'static,
    ) -> Self {
        Self::start(move |wishes, done, asked| {
            while let Ok(mut wish) = wishes.recv() {
                let now = asked.load(Ordering::Relaxed);
                if let Some(newer) = wishes.try_iter().last() {
                    wish = newer;
                }
                let take = |one: Drawn| {
                    done.send(vec![one]).is_ok()
                        && arrived()
                        && asked.load(Ordering::Relaxed) == now
                };
                load(&wish, &take);
            }
        })
    }

    fn start(
        work: impl FnOnce(Receiver<Vec<String>>, Sender<Vec<Drawn>>, Arc<AtomicUsize>) + Send + 'static,
    ) -> Self {
        let (wanted, wishes) = mpsc::channel();
        let (done, drawn) = mpsc::channel();
        let asked = Arc::new(AtomicUsize::new(0));
        let counter = asked.clone();
        let work = move || work(wishes, done, counter);
        let thread = thread::Builder::new().name("nimb-pictures".into()).spawn(work);
        report("start the thread for pictures", thread);
        Self { wanted, drawn, under_way: RefCell::default(), asked }
    }

    /// Everything that is needed now. What was asked for before and is not in it is forgotten.
    pub fn ask(&self, missing: Vec<String>) {
        let mut under_way = self.under_way.borrow_mut();
        if missing.iter().all(|key| under_way.contains(key)) {
            return;
        }
        *under_way = missing.iter().cloned().collect();
        self.asked.fetch_add(1, Ordering::Relaxed);
        // Fails only when the thread has ended, and then no picture can come.
        let _ = self.wanted.send(missing);
    }
}

/// Ends what is being loaded.
impl Drop for Painter {
    fn drop(&mut self) {
        self.asked.fetch_add(1, Ordering::Relaxed);
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::time::Duration;

    use super::*;

    fn entries(count: usize) -> Vec<Entry> {
        (0..count).map(|at| Entry { key: at.to_string(), ..Entry::default() }).collect()
    }

    fn dot(red: u8) -> SharedPixelBuffer<Rgba8Pixel> {
        SharedPixelBuffer::clone_from_slice(&[red, 0, 0, 255], 1, 1)
    }

    /// Waits until the thread has sent something.
    fn wait(gallery: &mut Gallery, painter: &Painter) {
        for _ in 0..200 {
            if gallery.take(painter) {
                return;
            }
            thread::sleep(Duration::from_millis(5));
        }
        panic!("no picture has come");
    }

    #[test]
    fn only_what_is_in_sight_is_drawn() {
        let mut gallery = Gallery::new(1000);
        let tiles = Tiles::grid(&[1000], 8, (40.0, 40.0), 0.0);
        gallery.show(entries(1000), tiles);
        let missing = gallery.fill(0.0, 200.0);
        assert_eq!(missing.len(), 48, "and the row after it");
        let painter = Painter::new(|| true, || Some(|key: &str| Some(dot(key.parse().ok()?))));
        painter.ask(missing);
        let mut left = 48;
        while left > 0 {
            wait(&mut gallery, &painter);
            let now = gallery.fill(0.0, 200.0);
            assert!(now.len() < left);
            left = now.len();
            painter.ask(now);
        }
        assert_eq!(painter.asked.load(Ordering::Relaxed), 1, "the rest was on its way");
        assert!(painter.under_way.borrow().is_empty());
        assert!(gallery.picture("47").is_some() && gallery.picture("48").is_none());
        let seen: Vec<_> = gallery.model().iter().filter(|tile| tile.index >= 0).collect();
        assert_eq!(seen.len(), 48);
        assert!(seen.iter().all(|tile| tile.picture.size().width == 1 && !tile.waits));
        assert_eq!(gallery.fill(4000.0, 200.0).len(), 56);
        assert!(gallery.model().iter().all(|tile| tile.index < 0 || tile.index >= 784));
    }

    #[test]
    fn a_new_wish_ends_the_old_one() {
        let painter = Painter::of_many(
            || true,
            |keys, take| {
                for key in keys {
                    thread::sleep(Duration::from_millis(5));
                    if !take((key.clone(), None)) {
                        return;
                    }
                }
            },
        );
        let keys = |from: usize, to: usize| (from..to).map(|at| at.to_string()).collect::<Vec<_>>();
        // What comes is waited for, because a busy computer makes every pause longer.
        let next = || painter.drawn.recv_timeout(Duration::from_secs(20)).unwrap();
        painter.ask(keys(0, 200));
        let mut came: Vec<_> = next().into_iter().map(|(key, _)| key).collect();
        painter.ask(keys(500, 502));
        while came.last().is_none_or(|key| key != "501") {
            came.extend(next().into_iter().map(|(key, _)| key));
        }
        assert!(came.len() < 100, "{}", came.len());
        assert_eq!(came[came.len() - 2..], ["500", "501"]);
    }

    #[test]
    fn one_tile_moves() {
        let mut gallery = Gallery::waiting(10);
        gallery.show(entries(4), Tiles::grid(&[4], 2, (40.0, 40.0), 0.0));
        gallery.pictures.insert("1".into(), Image::from_rgba8_premultiplied(dot(1)));
        gallery.fill(0.0, 100.0);
        let red = |gallery: &Gallery, at| {
            let picture = gallery.model().row_data(at).unwrap().picture;
            picture.to_rgba8_premultiplied().map_or(0, |pixels| pixels.as_slice()[0].r)
        };
        assert!(gallery.model().row_data(0).unwrap().waits);
        gallery.set_moving(Some((1, Image::from_rgba8_premultiplied(dot(9)))));
        assert_eq!(red(&gallery, 1), 9);
        gallery.fill(0.0, 100.0);
        assert_eq!(red(&gallery, 1), 9, "also after the list has moved");
        gallery.set_moving(None);
        assert_eq!(red(&gallery, 1), 1);
    }
}
