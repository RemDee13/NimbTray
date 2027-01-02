//! Opens, closes and dresses the panel.

use std::{
    cell::{Cell, Ref, RefCell},
    io,
    path::{Path, PathBuf},
    rc::{Rc, Weak},
    sync::Arc,
    thread,
    time::{Duration, Instant, SystemTime},
};

use nimb_calendar::{
    System,
    samples::{Samples, State as SampleState},
};
use nimb_clipboard::shelf::Item;
use nimb_controls::audio::{self, Microphones};
use nimb_core::{
    language::Language,
    layout::{self, Display, Placement, Rect, ShellStyle, place_zoomed},
    log, log_error, log_event,
    look::{Colour, Look},
    notice::{Size, Stage},
    panel::{FirstPage, Monitor, OnDisplay, PanelRules},
    presenting::Presenting,
    settings::{KeyAction, Modules as Functions, OnPress, Settings, Spot, Trigger},
    theme::Theme as ThemeChoice,
    version::Version,
    wheel,
};
use nimb_shell::{
    Backdrop, BackdropKind, BarPress, DragItem, Event, HotKey, PointerWatch, QuietWatch, Screen,
};
use nimb_ui::{
    Awake, Calculator, Calendar, Clips, Controls, Countdown, Home, Island, Limits, Live, Load,
    Notes as NotesPage, NoticeWords, Options as SettingsOptions, PageKind, Pages, Panel,
    PasteProblem, PickerTab, Rest, Settings as SettingsWindow, SettingsPage, Shelf, SlotKind,
    Speed, SpeedState, Theme, Tray, Typing, Windows,
};
use nimb_update::handover;
use slint::{Color, ComponentHandle, Image, Model, ModelRc, PlatformError, Timer, TimerMode};

use crate::{
    bar,
    bar_menu::{Menu, SAME_PRESS},
    calendar,
    choices::{self, gauge_kind, theme_kind},
    cleaning::Cleaner,
    countdown::State,
    demo,
    describing::Describing,
    hotkeys::HotKeys,
    languages::Languages,
    layout_options,
    layouts::{self, Layouts},
    looking::Looking,
    messages, mixer,
    modules::{self, COPIED_DELAY, MenuView, Modules},
    news,
    notices::{Button, Notice, Notices, Source},
    options::{Options, Popup},
    picker::Picker,
    pictures::Pictures,
    presenting::{self, Presenter},
    presenting_options, program_options, quick,
    reading::{self, Picture, Reading},
    search::Search,
    search_options, settings_window,
    signs::Signs,
    translation_options, tray,
    typing::{self, KEYBOARD_DELAY, Typed},
    updates::Updates,
    wheel::Wheel,
};

/// Long enough to cross the menu bar between the top edge and the panel.
const CLOSE_DELAY: Duration = Duration::from_millis(400);
/// Slightly longer than the closing animation in panel.slint.
const HIDE_DELAY: Duration = Duration::from_millis(240);
/// Until then the system may not have told yet that a window can be seen.
const SEEN_AFTER: Duration = Duration::from_millis(500);
/// Elsewhere nobody says whether a window can be seen.
const TELLS_WHAT_IS_SEEN: bool = cfg!(target_os = "macos");
/// Slightly longer than the animation of the island in island.slint.
const SHRINK_DELAY: Duration = Duration::from_millis(240);
/// The part of such a delay that does not depend on the speed of the movements.
const SPARE: Duration = Duration::from_millis(40);
/// How long the panel stays to be looked at after the hand has let go of a slider.
const LOOK_STAYS: Duration = Duration::from_secs(2);
/// Between the panel and a slider that must not be covered.
const SLIDER_MARGIN: f64 = 28.0;
/// The system reports a change a moment before it is complete.
const COVER_PAUSE: Duration = Duration::from_millis(600);
/// A game may hide the menu bar only when it has loaded, and that comes without an event.
const COVER_AGAIN: Duration = Duration::from_secs(5);
/// Longer than the pasting, the cross for a picture and the cleaning need to begin.
const INSTALL_PAUSE: Duration = Duration::from_secs(2);
/// The pointer often crosses the island on its way to a menu.
const DETAILS_DELAY: Duration = Duration::from_millis(300);
/// Many people press twice where once is enough. The second press must not undo the first.
const DOUBLE_PRESS: Duration = Duration::from_millis(400);
/// The old version may still hold the keys right after an update.
const KEYS_AGAIN: Duration = Duration::from_secs(1);
/// Lets the first frame appear before the modules start talking to the system.
const MODULE_DELAY: Duration = Duration::from_millis(50);
/// How often it is asked whether a day has passed since the last look for a new version.
const LOOK_FOR_NEWS: Duration = Duration::from_secs(60 * 60);
/// How often to try to read the settings, and how long to wait in between.
const LOADS: u32 = 4;
const LOAD_PAUSE: Duration = Duration::from_millis(60);

/// Uses single-shot timers and one that ticks once an hour, so nothing runs while the panel rests.
pub struct Controller {
    panel: Panel,
    rest: Rest,
    modules: Rc<Modules>,
    notices: Rc<Notices>,
    settings: RefCell<Settings>,
    settings_window: RefCell<Option<SettingsWindow>>,
    tray: RefCell<Option<Tray>>,
    menu: Menu,
    quick_row: quick::Row,
    layouts: Layouts,
    /// What the modules know is about to be shown in the other windows.
    live: Cell<bool>,
    wheel: Wheel,
    picker: Picker,
    cleaner: Cleaner,
    presenter: Presenter,
    search: Search,
    looking: Looking,
    languages: Languages,
    describing: Describing,
    signs: Signs,
    keys: HotKeys,
    news_timer: Timer,
    updates: Updates,
    reading: Reading,
    data_dir: Option<PathBuf>,
    /// There are settings that could not be read, so they are not the ones in use.
    unread: Cell<bool>,
    /// The last change is not in the file.
    unsaved: Cell<bool>,
    /// The version before an update whose news has not been shown yet.
    updated_from: Cell<Option<Version>>,
    /// Only while the news waits for the end of a film or a game.
    quiet: RefCell<Option<QuietWatch>>,
    /// Only while the island has to go when an application fills the display.
    cover: RefCell<Option<QuietWatch>>,
    /// Such an application is there now.
    covered: Cell<bool>,
    shift: f64,
    popup: Option<Popup>,
    /// For the search window among them.
    find: String,
    keep_open: bool,
    /// Sample data is shown, so nothing on this computer is read or changed.
    demo: bool,
    open: Cell<bool>,
    over_rest: Cell<bool>,
    over_panel: Cell<bool>,
    /// The user has closed it, so the pointer over what is left of it does not open it again.
    sent_away: Cell<bool>,
    /// Opened by a press, so it stays until the next one.
    held: Cell<bool>,
    /// The last press on the island that counted.
    pressed: Cell<Option<Instant>>,
    /// When a press somewhere else has closed it, and what it showed.
    pressed_away: Cell<Option<(Instant, PageKind)>>,
    /// Since when the panel is open.
    shown_at: Cell<Option<Instant>>,
    /// Whether the system says that the panel can be seen, and whether it has said so since then.
    seen: Cell<bool>,
    was_seen: Cell<bool>,
    /// Keys go to the panel, so it stays open without the pointer.
    typing: Cell<bool>,
    /// The keys for pasting, while they belong to the shelf.
    paste_keys: RefCell<Option<HotKey>>,
    /// Something is being dragged over one of the windows.
    dragging: Cell<bool>,
    /// The island is a little larger, because the pointer is over it.
    grown: Cell<bool>,
    /// The panel is out to show how it looks, because the user moves a slider.
    previews: Cell<bool>,
    /// The settings are in front of the panel then, because it would cover the slider.
    settings_in_front: Cell<bool>,
    /// Where the window of the island is now.
    rest_place: Cell<Option<Rect>>,
    panel_place: Cell<Option<Rect>>,
    /// The place that the island gets when the user lets it go.
    moving: Cell<Option<Spot>>,
    /// Tells that the pointer may be on another display, if that matters.
    displays: RefCell<Option<PointerWatch>>,
    /// The display with the island.
    at: RefCell<Option<String>>,
    pictures: Pictures,
    /// Behaves as on a display without a camera.
    no_camera: bool,
    hover: Timer,
    hide: Timer,
    shrink: Timer,
    details: Timer,
    look: Timer,
}

/// Of the displays, without their names.
fn sizes(monitors: &[Monitor]) -> String {
    let size = |monitor: &Monitor| format!("{}x{}", monitor.size.0, monitor.size.1);
    monitors.iter().map(size).collect::<Vec<_>>().join(", ")
}

impl Controller {
    pub fn new(options: &Options) -> Result<Rc<Self>, PlatformError> {
        let mut unread = false;
        let mut settings = options
            .data_dir
            .as_deref()
            .map(load_patiently)
            .transpose()
            .unwrap_or_else(|error| {
                log_error!("cannot read the settings, using defaults: {error}");
                unread = true;
                None
            })
            .unwrap_or_default();
        quick::carry_over(&mut settings);
        settings.style = options.style.unwrap_or(settings.style);
        if let Some(theme) = options.theme {
            settings.look.follow_system = false;
            settings.theme = theme;
        }

        let panel = Panel::new()?;
        let rest = nimb_shell::create_quiet_window(Rest::new)?;
        let (folder, board) = (options.content_dir.clone(), options.board.clone());
        let picker = Picker::new(folder.clone().filter(|_| !options.demo), board.clone());
        let search = Search::new(folder.clone().filter(|_| !options.demo), board.clone());
        let own = |folder: &Option<PathBuf>| folder.clone().filter(|_| !options.demo);
        let looking = Looking::new(own(&options.data_dir), own(&options.content_dir));
        let languages = Languages::new(own(&options.data_dir), options.languages_from.clone());
        let describing = Describing::new(own(&options.data_dir), options.models_from.clone());
        let update_folder = options.data_dir.clone().filter(|_| !options.demo);
        let updates = Updates::new(&panel, update_folder, board.clone());
        // Only one program can take what the system shows.
        let catches = !options.allow_multiple;
        let modules = Modules::new(&panel, &rest, folder, board, catches, calendars(options));
        let pause = modules.pauses.notices.clone();
        let this = Rc::new_cyclic(|weak: &Weak<Self>| Self {
            modules,
            notices: Notices::new(&panel, options.shift, pause, {
                let weak = weak.clone();
                move || weak.upgrade()?.stage()
            }),
            panel,
            rest,
            settings: RefCell::new(settings),
            settings_window: RefCell::default(),
            tray: RefCell::default(),
            menu: Menu::default(),
            quick_row: quick::Row::default(),
            layouts: Layouts::default(),
            live: Cell::new(false),
            wheel: Wheel::default(),
            picker,
            cleaner: Cleaner::default(),
            presenter: Presenter::default(),
            search,
            looking,
            languages,
            describing,
            signs: Signs::new(options.data_dir.clone()),
            keys: HotKeys::default(),
            news_timer: Timer::default(),
            updates,
            reading: Reading::default(),
            data_dir: options.data_dir.clone(),
            updated_from: Cell::default(),
            quiet: RefCell::default(),
            cover: RefCell::default(),
            covered: Cell::new(false),
            shift: options.shift,
            popup: options.show,
            find: options.find.clone(),
            keep_open: options.keep_open,
            demo: options.demo,
            open: Cell::new(false),
            over_rest: Cell::new(false),
            over_panel: Cell::new(false),
            sent_away: Cell::default(),
            held: Cell::new(false),
            pressed: Cell::default(),
            pressed_away: Cell::default(),
            shown_at: Cell::default(),
            seen: Cell::default(),
            was_seen: Cell::default(),
            typing: Cell::new(false),
            paste_keys: RefCell::default(),
            unread: Cell::new(unread),
            unsaved: Cell::default(),
            dragging: Cell::new(false),
            grown: Cell::new(false),
            previews: Cell::new(false),
            settings_in_front: Cell::new(false),
            rest_place: Cell::new(None),
            panel_place: Cell::new(None),
            moving: Cell::new(None),
            displays: RefCell::default(),
            at: RefCell::default(),
            pictures: Pictures::default(),
            no_camera: options.no_camera,
            hover: Timer::default(),
            hide: Timer::default(),
            shrink: Timer::default(),
            details: Timer::default(),
            look: Timer::default(),
        });
        this.panel.set_page(options.page);
        this.panel.global::<Calculator>().set_text((&options.calculate).into());
        this.connect();
        this.modules.connect_notices(&this.notices);
        let weak = Rc::downgrade(&this);
        this.modules.world.on_edit(move |change| {
            with(&weak, |this| this.edit_settings(|settings| change(&mut settings.world)));
        });
        let weak = Rc::downgrade(&this);
        this.notices.on_coming(move || with(&weak, Self::go_to_notices));
        let weak = Rc::downgrade(&this);
        let open = move || with(&weak, |this| this.open_page(PageKind::System));
        this.modules.guard.connect(&this.notices, Rc::new(open), &this.modules.load);
        let weak = Rc::downgrade(&this);
        this.modules.load.on_edit(move |change| {
            with(&weak, |this| this.edit_settings(|settings| change(&mut settings.load)));
        });
        let weak = Rc::downgrade(&this);
        this.modules.speed.on_edit(move |change| {
            with(&weak, |this| this.edit_settings(|settings| change(&mut settings.speed)));
        });
        let weak = Rc::downgrade(&this);
        // Later, because the settings may be on their way to the modules.
        this.modules.load.on_relief(move || {
            later(&weak, |this| this.looking.make_room(this));
        });
        let weak = Rc::downgrade(&this);
        this.modules.load.on_switched(move || {
            // Later, because this comes in the middle of new settings, too.
            later(&weak, |this| {
                quick::refresh(this);
                this.follow_live();
            });
        });
        let weak = Rc::downgrade(&this);
        this.modules.load.on_open(move |by_memory| {
            with(&weak, |this| {
                this.panel.global::<Load>().set_by_memory(by_memory);
                this.open_page(PageKind::Load);
            });
        });
        let weak = Rc::downgrade(&this);
        let open = move || with(&weak, |this| this.open_page(PageKind::Calendar));
        this.modules.connect_calendar(&this.notices, Rc::new(open));
        let weak = Rc::downgrade(&this);
        this.modules.messages.on_page(move |page| with(&weak, |this| this.open_page(page)));
        let weak = Rc::downgrade(&this);
        this.modules.messages.on_app(move |app, program| {
            let (app, program) = (app.to_owned(), program.map(Path::to_owned));
            // Later, because the new settings go to the same place that tells this.
            later(&weak, move |this| {
                this.edit_settings(|settings| {
                    settings.messages.change(&app, |rule| rule.program = program);
                });
            });
        });
        let weak = Rc::downgrade(&this);
        this.modules.ask_keys.on_allowed(move || with(&weak, |this| this.keys_allowed()));
        let weak = Rc::downgrade(&this);
        this.updates.connect(move || with(&weak, Self::follow_updates));
        let weak = Rc::downgrade(&this);
        this.news_timer.start(TimerMode::Repeated, LOOK_FOR_NEWS, move || {
            with(&weak, |this| {
                if !this.demo {
                    this.updates.look();
                    this.show_updates();
                    // Nothing else tells when a film or a game in full screen is over.
                    if cfg!(windows) {
                        this.install_update();
                    }
                }
            });
        });
        this.watch_displays();
        this.apply_settings();
        this.rest.show()?;
        this.log_start();
        // Some systems know the displays only from a window that is there.
        let weak = Rc::downgrade(&this);
        if options.test_speed {
            let panel = this.panel.as_weak();
            Timer::single_shot(Duration::from_secs(2), move || {
                let Some(panel) = panel.upgrade() else { return };
                let speed = panel.global::<Speed>();
                speed.invoke_start();
                if speed.get_state() == SpeedState::Asking {
                    speed.invoke_confirm();
                }
            });
        }
        nimb_shell::once_there(&this.rest, {
            let weak = weak.clone();
            move |rest| {
                // The panel closes when it loses the keyboard, so a press here must not take it.
                nimb_shell::keep_inactive(rest.window());
                with(&weak, |this| {
                    this.watch_displays();
                    this.place_rest();
                });
            }
        });
        let samples = options.notices.clone();
        let (update, search) = (options.update, options.search);
        let clean = options.clean;
        let waiting = options.data_dir.clone().filter(|_| options.after_update);
        Timer::single_shot(MODULE_DELAY, move || {
            with(&weak, |this| {
                this.apply_modules();
                let weak = Rc::downgrade(this);
                nimb_shell::on_icons(move || with(&weak, Self::fit_tray));
                this.fit_tray();
                if !this.demo {
                    this.modules.resume_microphone();
                }
                quick::prepare(this);
                // Everything runs. From now on the old version does not come back any more.
                if let Some(folder) = &waiting {
                    modules::report("answer the old version", handover::confirm(folder));
                    // It may have had the keys of the search until now.
                    if this.is_taken(KeyAction::Search) {
                        let weak = Rc::downgrade(this);
                        let again = move || with(&weak, |this| this.follow_shortcuts());
                        Timer::single_shot(KEYS_AGAIN, again);
                    }
                }
                let weak = Rc::downgrade(this);
                if let Some(folder) = this.data_dir.as_deref().filter(|_| !this.demo) {
                    nimb_shell::keep_permission(folder);
                }
                nimb_shell::on_key_answer(move || later(&weak, Self::follow_key_answers));
                let weak = Rc::downgrade(this);
                nimb_shell::on_act(move |name| {
                    if let Some(action) = KeyAction::from_name(name) {
                        later(&weak, move |this| this.act(action));
                    }
                });
                #[cfg(not(target_os = "macos"))]
                if !this.demo {
                    this.updates.settle();
                    #[cfg(target_os = "linux")]
                    modules::report("mend the start with the system", nimb_shell::mend_login());
                }
                this.look_for_news();
                this.modules.ask_at_start();
                if let Some(seconds) = clean {
                    this.clean_for(Duration::from_secs(seconds.into()));
                }
                samples.iter().for_each(|source| this.notices.show(demo::notice(*source)));
                if update {
                    this.updates.check_and_install();
                }
                if search {
                    this.act(KeyAction::Search);
                }
                this.show_sample();
            });
        });
        if options.open || options.keep_open {
            this.held.set(true);
            this.set_open(true);
        }
        if let Some(page) = options.settings_page {
            this.open_settings(Some(page));
        }
        Ok(this)
    }

    fn clean_for(self: &Rc<Self>, length: Duration) {
        self.cleaner.start(self);
        let weak = Rc::downgrade(self);
        Timer::single_shot(length, move || with(&weak, |this| this.cleaner.end(this)));
    }

    fn show_sample(self: &Rc<Self>) {
        let Some(popup) = self.popup else { return };
        let screen = nimb_shell::pointer(self.rest.window()).map(|(screen, _, _)| screen);
        match (popup, screen) {
            (Popup::Menu, Some(screen)) => {
                let icon = Rect { x: screen.width, y: 0.0, width: 0.0, height: screen.top_inset };
                self.menu.press(self, Some((screen, icon)));
            }
            (Popup::Wheel, _) => self.wheel.open(self, false),
            (Popup::Emoji, _) => self.picker.toggle(self, PickerTab::Emoji),
            (Popup::Search | Popup::Preview, _) => {
                self.search.toggle(self);
                self.search.find(self, &self.find, matches!(popup, Popup::Preview));
            }
            (Popup::Details, _) => {
                self.grown.set(true);
                self.show_details();
            }
            (Popup::Keys, _) => self.presenter.show_sample(self, &self.find),
            (Popup::Menu, None) => {}
        }
    }

    pub fn panel(&self) -> &Panel {
        &self.panel
    }

    pub fn rest(&self) -> &Rest {
        &self.rest
    }

    pub fn settings(&self) -> Ref<'_, Settings> {
        self.settings.borrow()
    }

    pub fn modules(&self) -> &Modules {
        &self.modules
    }

    /// The menu, the wheel and the emoji appear for a picture, not for the user.
    pub fn shows_samples(&self) -> bool {
        self.popup.is_some()
    }

    pub fn is_open(&self) -> bool {
        self.open.get()
    }

    /// Nothing on this computer may change for a picture.
    pub fn is_sample(&self) -> bool {
        self.demo || self.shows_samples()
    }

    pub fn layouts(&self) -> &Layouts {
        &self.layouts
    }

    pub fn quick_row(&self) -> &quick::Row {
        &self.quick_row
    }

    pub fn menu(&self) -> &Menu {
        &self.menu
    }

    pub fn wheel(&self) -> &Wheel {
        &self.wheel
    }

    pub fn signs(&self) -> &Signs {
        &self.signs
    }

    pub fn pictures(&self) -> &Pictures {
        &self.pictures
    }

    pub fn picker(&self) -> &Picker {
        &self.picker
    }

    pub fn cleaner(&self) -> &Cleaner {
        &self.cleaner
    }

    pub fn presenter(&self) -> &Presenter {
        &self.presenter
    }

    /// How far a copy for tests is beside the display.
    pub fn shift(&self) -> f64 {
        self.shift
    }

    /// Where the upper edge of this display ends for whatever belongs below the island.
    pub fn taken(&self, display: &str, screen: &Screen) -> f64 {
        let here = self.at.borrow().as_deref() == Some(display);
        let style = self.settings.borrow().style;
        // The pictures of the island are as high as it is at rest.
        let rest = Rect { x: 0.0, y: 0.0, width: 0.0, height: self.rest.get_rest_height().into() };
        let island = self.rest_place.get().filter(|_| here).or(Some(rest));
        let panel = self.panel_place.get().filter(|_| here && self.open.get());
        presenting::lowest(style, screen.top_inset, &[island, panel])
    }

    /// The presenter mode was turned on or off.
    pub fn presenting_changed(self: &Rc<Self>) {
        self.rest.set_presenting(self.presenter.is_on());
        self.follow_shortcuts();
        quick::refresh(self);
        self.show_presenting();
    }

    /// Whatever has a switch for it.
    pub fn show_presenting(&self) {
        let rules = self.settings.borrow().presenting.clone();
        if let Some(window) = &*self.settings_window.borrow() {
            presenting_options::show(self, &window.global(), &rules);
        }
        self.menu.refresh(self);
    }

    /// The hand is on a slider or on the circle with all colours.
    pub fn slide_presenting(self: &Rc<Self>, change: impl FnOnce(&mut Presenting)) {
        change(&mut self.settings.borrow_mut().presenting);
        self.presenter.follow(self);
        let rules = self.settings.borrow().presenting.clone();
        if let Some(window) = &*self.settings_window.borrow() {
            presenting_options::show(self, &window.global(), &rules);
        }
    }

    /// The hand has let go.
    pub fn keep_presenting(&self) {
        self.save_settings();
    }

    pub fn search(&self) -> &Search {
        &self.search
    }

    pub fn looking(&self) -> &Looking {
        &self.looking
    }

    /// The open windows show how far the looking has come.
    pub fn show_looking(&self) {
        if let Some(window) = &*self.settings_window.borrow() {
            search_options::show_looking(self, window);
        }
        self.search.show_looking(self);
    }

    pub fn describing(&self) -> &Describing {
        &self.describing
    }

    pub fn languages(&self) -> &Languages {
        &self.languages
    }

    /// The open windows show which languages are here, and how far the others are.
    pub fn show_languages(&self) {
        if let Some(window) = &*self.settings_window.borrow() {
            translation_options::show_languages(self, window);
        }
        self.search.show_languages(self);
    }

    pub fn shows_settings_page(&self, page: SettingsPage) -> bool {
        let window = self.settings_window.borrow();
        window.as_ref().is_some_and(|window| window.get_page() == page)
    }

    pub fn speaks_russian(&self) -> bool {
        speaks_russian(self.settings.borrow().language)
    }

    fn connect(self: &Rc<Self>) {
        let weak = Rc::downgrade(self);
        let on = |action: fn(&Rc<Self>)| {
            let weak = weak.clone();
            move || with(&weak, action)
        };
        self.panel.on_shape_changed(on(|this| this.fit_backdrop()));
        self.panel.on_content_changed({
            let weak = weak.clone();
            move || {
                let weak = weak.clone();
                // Later, because this can arrive in the middle of drawing.
                Timer::single_shot(Duration::ZERO, move || {
                    with(&weak, |this| {
                        if this.open.get() {
                            this.place_panel();
                        }
                    });
                });
            }
        });
        self.panel.on_open_settings(on(|this| {
            let page = this.panel.get_page();
            let own = (page == PageKind::Calculator).then_some(SettingsPage::Calculator);
            this.leave_for_settings(own);
        }));
        self.panel.global::<Limits>().on_set_up(on(|this| {
            this.leave_for_settings(Some(SettingsPage::Limits));
        }));
        self.panel.global::<Load>().on_set_up(on(|this| {
            this.leave_for_settings(Some(SettingsPage::System));
        }));
        self.panel.global::<nimb_ui::System>().on_set_up_calm(on(|this| {
            this.leave_for_settings(Some(SettingsPage::System));
        }));
        self.panel.global::<Speed>().on_set_up(on(|this| {
            this.leave_for_settings(Some(SettingsPage::System));
        }));
        self.panel.global::<Calendar>().on_set_up(on(|this| {
            this.leave_for_settings(Some(SettingsPage::Calendar));
        }));
        self.panel.global::<Limits>().on_pick_used({
            let weak = weak.clone();
            move |used| {
                with(&weak, |this| this.edit_settings(|settings| settings.limits.show_used = used));
            }
        });
        self.panel.global::<Countdown>().on_remember(on(|this| {
            let timer = this.modules.countdown.choices();
            this.edit_settings(|settings| settings.timer = timer);
        }));
        self.rest.on_pressed({
            let weak = weak.clone();
            move |on| with(&weak, |this| this.press_rest(on))
        });
        self.rest.on_lift(on(|this| this.lift()));
        self.rest.on_dragged({
            let weak = weak.clone();
            move |right, down| with(&weak, |this| this.drag(right.into(), down.into()))
        });
        self.rest.on_dropped(on(|this| this.drop_island()));
        self.rest.on_room_changed(on(|this| {
            this.fit_rest();
            if this.open.get() {
                this.place_panel();
            }
        }));
        self.rest.on_look_changed({
            let weak = weak.clone();
            move || with(&weak, |this| this.pictures.changed(&weak, Self::draw_pictures))
        });
        nimb_shell::on_event(self.rest.window(), {
            let weak = weak.clone();
            move |event| with(&weak, |this| this.window_event(event, true))
        });
        nimb_shell::on_event(self.panel.window(), {
            let weak = weak.clone();
            move |event| with(&weak, |this| this.window_event(event, false))
        });
        self.panel.on_page_changed(on(|this| {
            if this.open.get() && !this.demo {
                this.modules.show_page(true);
                // Later, because the interface is still handling the press on the tab.
                later(&Rc::downgrade(this), |this| {
                    this.type_sum();
                    layouts::opened(this);
                });
            }
            this.follow_paste();
        }));
        self.panel.on_dismissed(on(|this| this.dismiss()));
        // Closing does that, and before the first time no part of the panel would hear of any key.
        self.panel.invoke_stop_typing();
        self.panel.global::<Typing>().on_turn({
            let weak = weak.clone();
            move |step| with(&weak, |this| this.turn(step))
        });
        self.panel.global::<Typing>().on_paste({
            let weak = weak.clone();
            move || later(&weak, |this| this.modules.shelf.paste())
        });
        self.panel.global::<Typing>().on_started({
            let weak = weak.clone();
            move || {
                let weak = weak.clone();
                // Later, because the interface is still handling the click.
                Timer::single_shot(Duration::ZERO, move || {
                    with(&weak, |this| {
                        if this.open.get() {
                            nimb_shell::take_keyboard(this.panel.window());
                        }
                    });
                });
            }
        });
        self.panel.global::<Clips>().on_allow(choices::allow_clipboard);
        self.panel.global::<Shelf>().on_allow({
            let weak = self.panel.as_weak();
            move || {
                if let Some(panel) = weak.upgrade() {
                    panel.global::<Shelf>().set_problem(PasteProblem::None);
                }
                choices::allow_clipboard();
            }
        });
        self.panel.global::<Live>().on_changed(on(Self::follow_live));
        self.panel.global::<Clips>().on_copy({
            let weak = weak.clone();
            move |index| {
                with(&weak, |this| {
                    if !this.modules.clips.copy(index) {
                        return;
                    }
                    let pastes = this.pastes();
                    // The user is about to paste, and needs the keyboard in the other window.
                    if pastes || this.typing.get() {
                        let weak = Rc::downgrade(this);
                        Timer::single_shot(COPIED_DELAY, move || {
                            with(&weak, |this| {
                                this.dismiss();
                                if pastes {
                                    this.paste_after(this.takes(HIDE_DELAY));
                                }
                            });
                        });
                    }
                });
            }
        });
        self.panel.global::<Clips>().on_read({
            let weak = weak.clone();
            move |index| {
                with(&weak, |this| {
                    if let Some(picture) = this.modules.clips.picture(index) {
                        this.read(Picture::Bytes(picture));
                    }
                });
            }
        });
        self.panel.global::<Shelf>().on_read({
            let weak = weak.clone();
            move |index| {
                with(&weak, |this| {
                    if let Some(path) = this.modules.shelf.file(index) {
                        this.read(Picture::File(path));
                    }
                });
            }
        });
        self.panel.global::<Clips>().on_read_through(on(|this| {
            this.reading.finish(this, &this.settings.borrow().screen_text);
        }));
        quick::connect(self, &self.panel);
        layouts::connect(self, &self.panel);
        mixer::connect(self, &self.panel);
        self.panel.global::<Controls>().on_microphone_changed(on(|this| {
            if let Some(now) = this.modules.microphone_changed() {
                this.tell_microphone(&now, None);
            }
            quick::microphone_changed(this);
        }));
        nimb_shell::on_display_change(on(|this| {
            let monitors = nimb_shell::monitors(this.rest.window());
            let at = this.at.borrow().clone();
            if !monitors.iter().any(|monitor| Some(&monitor.id) == at.as_ref()) {
                // Its display is gone.
                this.dismiss();
            }
            log_event!("the displays have changed: {}", sizes(&monitors));
            this.watch_displays();
            this.draw_pictures();
            this.show_displays();
            this.place_rest();
            if this.open.get() {
                this.place_panel();
            }
            this.notices.refresh();
            this.cleaner.displays_changed(this);
            this.presenter.displays_changed(this);
            if !this.demo {
                this.modules.display_changed();
            }
            layouts::refresh(this);
            this.follow_live();
        }));
        nimb_shell::on_terminate(on(|this| {
            this.cleaner.end(this);
            this.save();
            this.modules.free_microphone();
            this.modules.awake.leave();
            log::end("the system has asked for it");
        }));
    }

    /// Stores what is still being typed, and from now on the system shows its notifications
    /// itself. Call it when the application ends.
    pub fn save(&self) {
        if self.unsaved.get() {
            self.save_settings();
        }
        self.modules.save();
        self.modules.messages.leave();
    }

    /// Call it when the user ends the application, and no new version follows.
    pub fn let_sleep(&self) {
        self.modules.awake.let_sleep();
        self.modules.free_microphone();
    }

    /// Keeps the computer awake beyond the end of this version, if it does so now.
    #[cfg(windows)]
    pub fn hold_on(&self) -> Option<nimb_controls::awake::KeepAwake> {
        self.modules.awake.hold_on()
    }

    /// Where notifications come from: the island as it is now.
    fn stage(&self) -> Option<Stage> {
        let display = nimb_shell::target_display(self.rest.window())?;
        let placement = self.placement(0.0)?;
        // What hangs down now is in the way of a banner.
        let hangs = self.rest.get_detailed() && self.rest.get_details_height() > 0.0;
        let closed = if hangs { placement.detailed } else { placement.closed };
        Some(Stage { display, closed: Rect { x: closed.x - self.shift, ..closed } })
    }

    pub fn preview_notice(&self) {
        self.notices.preview();
    }

    fn window_event(self: &Rc<Self>, event: Event, rest: bool) {
        let (this, other) = if rest {
            (&self.over_rest, &self.over_panel)
        } else {
            (&self.over_panel, &self.over_rest)
        };
        // The pointer is in one window at a time, even if an exit event was lost.
        let hover = |over| {
            this.set(over);
            other.set(other.get() && !over);
        };
        match event {
            Event::Hover(over) => {
                hover(over);
                // Whatever has opened it, from now on it follows the pointer.
                if over && !rest && self.settings.borrow().closes_on_leave() {
                    self.held.set(false);
                }
            }
            Event::Keyboard(ours) => {
                if rest {
                    return;
                }
                self.typing.set(ours);
                if !ours {
                    self.panel.invoke_stop_typing();
                }
            }
            Event::PressedOutside => {
                log_event!("a press outside of the panel");
                // Where presses are not visible, a press on the island looks the same. The
                // island handles its own.
                if !self.over_rest.get() {
                    // Later, because closing ends the watch that is reporting this.
                    later(&Rc::downgrade(self), |this| {
                        // Where only the loss of the keyboard is seen, the panel itself may have
                        // it by now, and then the press was on the panel.
                        let inside = !nimb_shell::SEES_PRESSES && this.typing.get();
                        // The press was on the slider that shows the panel.
                        if !inside && !this.previews.get() {
                            if this.open.get() && nimb_shell::pointer_in_bar() {
                                let page = this.panel.get_page();
                                this.pressed_away.set(Some((Instant::now(), page)));
                            }
                            this.dismiss();
                        }
                    });
                }
                return;
            }
            Event::Appearance => {
                if rest {
                    // Later, because the windows are still changing.
                    later(&Rc::downgrade(self), Self::follow_appearance);
                }
                return;
            }
            Event::Seen(seen) => {
                if rest {
                    self.rest.global::<Island>().set_seen(seen);
                    self.see_island();
                } else {
                    self.seen.set(seen);
                    self.was_seen.set(self.was_seen.get() || seen);
                }
                return;
            }
            // Some systems cannot be told that a window takes nothing.
            Event::DragOver(_) | Event::Dropped(_) if !self.takes_drags(rest) => return,
            Event::DragOver(over) => {
                self.set_dragging(over);
                if over {
                    self.panel.set_page(PageKind::Shelf);
                }
            }
            Event::DraggedOut(taken) => {
                // Later, because the page is still handling the end of it.
                later(&Rc::downgrade(self), move |this| this.modules.shelf.dragged_out(taken));
            }
            Event::Dropped(items) => {
                self.set_dragging(false);
                self.modules.shelf.add_named(items.into_iter().map(|item| match item {
                    DragItem::File(path) => (Item::File(path), None),
                    DragItem::Link(link, name) => (Item::Link(link), name),
                    DragItem::Text(text) => (Item::Text(text), None),
                }));
                // The system reports no movement during a drag.
                let window = if rest { self.rest.window() } else { self.panel.window() };
                hover(nimb_shell::pointer_inside(window));
            }
        }
        self.grow_island(self.over_rest.get());
        self.follow_pointer();
        self.follow_paste();
    }

    /// The keys for pasting work over the open shelf, so nobody has to press a field first. They
    /// are taken from other applications only while the pointer is there.
    fn follow_paste(self: &Rc<Self>) {
        let is_shown = nimb_shell::HAS_SHORTCUTS
            && !self.demo
            && self.open.get()
            && self.panel.get_page() == PageKind::Shelf
            && self.settings.borrow().modules.shelf;
        let wanted = is_shown && (self.over_panel.get() || self.typing.get());
        if wanted != self.paste_keys.borrow().is_some() {
            let weak = Rc::downgrade(self);
            let paste = move || later(&weak, |this| this.modules.shelf.paste());
            let keys = if cfg!(target_os = "macos") { "cmd+V" } else { "ctrl+V" };
            let keys = keys.parse().ok().filter(|_| wanted);
            self.paste_keys.replace(keys.and_then(|keys| HotKey::new(&keys, paste)));
        }
        // Some desktops of Linux give such keys to nobody, so the panel listens when it has the
        // keyboard.
        let hears = cfg!(target_os = "linux") && is_shown && self.paste_keys.borrow().is_none();
        self.panel.global::<Typing>().set_hears_paste(hears);
    }

    /// Opens the page that belongs to the pressed value, or closes the panel.
    fn press_rest(self: &Rc<Self>, on: SlotKind) {
        if self.pressed.get().is_some_and(|at| at.elapsed() < DOUBLE_PRESS) {
            return;
        }
        self.pressed.set(Some(Instant::now()));
        match on {
            SlotKind::Nothing => log_event!("a press on the island"),
            on => log_event!("a press on the island: {on:?}"),
        }
        self.hover.stop();
        // Touch input sends no hover, so there a second press has to close the panel.
        let by_click = self.settings.borrow().trigger == Trigger::Click;
        let toggle = by_click || !self.over_rest.get();
        let open = !(toggle && self.open.get());
        let modules = self.settings.borrow().modules;
        let page = match on {
            SlotKind::Task if modules.limits => Some(PageKind::Limits),
            SlotKind::Network | SlotKind::Processor | SlotKind::Memory if modules.system => {
                Some(PageKind::System)
            }
            SlotKind::Music | SlotKind::Timer | SlotKind::Awake | SlotKind::Charger => {
                Some(PageKind::Home)
            }
            _ => None,
        };
        if let Some(page) = page.filter(|_| open) {
            self.panel.set_page(page);
        }
        self.held.set(open && !self.settings.borrow().closes_on_leave());
        let was_open = self.open.get();
        self.sent_away.set(!open);
        self.set_open(open);
        if was_open && self.held.get() {
            // The pointer has opened it, and from now on a press somewhere else closes it.
            nimb_shell::watch_presses(self.panel.window(), true);
        }
        self.type_sum();
    }

    /// Shows that the island can be pressed, and after a moment what is behind its values.
    fn grow_island(self: &Rc<Self>, grown: bool) {
        if self.grown.replace(grown) == grown {
            return;
        }
        if !self.demo {
            self.modules.island.set_near(grown);
        }
        // Where the pointer opens the panel, the panel has all of it.
        if grown && self.settings.borrow().trigger == Trigger::Click {
            let weak = Rc::downgrade(self);
            self.details.start(TimerMode::SingleShot, DETAILS_DELAY, move || {
                with(&weak, |this| this.show_details());
            });
        } else {
            self.hide_details();
        }
        self.fit_rest();
    }

    /// The island comes off its place and follows the pointer.
    fn lift(self: &Rc<Self>) {
        self.hide_details();
        self.dismiss();
        self.place_rest();
        self.moving.set(Some(self.spot(self.at.borrow().as_deref())));
    }

    /// The distance is measured inside the window, so it is what the window has to move.
    fn drag(&self, right: f64, down: f64) {
        let (Some(rect), Some(display)) = (self.rest_place.get(), self.display()) else { return };
        if self.moving.get().is_none() {
            return;
        }
        let shift = self.shift;
        let wanted = Rect { x: rect.x - shift + right, y: rect.y + down, ..rect };
        let (shown, spot) = layout::drag(wanted, display);
        let shown = Rect { x: shown.x + shift, ..shown };
        self.moving.set(Some(spot));
        if shown != rect {
            self.rest_place.set(Some(shown));
            nimb_shell::place(self.rest.window(), shown);
        }
    }

    fn drop_island(self: &Rc<Self>) {
        let Some(spot) = self.moving.take() else { return };
        let several = nimb_shell::monitors(self.rest.window()).len() > 1;
        let at = self.at.borrow().clone().filter(|_| several);
        self.edit_settings(|settings| match at {
            Some(at) => {
                settings.panel.spots.insert(at, spot);
            }
            None => settings.island.spot = spot,
        });
        self.fit_rest();
    }

    fn show_details(self: &Rc<Self>) {
        if self.open.get() || !self.grown.get() || self.moving.get().is_some() {
            return;
        }
        if !self.demo {
            self.modules.island.set_detailed(true);
            self.modules.messages.set_detailed(true);
            self.modules.set_detailed(true);
        }
        self.rest.set_detailed(true);
        self.fit_rest();
        self.notices.refresh();
    }

    /// Whether a press on an entry of the history also pastes it. Without the permission it can
    /// only be copied.
    pub fn pastes(&self) -> bool {
        self.settings.borrow().clipboard.on_press == OnPress::Paste
            && nimb_shell::types()
            && nimb_shell::keys_allowed()
    }

    /// Pastes into the application in front, once our window has given the keyboard back.
    pub fn paste_after(self: &Rc<Self>, delay: Duration) {
        let weak = Rc::downgrade(self);
        Timer::single_shot(delay + KEYBOARD_DELAY, move || {
            with(&weak, |this| typing::now(this, Typed::Paste));
        });
    }

    fn hide_details(&self) {
        self.details.stop();
        if !self.rest.get_detailed() {
            return;
        }
        self.rest.set_detailed(false);
        self.modules.island.set_detailed(false);
        self.modules.messages.set_detailed(false);
        self.modules.set_detailed(false);
        self.notices.refresh();
    }

    fn set_dragging(&self, dragging: bool) {
        self.dragging.set(dragging);
        self.panel.global::<Shelf>().set_drop_target(dragging);
    }

    /// Opens the panel until the next press, because the pointer is somewhere else.
    pub fn keep_open(self: &Rc<Self>) {
        self.leave_display();
        self.follow_display();
        self.hover.stop();
        self.held.set(true);
        if self.open.get() {
            // It was only following the pointer.
            nimb_shell::watch_presses(self.panel.window(), true);
        }
        self.set_open(true);
    }

    /// It can go to another display only when it is away.
    fn leave_display(self: &Rc<Self>) {
        let here = || nimb_shell::pointer_monitor(self.rest.window());
        if self.hide.running() && here() != *self.at.borrow() {
            self.hide.stop();
            self.put_away();
        }
    }

    pub fn open_page(self: &Rc<Self>, page: PageKind) {
        // Before the page is set, because this forgets it.
        self.leave_display();
        if page != self.panel.get_page() {
            // A field of the old page would take the keyboard with it.
            self.panel.invoke_stop_typing();
        }
        self.panel.set_page(page);
        self.keep_open();
    }

    /// The hand is on the keyboard, so Escape and the arrows have to work.
    pub fn toggle_by_keys(self: &Rc<Self>) {
        if self.open.get() {
            self.dismiss();
        } else {
            self.keep_open();
            nimb_shell::take_keyboard(self.panel.window());
            self.type_sum();
        }
    }

    /// Does what belongs to these keys.
    pub fn act(self: &Rc<Self>, action: KeyAction) {
        log_event!("the keys for {action:?}");
        let opens_there = match action {
            KeyAction::Wheel => !self.wheel.is_open(),
            KeyAction::Picker => !self.picker.is_open(),
            KeyAction::Search => !self.search.is_open() && self.monitors().len() > 1,
            _ => false,
        };
        if opens_there {
            nimb_shell::look_for_pointer();
        }
        match action {
            KeyAction::Panel => self.toggle_by_keys(),
            KeyAction::Search => self.search.toggle(self),
            KeyAction::Wheel => self.wheel.toggle(self, true),
            // Where there is no window of ours for them, the one of the system opens.
            KeyAction::Picker if !nimb_shell::DRAWS_EMOJI => {
                quick::press(self, &wheel::Item::Emoji)
            }
            KeyAction::Picker => self.picker.toggle(self, PickerTab::Emoji),
            KeyAction::Awake => self.switch_awake(),
            KeyAction::Timer => self.switch_timer(),
            KeyAction::Clipboard => self.search_clipboard(),
            KeyAction::Note => self.write_note(),
            KeyAction::Microphone => self.switch_microphone(),
            KeyAction::ScreenText => {
                let wait = if self.is_open() { quick::PANEL_GONE } else { KEYBOARD_DELAY };
                self.dismiss();
                reading::take_from_screen(self, wait);
            }
            KeyAction::Cleaning => self.cleaner.start(self),
            KeyAction::Relief => self.modules.load.toggle_calm(!self.shows_load()),
            KeyAction::Presenting => self.presenter.toggle(self),
            KeyAction::Laser => self.presenter.toggle_pointer(self),
            KeyAction::Window(place) => layouts::go(self, place, true),
        }
    }

    /// Whoever looks at the page about the system sees at once what comes of the relief.
    fn shows_load(&self) -> bool {
        self.is_open() && matches!(self.panel.get_page(), PageKind::System | PageKind::Load)
    }

    pub fn switch_microphone(&self) {
        // While it is off, the system may have another one in its place.
        let before = audio::input();
        if let Some(now) = self.modules.toggle_microphone() {
            self.tell_microphone(&now, before);
        }
        quick::refresh(self);
    }

    fn switch_awake(&self) {
        let awake = &self.modules.awake;
        awake.toggle();
        let page = self.panel.global::<Awake>();
        let on = awake.is_on();
        let minutes = if on { page.get_left() } else { page.get_low() };
        self.notices.show(Notice {
            share: Some(on.into()),
            minutes: minutes.try_into().ok().filter(|minutes| *minutes > 0),
            ..Notice::new(Source::AwakeSwitched)
        });
    }

    fn switch_timer(self: &Rc<Self>) {
        self.switch_on(|functions| functions.timer = true);
        let countdown = &self.modules.countdown;
        if let State::Finished { .. } = countdown.state() {
            // It rings, so this is for the silence.
            return countdown.stop();
        }
        countdown.toggle();
        let (runs, left) = match countdown.state() {
            State::Running { end, .. } => (true, end.duration_since(SystemTime::now()).ok()),
            State::Counting { .. } => (true, None),
            State::Paused { left, .. } => (false, Some(left)),
            State::Stopped { passed } => (false, Some(passed)),
            State::Idle | State::Finished { .. } => return,
        };
        self.notices.show(Notice {
            share: Some(runs.into()),
            minutes: left.and_then(|left| left.as_secs().div_ceil(60).try_into().ok()),
            ..Notice::new(Source::TimerSwitched)
        });
    }

    /// The search takes the keys, so the next word finds something.
    fn search_clipboard(self: &Rc<Self>) {
        if !self.settings.borrow().modules.clipboard {
            // Only the user decides that copies are kept.
            return self.open_settings(Some(SettingsPage::Clipboard));
        }
        if self.open.get() && self.panel.get_page() == PageKind::Clipboard {
            return self.dismiss();
        }
        self.write_on(PageKind::Clipboard);
    }

    pub fn reading(&self) -> &Reading {
        &self.reading
    }

    pub fn read(self: &Rc<Self>, picture: Picture) {
        self.reading.start(self, picture, &self.settings.borrow().screen_text);
    }

    pub fn take_text_from_screen(self: &Rc<Self>) {
        self.reading.take_from_screen(self, &self.settings.borrow().screen_text);
    }

    /// Leads to the text that was just copied. Nothing without a history.
    pub fn show_copies(self: &Rc<Self>) -> Vec<Button> {
        if !self.settings.borrow().modules.clipboard {
            return Vec::new();
        }
        let weak = Rc::downgrade(self);
        let run = Rc::new(move || with(&weak, |this| this.write_on(PageKind::Clipboard)));
        let label = self.panel.global::<NoticeWords>().get_show().into();
        vec![Button { label, minutes: 0, run }]
    }

    fn write_note(self: &Rc<Self>) {
        self.switch_on(|functions| functions.notes = true);
        self.panel.set_page(PageKind::Notes);
        // The page has to know its notes before it gets another one.
        self.modules.show_page(true);
        let page = self.panel.global::<NotesPage>();
        self.modules.notes.begin(&page.get_new_name());
        self.write_on(PageKind::Notes);
    }

    fn write_on(self: &Rc<Self>, page: PageKind) {
        self.open_page(page);
        nimb_shell::take_keyboard(self.panel.window());
        self.panel.global::<Typing>().set_wanted(true);
    }

    /// The calculator is opened to type, so a press that shows it takes the keyboard too. A copy
    /// beside the screen leaves it to the user.
    fn type_sum(&self) {
        if self.open.get() && self.panel.get_page() == PageKind::Calculator && self.shift == 0.0 {
            nimb_shell::take_keyboard(self.panel.window());
            self.panel.global::<Typing>().set_wanted(true);
        }
    }

    fn tell_microphone(&self, now: &Microphones, before: Option<audio::Input>) {
        let empty = Notice::new(Source::Microphone);
        let name = |input: Option<audio::Input>| input.map(|input| input.name).unwrap_or_default();
        self.notices.show(match now {
            Microphones::On => Notice { text: name(audio::input()), share: Some(1.0), ..empty },
            Microphones::Off => Notice { text: name(before), share: Some(0.0), ..empty },
            Microphones::OnlyLeft(name) => Notice { text: name.clone(), ..empty },
            Microphones::Missing => empty,
        });
    }

    /// An arrow key that nobody else wanted.
    fn turn(&self, step: i32) {
        let page = choices::page_beside(&self.settings.borrow(), self.panel.get_page(), step);
        if page != self.panel.get_page() {
            self.panel.set_page(page);
            // Whatever had the keyboard may be gone with the old page, and the next key would be
            // lost.
            self.panel.invoke_stop_typing();
        }
    }

    /// Closes the panel whatever the pointer does.
    pub fn dismiss(self: &Rc<Self>) {
        self.hover.stop();
        self.over_panel.set(false);
        self.sent_away.set(true);
        self.set_open(false);
    }

    /// Whether the panel should be there now, as far as the pointer and what holds it say.
    fn is_wanted(&self) -> bool {
        // Resting on the edge keeps an open panel open, whatever opened it.
        let by_hover = self.settings.borrow().trigger == Trigger::Hover;
        let edge = self.over_rest.get() && (by_hover || self.open.get());
        let over_panel = self.over_panel.get();
        edge || self.dragging.get()
            || if self.open.get() {
                over_panel || self.typing.get() || self.held.get() || self.previews.get()
            } else {
                // It still moves away, and the pointer has come back to it.
                over_panel && !self.sent_away.get()
            }
    }

    fn follow_pointer(self: &Rc<Self>) {
        // The island is being moved, so the pointer over it means nothing else.
        if self.moving.get().is_some() {
            self.hover.stop();
            return;
        }
        let (closes, after) = {
            let settings = self.settings.borrow();
            let after = Duration::from_millis(u64::from(settings.panel.open_after) * 100);
            (settings.closes_on_leave(), after)
        };
        let open = self.is_wanted();
        if open == self.open.get() {
            self.hover.stop();
            return;
        }
        let weak = Rc::downgrade(self);
        let delay = if open { after } else { CLOSE_DELAY };
        self.hover.start(TimerMode::SingleShot, delay, move || {
            with(&weak, |this| {
                // The panel may have gone from under the pointer in the meantime.
                if this.is_wanted() != open {
                    return;
                }
                // A press somewhere else closes it then.
                this.held.set(this.held.get() || (open && !closes));
                this.set_open(open);
            });
        });
    }

    fn set_open(self: &Rc<Self>, open: bool) {
        let open = open || self.keep_open;
        if self.open.replace(open) == open {
            return;
        }
        self.hide.stop();
        if open {
            self.sent_away.set(false);
            self.menu.close(self);
            self.hide_details();
            quick::opened(self);
            layouts::forget_draft(self);
            // Later, because a program that does not answer must not hold the panel back.
            later(&Rc::downgrade(self), |this| layouts::opened(this));
            self.fit_rest();
            if !self.demo {
                self.modules.show_page(true);
                modules::show_lacks(&self.panel.global());
                self.updates.look();
                self.show_updates();
            }
            self.place_panel();
            if let Err(error) = self.panel.show() {
                log_error!("cannot show the panel: {error}");
                // Otherwise the next press would only close what is not there.
                self.open.set(false);
                self.held.set(false);
                if !self.demo {
                    self.modules.show_page(false);
                }
                return;
            }
            log_event!("the panel opens: {:?}", self.panel.get_page());
            // It may still be there, because it was just about to go.
            self.was_seen.set(self.seen.get());
            self.shown_at.set(Some(Instant::now()));
            // A panel that only follows the pointer must not take the keyboard for this.
            if self.held.get() || nimb_shell::SEES_PRESSES {
                // A program that starts with an open panel has no window for it yet.
                let weak = Rc::downgrade(self);
                nimb_shell::once_there(&self.panel, move |panel| {
                    with(&weak, |this| {
                        if this.open.get() {
                            nimb_shell::watch_presses(panel.window(), true);
                        }
                    });
                });
            }
            // Reading the closed size first gives the animation its starting point.
            self.panel.get_shape_width();
            self.panel.get_shape_height();
        } else {
            self.log_closing();
            self.held.set(false);
            quick::closed(self);
            nimb_shell::watch_presses(self.panel.window(), false);
            self.panel.invoke_stop_typing();
            let weak = Rc::downgrade(self);
            self.hide.start(TimerMode::SingleShot, self.takes(HIDE_DELAY), move || {
                with(&weak, |this| {
                    this.put_away();
                    this.follow_display();
                });
            });
            self.fit_rest();
        }
        self.panel.set_open(open);
        if !self.demo {
            self.modules.set_open(open);
            if open {
                self.modules.messages.see_all();
            }
            // The permission may have been given in the system settings.
            self.wheel.follow_fingers(self);
        }
        self.follow_paste();
    }

    fn log_start(&self) {
        let monitors = sizes(&nimb_shell::monitors(self.rest.window()));
        let settings = self.settings.borrow();
        let (style, trigger) = (settings.style, settings.trigger);
        log_event!("the look: {style:?}, opened by: {trigger:?}, displays: {monitors}");
    }

    /// The system can take a window for shown that nobody sees, and tells no error.
    fn log_closing(&self) {
        let Some(open) = self.shown_at.take().map(|at| at.elapsed()) else { return };
        // A copy for tests is beside the display.
        let hidden = TELLS_WHAT_IS_SEEN && self.shift == 0.0 && !self.was_seen.get();
        let open_for = open.as_secs_f64();
        if hidden && open > SEEN_AFTER {
            log_error!("the panel closes after {open_for:.1} s, and it was never on the display");
        } else {
            log_event!("the panel closes after {open_for:.1} s");
        }
    }

    /// Frees the picture and the glass, so a closed panel costs nothing.
    fn put_away(self: &Rc<Self>) {
        nimb_shell::set_backdrop(self.panel.window(), None);
        self.over_panel.set(false);
        // Hiding a window that is already hidden is harmless.
        let _ = self.panel.hide();
        // Pages without a tab of their own are not expected the next time.
        let page = self.panel.get_page();
        if page == PageKind::Speed && self.modules.speed.is_wanted() {
            // It goes on, or its result has not been seen.
        } else if page == PageKind::Sound || self.begins_at_home() {
            self.panel.set_page(PageKind::Home);
        } else if matches!(page, PageKind::Load | PageKind::Speed) {
            self.panel.set_page(PageKind::System);
        }
        self.typing.set(false);
        self.install_soon();
        if !self.demo {
            self.modules.show_page(false);
        }
    }

    fn begins_at_home(&self) -> bool {
        self.settings.borrow().panel.first_page == FirstPage::Home
    }

    /// Call it when the choice or the displays have changed. With one display nothing is watched.
    fn watch_displays(self: &Rc<Self>) {
        let follow = self.settings.borrow().panel.display == OnDisplay::Pointer;
        let weak = Rc::downgrade(self);
        let moved = move || with(&weak, Self::follow_display);
        let watch = follow.then(|| PointerWatch::new(self.rest.window(), moved));
        self.displays.replace(watch.flatten());
        self.follow_display();
    }

    /// Takes the island to the display with the pointer, if it may be there. Whatever is open
    /// stays where it is.
    fn follow_display(self: &Rc<Self>) {
        self.go_to(nimb_shell::pointer_monitor(self.rest.window()).as_deref());
    }

    /// Notifications come out of the island, so it has to be where they are wanted.
    fn go_to_notices(self: &Rc<Self>) {
        if self.over_rest.get() {
            // It does not leave from under the pointer.
            return;
        }
        if self.settings.borrow().panel.notices_at_pointer {
            return self.follow_display();
        }
        let monitors = nimb_shell::monitors(self.rest.window());
        let main = monitors.into_iter().find(|monitor| monitor.primary);
        self.go_to(main.map(|monitor| monitor.id).as_deref());
    }

    fn is_busy(&self) -> bool {
        self.open.get() || self.hide.running() || self.moving.get().is_some()
    }

    fn go_to(self: &Rc<Self>, wanted: Option<&str>) {
        let monitors = nimb_shell::monitors(self.rest.window());
        let wanted = wanted.filter(|_| !self.is_busy());
        let now = self.at.borrow().clone();
        let (island, others) = {
            let settings = self.settings.borrow();
            let places = settings.panel.places(&monitors, wanted, now.as_deref());
            let Some(places) = places else { return };
            let others: Vec<_> = places.pictures.iter().map(|other| other.id.clone()).collect();
            (places.island.id.clone(), others)
        };
        let moved = nimb_shell::aim(&island);
        self.at.replace(Some(island));
        if moved {
            self.place_rest();
        }
        self.pictures.keep(&Rc::downgrade(self), &others);
        self.draw_pictures();
        self.see_island();
        if moved {
            self.notices.refresh();
            nimb_shell::feel_pointer(self.rest.window());
        }
    }

    /// The pointer is on a picture of the island.
    pub fn enter(self: &Rc<Self>, display: &str) {
        if !self.is_busy() {
            self.go_to(Some(display));
        }
    }

    /// Without a pointer over it before, or while the panel is open on another display.
    pub fn press_picture(self: &Rc<Self>, display: &str, on: SlotKind) {
        let wait = if self.is_busy() {
            self.dismiss();
            self.takes(HIDE_DELAY) + SPARE
        } else {
            Duration::ZERO
        };
        let (weak, display) = (Rc::downgrade(self), display.to_owned());
        Timer::single_shot(wait, move || {
            with(&weak, |this| {
                this.go_to(Some(&display));
                this.press_rest(on);
            });
        });
    }

    pub fn draw_pictures(self: &Rc<Self>) {
        let covered = self.covered.get();
        for picture in self.pictures.all() {
            picture.copy(&self.rest);
            paint(&picture.rest.global(), ThemeChoice::NightGlass, &self.settings.borrow().look);
            let window = picture.rest.window();
            nimb_shell::set_over_full_screen(
                window,
                !self.settings.borrow().island.hide_full_screen,
            );
            nimb_shell::accept_drags(window, self.opens_on_drag());
            if let Some(rect) = self.shape(&picture.rest, Some(&picture.display()), false) {
                nimb_shell::place(window, rect);
            }
            // The island itself is there before anybody can take hold of it.
            picture.rest.set_movable(false);
            if covered == window.is_visible() {
                let done = if covered { picture.rest.hide() } else { picture.rest.show() };
                modules::report("show the island on a display", done);
            }
        }
    }

    /// A window covers the island or a picture of it, or does no more.
    pub fn see_island(self: &Rc<Self>) {
        self.modules.island.look_at(self.pictures.are_seen());
    }

    fn opens_on_drag(&self) -> bool {
        let settings = self.settings.borrow();
        !self.demo && settings.modules.shelf && settings.shelf.open_on_drag
    }

    /// Whether something can be dropped on the island, which is `rest`, or on the panel.
    fn takes_drags(&self, rest: bool) -> bool {
        if rest { self.opens_on_drag() } else { self.settings.borrow().modules.shelf }
    }

    /// The open settings name the displays.
    pub fn show_displays(&self) {
        if let Some(window) = &*self.settings_window.borrow() {
            choices::show_displays(window, &self.settings.borrow(), &self.monitors());
        }
    }

    pub fn monitors(&self) -> Vec<Monitor> {
        nimb_shell::monitors(self.rest.window())
    }

    pub fn display(&self) -> Option<Display> {
        self.display_of(&self.rest)
    }

    fn display_of(&self, rest: &Rest) -> Option<Display> {
        let display = nimb_shell::target_display(rest.window())?;
        Some(if self.no_camera { Display { cutout: None, ..display } } else { display })
    }

    /// Where the capsule is on this display.
    fn spot(&self, display: Option<&str>) -> Spot {
        let settings = self.settings.borrow();
        let own = display.and_then(|display| settings.panel.spots.get(display));
        own.copied().unwrap_or(settings.island.spot)
    }

    /// The height of the content is in the units of the interface.
    fn placement(&self, content_height: f64) -> Option<Placement> {
        self.placement_of(&self.rest, self.at.borrow().as_deref(), content_height)
    }

    fn placement_of(
        &self,
        rest: &Rest,
        at: Option<&str>,
        content_height: f64,
    ) -> Option<Placement> {
        let display = self.display_of(rest)?;
        let (style, zoom) = {
            let settings = self.settings.borrow();
            (settings.style, settings.look.zoom())
        };
        let mut placement = place_zoomed(style, display, content_height, zoom)
            .with_room(rest.get_room().into(), display);
        if rest.global::<Island>().get_listing() {
            placement = placement.with_list(display);
        }
        placement = placement.with_details(rest.get_details_height().into());
        if style == ShellStyle::Island {
            placement = placement.at(self.spot(at), display);
        }
        for rect in [
            &mut placement.closed,
            &mut placement.grown,
            &mut placement.detailed,
            &mut placement.open,
        ] {
            rect.x += self.shift;
        }
        Some(placement)
    }

    /// Nothing goes on, and then the user does not want to see the island. The pointer brings it
    /// back.
    fn is_tucked(&self, rest: &Rest, display: Display, used: bool) -> bool {
        let settings = self.settings.borrow();
        settings.style == ShellStyle::Island
            && settings.island.hide_idle
            && display.cutout.is_none()
            && rest.get_idle()
            && !used
    }

    fn shape_rest(&self) -> Option<Rect> {
        let used = self.moving.get().is_some()
            || self.grown.get()
            || self.rest.get_detailed()
            || self.open.get();
        self.shape(&self.rest, self.at.borrow().as_deref(), used)
    }

    /// Tells the island or a picture of it its size. `used` means that it has the pointer or the
    /// panel, which a picture never has. Returns where its window belongs.
    fn shape(&self, rest: &Rest, at: Option<&str>, used: bool) -> Option<Rect> {
        let display = self.display_of(rest)?;
        let island = self.settings.borrow().style == ShellStyle::Island;
        rest.set_island(island);
        rest.set_capsule(island && display.cutout.is_none());
        rest.set_movable(island && display.cutout.is_none());
        rest.set_camera(display.cutout.map_or(0.0, |cutout| cutout.width) as f32);
        let mut placement = self.placement_of(rest, at, 0.0)?;
        rest.set_rest_height(placement.closed.height as f32);
        rest.set_details_width(placement.detailed.width as f32);
        let tucked = self.is_tucked(rest, display, used);
        rest.set_tucked(tucked);
        if tucked {
            placement = placement.hidden(display);
        }
        let detailed = rest.get_detailed() && rest.get_details_height() > 0.0;
        let rect = match (detailed, used && self.grown.get()) {
            (true, _) => placement.detailed,
            (false, true) => placement.grown,
            (false, false) => placement.closed,
        };
        rest.set_shape_width(rect.width as f32);
        rest.set_shape_height(rect.height as f32);
        Some(rect)
    }

    fn place_rest(&self) {
        self.shrink.stop();
        // The pointer has it.
        if self.moving.get().is_some() {
            return;
        }
        if let Some(rect) = self.shape_rest() {
            self.rest_place.set(Some(rect));
            nimb_shell::place(self.rest.window(), rect);
        }
    }

    /// Lets the island move to the size it should have now. The window is only as large as
    /// needed, so at rest it covers nothing beside the island. It gets smaller at the end.
    fn fit_rest(self: &Rc<Self>) {
        self.shrink.stop();
        if self.moving.get().is_some() {
            return;
        }
        let before = self.rest_place.get();
        let Some(rect) = self.shape_rest() else { return };
        // Growing and shrinking keep the middle and the upper edge. Anything else is a new place.
        let middle = |rect: Rect| rect.x + rect.width / 2.0;
        let before = before
            .filter(|before| (middle(*before) - middle(rect)).abs() < 1.0 && before.y == rect.y);
        let room = before.map_or(rect, |before| Rect {
            x: rect.x.min(before.x),
            y: rect.y,
            width: rect.width.max(before.width),
            height: rect.height.max(before.height),
        });
        if before != Some(room) {
            self.rest_place.set(Some(room));
            nimb_shell::place(self.rest.window(), room);
        }
        if room != rect {
            let weak = Rc::downgrade(self);
            self.shrink.start(TimerMode::SingleShot, self.takes(SHRINK_DELAY), move || {
                with(&weak, |this| {
                    this.place_rest();
                    // It may have gone from under the pointer, and the system does not say so.
                    later(&Rc::downgrade(this), |this| {
                        let window = this.rest.window();
                        if this.over_rest.get() && !nimb_shell::pointer_inside(window) {
                            nimb_shell::feel_pointer(window);
                        }
                    });
                });
            });
        }
    }

    fn place_panel(&self) {
        // The width decides the layout, and the layout decides the height.
        let Some(Placement { open, mouth, columns, compact, .. }) = self.placement(0.0) else {
            return;
        };
        let zoom = self.settings.borrow().look.zoom();
        nimb_shell::set_zoom(self.panel.window(), zoom);
        self.panel.set_mouth((mouth / zoom) as f32);
        self.panel.set_columns(columns.into());
        self.panel.set_compact(compact);
        let height = f64::from(self.panel.get_content_height()) * zoom;
        nimb_shell::place(self.panel.window(), Rect { height, ..open });
        nimb_ui::settle(self.panel.window());
        let height = f64::from(self.panel.get_content_height());
        if let Some(placement) = self.placement(height) {
            nimb_shell::place(self.panel.window(), placement.open);
            self.panel_place.set(Some(placement.open));
            self.fit_backdrop();
        }
    }

    fn leave_for_settings(self: &Rc<Self>, page: Option<SettingsPage>) {
        self.over_panel.set(false);
        self.set_open(false);
        self.open_settings(page);
    }

    pub fn open_settings(self: &Rc<Self>, page: Option<SettingsPage>) {
        log_event!("the settings open");
        let open = self.settings_window.borrow().as_ref().map(SettingsWindow::clone_strong);
        let window = match open {
            Some(window) => {
                if let Some(page) = page {
                    window.invoke_turn_to(page);
                }
                window
            }
            None => {
                let window = match settings_window::create(self) {
                    Ok(window) => window,
                    Err(error) => {
                        log_error!("cannot open the settings: {error}");
                        return;
                    }
                };
                settings_window::show(self, &window, &self.settings.borrow());
                settings_window::show_state(self, &window);
                self.fill_news(&window);
                self.updates.show(&window.global());
                self.show_shortcuts(&window);
                if let Some(page) = page {
                    window.set_page(page);
                }
                self.settings_window.replace(Some(window.clone_strong()));
                window
            }
        };
        // Nothing is borrowed here, because showing a window first ends what was typed in this one
        // or in the menu, and that changes the settings.
        //
        // Where nothing else does it, hiding first brings an open window back to the front.
        if !nimb_shell::come_back(window.window()) {
            if let Err(error) = window.hide().and_then(|()| window.show()) {
                log_error!("cannot show the settings: {error}");
            }
            if self.shift == 0.0 {
                // Some systems show a window without giving it the keyboard.
                nimb_shell::once_there(&window, |window| {
                    nimb_shell::come_back(window.window());
                });
            }
        }
        if self.shift != 0.0 {
            // A copy for tests stays out of the user's way.
            let size = window.window().size().to_logical(window.window().scale_factor());
            let (width, height) = (size.width.into(), size.height.into());
            nimb_shell::place(window.window(), Rect { x: self.shift, y: 44.0, width, height });
        }
    }

    /// The first start after an update shows once what is new.
    fn look_for_news(self: &Rc<Self>) {
        let Some(folder) = self.data_dir.as_deref().filter(|_| !self.demo) else { return };
        self.updated_from.set(news::updated_from(folder, Version::current()));
        self.show_news();
    }

    fn show_news(self: &Rc<Self>) {
        let Some(folder) = self.data_dir.as_deref().filter(|_| self.updated_from.get().is_some())
        else {
            return;
        };
        if nimb_shell::is_quiet(true) {
            let weak = Rc::downgrade(self);
            self.quiet.borrow_mut().get_or_insert_with(|| {
                nimb_shell::watch_quiet(move || {
                    // Later, because the watch ends with the news and must not end inside its call.
                    let weak = weak.clone();
                    Timer::single_shot(Duration::ZERO, move || with(&weak, Self::show_news));
                })
            });
            return;
        }
        self.quiet.take();
        self.open_settings(Some(SettingsPage::About));
        // The open window keeps the list of all versions since the update.
        modules::report("remember the version", news::remember(folder, Version::current()));
    }

    fn fill_news(&self, window: &SettingsWindow) {
        let russian = speaks_russian(self.settings.borrow().language);
        window.global::<SettingsOptions>().set_news(news::model(russian, self.updated_from.get()));
    }

    /// Drops the closed window, because it is opened rarely and would only hold memory.
    pub fn forget_settings_window(self: &Rc<Self>) {
        let weak = Rc::downgrade(self);
        // Later, because the window is still handling the event that closed it.
        Timer::single_shot(Duration::ZERO, move || {
            with(&weak, |this| {
                this.settings_window.take();
                if this.presenter.is_placing() {
                    this.presenter.place_by_hand(this, false);
                }
                this.modules.calendar.set_watched(false);
                this.updated_from.take();
                this.settings_in_front.set(false);
                if this.previews.get() {
                    this.end_preview();
                }
                // It may have been closed while it was waiting for new keys.
                this.pause_shortcuts(false);
                this.install_soon();
            });
        });
    }

    /// The user may have allowed it in the system settings.
    pub fn follow_keys(self: &Rc<Self>) {
        self.modules.follow_keys();
        self.wheel.follow_fingers(self);
        self.presenter.follow(self);
    }

    pub fn allow_keys(&self) {
        self.modules.ask_keys.allow();
    }

    /// The user has answered the system.
    pub fn keys_allowed(self: &Rc<Self>) {
        self.follow_keys();
        if let Some(window) = &*self.settings_window.borrow() {
            settings_window::show_access(window);
        }
        self.picker.show_access();
        layouts::refresh(self);
        self.menu.refresh(self);
    }

    /// The menu has opened or closed, see [`Modules::set_menu`].
    pub fn follow_menu(self: &Rc<Self>, menu: MenuView) {
        if !self.demo {
            self.modules.set_menu(menu);
        }
        if menu == MenuView::Closed {
            // It may have waited for the end of this.
            self.install_update();
        }
    }

    /// Something that the modules know has changed, often several things at once.
    fn follow_live(self: &Rc<Self>) {
        let watched = self.open.get()
            || self.menu.is_open()
            || self.wheel.is_open()
            || self.settings_window.borrow().is_some();
        if watched && !self.live.replace(true) {
            later(&Rc::downgrade(self), |this| {
                this.live.set(false);
                if this.open.get() {
                    quick::refresh(this);
                }
                this.menu.follow(this);
                this.wheel.follow(this);
                if let Some(window) = &*this.settings_window.borrow() {
                    settings_window::show_state(this, window);
                }
            });
        }
    }

    /// Whoever uses a function that is off wants it on.
    pub fn switch_on(self: &Rc<Self>, function: fn(&mut Functions)) {
        self.edit_settings(|settings| function(&mut settings.modules));
    }

    pub fn keep_awake(&self, on: bool) {
        if on != self.modules.awake.is_wanted() {
            self.modules.awake.toggle();
        }
    }

    /// For one of the times on the home page.
    pub fn start_awake(&self, choice: i32) {
        self.panel.global::<Awake>().invoke_pick(choice);
    }

    /// Those of NimbTray off, or on in the size they had before.
    pub fn turn_notices(self: &Rc<Self>, on: bool) {
        self.edit_settings(|settings| turn_notices(settings, on));
    }

    /// Those of the other applications as well.
    pub fn turn_all_notices(self: &Rc<Self>, on: bool) {
        self.edit_settings(|settings| {
            turn_notices(settings, on);
            settings.messages.on = on;
        });
    }

    /// A press on a reading in the menu bar. The next one on the same reading closes the panel.
    fn toggle_page(self: &Rc<Self>, page: PageKind) {
        // The press itself has closed it already, because it was outside.
        let closed = self.pressed_away.take();
        let closed = closed.is_some_and(|(at, shown)| at.elapsed() < SAME_PRESS && shown == page);
        let shown = self.held.get() && self.open.get() && self.panel.get_page() == page;
        if closed || shown {
            self.dismiss();
        } else {
            self.open_page(page);
        }
    }

    /// Something in the menu bar was pressed.
    fn press_bar(self: &Rc<Self>, press: BarPress) {
        let page = press.reading.filter(|_| !press.menu).map(bar::page);
        let on = press.reading.map_or("the icon".to_owned(), |reading| format!("{reading:?}"));
        log_event!("a press in the menu bar: {on}");
        match page {
            // Without its page, the panel shows what it has.
            Some(PageKind::System) if !self.settings.borrow().modules.system => {
                self.toggle_page(PageKind::Home);
            }
            Some(page) => self.toggle_page(page),
            None => self.menu.press(self, Some((press.screen, press.place))),
        }
    }

    /// Opens the panel where this function is.
    pub fn show_function(self: &Rc<Self>, function: SettingsPage) {
        self.open_page(match function {
            SettingsPage::Limits => PageKind::Limits,
            SettingsPage::System => PageKind::System,
            SettingsPage::Timer => PageKind::Timer,
            SettingsPage::Clipboard => PageKind::Clipboard,
            SettingsPage::Shelf => PageKind::Shelf,
            SettingsPage::Notes => PageKind::Notes,
            SettingsPage::World => PageKind::World,
            SettingsPage::Calendar => PageKind::Calendar,
            SettingsPage::Calculator => PageKind::Calculator,
            SettingsPage::Sound => PageKind::Sound,
            SettingsPage::Windows => PageKind::Windows,
            _ => PageKind::Home,
        });
    }

    pub fn notices(&self) -> &Rc<Notices> {
        &self.notices
    }

    pub fn updates(&self) -> &Updates {
        &self.updates
    }

    /// The user has pressed something about a new version, or a thread has a result.
    pub fn follow_updates(self: &Rc<Self>) {
        self.updates.follow();
        self.show_updates();
        self.install_update();
    }

    fn show_updates(&self) {
        if let Some(window) = &*self.settings_window.borrow() {
            self.updates.show(&window.global());
        }
        self.show_new_version();
        self.menu.refresh(self);
    }

    /// The dot in the icon, for those who do not open the panel.
    fn show_new_version(&self) {
        let version = self.updates.version();
        let look = &self.settings.borrow().look;
        if nimb_shell::HOLDS_READINGS {
            self.modules.bar.set_news(&version, look);
        }
        if let Some(tray) = &*self.tray.borrow() {
            let icons = tray::icons(look, !version.is_empty());
            let [for_dark, for_light] = icons.map(Image::from_rgba8_premultiplied);
            let is_dark = nimb_shell::has_dark_bar();
            tray.set_for_light_bar(if is_dark { for_dark.clone() } else { for_light });
            tray.set_for_dark_bar(for_dark);
            tray.set_new_version(version);
        }
    }

    /// Lets go of the keys while the user chooses new ones, or takes them again.
    pub fn pause_shortcuts(self: &Rc<Self>, pause: bool) {
        if pause {
            self.keys.pause();
        } else {
            self.keys.resume();
            self.follow_shortcuts();
        }
    }

    fn follow_shortcuts(self: &Rc<Self>) {
        self.keys.apply(self, &self.settings.borrow());
        if let Some(window) = &*self.settings_window.borrow() {
            self.show_shortcuts(window);
        }
    }

    /// The desktop has decided about the keys, maybe together with the user.
    fn follow_key_answers(self: &Rc<Self>) {
        let refused = self.keys.refused();
        if !refused.is_empty() {
            // Otherwise it would ask again at every start.
            choices::edit(&Rc::downgrade(self), |settings| {
                refused.iter().for_each(|action| settings.set_keys(*action, None));
            });
        }
        if let Some(window) = &*self.settings_window.borrow() {
            self.show_shortcuts(window);
        }
    }

    fn show_shortcuts(&self, window: &SettingsWindow) {
        let settings = self.settings.borrow();
        choices::show_shortcuts(window, &settings, |action| self.is_taken(action));
        layout_options::show_lines(self, window, &settings);
    }

    /// Whether another application has the keys.
    pub fn is_taken(&self, action: KeyAction) -> bool {
        self.keys.is_taken(action)
    }

    pub fn update_from_menu(self: &Rc<Self>) {
        if self.updates.has_news() && self.updates.is_replaceable() {
            self.updates.install();
        } else {
            if !self.updates.has_news() {
                self.updates.check();
            }
            self.open_settings(Some(SettingsPage::General));
        }
        self.follow_updates();
    }

    /// The panel was the last thing in the way, but what was pressed in it can still be on its way,
    /// such as the keys that paste.
    fn install_soon(self: &Rc<Self>) {
        if self.updates.is_prepared() {
            let weak = Rc::downgrade(self);
            Timer::single_shot(INSTALL_PAUSE, move || with(&weak, |this| this.install_update()));
        }
    }

    /// Ends this version if a new one is ready to take its place, see `main`.
    fn install_update(&self) {
        let disturbs = self.open.get()
            || self.menu.is_open()
            || self.wheel.is_open()
            || self.picker.is_open()
            || self.search.is_open()
            || self.settings_window.borrow().is_some()
            // They would be on again, and the user may be in a call.
            || self.modules.is_microphone_off()
            // They would end in the middle.
            || self.presenter.is_used()
            || self.cleaner.is_running()
            || self.reading.is_taking()
            || self.modules.speed.is_wanted()
            || self.moving.get().is_some()
            // On Windows a new start could push a game or a film aside.
            || (cfg!(windows) && nimb_shell::is_covered(self.rest.window()))
            // What runs goes on in the new version, but a finished one still waits to be seen.
            || matches!(self.modules.countdown.state(), State::Finished { .. });
        if self.updates.hand_over(disturbs) {
            // Fails only when no event loop is running, and then there is nothing to stop.
            let _ = slint::quit_event_loop();
        }
    }

    /// Nothing of this version stays on the screen while the new one starts.
    pub fn hide(&self) {
        self.tray.take();
        self.modules.bar.hide();
        self.menu.hide();
        self.wheel.hide();
        self.picker.hide();
        self.search.hide(self);
        // Hiding a window that is already hidden is harmless.
        let _ = self.settings_window.take().map(|window| window.hide());
        let _ = self.panel.hide();
        let _ = self.rest.hide();
    }

    /// Puts the icon into the bar or takes it away.
    fn fit_tray(self: &Rc<Self>) {
        let settings = self.settings.borrow();
        let wanted = tray::is_available() && settings.tray && !self.demo;
        if nimb_shell::HOLDS_READINGS {
            // Nothing is borrowed then, because the readings come at once.
            drop(settings);
            self.show_new_version();
            let weak = Rc::downgrade(self);
            self.modules.bar.set_icon(wanted, move |press| {
                later(&weak, move |this| this.press_bar(press));
            });
            return;
        }
        let mut slot = self.tray.borrow_mut();
        if !wanted {
            slot.take();
        } else if slot.is_none() {
            *slot = modules::report("show the icon", self.create_tray());
        }
        if let Some(tray) = &*slot {
            tray.set_awake_available(self.modules.awake.is_available());
        }
        drop((slot, settings));
        self.show_new_version();
    }

    fn create_tray(self: &Rc<Self>) -> Result<Tray, PlatformError> {
        let tray = Tray::new()?;
        let weak = Rc::downgrade(self);
        let on = |action: fn(&Rc<Self>)| {
            let weak = weak.clone();
            // Later, because the menu is still closing.
            move || {
                let weak = weak.clone();
                Timer::single_shot(Duration::ZERO, move || with(&weak, action));
            }
        };
        tray.on_open_panel(on(Self::keep_open));
        tray.on_toggle_awake(on(|this| this.modules.awake.toggle()));
        tray.on_open_settings(on(|this| this.open_settings(None)));
        tray.on_update(on(Self::update_from_menu));
        tray.on_quit(|| {
            // Fails only when no event loop is running, and then there is nothing to stop.
            let _ = slint::quit_event_loop();
        });
        let weak = tray.as_weak();
        self.modules.awake.on_change(move |on| {
            if let Some(tray) = weak.upgrade() {
                tray.set_awake(on);
            }
        });
        tray.show()?;
        Ok(tray)
    }

    /// The theme for now, and how to write with its colours.
    pub fn dress(&self, global: &Theme) {
        self.paint(global);
        global.set_fill_opacity(fill_opacity(self.theme(), &self.settings.borrow().look));
    }

    /// The same for a window without glass.
    pub fn paint(&self, global: &Theme) {
        paint(global, self.theme(), &self.settings.borrow().look);
    }

    pub fn theme(&self) -> ThemeChoice {
        self.settings.borrow().theme_now(nimb_shell::is_dark(self.rest.window()))
    }

    /// How long to wait for a movement, if it usually takes a little less than `usual`.
    pub fn takes(&self, usual: Duration) -> Duration {
        let pace = self.settings.borrow().look.motion.pace(nimb_shell::reduce_motion());
        SPARE + usual.saturating_sub(SPARE).mul_f32(pace)
    }

    /// The system has become light or dark.
    fn follow_appearance(self: &Rc<Self>) {
        if self.settings.borrow().look.follow_system {
            self.apply_settings();
            self.apply_notices();
        }
    }

    /// The hand is on a slider. The panel comes out and follows at once, and nothing else has to
    /// know before the hand lets go, see [`Self::keep_look`].
    pub fn slide_look(self: &Rc<Self>, change: impl FnOnce(&mut Look)) {
        change(&mut self.settings.borrow_mut().look);
        self.look.stop();
        self.apply_theme();
        self.hover.stop();
        self.previews.set(true);
        self.held.set(true);
        if self.open.get() {
            self.place_panel();
        } else {
            self.set_open(true);
        }
        if let Some(window) = &*self.settings_window.borrow() {
            program_options::show_look(window, &self.settings.borrow());
            self.keep_slider_in_sight(window);
        }
    }

    /// The panel is in front of the settings, unless it would cover the slider.
    fn keep_slider_in_sight(&self, window: &SettingsWindow) {
        let covers = nimb_shell::pointer(window.window()).zip(self.panel_place.get());
        let covers = covers.is_some_and(|((_, x, y), panel)| {
            (panel.x - self.shift..panel.x - self.shift + panel.width).contains(&x)
                && y < panel.y + panel.height + SLIDER_MARGIN
        });
        if self.settings_in_front.replace(covers) != covers {
            nimb_shell::set_above_panels(window.window(), covers);
        }
    }

    /// The hand has let go of the slider.
    pub fn keep_look(self: &Rc<Self>) {
        if !self.previews.get() {
            return;
        }
        self.store_look();
        let weak = Rc::downgrade(self);
        self.look.start(TimerMode::SingleShot, LOOK_STAYS, move || {
            with(&weak, Self::end_preview);
        });
    }

    /// The hand is on the circle with all colours. What can be seen follows at once, and nothing
    /// is stored before the hand lets go, see [`Self::store_look`].
    pub fn try_accent(&self, accent: Colour) {
        self.settings.borrow_mut().look.pick_accent(accent);
        self.apply_theme();
        if let Some(window) = &*self.settings_window.borrow() {
            self.paint(&window.global());
            program_options::show_look(window, &self.settings.borrow());
        }
    }

    /// Whatever has not followed on the way does now.
    pub fn store_look(self: &Rc<Self>) {
        self.save_settings();
        self.apply_notices();
        self.menu.refresh(self);
    }

    fn end_preview(self: &Rc<Self>) {
        self.look.stop();
        self.previews.set(false);
        if self.settings_in_front.replace(false)
            && let Some(window) = &*self.settings_window.borrow()
        {
            nimb_shell::set_above_panels(window.window(), false);
        }
        if self.over_panel.get() {
            // Somebody has found something to do there.
            self.held.set(!self.settings.borrow().closes_on_leave());
        } else {
            self.dismiss();
        }
    }

    pub fn load_settings(self: &Rc<Self>, file: &Path) -> io::Result<()> {
        let loaded = self.settings.borrow().import(file)?;
        self.edit_settings(|settings| *settings = loaded);
        Ok(())
    }

    /// The island is over an application in full screen only if the user wants it. The panel opens
    /// everywhere, because it comes only when it is asked for.
    fn follow_full_screen(self: &Rc<Self>) {
        let hides = self.settings.borrow().island.hide_full_screen;
        nimb_shell::set_over_full_screen(self.rest.window(), !hides);
        nimb_shell::set_over_full_screen(self.panel.window(), true);
        let watches = hides && nimb_shell::SEES_FULL_SCREEN;
        if watches == self.cover.borrow().is_some() {
            return;
        }
        let weak = Rc::downgrade(self);
        let watch = watches.then(|| {
            nimb_shell::watch_quiet(move || {
                for pause in [COVER_PAUSE, COVER_AGAIN] {
                    let weak = weak.clone();
                    Timer::single_shot(pause, move || with(&weak, |this| this.fit_cover()));
                }
            })
        });
        self.cover.replace(watch);
        self.fit_cover();
    }

    fn fit_cover(self: &Rc<Self>) {
        let watches = self.cover.borrow().is_some();
        let covered = watches && nimb_shell::is_covered(self.rest.window());
        if self.covered.replace(covered) == covered {
            return;
        }
        if covered {
            // Hiding a window that is already hidden is harmless.
            let _ = self.rest.hide();
            // The pointer over it cannot leave it any more.
            self.over_rest.set(false);
            self.grow_island(false);
            self.follow_pointer();
        } else {
            modules::report("show the island", self.rest.show());
            self.place_rest();
            self.modules.island.look();
        }
        self.draw_pictures();
    }

    pub fn edit_settings(self: &Rc<Self>, change: impl FnOnce(&mut Settings)) {
        let before = self.settings.borrow().clone();
        change(&mut self.settings.borrow_mut());
        if before == *self.settings.borrow() {
            return;
        }
        let displays = |panel: &PanelRules| (panel.display, panel.left_out.clone());
        if displays(&before.panel) != displays(&self.settings.borrow().panel) {
            self.watch_displays();
        }
        self.apply_settings();
        self.apply_modules();
        self.fit_tray();
        self.save_settings();
    }

    fn save_settings(&self) {
        let Some(folder) = &self.data_dir else { return };
        // Nobody has seen what is in the file, so it must not be overwritten.
        let kept = if self.unread.get() { Settings::set_aside(folder) } else { Ok(()) };
        let saved = kept.and_then(|()| {
            self.unread.set(false);
            self.settings.borrow().save(folder)
        });
        self.unsaved.set(saved.is_err());
        if let Err(error) = saved {
            log_error!("cannot save the settings: {error}");
        }
    }

    fn apply_modules(self: &Rc<Self>) {
        modules::report("change the log", log::choose(self.settings.borrow().log));
        self.apply_notices();
        self.follow_full_screen();
        if self.demo {
            return;
        }
        let settings = self.settings.borrow().clone();
        self.modules.apply(&settings);
        let reads = settings.modules.screen_text && nimb_shell::READS_TEXT;
        self.reading.follow(reads, &settings.screen_text);
        self.wheel.apply(self, &settings);
        self.presenter.follow(self);
        self.follow_shortcuts();
        self.looking.apply(self, &settings);
        self.updates.apply(settings.updates);
        self.show_updates();
        nimb_shell::accept_drags(self.rest.window(), self.takes_drags(true));
        nimb_shell::accept_drags(self.panel.window(), self.takes_drags(false));
        self.draw_pictures();
    }

    fn apply_notices(&self) {
        self.notices.apply(&self.settings.borrow(), self.theme(), !self.demo);
    }

    pub fn history_length(&self) -> usize {
        if self.demo { 0 } else { self.modules.clips.count() }
    }

    pub fn clear_history(&self) {
        if !self.demo {
            self.modules.clips.clear();
        }
        self.apply_settings();
    }

    fn apply_settings(&self) {
        let settings = self.settings.borrow().clone();
        apply_language(settings.language);
        for limits in [self.panel.global::<Limits>(), self.rest.global::<Limits>()] {
            limits.set_show_used(settings.limits.show_used);
            limits.set_gauge(gauge_kind(settings.limits.gauge));
        }
        let (home, parts) = (self.panel.global::<Home>(), choices::home_parts(&settings));
        if !home.get_parts().iter().eq(parts.iter().copied()) {
            home.set_parts(ModelRc::from(&*parts));
        }
        let (tabs, order) = (self.panel.global::<Pages>(), choices::page_kinds(&settings));
        if !tabs.get_order().iter().eq(order.iter().copied()) {
            tabs.set_order(ModelRc::from(&*order));
        }
        quick::refresh(self);
        self.panel.global::<Windows>().set_enabled(layouts::are_on(&settings));
        layouts::refresh(self);
        if !self.open.get() && self.begins_at_home() {
            self.panel.set_page(PageKind::Home);
        }
        if self.demo {
            self.rest.global::<Island>().set_listing(messages::are_listed(&settings));
        }
        self.apply_theme();
        self.place_rest();
        if self.open.get() {
            self.place_panel();
        }
        if let Some(window) = &*self.settings_window.borrow() {
            settings_window::show(self, window, &settings);
            settings_window::show_state(self, window);
            self.fill_news(window);
        }
        self.menu.refresh(self);
    }

    fn apply_theme(&self) {
        self.dress(&self.panel.global());
        // The island is black in every theme.
        paint(&self.rest.global(), ThemeChoice::NightGlass, &self.settings.borrow().look);
        self.fit_backdrop();
    }

    /// Keeps the system glass the same size as the visible part of the panel.
    fn fit_backdrop(&self) {
        if !self.open.get() && !self.hide.running() {
            // Whatever has changed, a closed panel has none.
            return nimb_shell::set_backdrop(self.panel.window(), None);
        }
        let (theme, zoom) = (self.theme(), self.settings.borrow().look.zoom());
        let size = |size: f32| f64::from(size) * zoom;
        let backdrop = theme.is_glass().then(|| Backdrop {
            width: size(self.panel.get_shape_width()),
            height: size(self.panel.get_shape_height()),
            radius: size(self.panel.global::<Theme>().get_panel_radius()),
            dark: theme.is_dark(),
        });
        nimb_shell::set_backdrop(self.panel.window(), backdrop);
    }
}

/// Another program can hold the file for a moment, for example one that looks for viruses.
fn load_patiently(folder: &Path) -> io::Result<Settings> {
    for _ in 0..LOADS {
        if let Ok(settings) = Settings::load(folder) {
            return Ok(settings);
        }
        thread::sleep(LOAD_PAUSE);
    }
    Settings::load(folder)
}

/// Invented ones for tests and samples, so that they never see the real ones.
fn calendars(options: &Options) -> Arc<dyn System> {
    match options.sample_calendar.or(options.demo.then_some(SampleState::Full)) {
        Some(state) => Arc::new(Samples::new(state, calendar::now())),
        None => nimb_calendar::system(calendar::offset),
    }
}

fn turn_notices(settings: &mut Settings, on: bool) {
    let notices = &mut settings.notices;
    if on != (notices.size != Size::Off) {
        notices.resize(if on { notices.last_size } else { Size::Off });
    }
}

/// Gives a window its colours and the speed of its movements.
pub fn paint(global: &Theme, theme: ThemeChoice, look: &Look) {
    let (on_dark, on_light) = look.accents();
    global.set_kind(theme_kind(theme));
    global.set_accent_on_dark(colour(on_dark));
    global.set_accent_on_light(colour(on_light));
    global.set_pace(look.motion.pace(nimb_shell::reduce_motion()));
}

pub fn colour(Colour([red, green, blue]): Colour) -> Color {
    Color::from_rgb_u8(red, green, blue)
}

fn fill_opacity(theme: ThemeChoice, look: &Look) -> f32 {
    match (theme.glass_fill(look.transparency), nimb_shell::backdrop_kind()) {
        (Some(fill), BackdropKind::Glass | BackdropKind::Blur) => fill,
        _ => 1.0,
    }
}

pub fn speaks_russian(language: Language) -> bool {
    spoken(language) == Language::Russian
}

pub fn spoken(language: Language) -> Language {
    language.or_system(nimb_shell::preferred_language().as_deref())
}

fn apply_language(language: Language) {
    if let Err(error) = slint::select_bundled_translation(spoken(language).code()) {
        log_error!("cannot change the language: {error}");
    }
}

/// For everything that starts inside a window or an event that is still busy with it.
pub fn later(weak: &Weak<Controller>, action: impl FnOnce(&Rc<Controller>) + 'static) {
    let weak = weak.clone();
    Timer::single_shot(Duration::ZERO, move || with(&weak, action));
}

fn with(weak: &Weak<Controller>, action: impl FnOnce(&Rc<Controller>)) {
    if let Some(controller) = weak.upgrade() {
        action(&controller);
    }
}
