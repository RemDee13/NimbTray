//! Which programs keep the computer busy, and what holds them back.
//!
//! With the list out of sight, without a limit and without the automatic relief nothing here runs.
//! The relief alone reads two counters every few seconds. The programs themselves are read only
//! when one of them has to be found. The second process of `nimb_system::holder` does what is
//! decided here, so that everything goes back to normal whatever happens to this one.

use std::{
    cell::{Cell, RefCell},
    cmp::Ordering,
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    rc::{Rc, Weak},
    thread,
    time::{Duration, Instant},
};

use nimb_controls::audio::{SoundUser, sound_users};
use nimb_core::load::{
    Calm, Choices, Id, Limit, Meter, Process, Program, Reason, Relief, Session, Strain, heaviest,
    programs, session_tree,
};
use nimb_shell::FrontWatch;
use nimb_system::{
    Group, MemoryPressure, MemoryUse, Sampler,
    holder::{self, Holder, Order},
    programs::{self as system, LISTS, PAUSES, Programs},
};
use nimb_ui::{
    CalmText, Load as Page, LoadLine, LoadPart, LoadReason, Panel, Rest, System as SystemPage,
};
use slint::{ComponentHandle, Image, ModelRc, Timer, TimerMode};

use crate::{
    modules::report,
    notices::{Action, Button, Notice, Notices, Source},
};

/// Whether programs can be held back without a choice for each one. That must never hit the one that
/// the user works with, and not every desktop tells which one it is.
pub fn relieves() -> bool {
    LISTS && nimb_shell::knows_front()
}

/// While nobody looks.
const EVERY: Duration = Duration::from_secs(5);
/// Shares need two looks, so the second one comes soon after the first.
const SECOND_LOOK: Duration = Duration::from_millis(500);
/// Who has much to do has it for longer than this, and one notice says enough about it.
const NOTICE_AGAIN: Duration = Duration::from_secs(10 * 60);
/// So long the other process may take until a program is held back.
const PATIENCE: Duration = Duration::from_millis(1500);
/// Then something is wrong with the other process, and starting it again does not help.
const ENDS: u32 = 3;
/// Nobody reads further than this.
const LINES: usize = 40;
/// So many names fit beside the button.
const NAMES: usize = 3;
/// Beside the button nobody needs new numbers more often.
const SLOWLY: u32 = 2;
/// Numbers of this age still say who is busy.
const FRESH: Duration = Duration::from_secs(3);
/// The computer moves its memory in bursts, and the text beside the button must not jump.
const STILL_SHORT: Duration = Duration::from_secs(20);
/// A session may put its terminal in order before it is ended by force.
const POLITE: Duration = Duration::from_secs(2);
/// Whoever is still there after this does not end.
const STUCK: Duration = Duration::from_secs(5);
const ICON_SIDE: u32 = 48;
const GIBIBYTE: f32 = (1_u64 << 30) as f32;

/// Changes the choices of the user.
type Edit = Rc<dyn Fn(&dyn Fn(&mut Choices))>;
/// Shows the list, by the memory or by the processor.
type Open = Rc<dyn Fn(bool)>;
/// How the page writes a number.
type Words<'a> = &'a dyn Fn(f32) -> String;

/// Who has chosen the limit of a program.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum By {
    User,
    /// The button, as long as it is on.
    Button,
    /// NimbTray itself.
    Relief,
}

/// Programs that were told to end.
struct Ending {
    key: String,
    /// The number of a session, or 0 for all of the program.
    part: u32,
    ids: Vec<Id>,
    since: Instant,
}

impl Ending {
    fn is_stuck(&self) -> bool {
        self.since.elapsed() >= STUCK
    }
}

pub struct Load {
    panel: slint::Weak<Panel>,
    rest: slint::Weak<Rest>,
    folder: Option<PathBuf>,
    notices: RefCell<Weak<Notices>>,
    edit: RefCell<Option<Edit>>,
    open: RefCell<Option<Open>>,
    /// The relief has begun to hold something back.
    relieves: RefCell<Option<Rc<dyn Fn()>>>,
    /// The button is on or off now.
    switched: RefCell<Option<Rc<dyn Fn()>>>,
    choices: RefCell<Choices>,
    enabled: Cell<bool>,
    /// The page is in front, perhaps before the module has begun.
    in_front: Cell<bool>,
    /// The list is seen, and gets new numbers every so many seconds.
    shown: Cell<bool>,
    /// The page with the button is in front, and whether it is seen with it.
    button_in_front: Cell<bool>,
    button_shown: Cell<bool>,
    every: Cell<u32>,
    state: RefCell<State>,
    holder: RefCell<Option<Holder>>,
    /// Which of them it is, and how many have ended without being asked to.
    generation: Cell<i32>,
    ends: Cell<u32>,
    timer: Timer,
    second: Timer,
    /// A program that comes to the front gets its speed back at once.
    front: RefCell<Option<FrontWatch>>,
}

struct State {
    start: Instant,
    reader: Programs,
    meter: Meter,
    sampler: Option<Sampler>,
    /// How much has gone to the disk and back, and when that was read.
    moved: Option<(Instant, u64)>,
    strain: Strain,
    memory: Option<MemoryUse>,
    swapped: u64,
    relief: Relief,
    calm: Calm,
    /// Nobody has seen yet what the button has done.
    calm_is_new: bool,
    /// When the computer has waited for its memory last.
    short: Option<Instant>,
    ending: Vec<Ending>,
    /// Where the sessions work.
    folders: HashMap<Id, Option<PathBuf>>,
    /// Until the program ends.
    now: Vec<(String, Limit)>,
    programs: Vec<Program>,
    /// When they were read.
    read: Instant,
    reasons: HashMap<String, Reason>,
    /// Everything that is held at this moment, with its limit.
    held: Vec<(String, Limit)>,
    since: HashMap<Id, Instant>,
    /// The other process knows programs by a number, which is the place in here.
    numbers: Vec<String>,
    icons: HashMap<PathBuf, Option<Image>>,
    order: Vec<String>,
    /// The pointer is over the list.
    touched: bool,
    noticed: Option<Instant>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            start: Instant::now(),
            reader: Programs::new(),
            meter: Meter::default(),
            sampler: None,
            moved: None,
            strain: Strain::default(),
            memory: None,
            swapped: 0,
            relief: Relief::default(),
            calm: Calm::default(),
            calm_is_new: false,
            short: None,
            ending: Vec::new(),
            folders: HashMap::new(),
            now: Vec::new(),
            programs: Vec::new(),
            read: Instant::now(),
            reasons: HashMap::new(),
            held: Vec::new(),
            since: HashMap::new(),
            numbers: Vec::new(),
            icons: HashMap::new(),
            order: Vec::new(),
            touched: false,
            noticed: None,
        }
    }
}

impl Load {
    /// `folder` is where the other process keeps the names of what it holds.
    pub fn new(panel: &Panel, rest: &Rest, folder: Option<PathBuf>) -> Rc<Self> {
        let this = Rc::new(Self {
            panel: panel.as_weak(),
            rest: rest.as_weak(),
            folder,
            notices: RefCell::default(),
            edit: RefCell::default(),
            open: RefCell::default(),
            relieves: RefCell::default(),
            switched: RefCell::default(),
            choices: RefCell::default(),
            enabled: Cell::new(false),
            in_front: Cell::new(false),
            shown: Cell::new(false),
            button_in_front: Cell::new(false),
            button_shown: Cell::new(false),
            every: Cell::new(1),
            state: RefCell::default(),
            holder: RefCell::default(),
            generation: Cell::new(0),
            ends: Cell::new(0),
            timer: Timer::default(),
            second: Timer::default(),
            front: RefCell::default(),
        });
        this.connect(panel);
        this.clean_up();
        this
    }

    pub fn connect_notices(&self, notices: &Rc<Notices>) {
        self.notices.replace(Rc::downgrade(notices));
    }

    pub fn on_edit(&self, edit: impl Fn(&dyn Fn(&mut Choices)) + 'static) {
        self.edit.replace(Some(Rc::new(edit)));
    }

    pub fn on_open(&self, open: impl Fn(bool) + 'static) {
        self.open.replace(Some(Rc::new(open)));
    }

    pub fn on_relief(&self, relieves: impl Fn() + 'static) {
        self.relieves.replace(Some(Rc::new(relieves)));
    }

    pub fn on_switched(&self, switched: impl Fn() + 'static) {
        self.switched.replace(Some(Rc::new(switched)));
    }

    fn connect(self: &Rc<Self>, panel: &Panel) {
        let page = panel.global::<Page>();
        let weak = Rc::downgrade(self);
        panel.global::<SystemPage>().on_toggle_calm(move || {
            if let Some(this) = weak.upgrade() {
                this.toggle_calm(false);
            }
        });
        let weak = Rc::downgrade(self);
        page.on_end(move |key, part| {
            let weak = weak.clone();
            Timer::single_shot(Duration::ZERO, move || {
                if let Some(this) = weak.upgrade() {
                    this.end(&key, part.try_into().unwrap_or(0));
                }
            });
        });
        // Later, because the line that is pressed may go.
        let later = |action: fn(&Rc<Self>, &str)| {
            let weak = Rc::downgrade(self);
            move |key: slint::SharedString| {
                let weak = weak.clone();
                Timer::single_shot(Duration::ZERO, move || {
                    if let Some(this) = weak.upgrade() {
                        action(&this, &key);
                    }
                });
            }
        };
        page.on_give_back(later(|this, key| this.give_back(key)));
        page.on_show(later(|this, key| {
            if let Some(process) = this.window_of(key) {
                nimb_shell::bring_forward(process);
            }
        }));
        page.on_quit(later(|this, key| {
            if let Some(process) = this.window_of(key) {
                nimb_shell::ask_to_quit(process);
            }
        }));
        let all = later(|this, _| this.give_all_back());
        page.on_give_all_back(move || all("".into()));
        let weak = Rc::downgrade(self);
        page.on_limit(move |key, limit, lasting| {
            let weak = weak.clone();
            Timer::single_shot(Duration::ZERO, move || {
                let Some(this) = weak.upgrade() else { return };
                match u32::try_from(limit) {
                    Ok(limit) => this.limit(&key, limit.into(), lasting),
                    Err(_) => this.give_back(&key),
                }
            });
        });
        let weak = Rc::downgrade(self);
        page.on_set_relief(move |on| {
            if let Some(this) = weak.upgrade() {
                this.edit(&|choices| choices.relief = on);
            }
        });
        let weak = Rc::downgrade(self);
        page.on_touched(move |touched| {
            if let Some(this) = weak.upgrade() {
                this.state.borrow_mut().touched = touched;
            }
        });
        let weak = Rc::downgrade(self);
        page.on_sorted(move || {
            let weak = weak.clone();
            Timer::single_shot(Duration::ZERO, move || {
                if let Some(this) = weak.upgrade() {
                    this.state.borrow_mut().order.clear();
                    this.show();
                }
            });
        });
        let weak = Rc::downgrade(self);
        page.on_ended(move |generation| {
            if let Some(this) = weak.upgrade() {
                this.ended(generation);
            }
        });
    }

    /// `every` is the time between two readings, in seconds.
    pub fn apply(self: &Rc<Self>, enabled: bool, choices: &Choices, every: u32) {
        let enabled = enabled && LISTS;
        let without;
        let choices = if relieves() {
            choices
        } else {
            without = Choices { relief: false, button: false, ..choices.clone() };
            &without
        };
        let changed = *self.choices.borrow() != *choices;
        let was_enabled = self.enabled.replace(enabled);
        let was_every = self.every.replace(every.max(1));
        if enabled == was_enabled && !changed && every.max(1) == was_every {
            return;
        }
        let before = self.choices.replace(choices.clone());
        if !enabled {
            *self.state.borrow_mut() = State::default();
        } else {
            let mut state = self.state.borrow_mut();
            if before.relief && !choices.relief {
                state.relief = Relief::default();
            }
            // Without the button nothing on that page would tell that programs are held back.
            if before.button && !choices.button {
                state.calm.end();
            }
        }
        if let Some(panel) = self.panel.upgrade() {
            let page = panel.global::<Page>();
            page.set_available(enabled);
            page.set_relieves(enabled && relieves());
            page.set_relief(choices.relief);
            let system = panel.global::<SystemPage>();
            system.set_lists(enabled);
            system.set_calms(enabled && choices.button);
        }
        self.ends.set(0);
        self.follow();
        if enabled && self.has_limits() {
            // A program with a lasting limit may be running already.
            self.look();
        } else {
            self.obey();
            self.show();
        }
        self.set_shown(self.in_front.get());
        self.set_button_shown(self.button_in_front.get());
        self.tell_switched();
    }

    /// The page about the system, where the button is.
    pub fn set_button_shown(self: &Rc<Self>, in_front: bool) {
        self.button_in_front.set(in_front);
        let shown = in_front && self.enabled.get() && self.choices.borrow().button;
        if self.button_shown.replace(shown) == shown {
            return;
        }
        self.follow();
        if shown {
            self.look_twice();
        }
    }

    pub fn is_calm(&self) -> bool {
        self.state.borrow().calm.is_on()
    }

    /// The button. `tells` if it was pressed where nobody sees what comes of it.
    pub fn toggle_calm(self: &Rc<Self>, tells: bool) {
        if !self.enabled.get() {
            return;
        }
        let mut state = self.state.borrow_mut();
        let on = !state.calm.is_on();
        state.calm_is_new = on && tells;
        if on {
            let held: Vec<_> = state.relief.held().map(str::to_owned).collect();
            state.calm.begin(held);
        } else {
            state.calm.end();
        }
        // It begins anew afterwards, if there is still too much to do.
        state.relief = Relief::default();
        let known = state.programs.iter().any(|program| program.share > 0.0);
        let fresh = known && state.read.elapsed() < FRESH;
        drop(state);
        self.ends.set(0);
        if !on {
            self.withdraw();
            self.changed();
        } else if fresh {
            self.follow();
            self.decide(true);
        } else {
            self.look_twice();
        }
        self.tell_switched();
    }

    fn tell_switched(&self) {
        let switched = self.switched.borrow().clone();
        if let Some(switched) = switched {
            switched();
        }
    }

    /// Shares are the difference between two looks.
    fn look_twice(self: &Rc<Self>) {
        self.look();
        let weak = Rc::downgrade(self);
        self.second.start(TimerMode::SingleShot, SECOND_LOOK, move || {
            if let Some(this) = weak.upgrade() {
                this.look();
            }
        });
    }

    pub fn set_shown(self: &Rc<Self>, in_front: bool) {
        self.in_front.set(in_front);
        let shown = in_front && self.enabled.get();
        if self.shown.replace(shown) == shown {
            return;
        }
        if !shown {
            let mut state = self.state.borrow_mut();
            state.icons.clear();
            state.order.clear();
            state.touched = false;
            drop(state);
            if let Some(panel) = self.panel.upgrade() {
                let page = panel.global::<Page>();
                page.set_lines(ModelRc::default());
                page.set_opened("".into());
                page.set_asked(-1);
            }
            self.follow();
            return;
        }
        self.follow();
        self.look_twice();
    }

    /// The programs with the most memory, such as `Browser 3.3 GB, Editor 1.8 GB`.
    pub fn largest(&self, count: usize) -> String {
        let Some(panel) = self.panel.upgrade().filter(|_| self.enabled.get()) else {
            return String::new();
        };
        let page = panel.global::<Page>();
        let mut state = self.state.borrow_mut();
        // The meter does not learn of this look, or its next shares would be of another time.
        let processes = state.reader.look();
        let found = programs(&processes, &HashMap::new(), std::process::id());
        with_memory(&found, count, &|size| page.invoke_size(size).into())
    }

    /// Ends a program, or one of its sessions. Everything it has started from its own folder goes
    /// along.
    fn end(self: &Rc<Self>, key: &str, part: u32) {
        let mut state = self.state.borrow_mut();
        // Some have started and others have ended since the last look.
        let processes = state.reader.look();
        let own = std::process::id();
        let found = programs(&processes, &HashMap::new(), own);
        let Some(program) = found.iter().find(|program| program.key == key) else { return };
        if program.is_system() || program.own {
            return;
        }
        let sessions =
            program.sessions.iter().filter(|session| part == 0 || session.id.number == part);
        let mut ids: Vec<Id> =
            sessions.flat_map(|session| session_tree(&processes, session.id, own)).collect();
        if ids.is_empty() && part == 0 {
            ids.clone_from(&program.members);
        }
        // Whoever has started the others would start them again.
        ids.sort_by_key(|id| id.started);
        // The terminal of a session is left in disorder by force.
        let by_force = program.sessions.is_empty();
        state.ending.retain(|ending| ending.key != key || ending.part != part);
        let since = Instant::now();
        state.ending.push(Ending { key: key.to_owned(), part, ids: ids.clone(), since });
        drop(state);
        end_all(&ids, by_force);
        if !by_force {
            Timer::single_shot(POLITE, move || end_all(&ids, true));
        }
        for wait in [SECOND_LOOK, STUCK + SECOND_LOOK] {
            let weak = Rc::downgrade(self);
            Timer::single_shot(wait, move || {
                if let Some(this) = weak.upgrade().filter(|this| this.shown.get()) {
                    this.look();
                }
            });
        }
        self.show();
    }

    /// Shows the list, by the memory or by the processor.
    pub fn open(&self, by_memory: bool) -> Option<Action> {
        let open = self.open.borrow().clone()?;
        Some(Rc::new(move || open(by_memory)))
    }

    /// The process with a window.
    fn window_of(&self, key: &str) -> Option<u32> {
        let windows = nimb_shell::processes_with_windows();
        let state = self.state.borrow();
        let program = state.programs.iter().find(|program| program.key == key)?;
        let numbers = program.members.iter().map(|id| id.number);
        numbers.into_iter().find(|number| windows.contains(number))
    }

    fn edit(&self, change: &dyn Fn(&mut Choices)) {
        // The new choices come back through `apply`.
        let edit = self.edit.borrow().clone();
        if let Some(edit) = edit {
            edit(change);
        }
    }

    fn limit(self: &Rc<Self>, key: &str, limit: Limit, lasting: bool) {
        self.state.borrow_mut().now.retain(|(known, _)| known != key);
        self.ends.set(0);
        if lasting {
            self.edit(&|choices| choices.set_limit(key, Some(limit)));
        } else {
            self.state.borrow_mut().now.push((key.to_owned(), limit));
            if self.choices.borrow().always.iter().any(|always| always.program == key) {
                self.edit(&|choices| choices.set_limit(key, None));
            }
        }
        self.changed();
    }

    fn give_back(self: &Rc<Self>, key: &str) {
        let mut state = self.state.borrow_mut();
        state.now.retain(|(known, _)| known != key);
        let at = state.start.elapsed();
        if state.relief.holds(key) {
            state.relief.give_back(key, at);
        }
        state.calm.give_back(key);
        // A lasting limit may have been written by its name.
        let program = state.programs.iter().find(|program| program.key == key).cloned();
        drop(state);
        let mut lasting: Vec<_> = self.choices.borrow().always.clone();
        lasting.retain(|always| {
            always.program == key
                || program.as_ref().is_some_and(|program| program.is_called(&always.program))
        });
        if !lasting.is_empty() {
            self.edit(&|choices| {
                for always in &lasting {
                    choices.set_limit(&always.program, None);
                }
            });
        }
        self.changed();
    }

    fn give_all_back(self: &Rc<Self>) {
        if self.is_calm() {
            self.toggle_calm(false);
        }
        let keys: Vec<_> = self.state.borrow().held.iter().map(|(key, _)| key.clone()).collect();
        let waiting = self.state.borrow().now.iter().map(|(key, _)| key.clone()).collect();
        for key in [keys, waiting].concat() {
            self.give_back(&key);
        }
    }

    /// Only what the relief holds.
    fn end_relief(self: &Rc<Self>) {
        if self.is_calm() {
            return self.toggle_calm(false);
        }
        let mut state = self.state.borrow_mut();
        let at = state.start.elapsed();
        state.relief.give_all_back(at);
        drop(state);
        self.changed();
    }

    fn changed(self: &Rc<Self>) {
        self.follow();
        self.obey();
        self.show();
    }

    fn has_limits(&self) -> bool {
        !self.state.borrow().now.is_empty() || !self.choices.borrow().always.is_empty()
    }

    /// The timer runs only while there is something to look at.
    fn follow(self: &Rc<Self>) {
        let enabled = self.enabled.get();
        let seen = self.shown.get() || self.button_shown.get();
        let wanted = enabled
            && (seen || self.choices.borrow().relief || self.has_limits() || self.is_calm());
        if !wanted {
            self.timer.stop();
            self.front.take();
            let mut state = self.state.borrow_mut();
            // What it would say next would be about the time since then.
            state.sampler = None;
            state.meter = Meter::default();
            state.moved = None;
            state.strain = Strain::default();
            return;
        }
        self.state.borrow_mut().sampler.get_or_insert_with(Sampler::new);
        let every = if self.shown.get() {
            Duration::from_secs(self.every.get().into())
        } else if self.button_shown.get() {
            Duration::from_secs(self.every.get().max(SLOWLY).into())
        } else {
            EVERY
        };
        if !self.timer.running() || self.timer.interval() != every {
            let weak = Rc::downgrade(self);
            self.timer.start(TimerMode::Repeated, every, move || {
                if let Some(this) = weak.upgrade() {
                    this.look();
                }
            });
        }
    }

    fn look(self: &Rc<Self>) {
        let choices = self.choices.borrow().clone();
        let mut state = self.state.borrow_mut();
        state.read_strain();
        let rules = choices.rules();
        let needed = self.shown.get()
            || self.button_shown.get()
            || state.calm.is_on()
            || !state.now.is_empty()
            || !choices.always.is_empty()
            || choices.relief && state.relief.needs_programs(state.strain, rules);
        if needed {
            state.read_programs();
        } else {
            state.programs.clear();
            state.meter = Meter::default();
        }
        drop(state);
        self.decide(needed);
    }

    /// Finds out what to hold back now, with the numbers that are there.
    fn decide(self: &Rc<Self>, needed: bool) {
        let choices = self.choices.borrow().clone();
        let mut state = self.state.borrow_mut();
        let rules = choices.rules();
        state.find_reasons(&choices);
        let mut started = Vec::new();
        if state.calm.is_on() {
            let State { calm, programs, reasons, .. } = &mut *state;
            started = calm.step(programs, |program| {
                !reasons.contains_key(&program.key) && program.eased.len() < program.members.len()
            });
        } else if choices.relief {
            let before: HashSet<String> = state.relief.held().map(str::to_owned).collect();
            let at = state.start.elapsed();
            let State { relief, strain, programs, reasons, .. } = &mut *state;
            relief.step(at, *strain, rules, programs, |program| {
                // All of it is in the background already, but not because of the relief.
                let is_done = program.eased.len() >= program.members.len();
                !reasons.contains_key(&program.key) && (before.contains(&program.key) || !is_done)
            });
            let new = state.relief.held().filter(|key| !before.contains(*key));
            let name = |key: &str| state.programs.iter().find(|program| program.key == key);
            started = new.filter_map(name).map(|program| program.name.clone()).collect();
        }
        // It has ended, and with it the limit for this time.
        if needed {
            let State { now, programs, .. } = &mut *state;
            now.retain(|(key, _)| programs.iter().any(|program| program.key == *key));
        }
        drop(state);
        self.obey();
        let relieves = self.relieves.borrow().clone().filter(|_| !started.is_empty());
        if let Some(relieves) = relieves {
            relieves();
        }
        self.tell(started);
        self.show();
        self.follow();
    }

    /// Tells the other process what to hold back now.
    fn obey(self: &Rc<Self>) {
        let choices = self.choices.borrow();
        let mut state = self.state.borrow_mut();
        if !state.programs.is_empty() {
            state.find_reasons(&choices);
        }
        let told: HashSet<Id> = self.holder.borrow().iter().flat_map(eased_by).collect();
        let (held, orders) = state.orders(&choices, &told);
        state.held = held;
        let ids: HashSet<Id> = orders.iter().map(|order| order.id).collect();
        state.since.retain(|id, _| ids.contains(id));
        for id in ids {
            state.since.entry(id).or_insert_with(Instant::now);
        }
        drop((choices, state));
        self.follow_front(!orders.is_empty() || self.has_limits());
        if orders.is_empty() {
            // It lets everything go and ends.
            self.holder.take();
            return;
        }
        let mut holder = self.holder.borrow_mut();
        if holder.is_none() && self.ends.get() < ENDS {
            *holder = self.start_holder();
        }
        if let Some(holder) = &mut *holder {
            report("hold a program back", holder.set(&orders));
        }
    }

    fn follow_front(self: &Rc<Self>, wanted: bool) {
        if !wanted {
            self.front.take();
        } else if self.front.borrow().is_none() {
            let weak = Rc::downgrade(self);
            self.front.replace(Some(FrontWatch::new(move || {
                if let Some(this) = weak.upgrade() {
                    this.obey();
                    this.show();
                }
            })));
        }
    }

    fn start_holder(&self) -> Option<Holder> {
        let folder = self.folder.as_deref()?;
        let program = report("find the program", nimb_system::own::again())?;
        let generation = self.generation.get() + 1;
        self.generation.set(generation);
        let panel = self.panel.clone();
        let ended = move || {
            // Fails only when the event loop has ended.
            let _ = panel.upgrade_in_event_loop(move |panel| {
                panel.global::<Page>().invoke_ended(generation);
            });
        };
        report("start the process that holds programs back", Holder::new(program, folder, ended))
    }

    /// The other process has ended. If that was not wanted, its programs still wait for somebody.
    fn ended(self: &Rc<Self>, generation: i32) {
        if generation != self.generation.get() {
            return;
        }
        let Some(holder) = self.holder.take() else { return };
        self.ends.set(self.ends.get() + 1);
        holder::release(holder.told());
        self.state.borrow_mut().since.clear();
        self.show();
    }

    /// After a crash of both, what they held may still be waiting.
    fn clean_up(&self) {
        if self.folder.as_deref().is_some_and(holder::is_left_over) {
            // It begins with letting go, and has nothing else to do.
            drop(self.start_holder());
        }
    }

    fn withdraw(&self) {
        if let Some(notices) = self.notices.borrow().upgrade() {
            notices.withdraw(Source::Relief);
        }
    }

    /// Says once that something is held back, and who.
    fn tell(self: &Rc<Self>, started: Vec<String>) {
        let mut state = self.state.borrow_mut();
        let calm = state.calm.is_on();
        let holds = calm || state.relief.held().next().is_some();
        let Some(notices) = self.notices.borrow().upgrade() else { return };
        if !holds {
            drop(state);
            notices.withdraw(Source::Relief);
            return;
        }
        // Whoever has pressed the button knows it, unless it was done by keys.
        let recently = if calm {
            !state.calm_is_new
        } else {
            state.noticed.is_some_and(|at| at.elapsed() < NOTICE_AGAIN)
        };
        if started.is_empty() || recently || !self.choices.borrow().notify {
            return;
        }
        state.calm_is_new = false;
        state.noticed = Some(Instant::now());
        let for_memory = !calm && state.strain.swaps() && state.strain.processor < self.start();
        drop(state);
        if for_memory {
            notices.show(Notice {
                text: self.largest(2),
                action: self.open(true),
                ..Notice::new(Source::MemoryLow)
            });
            return;
        }
        let Some(panel) = self.panel.upgrade() else { return };
        let weak = Rc::downgrade(self);
        let back = move || {
            if let Some(this) = weak.upgrade() {
                this.end_relief();
            }
        };
        let label = panel.global::<Page>().get_give_back_name().into();
        notices.show(Notice {
            text: started.iter().take(NAMES).cloned().collect::<Vec<_>>().join(", "),
            action: self.open(false),
            buttons: vec![Button { label, minutes: 0, run: Rc::new(back) }],
            ..Notice::new(Source::Relief)
        });
    }

    fn start(&self) -> f32 {
        self.choices.borrow().rules().start
    }

    /// Brings the page and the island up to date.
    fn show(&self) {
        let (Some(panel), Some(rest)) = (self.panel.upgrade(), self.rest.upgrade()) else { return };
        let page = panel.global::<Page>();
        let choices = self.choices.borrow();
        let mut state = self.state.borrow_mut();
        let calm = state.calm.is_on();
        let relieving = state.held.iter().any(|(key, _)| state.relief.holds(key));
        page.set_relieving(relieving || calm);
        rest.set_relieving((relieving || calm) && choices.sign);
        if self.button_shown.get() || calm != panel.global::<SystemPage>().get_calm() {
            let system = panel.global::<SystemPage>();
            system.set_calm(calm);
            let size = |size| page.invoke_size(size).into();
            let percent = |share| page.invoke_percent(share).into();
            let (what, names) = state.beside_the_button(choices.rules().start, &size, &percent);
            system.set_calm_text(what);
            system.set_calm_names(names.into());
        }
        // The large numbers above the pages have the same colour.
        page.set_busy(state.strain.processor >= choices.rules().start);
        page.set_short(state.strain.swaps());
        page.set_held(state.held.len().try_into().unwrap_or(i32::MAX));
        if !self.shown.get() {
            return;
        }
        let memory = state.memory.map(|memory| (memory.used, memory.total));
        let (used, total) = memory.unwrap_or_default();
        page.set_used(used as f32 / GIBIBYTE);
        page.set_total(total as f32 / GIBIBYTE);
        page.set_swapped(state.swapped as f32 / GIBIBYTE);
        let gone = self.ends.get() >= ENDS || self.folder.is_none();
        let lines = state.lines(&choices, page.get_by_memory(), gone);
        page.set_lines(ModelRc::from(&*lines));
    }
}

fn end_all(ids: &[Id], by_force: bool) {
    for id in ids {
        // Many have ended with the first one, and those are no failure.
        if let Err(error) = system::end(*id, by_force)
            && system::is_alive(*id)
        {
            nimb_core::log_error!("a program does not end: {error}");
        }
    }
}

/// The largest programs and their memory, such as `Browser 3.3 GB, Editor 1.8 GB`.
fn with_memory(programs: &[Program], count: usize, size: Words) -> String {
    let mut found: Vec<_> = programs.iter().filter(|program| !program.is_system()).collect();
    found.sort_by_key(|program| std::cmp::Reverse(program.memory));
    let name =
        |program: &&Program| format!("{} {}", program.name, size(program.memory as f32 / GIBIBYTE));
    found.iter().take(count).map(name).collect::<Vec<_>>().join(", ")
}

/// What the other process was told to ease. The rest of what is eased is so without us.
fn eased_by(holder: &Holder) -> impl Iterator<Item = Id> {
    holder.told().iter().filter(|order| order.limit == Limit::Ease).map(|order| order.id)
}

impl State {
    fn read_strain(&mut self) {
        let Some(sampler) = &mut self.sampler else { return };
        let load = sampler.sample_only(&[Group::Cpu]).cpu.map(|cpu| cpu.total);
        self.memory = sampler.memory();
        let swap = sampler.swap();
        self.swapped = swap.map_or(0, |swap| swap.used);
        let now = Instant::now();
        let before = swap.and_then(|swap| self.moved.replace((now, swap.moved)));
        let swapping = match (before, swap) {
            (Some((at, before)), Some(swap)) if now > at => {
                swap.moved.saturating_sub(before) as f64 / (now - at).as_secs_f64()
            }
            _ => 0.0,
        };
        self.strain = Strain {
            processor: load.unwrap_or_default(),
            memory_short: self
                .memory
                .and_then(|memory| memory.pressure)
                .is_some_and(|pressure| pressure != MemoryPressure::Normal),
            swapping,
        };
        if self.strain.swaps() {
            self.short = Some(now);
        }
    }

    /// What stands beside the button, and the names that belong to it.
    fn beside_the_button(&self, start: f32, size: Words, percent: Words) -> (CalmText, String) {
        if !self.programs.iter().any(|program| program.share > 0.0) {
            return (CalmText::Nothing, String::new());
        }
        // Holding programs back does not give any memory back, so whoever has it is named.
        let short = self.short.is_some_and(|at| at.elapsed() < STILL_SHORT);
        if short && self.strain.processor < start {
            return (CalmText::Memory, with_memory(&self.programs, 2, size));
        }
        let held =
            self.held.iter().filter(|(key, _)| self.calm.holds(key) || self.relief.holds(key));
        let find = |key: &str| self.programs.iter().find(|program| program.key == key);
        let mut held: Vec<_> = held.filter_map(|(key, _)| find(key)).collect();
        held.sort_by(|one, other| in_order(one, other, false));
        if !held.is_empty() {
            let names: Vec<_> = held.iter().take(NAMES).map(|program| &*program.name).collect();
            return (CalmText::Held, names.join(", "));
        }
        let heavy = heaviest(&self.programs, |program| !self.reasons.contains_key(&program.key));
        if self.calm.is_on() || heavy.is_empty() {
            return (CalmText::Quiet, String::new());
        }
        let name = |program: &&Program| format!("{} {}", program.name, percent(program.share));
        let names: Vec<_> = heavy.iter().take(NAMES).map(name).collect();
        (CalmText::Heaviest, names.join(", "))
    }

    fn read_programs(&mut self) {
        let processes: Vec<Process> = self.reader.look();
        let cores = thread::available_parallelism().map_or(1, usize::from);
        let shares = self.meter.step(self.start.elapsed(), cores, &processes);
        self.programs = programs(&processes, &shares, std::process::id());
        self.read = Instant::now();
    }

    fn find_reasons(&mut self, choices: &Choices) {
        if self.programs.is_empty() {
            self.reasons.clear();
            return;
        }
        let front = nimb_shell::front_process();
        let (sounds, filters) = (sound_users(), nimb_shell::input_filters());
        let reason = |program: &Program| {
            reason_of(program, front, &sounds, &filters, choices.spares(program))
        };
        let found = self
            .programs
            .iter()
            .filter_map(|program| Some((program.key.clone(), reason(program)?)));
        self.reasons = found.collect();
    }

    /// What is held back now, and what the other process has to do for it.
    fn orders(
        &mut self,
        choices: &Choices,
        eased_by_us: &HashSet<Id>,
    ) -> (Vec<(String, Limit)>, Vec<Order>) {
        let mut held = Vec::new();
        let mut orders = Vec::new();
        for program in &self.programs {
            let Some((limit, by)) = self.limit_of(program, choices) else { continue };
            let waits = match self.reasons.get(&program.key) {
                None => false,
                // The list of the user is for the relief. A limit was asked for by name.
                Some(Reason::Kept) => by != By::User,
                Some(_) => true,
            };
            if waits {
                continue;
            }
            let number = match self.numbers.iter().position(|key| *key == program.key) {
                Some(place) => place,
                None => {
                    self.numbers.push(program.key.clone());
                    self.numbers.len() - 1
                }
            };
            held.push((program.key.clone(), limit));
            for id in &program.members {
                let limit = match limit {
                    Limit::Share(_) if !PAUSES || program.in_terminal.contains(id) => Limit::Ease,
                    limit => limit,
                };
                // It went to the background by somebody else, and has to stay there afterwards.
                let is_foreign = program.eased.contains(id) && !eased_by_us.contains(id);
                if limit == Limit::Ease && is_foreign {
                    continue;
                }
                orders.push(Order { id: *id, limit, program: number as u32 });
            }
        }
        // Always the same way round, so that nothing is said twice.
        orders.sort_by_key(|order| order.id.number);
        (held, orders)
    }

    /// The limit of a program, and who has chosen it.
    fn limit_of(&self, program: &Program, choices: &Choices) -> Option<(Limit, By)> {
        if program.is_system() || program.own {
            return None;
        }
        let now = self.now.iter().find(|(key, _)| *key == program.key).map(|(_, limit)| *limit);
        now.or_else(|| choices.limit_of(program))
            .map(|limit| (limit, By::User))
            .or_else(|| self.calm.holds(&program.key).then_some((choices.slow, By::Button)))
            .or_else(|| self.relief.holds(&program.key).then_some((choices.slow, By::Relief)))
    }

    /// The sessions of a program, the largest one first. One alone has only a folder.
    fn parts(&mut self, program: &Program, known: bool) -> Vec<LoadPart> {
        let folders = &mut self.folders;
        let mut sessions: Vec<_> = program
            .sessions
            .iter()
            .map(|session| {
                let folder =
                    folders.entry(session.id).or_insert_with(|| system::folder(session.id));
                (session, folder.as_deref().map(folder_name).unwrap_or_default())
            })
            .collect();
        sessions.sort_by(|(one, _), (other, _)| {
            other.memory.cmp(&one.memory).then_with(|| one.id.cmp(&other.id))
        });
        let is_alone = |name: &str| sessions.iter().filter(|(_, other)| other == name).count() < 2;
        let part = |(session, name): &(&Session, String)| {
            let ending = self
                .ending
                .iter()
                .find(|ending| ending.key == program.key && ending.part == session.id.number);
            LoadPart {
                number: session.id.number.try_into().unwrap_or(0),
                name: name.into(),
                // Two of them in one folder have only their beginning to tell them apart.
                minutes: if is_alone(name) { -1 } else { minutes_since(session.id.started) },
                share: if known { session.share } else { -1.0 },
                memory: session.memory as f32 / GIBIBYTE,
                ending: ending.is_some(),
                stuck: ending.is_some_and(Ending::is_stuck),
            }
        };
        sessions.iter().map(part).collect()
    }

    fn lines(&mut self, choices: &Choices, by_memory: bool, gone: bool) -> Vec<LoadLine> {
        let windows = nimb_shell::processes_with_windows();
        self.ending.retain(|ending| ending.ids.iter().any(|id| system::is_alive(*id)));
        self.folders.retain(|id, _| {
            let sessions = self.programs.iter().flat_map(|program| &program.sessions);
            sessions.into_iter().any(|session| session.id == *id)
        });
        // Out of the way of everything else that is changed below.
        let all = std::mem::take(&mut self.programs);
        let known = all.iter().any(|program| program.share > 0.0);
        let mut sorted: Vec<_> = all.iter().filter(|program| !program.is_system()).collect();
        sorted.sort_by(|one, other| in_order(one, other, by_memory));
        if self.touched {
            // Whatever is under the pointer stays there.
            let place = |program: &&Program| {
                self.order.iter().position(|key| *key == program.key).unwrap_or(usize::MAX)
            };
            sorted.sort_by_key(place);
        }
        let is_limited = |program: &Program| self.limit_of(program, choices).is_some();
        let used: f32 = sorted.iter().map(|program| program.share).sum();
        let mut room = LINES;
        sorted.retain(|program| {
            room = room.saturating_sub(1);
            room > 0 || is_limited(program)
        });
        let order = sorted.iter().map(|program| program.key.clone()).collect();
        let mut lines = Vec::with_capacity(sorted.len() + 1);
        for program in &sorted {
            let limit = self.limit_of(program, choices);
            let lasting = limit.is_some()
                && !self.now.iter().any(|(key, _)| *key == program.key)
                && choices.limit_of(program).is_some();
            let application = program.application.clone();
            let application = application.or_else(|| nimb_shell::app_of(&program.key));
            let icon = application.and_then(|path| {
                let icon = || nimb_shell::file_icon(&path, ICON_SIDE).map(Image::from_rgba8);
                self.icons.entry(path.clone()).or_insert_with(icon).clone()
            });
            // The last look at the programs came too early to tell.
            let is_new = |id: &Id| self.since.get(id).is_none_or(|at| *at + PATIENCE > self.read);
            let is_held = self.held.iter().any(|(key, _)| *key == program.key);
            let stays = matches!(limit, Some((Limit::Ease, _)))
                && program.members.iter().any(|id| !is_new(id) && !program.eased.contains(id));
            let sessions = program.sessions.len();
            let ending =
                self.ending.iter().find(|ending| ending.key == program.key && ending.part == 0);
            let (is_ending, is_stuck) = (ending.is_some(), ending.is_some_and(Ending::is_stuck));
            let windowed = program.members.iter().any(|id| windows.contains(&id.number));
            let reason = self.reasons.get(&program.key).map_or(LoadReason::Nothing, shown);
            lines.push(LoadLine {
                key: (&program.key).into(),
                name: (&program.name).into(),
                pictured: icon.is_some(),
                icon: icon.unwrap_or_default(),
                share: if known { program.share } else { -1.0 },
                memory: program.memory as f32 / GIBIBYTE,
                from: (&program.from).into(),
                sessions: if sessions > 1 { sessions.try_into().unwrap_or(0) } else { 0 },
                limit: limit.map_or(-1, |(limit, _)| u32::from(limit).try_into().unwrap_or(0)),
                lasting,
                unasked: limit.is_some_and(|(_, by)| by == By::Relief),
                failed: is_held && (gone || stays),
                reason,
                shares: PAUSES && program.in_terminal.is_empty(),
                windowed,
                ending: is_ending,
                stuck: is_stuck,
                parts: ModelRc::from(&*self.parts(program, known)),
            });
        }
        lines.push(LoadLine {
            name: SYSTEM.into(),
            share: if known { (self.strain.processor - used).max(0.0) } else { -1.0 },
            // Services that belong to somebody else cannot be read, so a sum would be wrong.
            memory: -1.0,
            limit: -1,
            reason: LoadReason::Untouchable,
            ..LoadLine::default()
        });
        self.order = order;
        self.programs = all;
        lines
    }
}

/// `started` is the one of a process.
fn minutes_since(started: u64) -> i32 {
    let age = Duration::from_micros(system::now().saturating_sub(started));
    (age.as_secs() / 60).try_into().unwrap_or(i32::MAX)
}

/// How somebody knows the place of a session. A copy of a project that was made for one piece of
/// work lies inside of the project and is called by both names.
fn folder_name(folder: &Path) -> String {
    let name = |path: &Path| path.file_name().map(|name| name.to_string_lossy().into_owned());
    let own = name(folder).unwrap_or_default();
    let mut above = folder.ancestors().skip(1);
    let copies = above.next().is_some_and(|path| path.ends_with(Path::new(".claude/worktrees")));
    match above.nth(1).filter(|_| copies).and_then(name) {
        Some(project) => format!("{project}, {own}"),
        None => own,
    }
}

const SYSTEM: &str = if cfg!(windows) {
    "Windows"
} else if cfg!(target_os = "linux") {
    "Linux"
} else {
    "macOS"
};

fn in_order(one: &Program, other: &Program, by_memory: bool) -> Ordering {
    // Shares that look the same must not change their places all the time.
    let percent = |program: &Program| (program.share * 100.0).round();
    let by_share = || percent(other).total_cmp(&percent(one));
    let memory = || other.memory.cmp(&one.memory);
    let order = if by_memory { memory() } else { by_share().then_with(memory) };
    order.then_with(|| one.key.cmp(&other.key))
}

fn shown(reason: &Reason) -> LoadReason {
    match reason {
        Reason::Front => LoadReason::Front,
        Reason::Call => LoadReason::Call,
        Reason::Sound => LoadReason::Sound,
        Reason::Input => LoadReason::Input,
        Reason::System | Reason::Own => LoadReason::Untouchable,
        Reason::Kept => LoadReason::Nothing,
    }
}

fn reason_of(
    program: &Program,
    front: Option<u32>,
    sounds: &[SoundUser],
    filters: &[u32],
    spared: bool,
) -> Option<Reason> {
    let has = |number: u32| program.members.iter().any(|id| id.number == number);
    if program.is_system() {
        return Some(Reason::System);
    }
    if program.own {
        return Some(Reason::Own);
    }
    if front.is_some_and(has) {
        return Some(Reason::Front);
    }
    let users = || sounds.iter().filter(|user| has(user.process));
    if users().any(|user| user.listens) {
        return Some(Reason::Call);
    }
    if users().any(|user| user.plays) {
        return Some(Reason::Sound);
    }
    if filters.iter().any(|number| has(*number)) {
        return Some(Reason::Input);
    }
    spared.then_some(Reason::Kept)
}

/// How the user knows it, from the key of a program or from a typed name.
pub fn name_of(key: &str) -> String {
    let path = Path::new(key);
    let name = if path.is_absolute() { path.file_stem() } else { None };
    name.map_or_else(|| key.to_owned(), |name| name.to_string_lossy().into_owned())
}

/// The other process of this program. Returns `None` if this one is something else.
pub fn helper(mut arguments: impl Iterator<Item = String>) -> Option<bool> {
    if arguments.next()? != holder::ARGUMENT {
        return None;
    }
    let held = holder::hold(Path::new(&arguments.next()?));
    Some(report("hold programs back", held).is_some())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn id(number: u32) -> Id {
        Id { number, started: 1 }
    }

    fn program(key: &str, members: &[u32]) -> Program {
        Program {
            key: key.into(),
            name: key.into(),
            members: members.iter().copied().map(id).collect(),
            ..Program::default()
        }
    }

    fn state(programs: Vec<Program>) -> State {
        State { programs, ..State::default() }
    }

    #[test]
    fn who_is_in_use_is_left_alone() {
        let find = |program: &Program, front, sounds: &[SoundUser], filters: &[u32]| {
            reason_of(program, front, sounds, filters, true)
        };
        let user = |process, plays, listens| SoundUser { process, plays, listens };
        let browser = program("browser", &[4, 5]);
        assert_eq!(find(&browser, Some(5), &[], &[]), Some(Reason::Front));
        let sounds = [user(4, true, false), user(5, true, true)];
        assert_eq!(find(&browser, Some(9), &sounds, &[]), Some(Reason::Call));
        assert_eq!(find(&browser, None, &sounds[..1], &[]), Some(Reason::Sound));
        assert_eq!(find(&browser, None, &[user(9, true, true)], &[4]), Some(Reason::Input));
        assert_eq!(find(&browser, None, &[], &[9]), Some(Reason::Kept));
        assert_eq!(reason_of(&browser, None, &[], &[], false), None);
        assert_eq!(find(&program("", &[1]), None, &[], &[]), Some(Reason::System));
        let own = Program { own: true, ..program("own", &[2]) };
        assert_eq!(find(&own, Some(2), &[], &[]), Some(Reason::Own));
    }

    #[test]
    fn a_limit_waits_while_its_program_is_used() {
        let mut state = state(vec![program("browser", &[4, 5]), program("cargo", &[7])]);
        state.now = vec![("browser".into(), Limit::Share(25)), ("cargo".into(), Limit::Ease)];
        let choices = Choices::default();
        let (held, orders) = state.orders(&choices, &HashSet::new());
        assert_eq!((held.len(), orders.len()), (2, 3));
        assert_eq!(orders[2], Order { id: id(7), limit: Limit::Ease, program: 1 });
        state.reasons.insert("browser".into(), Reason::Front);
        let (held, orders) = state.orders(&choices, &HashSet::new());
        assert_eq!(held, [("cargo".to_owned(), Limit::Ease)]);
        assert_eq!(orders.len(), 1);
        assert_eq!(orders[0].program, 1, "the number stays the same");
        state.reasons.insert("cargo".into(), Reason::Kept);
        assert_eq!(state.orders(&choices, &HashSet::new()).1.len(), 1, "it was asked for by name");
    }

    #[test]
    fn terminal_programs_are_never_paused() {
        let mut tool = program("tool", &[3, 4]);
        tool.in_terminal = vec![id(4)];
        let mut state = state(vec![tool]);
        state.now = vec![("tool".into(), Limit::Share(50))];
        let (_, orders) = state.orders(&Choices::default(), &HashSet::new());
        let first = if PAUSES { Limit::Share(50) } else { Limit::Ease };
        assert_eq!([orders[0].limit, orders[1].limit], [first, Limit::Ease]);
    }

    #[test]
    fn what_was_in_the_background_before_stays_there() {
        let mut tool = program("tool", &[3, 4]);
        tool.eased = vec![id(3), id(4)];
        let mut state = state(vec![tool]);
        state.now = vec![("tool".into(), Limit::Ease)];
        let ours = HashSet::from([id(4)]);
        let (_, orders) = state.orders(&Choices::default(), &ours);
        assert_eq!(orders.iter().map(|order| order.id).collect::<Vec<_>>(), [id(4)]);
    }

    #[test]
    fn this_program_and_the_system_have_no_limit() {
        let own = Program { own: true, ..program("own", &[2]) };
        let mut state = state(vec![own, program("", &[1])]);
        state.now = vec![("own".into(), Limit::Ease), (String::new(), Limit::Ease)];
        assert_eq!(state.orders(&Choices::default(), &HashSet::new()), (vec![], vec![]));
    }

    #[test]
    fn lines_stay_where_they_are_under_the_pointer() {
        let with = |key: &str, share, memory| Program { share, memory, ..program(key, &[]) };
        let mut state = state(vec![with("a", 0.1, 9 << 30), with("b", 0.5, 1 << 30)]);
        let choices = Choices::default();
        let keys = |state: &mut State, by_memory| {
            let lines = state.lines(&choices, by_memory, false);
            lines.iter().map(|line| line.key.to_string()).collect::<Vec<_>>()
        };
        assert_eq!(keys(&mut state, false), ["b", "a", ""]);
        assert_eq!(keys(&mut state, true), ["a", "b", ""]);
        state.touched = true;
        assert_eq!(keys(&mut state, false), ["a", "b", ""]);
        state.programs.insert(0, with("c", 0.9, 0));
        assert_eq!(keys(&mut state, false), ["a", "b", "c", ""], "a new one comes last");
        state.touched = false;
        assert_eq!(keys(&mut state, false), ["c", "b", "a", ""]);
    }

    #[test]
    fn the_button_holds_back_but_not_what_is_in_use() {
        let busy = |key: &str, number, share| Program { share, ..program(key, &[number]) };
        let mut state = state(vec![busy("build", 3, 0.5), busy("editor", 4, 0.3)]);
        state.calm.begin([]);
        state.calm.step(&state.programs, |_| true);
        state.reasons.insert("editor".into(), Reason::Front);
        let (held, orders) = state.orders(&Choices::default(), &HashSet::new());
        assert_eq!(held, [("build".to_owned(), Limit::Ease)]);
        assert_eq!(orders.iter().map(|order| order.id.number).collect::<Vec<_>>(), [3]);
        state.reasons.clear();
        assert_eq!(state.orders(&Choices::default(), &HashSet::new()).0.len(), 2, "not in front");
        state.now = vec![("build".into(), Limit::Share(25))];
        let (held, _) = state.orders(&Choices::default(), &HashSet::new());
        assert_eq!(held[0].1, Limit::Share(25), "the user has said more");
        state.calm.end();
        let (held, _) = state.orders(&Choices::default(), &HashSet::new());
        assert_eq!(held, [("build".to_owned(), Limit::Share(25))], "and that stays");
    }

    #[test]
    fn beside_the_button_is_who_it_is_about() {
        let with = |key: &str, share, memory| Program { share, memory, ..program(key, &[]) };
        let percent = |share: f32| format!("{:.0}%", share * 100.0);
        let size = |size: f32| format!("{size:.1} GB");
        let said = |state: &State| state.beside_the_button(0.85, &size, &percent);
        let mut state = state(vec![with("build", 0.0, 0)]);
        assert_eq!(said(&state).0, CalmText::Nothing, "one look says nothing");
        state.programs = vec![
            with("editor", 0.3, 3 << 30),
            with("sync", 0.05, 1 << 29),
            with("build", 0.4, 1 << 30),
            with("chat", 0.01, 5 << 30),
        ];
        state.reasons.insert("editor".into(), Reason::Front);
        assert_eq!(said(&state), (CalmText::Heaviest, "build 40%, sync 5%".into()));
        state.calm.begin([]);
        assert_eq!(said(&state).0, CalmText::Quiet);
        state.calm.step(&state.programs, |program| program.key != "editor");
        state.held = vec![("sync".into(), Limit::Ease), ("build".into(), Limit::Ease)];
        assert_eq!(said(&state), (CalmText::Held, "build, sync".into()));
        state.short = Some(Instant::now());
        assert_eq!(said(&state), (CalmText::Memory, "chat 5.0 GB, editor 3.0 GB".into()));
        state.strain.processor = 0.9;
        assert_eq!(said(&state).0, CalmText::Held, "the processor is what hurts");
    }

    #[test]
    fn sessions_are_known_by_their_folders() {
        assert_eq!(folder_name(Path::new("/Users/me/Projects/Bot")), "Bot");
        let copy = Path::new("/Users/me/Projects/Bot/.claude/worktrees/quick-fox");
        assert_eq!(folder_name(copy), "Bot, quick-fox");
        assert_eq!(folder_name(Path::new("/Users/me/worktrees/fox")), "fox");
        assert_eq!(folder_name(Path::new("/")), "");
    }

    #[test]
    fn two_sessions_of_one_folder_have_their_age() {
        let started = |minutes: u64| system::now() - minutes * 60_000_000 - 1_000_000;
        let session = |number, minutes, memory| Session {
            id: Id { number, started: started(minutes) },
            share: 0.1,
            memory,
        };
        let sessions = vec![session(5, 10, 1), session(6, 90, 3), session(7, 1, 2)];
        let tool = Program { sessions: sessions.clone(), ..program("tool", &[5, 6, 7]) };
        let mut state = state(vec![]);
        for (session, folder) in sessions.iter().zip(["/a/Bot", "/b/Bot", "/a/Site"]) {
            state.folders.insert(session.id, Some(folder.into()));
        }
        let since = Instant::now().checked_sub(STUCK).unwrap();
        let ids = vec![sessions[2].id];
        state.ending.push(Ending { key: "tool".into(), part: 7, ids, since });
        let parts = state.parts(&tool, true);
        let seen: Vec<_> =
            parts.iter().map(|part| (part.number, &*part.name, part.minutes)).collect();
        assert_eq!(seen, [(6, "Bot", 90), (7, "Site", -1), (5, "Bot", 10)]);
        assert!(parts[1].ending && parts[1].stuck && !parts[0].ending);
        assert!(state.parts(&tool, false)[0].share < 0.0, "nothing is known yet");
    }

    #[test]
    fn the_rest_of_the_processor_belongs_to_the_system() {
        let mut state = state(vec![Program { share: 0.5, ..program("a", &[]) }]);
        state.strain.processor = 0.75;
        let lines = state.lines(&Choices::default(), false, false);
        assert!((lines[1].share - 0.25).abs() < 0.001 && lines[1].memory < 0.0);
        state.strain.processor = 0.4;
        assert!(state.lines(&Choices::default(), false, false)[1].share.abs() < 0.001);
    }
}
