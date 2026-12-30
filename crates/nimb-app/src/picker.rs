//! The window for emoji, moving pictures, photos and stickers. It exists only while it is open, and
//! so do its lists, its pictures and the threads that read them.

use std::{
    cell::{Cell, RefCell},
    path::PathBuf,
    rc::Rc,
    time::Duration,
};

use nimb_clipboard::{Board, Content, paste};
use nimb_core::{layout::Rect, stickers::Stickers, wheel::centred};
use nimb_pictures::{Network, Service};
use nimb_shell::{DragItem, Event, Screen};
use nimb_ui::{Picker as Window, PickerTab};
use slint::{ComponentHandle, ModelRc, PlatformError, Timer, TimerMode};

use crate::{
    controller::{Controller, later},
    emoji_tab::{self, Emoji},
    gallery::{Gallery, number},
    modules::report,
    recent::Recent,
    sticker_tab::{self, StickerSets, Words},
    web_tab::{Keys, Web},
    wheel::type_soon,
};

const RECENT_EMOJI: &str = "emoji-recent";
const RECENT_STICKERS: &str = "sticker-recent";
/// One folder in it for each set.
const STICKERS: &str = "stickers";
/// Slightly longer than the fading in picker.slint.
const HIDE_DELAY: Duration = Duration::from_millis(150);
/// Pastes on every Mac, also with a Russian keyboard.
const PASTE: &str = "cmd+V";
/// How often the button of the mouse is looked at while something may be dragged here.
const RELEASE: Duration = Duration::from_millis(60);
/// The application in front has read the clipboard by then.
const LENT_FOR: Duration = Duration::from_millis(1500);

/// Where on which display something opens.
pub type Place = (Screen, f64, f64);

/// What goes into the application in front.
#[derive(Clone)]
pub enum Pick {
    Text(String),
    /// Goes over the clipboard, because there is no other way.
    Content(Content),
}

/// What the window shows. Only the open tab exists.
pub trait Tab {
    fn gallery(&self) -> &Gallery;
    /// Shows what fits the text in the field, or everything.
    fn search(&mut self, window: &Window);
    /// Gives the window the tiles that it shows now, and asks for the pictures that are missing.
    fn fill(&mut self, window: &Window);
    /// Something from another thread is there.
    fn take(&mut self, window: &Window) -> Option<Pick>;
    fn pick(&mut self, window: &Window, index: usize) -> Option<Pick>;
    /// The pointer is over a tile, or over none.
    fn point(&mut self, _: &Window, _: Option<usize>) {}
    /// More about a tile that was pressed for longer. False if there is nothing.
    fn offer(&mut self, _: &Window, _: usize) -> bool {
        false
    }
    fn pick_offered(&mut self, _: &Window, _: usize) -> Option<Pick> {
        None
    }
    /// The room above the first row that belongs to it.
    fn heading(&self) -> f32 {
        0.0
    }
    fn go_to(&mut self, _: &Window, _group: usize) {}
    fn go_to_set(&mut self, _: &Window, _: usize) {}
    fn shown_set(&self) -> Option<String> {
        None
    }
    fn show_file(&mut self) -> bool {
        false
    }
    fn remove(&mut self, _: &Window) {}
    /// Something is held over the window. Returns whether it can be dropped here.
    fn hold_over(&mut self, _: &Window, _over: bool) -> bool {
        false
    }
    fn drop_in(&mut self, _: &Window, _: Vec<DragItem>) {}
    fn turn_on(&mut self, _: &Window) {}
    fn take_key(&mut self, _: &Window, _: &str) {}
    /// Whom it asks.
    fn service(&self) -> Option<Service> {
        None
    }
}

pub struct Picker {
    open: RefCell<Option<Open>>,
    /// `None` until the font was asked.
    version: Cell<Option<u16>>,
    folder: Option<PathBuf>,
    board: Board,
    hide: Timer,
    /// The set of stickers that was shown last.
    set: RefCell<Option<String>>,
    /// The user has gone to the page of a service or chooses a file, and comes back.
    is_away: Cell<bool>,
    give_back: Timer,
    /// Runs only from a press beside the stickers until its end.
    release: Timer,
}

struct Open {
    window: Window,
    tab: Box<dyn Tab>,
}

/// What a thread calls when it has something for the window. False if the window is gone.
pub fn arrives(window: &Window) -> impl Fn() -> bool + Send + Sync + 'static {
    let window = window.as_weak();
    move || window.upgrade_in_event_loop(|window| window.invoke_arrived()).is_ok()
}

impl Picker {
    pub fn new(folder: Option<PathBuf>, board: Board) -> Self {
        Self {
            open: RefCell::default(),
            version: Cell::default(),
            folder,
            board,
            hide: Timer::default(),
            set: RefCell::default(),
            is_away: Cell::default(),
            give_back: Timer::default(),
            release: Timer::default(),
        }
    }

    pub fn is_open(&self) -> bool {
        self.open.borrow().is_some()
    }

    pub fn toggle(&self, controller: &Rc<Controller>, tab: PickerTab) {
        if self.is_open() {
            self.close(controller, None);
        } else if let Some(place) = nimb_shell::pointer(controller.rest().window()) {
            self.open(controller, place, tab);
        }
    }

    /// `place` is where its middle should be.
    pub fn open(&self, controller: &Rc<Controller>, place: Place, tab: PickerTab) {
        if self.is_open() {
            return;
        }
        report("open the emoji", self.show(controller, place, tab));
    }

    fn show(
        &self,
        controller: &Rc<Controller>,
        place: Place,
        tab: PickerTab,
    ) -> Result<(), PlatformError> {
        let (screen, x, y) = place;
        let sample = controller.shows_samples();
        let window = Window::new()?;
        controller.dress(&window.global());
        window.set_fades_itself(!nimb_shell::FADES_WINDOWS);
        window.set_allowed(sample || can_type());
        window.set_tabs(ModelRc::from([
            PickerTab::Emoji,
            PickerTab::Gifs,
            PickerTab::Photos,
            PickerTab::Stickers,
        ]));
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
        self.is_away.set(false);
        let Some(tab) = self.start(controller, &window, tab) else { return Ok(()) };
        let window = window.clone_strong();
        nimb_shell::set_opacity(window.window(), 0.0);
        nimb_shell::prepare_banner(window.window());
        // After the way to a web page or into a text, its field has to work again.
        nimb_shell::take_keys_on_press(window.window());
        window.show()?;
        if !sample {
            nimb_shell::once_there(&window, |window| {
                nimb_shell::watch_presses(window.window(), true);
                nimb_shell::take_keyboard(window.window());
            });
        }
        window.invoke_start();
        window.set_open(true);
        self.open.replace(Some(Open { window, tab }));
        Ok(())
    }

    /// Fills the window with a tab.
    fn start(
        &self,
        controller: &Rc<Controller>,
        window: &Window,
        tab: PickerTab,
    ) -> Option<Box<dyn Tab>> {
        window.set_tab(tab);
        window.set_held(-1);
        window.set_getting(false);
        window.set_headings(ModelRc::default());
        window.set_sets(ModelRc::default());
        let web = |service| {
            let folder = self.folder.clone();
            Box::new(Web::new(controller, window, service, Network::default(), folder))
        };
        let tab: Box<dyn Tab> = match tab {
            PickerTab::Emoji => {
                let Some(version) = self.version.get().or_else(emoji_tab::newest) else {
                    nimb_core::log_error!("cannot read the font with the emoji");
                    return None;
                };
                self.version.set(Some(version));
                Box::new(Emoji::new(controller, window, self.recent_emoji(), version))
            }
            PickerTab::Gifs => web(Service::Giphy),
            PickerTab::Photos => web(Service::Pexels),
            PickerTab::Stickers => {
                let words = Words { recent: window.get_recent(), mine: window.get_mine() };
                let shown = self.set.borrow().clone();
                Box::new(StickerSets::new(
                    window,
                    self.stickers()?,
                    self.recent_stickers(),
                    words,
                    shown,
                ))
            }
        };
        window.set_tiles(tab.gallery().model());
        let mut open = Open { window: window.clone_strong(), tab };
        open.search();
        // The drops of the clipboard go into the sets.
        nimb_shell::accept_drags(window.window(), window.get_tab() == PickerTab::Stickers);
        Some(open.tab)
    }

    fn change_tab(&self, controller: &Rc<Controller>, tab: PickerTab) {
        let Some(mut open) = self.open.take() else { return };
        self.set.replace(open.tab.shown_set().or(self.set.take()));
        self.is_away.set(false);
        open.window.set_query("".into());
        if let Some(new) = self.start(controller, &open.window, tab) {
            open.tab = new;
        }
        open.window.invoke_start();
        self.open.replace(Some(open));
    }

    pub fn hide(&self) {
        // Hiding a window that is already hidden is harmless.
        let open = self.open.take();
        if let Some(open) = &open {
            self.set.replace(open.tab.shown_set().or(self.set.take()));
        }
        let _ = open.map(|open| open.window.hide());
    }

    /// `pick` goes into the application in front as soon as the window is gone.
    fn close(&self, controller: &Rc<Controller>, pick: Option<Pick>) {
        let open = self.open.borrow();
        // It may be closing already, and what was picked must not be forgotten.
        let Some(open) = open.as_ref().filter(|_| !self.hide.running()) else { return };
        nimb_shell::watch_presses(open.window.window(), false);
        open.window.set_open(false);
        let weak = Rc::downgrade(controller);
        let pick = Cell::new(pick);
        self.hide.start(TimerMode::SingleShot, controller.takes(HIDE_DELAY), move || {
            let Some(controller) = weak.upgrade() else { return };
            controller.picker().hide();
            if let Some(pick) = pick.take() {
                controller.picker().put(&controller, pick);
            }
        });
    }

    /// The user has pressed somewhere else. That closes the window, unless a sticker is dragged
    /// from there.
    fn pressed_outside(&self, controller: &Rc<Controller>) {
        if self.is_away.get() {
            return;
        }
        let takes = |open: &Open| open.window.get_tab() == PickerTab::Stickers;
        if !self.open.borrow().as_ref().is_some_and(takes) {
            return self.close(controller, None);
        }
        let weak = Rc::downgrade(controller);
        let (_, before) = nimb_shell::press_state();
        self.release.start(TimerMode::Repeated, RELEASE, move || {
            let (down, drags) = nimb_shell::press_state();
            if down {
                return;
            }
            let Some(controller) = weak.upgrade() else { return };
            controller.picker().release.stop();
            if drags == before {
                controller.picker().close(&controller, None);
            }
        });
    }

    /// The user may have allowed it in the system settings.
    pub fn show_access(&self) {
        if let Some(open) = &*self.open.borrow() {
            open.window.set_allowed(can_type());
        }
    }

    fn insert(&self, controller: &Rc<Controller>, pick: Pick) {
        // The second half of a double press.
        if self.hide.running() {
            return;
        }
        if !can_type() && !controller.shows_samples() {
            let content = match pick {
                Pick::Text(text) => Content::text(text),
                Pick::Content(content) => content,
            };
            let copied = report("copy the emoji", paste::put(&self.board, &content));
            if let Some(open) = &*self.open.borrow() {
                open.window.set_copied(copied.is_some());
            }
            return;
        }
        if controller.settings().picker.close_after {
            return self.close(controller, Some(pick));
        }
        if let Some(open) = &*self.open.borrow() {
            nimb_shell::return_keyboard(open.window.window());
        }
        self.put(controller, pick);
    }

    fn put(&self, controller: &Rc<Controller>, pick: Pick) {
        let weak = Rc::downgrade(controller);
        let content = match pick {
            Pick::Text(text) => return type_soon(&weak, move || nimb_shell::type_text(&text)),
            Pick::Content(content) => content,
        };
        let own = weak.clone();
        type_soon(&weak, move || {
            let (Some(controller), Ok(keys)) = (own.upgrade(), PASTE.parse()) else { return true };
            let board = controller.picker().board.clone();
            let Some(lent) = report("copy the picture", paste::lend(&board, &content)) else {
                return true;
            };
            let pressed = nimb_shell::press_keys(&keys);
            if pressed {
                let lent = Cell::new(Some(lent));
                let give_back = move || {
                    if let Some(lent) = lent.take() {
                        report("bring back the clipboard", lent.give_back(&board));
                    }
                };
                controller.picker().give_back.start(TimerMode::SingleShot, LENT_FOR, give_back);
            }
            pressed
        });
    }

    /// Lets the tab do something, and puts what comes out of it into the application in front.
    fn act(&self, controller: &Rc<Controller>, action: impl FnOnce(&mut Open) -> Option<Pick>) {
        let pick = self.open.borrow_mut().as_mut().and_then(action);
        if let Some(pick) = pick {
            self.insert(controller, pick);
        }
    }

    fn change(&self, action: impl FnOnce(&mut Open)) {
        if let Some(open) = &mut *self.open.borrow_mut() {
            action(open);
        }
    }

    fn recent_emoji(&self) -> Recent {
        Recent::new(self.folder.as_ref(), RECENT_EMOJI, emoji_tab::MOST_RECENT)
    }

    fn recent_stickers(&self) -> Recent {
        Recent::new(self.folder.as_ref(), RECENT_STICKERS, sticker_tab::MOST_RECENT)
    }

    /// `None` in a demo, which keeps nothing.
    pub fn stickers(&self) -> Option<Stickers> {
        Some(Stickers::new(self.folder.as_ref()?.join(STICKERS)))
    }

    pub fn keys(&self) -> Keys {
        Keys::new(self.folder.clone())
    }

    pub fn has_recent(&self) -> bool {
        !self.recent_emoji().is_empty() || !self.recent_stickers().is_empty()
    }

    pub fn forget_recent(&self) {
        self.recent_emoji().write(&[]);
        self.recent_stickers().write(&[]);
    }
}

impl Open {
    /// Shows what fits the text in the field, or everything.
    fn search(&mut self) {
        let Self { window, tab } = self;
        tab.search(window);
        window.set_content_height(tab.gallery().tiles().height);
        window.set_hot(-1);
        window.invoke_scroll_to(0.0);
        tab.fill(window);
    }

    fn offer(&mut self, index: usize) {
        if !self.tab.offer(&self.window, index) {
            return;
        }
        let Some(place) = self.tab.gallery().tiles().places.get(index).copied() else { return };
        self.window.set_held_x(place.x + place.width / 2.0);
        self.window.set_held_y(place.y);
        self.window.set_held(number(index));
        self.tab.fill(&self.window);
    }

    fn step(&mut self, right: i32, down: i32) {
        let gallery = self.tab.gallery();
        let Some(index) = gallery.step(self.window.get_hot(), right, down) else {
            // Back to the text.
            return self.window.set_hot(-1);
        };
        let place = gallery.tiles().places[index];
        self.window.set_hot(number(index));
        let top = if place.y <= self.tab.heading() { 0.0 } else { place.y };
        self.window.invoke_reveal(top, place.y + place.height);
        self.tab.fill(&self.window);
        self.tab.point(&self.window, Some(index));
    }
}

fn can_type() -> bool {
    nimb_shell::TYPES && nimb_shell::keys_allowed()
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
    let on = |action: fn(&mut Open, usize) -> Option<Pick>| {
        let weak = weak.clone();
        move |index: i32| {
            if let Ok(index) = index.try_into() {
                later(&weak, move |controller| {
                    controller.picker().act(controller, |open| action(open, index));
                });
            }
        }
    };
    window.on_picked(on(|open, index| open.tab.pick(&open.window, index)));
    window.on_picked_tone(on(|open, index| {
        open.window.set_held(-1);
        open.tab.pick_offered(&open.window, index)
    }));
    window.on_moved_to_set(on(|open, index| {
        open.window.set_held(-1);
        open.tab.pick_offered(&open.window, index)
    }));
    window.on_offer(on(|open, index| {
        open.offer(index);
        None
    }));
    window.on_go_to_group(on(|open, group| {
        open.tab.go_to(&open.window, group);
        None
    }));
    window.on_go_to_set(on(|open, set| {
        open.tab.go_to_set(&open.window, set);
        None
    }));
    let act = |action: fn(&mut Open) -> Option<Pick>| {
        let weak = weak.clone();
        move || later(&weak, move |controller| controller.picker().act(controller, action))
    };
    window.on_arrived(act(|open| open.tab.take(&open.window)));
    window.on_searched(act(|open| {
        open.search();
        None
    }));
    window.on_scrolled(act(|open| {
        open.tab.fill(&open.window);
        None
    }));
    window.on_retry(act(|open| {
        open.search();
        None
    }));
    window.on_turn_on(act(|open| {
        open.tab.turn_on(&open.window);
        open.window.invoke_start();
        None
    }));
    window.on_change_key(act(|open| {
        open.window.set_state(nimb_ui::PickerState::NoKey);
        open.window.invoke_start();
        None
    }));
    window.on_show_file(act(|open| {
        open.window.set_held(-1);
        if !open.tab.show_file() {
            nimb_core::log_error!("cannot show the file");
        }
        None
    }));
    window.on_remove(act(|open| {
        open.window.set_held(-1);
        open.tab.remove(&open.window);
        None
    }));
    window.on_open_home(act(|open| {
        if open.tab.service().is_some_and(|service| !nimb_shell::open_link(service.home())) {
            nimb_core::log_error!("cannot open a web page");
        }
        None
    }));
    window.on_get_key({
        let weak = weak.clone();
        move || {
            later(&weak, |controller| {
                let picker = controller.picker();
                picker.change(|open| {
                    let page = open.tab.service().map(Service::key_page);
                    picker.is_away.set(page.is_some_and(nimb_shell::open_link));
                });
            });
        }
    });
    window.on_key_typed({
        let weak = weak.clone();
        move |key| {
            later(&weak, move |controller| {
                controller.picker().is_away.set(false);
                controller.picker().change(|open| {
                    open.tab.take_key(&open.window, &key);
                    open.window.invoke_start();
                });
            });
        }
    });
    window.on_pointed({
        let weak = weak.clone();
        move |index| {
            let index = usize::try_from(index).ok();
            later(&weak, move |controller| {
                controller.picker().change(|open| open.tab.point(&open.window, index));
            });
        }
    });
    window.on_pick_tab({
        let weak = weak.clone();
        move |tab| {
            later(&weak, move |controller| controller.picker().change_tab(controller, tab));
        }
    });
    window.on_add({
        let weak = weak.clone();
        move || later(&weak, add_files)
    });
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
    let close = {
        let weak = weak.clone();
        move || later(&weak, |controller| controller.picker().close(controller, None))
    };
    window.on_dismissed(close);
    nimb_shell::on_event(window.window(), move |event| match event {
        Event::PressedOutside => {
            later(&weak, |controller| controller.picker().pressed_outside(controller));
        }
        // The user is back from the page of a service or from choosing a file.
        Event::Keyboard(true) => {
            if let Some(controller) = weak.upgrade() {
                controller.picker().is_away.set(false);
            }
        }
        Event::DragOver(over) => later(&weak, move |controller| {
            controller.picker().change(|open| {
                let takes = open.tab.hold_over(&open.window, over);
                open.window.set_dropping(takes);
            });
        }),
        Event::Dropped(items) => later(&weak, move |controller| {
            controller.picker().change(|open| {
                open.window.set_dropping(false);
                open.tab.drop_in(&open.window, items);
            });
        }),
        _ => {}
    });
}

/// Lets the user choose pictures for the open set, or folders with pictures.
fn add_files(controller: &Rc<Controller>) {
    let own = std::env::home_dir().map(|home| home.join("Pictures")).unwrap_or_default();
    // The other window takes the keyboard and all presses.
    controller.picker().is_away.set(true);
    let weak = Rc::downgrade(controller);
    nimb_shell::choose_pictures(&own, move |paths| {
        later(&weak, move |controller| {
            controller.picker().is_away.set(false);
            controller.picker().change(|open| {
                nimb_shell::take_keyboard(open.window.window());
                let files = paths.into_iter().map(DragItem::File).collect();
                open.tab.drop_in(&open.window, files);
            });
        });
    });
}
