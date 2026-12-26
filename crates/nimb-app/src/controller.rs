//! Opens, closes and dresses the panel.

use std::{
    cell::{Cell, RefCell},
    path::PathBuf,
    rc::{Rc, Weak},
    time::Duration,
};

use nimb_clipboard::shelf::Item;
use nimb_core::{
    layout::{Display, Placement, Rect, ShellStyle, place},
    settings::{Language, Settings, Trigger},
};
use nimb_shell::{Backdrop, BackdropKind, DragItem, Event};
use nimb_ui::{
    Clips, Limits, PageKind, Panel, Rest, Settings as SettingsWindow, Shelf, Theme, Typing,
};
use slint::{ComponentHandle, PlatformError, Timer, TimerMode};

use crate::{
    modules::Modules,
    options::Options,
    settings_window::{self, gauge_kind, theme_kind},
};

const OPEN_DELAY: Duration = Duration::from_millis(80);
/// Long enough to cross the menu bar between the top edge and the panel.
const CLOSE_DELAY: Duration = Duration::from_millis(400);
/// Slightly longer than the closing animation in panel.slint.
const HIDE_DELAY: Duration = Duration::from_millis(240);
/// Slightly longer than the animation of the island in panel.slint.
const SHRINK_DELAY: Duration = Duration::from_millis(240);
/// Lets the first frame appear before the modules start talking to the system.
const MODULE_DELAY: Duration = Duration::from_millis(50);
/// Lets the user see the check mark before the panel gives the keyboard back.
const COPIED_DELAY: Duration = Duration::from_millis(300);

/// Uses single-shot timers only, so nothing ticks while the panel rests.
pub struct Controller {
    panel: Panel,
    rest: Rest,
    modules: Rc<Modules>,
    settings: RefCell<Settings>,
    settings_window: RefCell<Option<SettingsWindow>>,
    data_dir: Option<PathBuf>,
    shift: f64,
    keep_open: bool,
    /// Sample data is shown, so nothing on this computer is read or changed.
    demo: bool,
    open: Cell<bool>,
    over_rest: Cell<bool>,
    over_panel: Cell<bool>,
    /// Opened by a press, so it stays until the next one.
    held: Cell<bool>,
    /// Keys go to the panel, so it stays open without the pointer.
    typing: Cell<bool>,
    /// Something is being dragged over one of the windows.
    dragging: Cell<bool>,
    hover: Timer,
    hide: Timer,
    shrink: Timer,
}

impl Controller {
    pub fn new(options: &Options) -> Result<Rc<Self>, PlatformError> {
        let mut settings = options
            .data_dir
            .as_deref()
            .map(Settings::load)
            .transpose()
            .unwrap_or_else(|error| {
                eprintln!("cannot read the settings, using defaults: {error}");
                None
            })
            .unwrap_or_default();
        settings.style = options.style.unwrap_or(settings.style);
        settings.theme = options.theme.unwrap_or(settings.theme);

        let panel = Panel::new()?;
        let rest = Rest::new()?;
        let (folder, board) = (options.content_dir.clone(), options.board.clone());
        let this = Rc::new(Self {
            modules: Modules::new(&panel, &rest, folder, board),
            panel,
            rest,
            settings: RefCell::new(settings),
            settings_window: RefCell::default(),
            data_dir: options.data_dir.clone(),
            shift: options.shift,
            keep_open: options.keep_open,
            demo: options.demo,
            open: Cell::new(false),
            over_rest: Cell::new(false),
            over_panel: Cell::new(false),
            held: Cell::new(false),
            typing: Cell::new(false),
            dragging: Cell::new(false),
            hover: Timer::default(),
            hide: Timer::default(),
            shrink: Timer::default(),
        });
        this.panel.set_page(options.page);
        this.connect();
        this.apply_settings();
        this.rest.show()?;
        let weak = Rc::downgrade(&this);
        Timer::single_shot(MODULE_DELAY, move || with(&weak, |this| this.apply_modules()));
        if options.open || options.keep_open {
            this.held.set(true);
            this.set_open(true);
        }
        if let Some(page) = options.settings_page {
            this.open_settings(Some(page));
        }
        Ok(this)
    }

    pub fn panel(&self) -> &Panel {
        &self.panel
    }

    pub fn rest(&self) -> &Rest {
        &self.rest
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
        self.panel.on_open_settings(on(|this| this.leave_for_settings(None)));
        self.panel.global::<Limits>().on_set_up(on(|this| {
            this.leave_for_settings(Some(settings_window::LIMITS_PAGE));
        }));
        self.panel.global::<Limits>().on_pick_used({
            let weak = weak.clone();
            move |used| {
                with(&weak, |this| this.edit_settings(|settings| settings.limits.show_used = used));
            }
        });
        self.rest.on_pressed(on(|this| {
            this.hover.stop();
            // Touch input sends no hover, so there a second press has to close the panel.
            let by_click = this.settings.borrow().trigger == Trigger::Click;
            let toggle = by_click || !this.over_rest.get();
            let open = !(toggle && this.open.get());
            this.held.set(by_click && open);
            this.set_open(open);
        }));
        self.rest.on_awake_changed(on(|this| {
            this.place_rest();
            if this.open.get() {
                this.place_panel();
            }
        }));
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
            }
        }));
        self.panel.on_dismissed(on(|this| this.dismiss()));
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
        self.panel.global::<Clips>().on_allow(settings_window::allow_clipboard);
        self.panel.global::<Clips>().on_copy({
            let weak = weak.clone();
            move |index| {
                with(&weak, |this| {
                    // The user is about to paste, and needs the keyboard in the other window.
                    if this.modules.clips.copy(index) && this.typing.get() {
                        let weak = Rc::downgrade(this);
                        Timer::single_shot(COPIED_DELAY, move || {
                            with(&weak, |this| this.dismiss())
                        });
                    }
                });
            }
        });
        nimb_shell::on_display_change(on(|this| {
            this.place_rest();
            if this.open.get() {
                this.place_panel();
            }
        }));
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
            Event::Hover(over) => hover(over),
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
                // Where presses are not visible, a press on the island looks the same. The
                // island handles its own.
                if !self.over_rest.get() {
                    let weak = Rc::downgrade(self);
                    // Later, because closing ends the watch that is reporting this.
                    Timer::single_shot(Duration::ZERO, move || with(&weak, |this| this.dismiss()));
                }
                return;
            }
            Event::DragOver(over) => {
                self.set_dragging(over);
                if over {
                    self.panel.set_page(PageKind::Shelf);
                }
            }
            Event::Dropped(items) => {
                self.set_dragging(false);
                self.modules.shelf.add(items.into_iter().map(|item| match item {
                    DragItem::File(path) => Item::File(path),
                    DragItem::Link(link) => Item::Link(link),
                    DragItem::Text(text) => Item::Text(text),
                }));
                // The system reports no movement during a drag.
                let window = if rest { self.rest.window() } else { self.panel.window() };
                hover(nimb_shell::pointer_inside(window));
            }
        }
        self.grow_island(self.over_rest.get());
        self.follow_pointer();
    }

    /// Shows that the island can be pressed. Its window is larger only while it is grown, so at
    /// rest it covers nothing beside it.
    fn grow_island(self: &Rc<Self>, grown: bool) {
        if self.rest.get_grown() == grown {
            return;
        }
        self.shrink.stop();
        if grown {
            self.rest.set_grown(true);
            self.place_rest();
        } else {
            self.rest.set_grown(false);
            let weak = Rc::downgrade(self);
            self.shrink.start(TimerMode::SingleShot, SHRINK_DELAY, move || {
                with(&weak, |this| this.place_rest());
            });
        }
    }

    fn set_dragging(&self, dragging: bool) {
        self.dragging.set(dragging);
        self.panel.global::<Shelf>().set_drop_target(dragging);
    }

    /// Closes the panel whatever the pointer does.
    fn dismiss(self: &Rc<Self>) {
        self.hover.stop();
        self.over_panel.set(false);
        self.set_open(false);
    }

    fn follow_pointer(self: &Rc<Self>) {
        let by_hover = self.settings.borrow().trigger == Trigger::Hover;
        // Resting on the edge keeps an open panel open, whatever opened it.
        let edge = self.over_rest.get() && (by_hover || self.open.get());
        let busy = self.typing.get() || self.dragging.get() || self.held.get();
        let open = edge || busy || self.over_panel.get();
        if open == self.open.get() {
            self.hover.stop();
            return;
        }
        let weak = Rc::downgrade(self);
        let delay = if open { OPEN_DELAY } else { CLOSE_DELAY };
        self.hover.start(TimerMode::SingleShot, delay, move || {
            with(&weak, |this| this.set_open(open));
        });
    }

    fn set_open(self: &Rc<Self>, open: bool) {
        let open = open || self.keep_open;
        if self.open.replace(open) == open {
            return;
        }
        self.hide.stop();
        if open {
            if !self.demo {
                self.modules.show_page(true);
            }
            self.place_panel();
            if let Err(error) = self.panel.show() {
                eprintln!("cannot show the panel: {error}");
                return;
            }
            // A panel that only follows the pointer must not take the keyboard for this.
            if self.held.get() || nimb_shell::SEES_PRESSES {
                nimb_shell::watch_presses(self.panel.window(), true);
            }
            // Reading the closed size first gives the animation its starting point.
            self.panel.get_shape_width();
            self.panel.get_shape_height();
        } else {
            self.held.set(false);
            nimb_shell::watch_presses(self.panel.window(), false);
            self.panel.invoke_stop_typing();
            let weak = Rc::downgrade(self);
            self.hide.start(TimerMode::SingleShot, HIDE_DELAY, move || {
                with(&weak, |this| this.put_away());
            });
        }
        self.panel.set_open(open);
        if !self.demo {
            self.modules.set_open(open);
        }
    }

    /// Frees the picture and the glass, so a closed panel costs nothing.
    fn put_away(&self) {
        nimb_shell::set_backdrop(self.panel.window(), None);
        self.over_panel.set(false);
        // Hiding a window that is already hidden is harmless.
        let _ = self.panel.hide();
        self.typing.set(false);
        if !self.demo {
            self.modules.show_page(false);
        }
    }

    fn placement(&self, content_height: f64) -> Option<Placement> {
        let display = nimb_shell::target_display(self.rest.window())?;
        let mut placement = place(self.settings.borrow().style, display, content_height);
        if self.has_wings(display) {
            placement = placement.with_wings();
        }
        placement.closed.x += self.shift;
        placement.grown.x += self.shift;
        placement.open.x += self.shift;
        Some(placement)
    }

    /// Whether the island has to reach beyond the camera, so that its mark can be seen.
    fn has_wings(&self, display: Display) -> bool {
        let island = self.settings.borrow().style == ShellStyle::Island;
        island && display.cutout.is_some() && self.rest.get_awake()
    }

    fn place_rest(&self) {
        let Some(display) = nimb_shell::target_display(self.rest.window()) else { return };
        let Some(placement) = self.placement(0.0) else { return };
        let island = self.settings.borrow().style == ShellStyle::Island;
        self.rest.set_capsule(island && display.cutout.is_none());
        self.rest.set_wings(self.has_wings(display));
        self.rest.set_rest_width(placement.closed.width as f32);
        self.rest.set_rest_height(placement.closed.height as f32);
        let grown = self.rest.get_grown();
        nimb_shell::place(
            self.rest.window(),
            if grown { placement.grown } else { placement.closed },
        );
    }

    fn place_panel(&self) {
        // The width decides the layout, and the layout decides the height.
        let Some(Placement { open, mouth, columns, compact, .. }) = self.placement(0.0) else {
            return;
        };
        self.panel.set_mouth(mouth as f32);
        self.panel.set_columns(columns.into());
        self.panel.set_compact(compact);
        let height = self.panel.get_content_height().into();
        nimb_shell::place(self.panel.window(), Rect { height, ..open });
        nimb_ui::settle(self.panel.window());
        let height = f64::from(self.panel.get_content_height());
        if let Some(placement) = self.placement(height) {
            nimb_shell::place(self.panel.window(), placement.open);
            self.fit_backdrop();
        }
    }

    fn leave_for_settings(self: &Rc<Self>, page: Option<i32>) {
        self.over_panel.set(false);
        self.set_open(false);
        self.open_settings(page);
    }

    fn open_settings(self: &Rc<Self>, page: Option<i32>) {
        let mut slot = self.settings_window.borrow_mut();
        if slot.is_none() {
            match settings_window::create(self) {
                Ok(window) => {
                    settings_window::show(&window, &self.settings.borrow(), self.history_length());
                    *slot = Some(window);
                }
                Err(error) => eprintln!("cannot open the settings: {error}"),
            }
        }
        if let Some(window) = &*slot {
            if let Some(page) = page {
                window.set_page(page);
            }
            // Hiding first brings a window that is already open back to the front.
            let shown = window.hide().and_then(|()| window.show());
            if let Err(error) = shown {
                eprintln!("cannot show the settings: {error}");
            }
        }
    }

    /// Drops the closed window, because it is opened rarely and would only hold memory.
    pub fn forget_settings_window(self: &Rc<Self>) {
        let weak = Rc::downgrade(self);
        // Later, because the window is still handling the event that closed it.
        Timer::single_shot(Duration::ZERO, move || {
            with(&weak, |this| {
                this.settings_window.take();
            });
        });
    }

    pub fn edit_settings(self: &Rc<Self>, change: impl FnOnce(&mut Settings)) {
        let before = self.settings.borrow().clone();
        change(&mut self.settings.borrow_mut());
        if before == *self.settings.borrow() {
            return;
        }
        self.apply_settings();
        self.apply_modules();
        if let Some(folder) = &self.data_dir
            && let Err(error) = self.settings.borrow().save(folder)
        {
            eprintln!("cannot save the settings: {error}");
        }
    }

    fn apply_modules(&self) {
        if self.demo {
            return;
        }
        let settings = self.settings.borrow().clone();
        self.modules.apply(&settings);
        for window in [self.rest.window(), self.panel.window()] {
            nimb_shell::accept_drags(window, settings.modules.shelf);
        }
    }

    fn history_length(&self) -> usize {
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
        let limits = self.panel.global::<Limits>();
        limits.set_show_used(settings.limits.show_used);
        limits.set_gauge(gauge_kind(settings.limits.gauge));
        self.apply_theme();
        self.place_rest();
        if self.open.get() {
            self.place_panel();
        }
        if let Some(window) = &*self.settings_window.borrow() {
            settings_window::show(window, &settings, self.history_length());
        }
    }

    fn apply_theme(&self) {
        let theme = self.settings.borrow().theme;
        let global = self.panel.global::<Theme>();
        global.set_kind(theme_kind(theme));
        global.set_fill_opacity(match (theme.glass_fill(), nimb_shell::backdrop_kind()) {
            (Some(fill), BackdropKind::Glass | BackdropKind::Blur) => fill,
            _ => 1.0,
        });
        let calm = nimb_shell::reduce_motion();
        global.set_reduce_motion(calm);
        self.rest.global::<Theme>().set_reduce_motion(calm);
        self.fit_backdrop();
    }

    /// Keeps the system glass the same size as the visible part of the panel.
    fn fit_backdrop(&self) {
        let theme = self.settings.borrow().theme;
        let backdrop = theme.glass_fill().map(|_| Backdrop {
            width: self.panel.get_shape_width().into(),
            height: self.panel.get_shape_height().into(),
            radius: self.panel.global::<Theme>().get_panel_radius().into(),
            dark: theme.is_dark(),
        });
        nimb_shell::set_backdrop(self.panel.window(), backdrop);
    }
}

fn apply_language(language: Language) {
    let russian = match language {
        Language::English => false,
        Language::Russian => true,
        Language::System => {
            nimb_shell::preferred_language().is_some_and(|language| language.starts_with("ru"))
        }
    };
    // An empty name selects the original English text.
    if let Err(error) = slint::select_bundled_translation(if russian { "ru" } else { "" }) {
        eprintln!("cannot change the language: {error}");
    }
}

fn with(weak: &Weak<Controller>, action: impl FnOnce(&Rc<Controller>)) {
    if let Some(controller) = weak.upgrade() {
        action(&controller);
    }
}
