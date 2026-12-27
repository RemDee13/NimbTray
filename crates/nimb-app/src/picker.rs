//! The window for emoji. It exists only while it is open, and so do its list, its pictures and the
//! thread that reads them.

use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    fs,
    path::PathBuf,
    rc::Rc,
    sync::mpsc::{self, Receiver, Sender},
    thread,
    time::Duration,
};

use nimb_clipboard::{Board, Content, paste};
use nimb_core::{
    emoji::{self, List, Tone},
    files,
    layout::Rect,
    tiles::{Step, Tiles},
    wheel::centred,
};
use nimb_shell::{EmojiFont, Event, Screen};
use nimb_ui::{Heading, Picker as Window, PickerState, PickerTab, Tile};
use slint::{
    ComponentHandle, Image, Model, ModelRc, PlatformError, Rgba8Pixel, SharedPixelBuffer, Timer,
    TimerMode, VecModel, Weak,
};

use crate::{
    choices::edit,
    controller::{Controller, later},
    modules::report,
    wheel::type_soon,
};

/// One emoji per line, the last one first.
const RECENT: &str = "emoji-recent";
/// Two rows.
const MOST_RECENT: usize = 16;
const COLUMNS: usize = 8;
const TILE: f32 = 40.0;
/// Points of the picture in a tile.
const PICTURE: f32 = 26.0;
const HEADING: f32 = 24.0;
/// More tiles than ever fit into the window.
const SLOTS: usize = 96;
/// Points above and below the window whose pictures are there before they are seen.
const AHEAD: f32 = 40.0;
/// About 7 MB. The list has three times as many.
const MOST_PICTURES: usize = 640;
/// So many pictures come at once, because each arrival draws the window.
const BATCH: usize = 16;
/// Slightly longer than the fading in picker.slint.
const HIDE_DELAY: Duration = Duration::from_millis(150);

/// Where on which display something opens.
pub type Place = (Screen, f64, f64);

pub struct Picker {
    open: RefCell<Option<Open>>,
    /// `None` until the font was asked.
    version: Cell<Option<u16>>,
    folder: Option<PathBuf>,
    board: Board,
    hide: Timer,
}

/// An emoji and its picture, or nothing if it cannot be drawn.
type Drawn = (String, Option<SharedPixelBuffer<Rgba8Pixel>>);

struct Open {
    window: Window,
    list: List,
    russian: bool,
    tone: Tone,
    recent: Vec<String>,
    /// What each tile puts into the text, with the place in the list if it is there.
    shown: Vec<(String, Option<usize>)>,
    tiles: Tiles,
    slots: Rc<VecModel<Tile>>,
    pictures: HashMap<String, Image>,
    /// The emoji that waits for a skin tone.
    toned: Option<usize>,
    wanted: Sender<Vec<String>>,
    drawn: Receiver<Vec<Drawn>>,
}

impl Picker {
    pub fn new(folder: Option<PathBuf>, board: Board) -> Self {
        let (open, version) = (RefCell::default(), Cell::default());
        Self { open, version, folder, board, hide: Timer::default() }
    }

    pub fn is_open(&self) -> bool {
        self.open.borrow().is_some()
    }

    pub fn toggle(&self, controller: &Rc<Controller>) {
        if self.is_open() {
            self.close(controller, None);
        } else if let Some(place) = nimb_shell::pointer(controller.rest().window()) {
            self.open(controller, place);
        }
    }

    /// `place` is where its middle should be.
    pub fn open(&self, controller: &Rc<Controller>, place: Place) {
        if self.is_open() {
            return;
        }
        report("open the emoji", self.show(controller, place));
    }

    fn show(&self, controller: &Rc<Controller>, place: Place) -> Result<(), PlatformError> {
        let (screen, x, y) = place;
        let Some(version) = self.version.get().or_else(newest) else {
            eprintln!("cannot read the font with the emoji");
            return Ok(());
        };
        self.version.set(Some(version));
        let sample = controller.shows_samples();
        let window = Window::new()?;
        controller.dress(&window.global());
        window.set_fades_itself(!nimb_shell::FADES_WINDOWS);
        window.set_allowed(sample || can_type());
        window.set_tabs(ModelRc::from([PickerTab::Emoji]));
        connect(controller, &window);
        let theme = controller.theme();
        nimb_shell::set_bubbles(window.window(), theme.is_glass().into(), theme.is_dark());
        let size = (window.get_wide().into(), window.get_high().into());
        let mut place = centred((x, y), size, (screen.width, screen.height), screen.top_inset);
        if sample {
            // Beside the screen, where it is in nobody's way. One point of it has to be visible.
            place.x = screen.width - 1.0;
        }
        nimb_shell::place_on(window.window(), &screen, place);
        nimb_ui::settle(window.window());
        let side = (PICTURE * window.window().scale_factor()).round() as u32;
        let (wanted, drawn) = draw_beside(&window.as_weak(), side);
        let slots = Rc::new(VecModel::from(vec![Tile { index: -1, ..Tile::default() }; SLOTS]));
        window.set_tiles(ModelRc::from(slots.clone()));
        let mut open = Open {
            list: List::read(version),
            russian: controller.speaks_russian(),
            tone: controller.settings().picker.tone,
            recent: self.recent(),
            shown: Vec::new(),
            tiles: Tiles::default(),
            pictures: HashMap::new(),
            toned: None,
            window,
            slots,
            wanted,
            drawn,
        };
        open.search();
        nimb_shell::set_opacity(open.window.window(), 0.0);
        nimb_shell::prepare_banner(open.window.window());
        open.window.show()?;
        if !sample {
            nimb_shell::watch_presses(open.window.window(), true);
            nimb_shell::take_keyboard(open.window.window());
        }
        open.window.invoke_start();
        open.window.set_open(true);
        self.open.replace(Some(open));
        Ok(())
    }

    pub fn hide(&self) {
        // Hiding a window that is already hidden is harmless.
        let _ = self.open.take().map(|open| open.window.hide());
    }

    /// `text` goes into the application in front as soon as the window is gone.
    fn close(&self, controller: &Rc<Controller>, text: Option<String>) {
        let open = self.open.borrow();
        // It may be closing already, and what was picked must not be forgotten.
        let Some(open) = open.as_ref().filter(|_| !self.hide.running()) else { return };
        nimb_shell::watch_presses(open.window.window(), false);
        open.window.set_open(false);
        let weak = Rc::downgrade(controller);
        let text = Cell::new(text);
        self.hide.start(TimerMode::SingleShot, controller.takes(HIDE_DELAY), move || {
            let Some(controller) = weak.upgrade() else { return };
            controller.picker().hide();
            if let Some(text) = text.take() {
                type_soon(&weak, move || nimb_shell::type_text(&text));
            }
        });
    }

    /// The user may have allowed it in the system settings.
    pub fn show_access(&self) {
        if let Some(open) = &*self.open.borrow() {
            open.window.set_allowed(can_type());
        }
    }

    fn pick(&self, controller: &Rc<Controller>, index: usize) {
        let text = {
            let open = self.open.borrow();
            open.as_ref().and_then(|open| Some(open.shown.get(index)?.0.clone()))
        };
        if let Some(text) = text {
            self.insert(controller, text);
        }
    }

    fn pick_tone(&self, controller: &Rc<Controller>, index: usize) {
        let Some(tone) = Tone::ALL.get(index).copied() else { return };
        let text = {
            let mut open = self.open.borrow_mut();
            let Some(open) = open.as_mut() else { return };
            let Some(at) = open.toned.take() else { return };
            open.tone = tone;
            open.window.set_toned(-1);
            open.list.emoji[at].with(tone)
        };
        edit(&Rc::downgrade(controller), |settings| settings.picker.tone = tone);
        self.insert(controller, text);
    }

    fn insert(&self, controller: &Rc<Controller>, text: String) {
        // The second half of a double press.
        if self.hide.running() {
            return;
        }
        let mut recent = self.recent();
        emoji::remember(&mut recent, &text, MOST_RECENT);
        self.keep_recent(&recent);
        if !can_type() {
            let copied = report("copy the emoji", paste::put(&self.board, &Content::text(text)));
            if let Some(open) = &*self.open.borrow() {
                open.window.set_copied(copied.is_some());
            }
            return;
        }
        if controller.settings().picker.close_after {
            return self.close(controller, Some(text));
        }
        if let Some(open) = &mut *self.open.borrow_mut() {
            open.follow_tone();
            nimb_shell::return_keyboard(open.window.window());
        }
        type_soon(&Rc::downgrade(controller), move || nimb_shell::type_text(&text));
    }

    fn change(&self, action: impl FnOnce(&mut Open)) {
        if let Some(open) = &mut *self.open.borrow_mut() {
            action(open);
        }
    }

    fn recent(&self) -> Vec<String> {
        let Some(folder) = &self.folder else { return Vec::new() };
        // Without the file nothing was used yet.
        let text = fs::read_to_string(folder.join(RECENT)).unwrap_or_default();
        text.lines().take(MOST_RECENT).map(str::to_owned).collect()
    }

    fn keep_recent(&self, recent: &[String]) {
        let Some(folder) = &self.folder else { return };
        let path = folder.join(RECENT);
        let kept = if recent.is_empty() {
            files::remove_if_exists(&path)
        } else {
            files::write_atomic(&path, (recent.join("\n") + "\n").as_bytes())
        };
        report("remember the emoji", kept);
    }

    pub fn has_recent(&self) -> bool {
        self.folder.as_ref().is_some_and(|folder| folder.join(RECENT).exists())
    }

    pub fn forget_recent(&self) {
        self.keep_recent(&[]);
    }
}

impl Open {
    /// Shows what fits the text in the field, or everything.
    fn search(&mut self) {
        let query = self.window.get_query();
        let toned = |at: usize| (self.list.emoji[at].with(self.tone), Some(at));
        let sections = if query.trim().is_empty() {
            let known = |text: &String| (text.clone(), self.list.find(text));
            self.shown = self.recent.iter().map(known).collect();
            self.shown.extend((0..self.list.emoji.len()).map(toned));
            let groups = self.list.groups.iter().map(ExactSizeIterator::len);
            std::iter::once(self.recent.len()).chain(groups).collect()
        } else {
            self.shown = self.list.search(&query).into_iter().map(toned).collect();
            vec![self.shown.len()]
        };
        let heading = if sections.len() > 1 { HEADING } else { 0.0 };
        self.tiles = Tiles::grid(&sections, COLUMNS, (TILE, TILE), heading);
        let headings = self.tiles.sections.iter().zip(&sections).enumerate();
        let headings = headings.filter(|(_, (_, count))| heading > 0.0 && **count > 0);
        let headings = headings.map(|(name, (y, _))| Heading { name: number(name), y: *y });
        self.window.set_headings(ModelRc::from(&*headings.collect::<Vec<_>>()));
        self.window.set_content_height(self.tiles.height);
        let empty = self.shown.is_empty();
        self.window.set_state(if empty { PickerState::Nothing } else { PickerState::List });
        self.window.set_hot(-1);
        self.window.invoke_scroll_to(0.0);
        self.fill();
    }

    /// After another skin tone was chosen, without moving anything.
    fn follow_tone(&mut self) {
        for (text, at) in self.shown.iter_mut().skip(self.recent.len()) {
            if let Some(at) = at {
                *text = self.list.emoji[*at].with(self.tone);
            }
        }
        self.fill();
    }

    /// Gives the window the tiles that it shows now, and asks for the pictures that are missing.
    fn fill(&mut self) {
        let (top, height) = (self.window.get_top(), self.window.get_visible_height());
        let visible = self.tiles.visible(top - AHEAD, top + height.max(TILE) + AHEAD);
        let mut missing = Vec::new();
        let mut used = [false; SLOTS];
        for index in visible.clone().take(SLOTS) {
            let (text, at) = &self.shown[index];
            let picture = self.pictures.get(text);
            if picture.is_none() {
                missing.push(text.clone());
            }
            let place = self.tiles.places[index];
            let emoji = at.map(|at| &self.list.emoji[at]);
            let tile = Tile {
                index: number(index),
                x: place.x,
                y: place.y,
                width: place.width,
                height: place.height,
                label: emoji.map_or(&**text, |emoji| emoji.name(self.russian)).into(),
                picture: picture.cloned().unwrap_or_default(),
                more: emoji.is_some_and(emoji::Emoji::has_tones),
                ..Tile::default()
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
        if let Some(at) = self.toned {
            missing.extend(self.show_tones(at));
        }
        let section = self.tiles.section(top + HEADING / 2.0);
        self.window.set_group(number(section));
        if !missing.is_empty() {
            // Fails only when the thread has ended, and then no picture can come.
            let _ = self.wanted.send(missing);
        }
        if self.pictures.len() > MOST_PICTURES {
            let seen: Vec<_> = visible.map(|index| &self.shown[index].0).collect();
            self.pictures.retain(|text, _| seen.contains(&text));
        }
    }

    /// Returns those without a picture.
    fn show_tones(&self, at: usize) -> Vec<String> {
        let texts = Tone::ALL.map(|tone| self.list.emoji[at].with(tone));
        let pictures = texts.iter().map(|text| self.pictures.get(text).cloned());
        self.window.set_tones(ModelRc::from(
            &*pictures.map(Option::unwrap_or_default).collect::<Vec<Image>>(),
        ));
        texts.into_iter().filter(|text| !self.pictures.contains_key(text)).collect()
    }

    fn offer_tones(&mut self, index: usize) {
        let Some((_, Some(at))) = self.shown.get(index) else { return };
        let place = self.tiles.places[index];
        self.toned = Some(*at);
        self.window.set_toned_x(place.x + place.width / 2.0);
        self.window.set_toned_y(place.y);
        self.window.set_toned(number(index));
        self.fill();
    }

    /// New pictures are there.
    fn take(&mut self) {
        let mut any = false;
        while let Ok(drawn) = self.drawn.try_recv() {
            any = true;
            // One that cannot be drawn stays empty and is not asked for again.
            let image = |picture: Option<_>| picture.map(Image::from_rgba8_premultiplied);
            let drawn = drawn.into_iter();
            self.pictures.extend(drawn.map(|(text, one)| (text, image(one).unwrap_or_default())));
        }
        if any {
            self.fill();
        }
    }

    fn step(&mut self, right: i32, down: i32) {
        let Ok(hot) = usize::try_from(self.window.get_hot()) else {
            if right + down > 0 && !self.shown.is_empty() {
                self.choose(0);
            }
            return;
        };
        let step = match (right, down) {
            (1.., _) => Step::Right,
            (..=-1, _) => Step::Left,
            (_, 1..) => Step::Down,
            _ => Step::Up,
        };
        let next = self.tiles.step(hot, step);
        if next == hot && step == Step::Up {
            // Back to the text.
            self.window.set_hot(-1);
        } else {
            self.choose(next);
        }
    }

    fn choose(&mut self, index: usize) {
        let place = self.tiles.places[index];
        self.window.set_hot(number(index));
        // The first row brings its heading with it.
        let top = if place.y <= HEADING { 0.0 } else { place.y };
        self.window.invoke_reveal(top, place.y + place.height);
        self.fill();
    }

    fn go_to_group(&mut self, group: usize) {
        if let Some(top) = self.tiles.sections.get(group) {
            self.window.invoke_scroll_to(*top);
            self.fill();
        }
    }
}

fn number(index: usize) -> i32 {
    i32::try_from(index).unwrap_or(i32::MAX)
}

fn can_type() -> bool {
    nimb_shell::TYPES && nimb_shell::keys_allowed()
}

/// The newest version of which the system has the emoji.
fn newest() -> Option<u16> {
    let font = EmojiFont::open()?;
    emoji::samples().into_iter().find(|(_, text)| font.knows(text)).map(|(version, _)| version)
}

/// Starts the thread that reads pictures. It ends when the sender is gone, so with the window.
fn draw_beside(window: &Weak<Window>, side: u32) -> (Sender<Vec<String>>, Receiver<Vec<Drawn>>) {
    let (wanted, wishes) = mpsc::channel::<Vec<String>>();
    let (done, drawn) = mpsc::channel();
    let window = window.clone();
    let work = move || {
        let Some(font) = EmojiFont::open() else { return };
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
            let some = some.map(|text| {
                let picture = font.draw(&text, side);
                (text, picture)
            });
            // Both fail only when the window is gone.
            if done.send(some.collect()).is_err()
                || window.upgrade_in_event_loop(|window| window.invoke_arrived()).is_err()
            {
                return;
            }
        }
    };
    let thread = thread::Builder::new().name("nimb-emoji".into()).spawn(work);
    report("start the thread for pictures", thread);
    (wanted, drawn)
}

fn connect(controller: &Rc<Controller>, window: &Window) {
    let weak = Rc::downgrade(controller);
    let shown = window.as_weak();
    window.on_moved(move |x, y, width, height, radius| {
        if let Some(window) = shown.upgrade() {
            let rect =
                Rect { x: x.into(), y: y.into(), width: width.into(), height: height.into() };
            nimb_shell::move_bubble(window.window(), 0, rect, radius.into());
        }
    });
    let shown = window.as_weak();
    window.on_seen_changed(move |seen| {
        if let Some(window) = shown.upgrade() {
            nimb_shell::set_opacity(window.window(), seen.into());
        }
    });
    let on = |action: fn(&Picker, &Rc<Controller>, usize)| {
        let weak = weak.clone();
        move |index: i32| {
            if let Ok(index) = index.try_into() {
                later(&weak, move |controller| action(controller.picker(), controller, index));
            }
        }
    };
    window.on_picked(on(Picker::pick));
    window.on_picked_tone(on(Picker::pick_tone));
    window.on_held(on(|this, _, index| this.change(|open| open.offer_tones(index))));
    window.on_go_to_group(on(|this, _, group| this.change(|open| open.go_to_group(group))));
    let act = |action: fn(&mut Open)| {
        let weak = weak.clone();
        move || later(&weak, move |controller| controller.picker().change(action))
    };
    window.on_searched(act(Open::search));
    window.on_scrolled(act(Open::fill));
    window.on_arrived(act(Open::take));
    window.on_step({
        let weak = weak.clone();
        move |right, down| {
            later(&weak, move |controller| {
                controller.picker().change(|open| open.step(right, down));
            });
        }
    });
    window.on_allow({
        let weak = weak.clone();
        move || later(&weak, |controller| controller.allow_keys())
    });
    let close = move || {
        later(&weak, |controller| controller.picker().close(controller, None));
    };
    window.on_dismissed(close.clone());
    nimb_shell::on_event(window.window(), move |event| {
        if event == Event::PressedOutside {
            close();
        }
    });
}
