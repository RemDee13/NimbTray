//! The presenter mode: the keys, the clicks and the pointer in front of every application, for
//! others to see. Nothing of what is typed is stored or written to a log.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::{Duration, Instant},
};

use nimb_core::{
    layout::{Rect, ShellStyle},
    presenting::{
        Button, Cap, HoldKey, Keys, LaserKind, Line, Look, Marks, Place, Point, Presenting,
    },
};
use nimb_shell::{Backdrop, BackdropKind, Input, InputWatch, Overlay, Screen};
use nimb_ui::{KeyCap, KeyLook, KeysWindow, SettingsPage};
use slint::{ComponentHandle, ModelRc, PlatformError, Timer, TimerMode};

use crate::{
    controller::{Controller, colour, later},
    modules::report,
};

/// The keyboard of a Mac has signs on it, the others have words.
pub const SIGNS: bool = cfg!(target_os = "macos");
/// Until then, holding the key may be the beginning of a shortcut.
const POINTS_AFTER: Duration = Duration::from_millis(250);
const FRAME: Duration = Duration::from_millis(16);
/// Some mice tell of their movements a thousand times a second.
const SHORTEST: Duration = Duration::from_millis(7);
/// How often to look whether the system still lets us see the keys. Only while the mode is on.
const LOOK_EVERY: Duration = Duration::from_secs(10);
/// Longer than the pointer needs to go.
const POINTER_GONE: Duration = Duration::from_millis(500);
/// How opaque the glass is. Words have to be readable on any desktop.
const GLASS: f32 = 0.55;
const SOLID: f32 = 0.88;

/// It is not in the settings: after a restart nobody shows the keys by accident.
#[derive(Default)]
pub struct Presenter {
    on: Cell<bool>,
    /// The pointer for the audience stays until its keys are pressed again.
    stays: Cell<bool>,
    session: RefCell<Option<Rc<Session>>>,
    placing: RefCell<Option<Placing>>,
}

struct Session {
    /// There is none in a sample.
    watch: Option<InputWatch>,
    hold: HoldKey,
    began: Instant,
    line: RefCell<Line>,
    /// Shown while nothing has been pressed yet.
    first: RefCell<Vec<Cap>>,
    marks: RefCell<Marks>,
    overlay: RefCell<Option<Overlay>>,
    drops: RefCell<Vec<Drop>>,
    secret: Cell<bool>,
    follows: Cell<bool>,
    /// The display with the pointer, and whether the pointer is drawn there.
    place: Cell<Option<(Screen, bool)>>,
    drawn: Cell<Option<Instant>>,
    frames: Timer,
    ends: Timer,
    holds: Timer,
    look: Timer,
}

/// The keys on one display.
struct Drop {
    display: String,
    window: KeysWindow,
}

/// An example that the user moves to where the keys should be.
struct Placing {
    window: KeysWindow,
    screen: Screen,
    rect: Rect,
}

fn keep(rules: &Presenting) -> Duration {
    Duration::from_secs(rules.keep.clamp(1, Presenting::LONGEST).into())
}

/// What the page and the place by hand show.
pub fn sample() -> Vec<Cap> {
    let keys: &[&str] = if SIGNS { &["⌘", "⇧", "4"] } else { &["Ctrl", "Shift", "T"] };
    keys.iter().map(|key| Cap { text: (*key).to_owned(), times: 1 }).collect()
}

pub fn caps(caps: &[Cap]) -> ModelRc<KeyCap> {
    let cap = |cap: &Cap| KeyCap {
        text: cap.text.as_str().into(),
        times: cap.times.try_into().unwrap_or(i32::MAX),
    };
    ModelRc::from(&*caps.iter().map(cap).collect::<Vec<_>>())
}

pub fn look(look: Look) -> KeyLook {
    match look {
        Look::Glass => KeyLook::Glass,
        Look::Caps => KeyLook::Caps,
        Look::Plain => KeyLook::Plain,
    }
}

/// The keys that turn it on, which are the same that turn it off.
fn own_keys(rules: &Presenting) -> Vec<Cap> {
    let Some(keys) = rules.shortcut else { return Vec::new() };
    let cap = |text: &str| Cap { text: text.to_owned(), times: 1 };
    if !SIGNS {
        return keys.words().split('+').map(cap).collect();
    }
    let symbols = keys.symbols();
    let held = [keys.control, keys.option, keys.shift, keys.command];
    let (held, key) = symbols
        .char_indices()
        .nth(held.into_iter().filter(|held| *held).count())
        .map_or((&*symbols, ""), |(at, _)| symbols.split_at(at));
    held.chars()
        .map(|sign| cap(&sign.to_string()))
        .chain((!key.is_empty()).then(|| cap(key)))
        .collect()
}

fn has_glass(rules: &Presenting) -> bool {
    rules.look == Look::Glass && nimb_shell::backdrop_kind() != BackdropKind::None
}

/// Gives a window its look. Returns the size that it needs.
fn dress(controller: &Controller, window: &KeysWindow, rules: &Presenting) -> (f64, f64) {
    controller.paint(&window.global());
    window.set_look(look(rules.look));
    window.set_tone(colour(rules.colour));
    window.set_zoom(rules.zoom() as f32);
    window.set_fill(if has_glass(rules) { GLASS } else { SOLID });
    nimb_ui::settle(window.window());
    (window.get_wide().into(), window.get_high().into())
}

/// The glass is measured from the edges of the window, so it comes after the new size.
fn place(window: &KeysWindow, rules: &Presenting, screen: &Screen, rect: Rect) {
    nimb_shell::place_on(window.window(), screen, rect);
    let Rect { width, height, .. } = rect;
    let backdrop = Backdrop { width, height, radius: window.get_corner().into(), dark: true };
    nimb_shell::set_backdrop(window.window(), has_glass(rules).then_some(backdrop));
}

impl Drop {
    fn new(controller: &Rc<Controller>, display: String) -> Result<Self, PlatformError> {
        let window = nimb_shell::create_quiet_window(KeysWindow::new)?;
        window.set_fades_itself(!nimb_shell::FADES_WINDOWS);
        let (weak, shown) = (Rc::downgrade(controller), window.as_weak());
        window.on_faded(move || {
            let Some(window) = shown.upgrade() else { return };
            let level = window.get_level();
            nimb_shell::set_opacity(window.window(), level.into());
            if level <= 0.0 && !window.get_lit() {
                // Later, because this window is still being drawn.
                later(&weak, |controller| controller.presenter().clear_away());
            }
        });
        Ok(Self { display, window })
    }

    /// The size depends on the display, so the window goes there first.
    fn show(&self, controller: &Controller, rules: &Presenting, screen: &Screen) {
        let window = &self.window;
        let was_there = window.window().is_visible();
        if !was_there {
            let corner = Rect { x: controller.shift(), y: 0.0, width: 1.0, height: 1.0 };
            nimb_shell::place_on(window.window(), screen, corner);
            nimb_shell::set_opacity(window.window(), 0.0);
        }
        let size = dress(controller, window, rules);
        let taken = controller.taken(&self.display, screen);
        let (x, y) = rules.place.corner(size, (screen.width, screen.height), taken);
        let rect =
            Rect { x: x.round() + controller.shift(), y: y.round(), width: size.0, height: size.1 };
        place(window, rules, screen, rect);
        if !was_there {
            nimb_shell::set_above_all(window.window(), true);
            report("show the keys", window.show());
            nimb_shell::once_there(window, |window| {
                nimb_shell::set_above_all(window.window(), true);
            });
        }
        window.set_lit(true);
    }

    fn hide(&self) {
        report("hide the keys", self.window.hide());
    }
}

impl Session {
    fn now(&self) -> Duration {
        self.began.elapsed()
    }

    fn is_pointing(&self) -> bool {
        self.marks.borrow().is_pointing()
    }

    /// Where the pointer is, if it is drawn there.
    fn pointer(&self, controller: &Controller, rules: &Presenting) -> Option<(Screen, Point)> {
        let window = controller.rest().window();
        let (screen, x, y) = nimb_shell::pointer(window)?;
        let known = self.place.get().filter(|(known, _)| *known == screen);
        let (_, drawn) = known.unwrap_or_else(|| {
            // The places on another display have nothing to do with those here.
            self.marks.borrow_mut().leave();
            let display = nimb_shell::pointer_monitor(window);
            let drawn = rules.draws_on(&controller.monitors(), display.as_deref());
            self.place.set(Some((screen, drawn)));
            (screen, drawn)
        });
        drawn.then_some((screen, Point::new(x, y)))
    }

    /// `on`: the mode, and not only the pointer for the audience.
    fn draw(&self, controller: &Rc<Controller>, on: bool) {
        let mut rules = controller.settings().presenting.clone();
        rules.halo &= on;
        let now = self.now();
        let at = self.pointer(controller, &rules);
        let mut marks = self.marks.borrow_mut();
        match at {
            Some((_, point)) => marks.move_to(point, now),
            None => marks.leave(),
        }
        marks.look(&rules, now);
        let follows = rules.halo || marks.is_pressed() || marks.is_pointing();
        if self.follows.replace(follows) != follows
            && let Some(watch) = &self.watch
        {
            watch.follow(follows);
        }
        let list = marks.draw(&rules, nimb_shell::reduce_motion(), now);
        let changes = marks.changes(now);
        drop(marks);
        let mut overlay = self.overlay.borrow_mut();
        if overlay.is_none() && !list.is_empty() {
            *overlay = Overlay::new();
        }
        if let (Some(overlay), Some((screen, _))) = (&*overlay, self.place.get()) {
            overlay.draw(&screen.beside(controller.shift()), &list);
        }
        self.drawn.set(Some(Instant::now()));
        if !changes {
            self.frames.stop();
        } else if !self.frames.running() {
            self.draw_again(controller);
        }
    }

    fn draw_again(&self, controller: &Rc<Controller>) {
        let weak = Rc::downgrade(controller);
        self.frames.start(TimerMode::Repeated, FRAME, move || {
            if let Some(controller) = weak.upgrade() {
                controller.presenter().draw(&controller);
            }
        });
    }

    /// Not more often than a display can show it.
    fn moved(&self, controller: &Rc<Controller>, on: bool) {
        if self.drawn.get().is_none_or(|drawn| drawn.elapsed() >= SHORTEST) {
            self.draw(controller, on);
        } else if !self.frames.running() {
            self.draw_again(controller);
        }
    }

    /// Whether the window with the keyboard is where nobody should see what is typed.
    fn hides(&self, controller: &Controller, rules: &Presenting) -> bool {
        let monitors = controller.monitors();
        let front = || nimb_shell::front_monitor(controller.rest().window());
        monitors.len() > 1 && rules.hides_keys(&monitors, front().as_deref())
    }

    fn show_keys(&self, controller: &Rc<Controller>) {
        let rules = controller.settings().presenting.clone();
        let secret =
            self.secret.get() && rules.keys == Keys::All && !self.hides(controller, &rules);
        let mut now = self.line.borrow().caps(SIGNS);
        if now.is_empty() {
            now.clone_from(&self.first.borrow());
        }
        let mut drops = self.drops.borrow_mut();
        if now.is_empty() && !secret {
            // They go with what they had, and slowly.
            drops.iter().for_each(|drop| drop.window.set_lit(false));
            return;
        }
        let monitors = controller.monitors();
        let pointer = nimb_shell::pointer_monitor(controller.rest().window());
        let wanted = rules.displays(&monitors, pointer.as_deref());
        drops.retain(|drop| {
            let stays = wanted.iter().any(|monitor| monitor.id == drop.display);
            if !stays {
                drop.hide();
            }
            stays
        });
        for monitor in wanted {
            let Some(screen) = nimb_shell::screen_with(controller.rest().window(), &monitor.id)
            else {
                continue;
            };
            if !drops.iter().any(|drop| drop.display == monitor.id) {
                drops.extend(report("show the keys", Drop::new(controller, monitor.id.clone())));
            }
            let Some(drop) = drops.iter().find(|drop| drop.display == monitor.id) else { continue };
            drop.window.set_secret(secret);
            drop.window.set_caps(caps(&now));
            drop.show(controller, &rules, &screen);
        }
        drop(drops);
        let ends = self.line.borrow().ends(keep(&rules));
        let ends = ends.or((!self.first.borrow().is_empty()).then(|| keep(&rules)));
        let Some(ends) = ends.filter(|_| !secret) else { return self.ends.stop() };
        let weak = Rc::downgrade(controller);
        self.ends.start(TimerMode::SingleShot, ends.saturating_sub(self.now()), move || {
            if let Some(controller) = weak.upgrade() {
                controller.presenter().end_keys(&controller);
            }
        });
    }

    fn leave(&self) {
        self.drops.borrow().iter().for_each(Drop::hide);
        self.overlay.take();
    }
}

impl Presenter {
    pub fn is_on(&self) -> bool {
        self.on.get()
    }

    /// Somebody is showing something with it.
    pub fn is_used(&self) -> bool {
        self.on.get() || self.stays.get()
    }

    /// Whether the keys for the pointer do something now.
    pub fn can_point(&self, rules: &Presenting) -> bool {
        nimb_shell::SEES_INPUT
            && rules.laser.kind != LaserKind::Nothing
            && (rules.laser.always || self.on.get())
    }

    fn session(&self) -> Option<Rc<Session>> {
        self.session.borrow().clone()
    }

    pub fn toggle(&self, controller: &Rc<Controller>) {
        self.turn(controller, !self.on.get());
    }

    /// Do not call it from inside of a window or a watch that this drops.
    pub fn turn(&self, controller: &Rc<Controller>, on: bool) {
        if !nimb_shell::SEES_INPUT || self.on.get() == on {
            return;
        }
        if on && !controller.is_sample() && !nimb_shell::keys_allowed() {
            controller.open_settings(Some(SettingsPage::Permissions));
            return;
        }
        self.on.set(on);
        self.stays.set(false);
        self.leave();
        self.follow(controller);
        if let Some(session) = self.session().filter(|_| on) {
            let rules = controller.settings().presenting.clone();
            if rules.keys != Keys::Nothing {
                session.first.replace(own_keys(&rules));
                session.show_keys(controller);
            }
            session.draw(controller, on);
        }
        controller.presenting_changed();
    }

    /// The settings have changed, or the user has allowed it.
    pub fn follow(&self, controller: &Rc<Controller>) {
        let rules = controller.settings().presenting.clone();
        let laser = &rules.laser;
        let points = laser.always
            && laser.kind != LaserKind::Nothing
            && (laser.hold != HoldKey::Nothing || self.stays.get());
        let sample = controller.is_sample();
        let wanted = nimb_shell::SEES_INPUT
            && (self.on.get() || (points && !sample))
            && (sample || nimb_shell::keys_allowed());
        let known = self.session().is_some_and(|session| session.hold == laser.hold);
        if !wanted {
            self.leave();
        } else if !known {
            self.leave();
            self.begin(controller, laser.hold);
        }
        let Some(session) = self.session() else { return };
        session.place.set(None);
        if !self.can_point(&rules) || (!self.stays.get() && laser.hold == HoldKey::Nothing) {
            session.marks.borrow_mut().point(false, session.now());
        }
        session.draw(controller, self.on.get());
        if session.drops.borrow().iter().any(|drop| drop.window.get_lit()) {
            session.show_keys(controller);
        }
    }

    fn begin(&self, controller: &Rc<Controller>, hold: HoldKey) {
        let weak = Rc::downgrade(controller);
        let on_input = move |input| {
            if let Some(controller) = weak.upgrade() {
                controller.presenter().feel(&controller, input);
            }
        };
        // A picture must not have what the user types.
        let sample = controller.is_sample();
        let watch = if sample { None } else { InputWatch::new(hold, on_input) };
        if watch.is_none() && !sample {
            nimb_core::log_error!("the system does not show us the keys");
            self.on.set(false);
            return;
        }
        let session = Rc::new(Session {
            watch,
            hold,
            began: Instant::now(),
            line: RefCell::default(),
            first: RefCell::default(),
            marks: RefCell::default(),
            overlay: RefCell::default(),
            drops: RefCell::default(),
            secret: Cell::default(),
            follows: Cell::default(),
            place: Cell::default(),
            drawn: Cell::default(),
            frames: Timer::default(),
            ends: Timer::default(),
            holds: Timer::default(),
            look: Timer::default(),
        });
        let weak = Rc::downgrade(controller);
        session.look.start(TimerMode::Repeated, LOOK_EVERY, move || {
            // Later, because this timer may go.
            later(&weak, |controller| controller.presenter().check(controller));
        });
        self.session.replace(Some(session));
    }

    /// The permission can be taken away at any time, and then the sign would not tell the truth.
    fn check(&self, controller: &Rc<Controller>) {
        let works = |session: &Rc<Session>| session.watch.as_ref().is_none_or(InputWatch::works);
        if self.session().is_some_and(|session| !works(&session)) {
            self.leave();
            if self.on.replace(false) {
                controller.presenting_changed();
            }
        }
    }

    fn leave(&self) {
        if let Some(session) = self.session.take() {
            session.leave();
        }
    }

    /// Runs inside of the watch, which must stay.
    fn feel(&self, controller: &Rc<Controller>, input: Input) {
        let Some(session) = self.session() else { return };
        let rules = controller.settings().presenting.clone();
        let (on, now) = (self.on.get(), session.now());
        match input {
            Input::Stroke(stroke) => {
                session.holds.stop();
                if on
                    && rules.keys != Keys::Nothing
                    && !session.hides(controller, &rules)
                    && session.line.borrow_mut().press(stroke, rules.keys, keep(&rules), now)
                {
                    session.first.take();
                    session.show_keys(controller);
                }
            }
            Input::Held(held) => {
                let mut line = session.line.borrow_mut();
                let seen = on && !session.hides(controller, &rules);
                let keys = if seen { rules.keys } else { Keys::Nothing };
                let new = line.hold(held, keys, keep(&rules), now);
                drop(line);
                if new {
                    session.first.take();
                    session.show_keys(controller);
                }
            }
            Input::Hold(true) => {
                if self.can_point(&rules) && rules.laser.is_held() && !session.is_pointing() {
                    let weak = Rc::downgrade(controller);
                    session.holds.start(TimerMode::SingleShot, POINTS_AFTER, move || {
                        if let Some(controller) = weak.upgrade() {
                            controller.presenter().point(&controller, true);
                        }
                    });
                }
            }
            Input::Hold(false) => {
                session.holds.stop();
                if !self.stays.get() {
                    self.point(controller, false);
                }
            }
            Input::Down(button) => {
                session.holds.stop();
                session.line.borrow_mut().use_held();
                if on && let Some((_, at)) = session.pointer(controller, &rules) {
                    session.marks.borrow_mut().press(button, at, now);
                    session.draw(controller, on);
                }
            }
            Input::Up(button) => {
                session.marks.borrow_mut().release(button, now);
                session.draw(controller, on);
            }
            Input::Moved => session.moved(controller, on),
            Input::Secret(secret) => {
                session.secret.set(secret);
                session.line.borrow_mut().clear();
                session.first.take();
                if on {
                    session.show_keys(controller);
                }
            }
        }
    }

    fn point(&self, controller: &Rc<Controller>, on: bool) {
        if let Some(session) = self.session().filter(|session| session.is_pointing() != on) {
            session.marks.borrow_mut().point(on, session.now());
            if on {
                // The key was held for this, and nobody has to see it.
                session.line.borrow_mut().use_held();
            }
            session.draw(controller, self.on.get());
        }
    }

    /// The keys for the pointer were pressed.
    pub fn toggle_pointer(&self, controller: &Rc<Controller>) {
        if !self.can_point(&controller.settings().presenting) {
            return;
        }
        if !controller.is_sample() && !nimb_shell::keys_allowed() {
            return controller.open_settings(Some(SettingsPage::Permissions));
        }
        let on = !self.stays.get();
        self.stays.set(on);
        if on {
            self.follow(controller);
            self.point(controller, true);
        } else {
            self.point(controller, false);
            let weak = Rc::downgrade(controller);
            Timer::single_shot(POINTER_GONE, move || {
                if let Some(controller) = weak.upgrade() {
                    controller.presenter().follow(&controller);
                }
            });
        }
    }

    fn draw(&self, controller: &Rc<Controller>) {
        if let Some(session) = self.session() {
            session.draw(controller, self.on.get());
        }
    }

    fn end_keys(&self, controller: &Rc<Controller>) {
        if let Some(session) = self.session() {
            let keep = keep(&controller.settings().presenting);
            session.first.take();
            session.line.borrow_mut().look(keep, session.now());
            session.show_keys(controller);
        }
    }

    /// Windows that nobody sees any more are not on the display either.
    fn clear_away(&self) {
        if let Some(session) = self.session() {
            let drops = session.drops.borrow();
            drops.iter().filter(|drop| !drop.window.get_lit()).for_each(Drop::hide);
        }
    }

    pub fn displays_changed(&self, controller: &Rc<Controller>) {
        self.follow(controller);
        if self.placing.borrow().is_some() {
            self.place_by_hand(controller, false);
        }
    }

    pub fn is_placing(&self) -> bool {
        self.placing.borrow().is_some()
    }

    /// Shows an example that can be moved, or takes it away.
    pub fn place_by_hand(&self, controller: &Rc<Controller>, on: bool) {
        if let Some(placing) = self.placing.take() {
            report("hide the example", placing.window.hide());
        }
        if on {
            let placing = report("show an example", Placing::new(controller));
            self.placing.replace(placing.flatten());
        }
        controller.show_presenting();
    }

    fn drag(&self, controller: &Controller, right: f64, down: f64) {
        if let Some(placing) = &mut *self.placing.borrow_mut() {
            let (screen, rect) = (placing.screen, &mut placing.rect);
            let inside = |at: f64, size: f64, whole: f64| at.min(whole - size).max(0.0);
            rect.x = inside(rect.x + right, rect.width, screen.width);
            rect.y = inside(rect.y + down, rect.height, screen.height);
            let there = Rect { x: rect.x + controller.shift(), ..*rect };
            nimb_shell::place_on(placing.window.window(), &screen, there);
        }
    }

    fn let_go(&self, controller: &Rc<Controller>) {
        let place = self.placing.borrow().as_ref().map(|placing| {
            let (screen, rect) = (placing.screen, placing.rect);
            let middle = (rect.x + rect.width / 2.0, rect.y + rect.height / 2.0);
            Place::free(middle, (screen.width, screen.height))
        });
        if let Some(place) = place {
            controller.edit_settings(|settings| settings.presenting.place = place);
        }
    }

    /// For a picture: some keys that nobody has pressed, a click and the pointer.
    pub fn show_sample(&self, controller: &Rc<Controller>, text: &str) {
        self.turn(controller, true);
        let Some(session) = self.session() else { return };
        let mut keys = if text.is_empty() { sample() } else { Vec::new() };
        if !text.is_empty() {
            keys.push(Cap { text: text.to_owned(), times: 1 });
            let enter = if SIGNS { "⏎" } else { "Enter" };
            keys.push(Cap { text: enter.to_owned(), times: 6 });
        }
        session.first.replace(keys);
        session.show_keys(controller);
        session.ends.stop();
        let (rules, mut marks) = (controller.settings().presenting.clone(), Marks::default());
        let at =
            |step: u32| Point::new(260.0 + 9.0 * f64::from(step), 420.0 - 5.0 * f64::from(step));
        let time = |step: u32| FRAME * (step + 10);
        marks.point(true, time(0));
        (0..20).for_each(|step| marks.move_to(at(step), time(step)));
        if let (Some(overlay), Some((screen, _))) = (Overlay::new(), session.place.get()) {
            // A press goes along with the pointer, so it is a picture of its own.
            let mut list = marks.draw(&rules, true, time(20));
            let mut press = Marks::default();
            press.press(Button::Right, Point::new(240.0, 240.0), time(0));
            list.extend(press.draw(&Presenting { halo: true, ..rules }, true, time(20)));
            overlay.draw(&screen.beside(controller.shift()), &list);
            session.overlay.replace(Some(overlay));
        }
    }
}

impl Placing {
    fn new(controller: &Rc<Controller>) -> Result<Option<Self>, PlatformError> {
        let rules = controller.settings().presenting.clone();
        let own = controller.rest().window();
        let (monitors, pointer) = (controller.monitors(), nimb_shell::pointer_monitor(own));
        let display = rules.displays(&monitors, pointer.as_deref()).first().map(|it| it.id.clone());
        let Some(display) = display else { return Ok(None) };
        let Some(screen) = nimb_shell::screen_with(own, &display) else { return Ok(None) };
        let window = nimb_shell::create_quiet_window(KeysWindow::new)?;
        window.set_movable(true);
        window.set_fades_itself(!nimb_shell::FADES_WINDOWS);
        window.set_caps(caps(&sample()));
        window.set_lit(true);
        let weak = Rc::downgrade(controller);
        window.on_dragged({
            let weak = weak.clone();
            move |right, down| {
                if let Some(controller) = weak.upgrade() {
                    controller.presenter().drag(&controller, right.into(), down.into());
                }
            }
        });
        window.on_dropped(move || {
            later(&weak, |controller| controller.presenter().let_go(controller))
        });
        let corner = Rect { x: controller.shift(), y: 0.0, width: 1.0, height: 1.0 };
        nimb_shell::place_on(window.window(), &screen, corner);
        let size = dress(controller, &window, &rules);
        let whole = (screen.width, screen.height);
        let (x, y) = rules.place.corner(size, whole, controller.taken(&display, &screen));
        let rect = Rect { x: x.round(), y: y.round(), width: size.0, height: size.1 };
        let there = Rect { x: rect.x + controller.shift(), ..rect };
        place(&window, &rules, &screen, there);
        window.show()?;
        nimb_shell::once_there(&window, |window| {
            nimb_shell::set_above_all(window.window(), false);
        });
        Ok(Some(Self { window, screen, rect }))
    }
}

/// What hangs at the upper edge of a display, such as the island, ends here.
pub fn lowest(style: ShellStyle, top_inset: f64, there: &[Option<Rect>]) -> f64 {
    let there = there.iter().flatten().filter(|_| style != ShellStyle::Hidden);
    there.map(|rect| rect.y + rect.height).fold(top_inset, f64::max)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn the_keys_that_turn_it_on_are_the_first_ones_to_be_seen() {
        let mut rules = Presenting::default();
        let words: Vec<_> = own_keys(&rules).into_iter().map(|cap| cap.text).collect();
        if SIGNS {
            assert_eq!(words, ["⌃", "⌥", "K"]);
        } else {
            assert_eq!(words.last().unwrap(), "K");
        }
        rules.shortcut = "ctrl+F5".parse().ok();
        assert_eq!(own_keys(&rules).last().unwrap().text, "F5");
        rules.shortcut = None;
        assert!(own_keys(&rules).is_empty());
    }

    #[test]
    fn the_keys_are_below_whatever_hangs_down() {
        let rect = |height| Some(Rect { x: 0.0, y: 0.0, width: 10.0, height });
        assert_eq!(lowest(ShellStyle::Island, 33.0, &[rect(30.0), None]), 33.0);
        assert_eq!(lowest(ShellStyle::Island, 33.0, &[rect(30.0), rect(500.0)]), 500.0);
        assert_eq!(lowest(ShellStyle::Hidden, 0.0, &[rect(30.0)]), 0.0);
    }
}
