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
    CLAUDE_CODE, Choices, Id, Limit, Meter, Process, Program, Reason, Relief, Strain, programs,
};
use nimb_shell::FrontWatch;
use nimb_system::{
    Group, MemoryPressure, MemoryUse, Sampler,
    holder::{self, Holder, Order},
    programs::{LISTS, PAUSES, Programs},
};
use nimb_ui::{Load as Page, LoadLine, LoadReason, Panel, Rest};
use slint::{ComponentHandle, Image, ModelRc, Timer, TimerMode};

use crate::{
    modules::report,
    notices::{Action, Button, Notice, Notices, Source},
};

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
const ICON_SIDE: u32 = 48;
const GIBIBYTE: f32 = (1_u64 << 30) as f32;

/// Changes the choices of the user.
type Edit = Rc<dyn Fn(&dyn Fn(&mut Choices))>;
/// Shows the list, by the memory or by the processor.
type Open = Rc<dyn Fn(bool)>;

pub struct Load {
    panel: slint::Weak<Panel>,
    rest: slint::Weak<Rest>,
    folder: Option<PathBuf>,
    notices: RefCell<Weak<Notices>>,
    edit: RefCell<Option<Edit>>,
    open: RefCell<Option<Open>>,
    /// The relief has begun to hold something back.
    relieves: RefCell<Option<Rc<dyn Fn()>>>,
    choices: RefCell<Choices>,
    enabled: Cell<bool>,
    /// The page is in front, perhaps before the module has begun.
    in_front: Cell<bool>,
    /// The list is seen, and gets new numbers every so many seconds.
    shown: Cell<bool>,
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
            choices: RefCell::default(),
            enabled: Cell::new(false),
            in_front: Cell::new(false),
            shown: Cell::new(false),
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

    fn connect(self: &Rc<Self>, panel: &Panel) {
        let page = panel.global::<Page>();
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
        let changed = *self.choices.borrow() != *choices;
        let was_enabled = self.enabled.replace(enabled);
        let was_every = self.every.replace(every.max(1));
        if enabled == was_enabled && !changed && every.max(1) == was_every {
            return;
        }
        let relieved = self.choices.replace(choices.clone()).relief;
        if !enabled {
            *self.state.borrow_mut() = State::default();
        } else if relieved && !choices.relief {
            self.state.borrow_mut().relief = Relief::default();
        }
        if let Some(panel) = self.panel.upgrade() {
            let page = panel.global::<Page>();
            page.set_available(enabled);
            page.set_relief(choices.relief);
            panel.global::<nimb_ui::System>().set_lists(enabled);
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
    }

    pub fn set_shown(self: &Rc<Self>, in_front: bool) {
        self.in_front.set(in_front);
        let shown = in_front && self.enabled.get();
        if self.shown.replace(shown) == shown {
            return;
        }
        if !shown {
            self.second.stop();
            let mut state = self.state.borrow_mut();
            state.icons.clear();
            state.order.clear();
            state.touched = false;
            drop(state);
            if let Some(panel) = self.panel.upgrade() {
                let page = panel.global::<Page>();
                page.set_lines(ModelRc::default());
                page.set_opened("".into());
            }
            self.follow();
            return;
        }
        self.follow();
        self.look();
        let weak = Rc::downgrade(self);
        self.second.start(TimerMode::SingleShot, SECOND_LOOK, move || {
            if let Some(this) = weak.upgrade() {
                this.look();
            }
        });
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
        let mut found = programs(&processes, &HashMap::new(), std::process::id());
        found.retain(|program| !program.is_system());
        found.sort_by_key(|program| std::cmp::Reverse(program.memory));
        let name = |program: &Program| {
            format!("{} {}", program.name, page.invoke_size(program.memory as f32 / GIBIBYTE))
        };
        found.iter().take(count).map(name).collect::<Vec<_>>().join(", ")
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
        let keys: Vec<_> = self.state.borrow().held.iter().map(|(key, _)| key.clone()).collect();
        let waiting = self.state.borrow().now.iter().map(|(key, _)| key.clone()).collect();
        for key in [keys, waiting].concat() {
            self.give_back(&key);
        }
    }

    /// Only what the relief holds.
    fn end_relief(self: &Rc<Self>) {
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
        let wanted =
            enabled && (self.shown.get() || self.choices.borrow().relief || self.has_limits());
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
        let every =
            if self.shown.get() { Duration::from_secs(self.every.get().into()) } else { EVERY };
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
            || !state.now.is_empty()
            || !choices.always.is_empty()
            || choices.relief && state.relief.needs_programs(state.strain, rules);
        if needed {
            state.read_programs();
        } else {
            state.programs.clear();
            state.meter = Meter::default();
        }
        state.find_reasons(&choices);
        let mut started = Vec::new();
        if choices.relief {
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
        let program = report("find the program", std::env::current_exe())?;
        let generation = self.generation.get() + 1;
        self.generation.set(generation);
        let panel = self.panel.clone();
        let ended = move || {
            // Fails only when the event loop has ended.
            let _ = panel.upgrade_in_event_loop(move |panel| {
                panel.global::<Page>().invoke_ended(generation);
            });
        };
        report("start the process that holds programs back", Holder::new(&program, folder, ended))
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

    /// Says once that something is held back, and who.
    fn tell(self: &Rc<Self>, started: Vec<String>) {
        let mut state = self.state.borrow_mut();
        let holds = state.relief.held().next().is_some();
        let Some(notices) = self.notices.borrow().upgrade() else { return };
        if !holds {
            drop(state);
            notices.withdraw(Source::Relief);
            return;
        }
        let recently = state.noticed.is_some_and(|at| at.elapsed() < NOTICE_AGAIN);
        if started.is_empty() || recently || !self.choices.borrow().notify {
            return;
        }
        state.noticed = Some(Instant::now());
        let for_memory = state.strain.swaps() && state.strain.processor < self.start();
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
            text: started.join(", "),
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
        let relieving = state.held.iter().any(|(key, _)| state.relief.holds(key));
        page.set_relieving(relieving);
        rest.set_relieving(relieving && choices.sign);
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
            let Some((limit, unasked)) = self.limit_of(program, choices) else { continue };
            let waits = match self.reasons.get(&program.key) {
                None => false,
                // The list of the user is for the relief. A limit was asked for by name.
                Some(Reason::Kept) => unasked,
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

    /// The limit of a program, and whether NimbTray has chosen it by itself.
    fn limit_of(&self, program: &Program, choices: &Choices) -> Option<(Limit, bool)> {
        if program.is_system() || program.own {
            return None;
        }
        let now = self.now.iter().find(|(key, _)| *key == program.key).map(|(_, limit)| *limit);
        now.or_else(|| choices.limit_of(program))
            .map(|limit| (limit, false))
            .or_else(|| self.relief.holds(&program.key).then_some((choices.slow, true)))
    }

    fn lines(&mut self, choices: &Choices, by_memory: bool, gone: bool) -> Vec<LoadLine> {
        let windows = nimb_shell::processes_with_windows();
        let known = self.programs.iter().any(|program| program.share > 0.0);
        let mut sorted: Vec<_> =
            self.programs.iter().filter(|program| !program.is_system()).collect();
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
            let icon = program.application.as_ref().and_then(|path| {
                let icon = || nimb_shell::file_icon(path, ICON_SIDE).map(Image::from_rgba8);
                self.icons.entry(path.clone()).or_insert_with(icon).clone()
            });
            // The last look at the programs came too early to tell.
            let is_new = |id: &Id| self.since.get(id).is_none_or(|at| *at + PATIENCE > self.read);
            let is_held = self.held.iter().any(|(key, _)| *key == program.key);
            let stays = matches!(limit, Some((Limit::Ease, _)))
                && program.members.iter().any(|id| !is_new(id) && !program.eased.contains(id));
            let sessions = if program.name == CLAUDE_CODE { program.times } else { 0 };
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
                unasked: limit.is_some_and(|(_, unasked)| unasked),
                failed: is_held && (gone || stays),
                reason: self.reasons.get(&program.key).map_or(LoadReason::Nothing, shown),
                shares: PAUSES && program.in_terminal.is_empty(),
                windowed: program.members.iter().any(|id| windows.contains(&id.number)),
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
        lines
    }
}

const SYSTEM: &str = if cfg!(windows) { "Windows" } else { "macOS" };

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
    fn the_rest_of_the_processor_belongs_to_the_system() {
        let mut state = state(vec![Program { share: 0.5, ..program("a", &[]) }]);
        state.strain.processor = 0.75;
        let lines = state.lines(&Choices::default(), false, false);
        assert!((lines[1].share - 0.25).abs() < 0.001 && lines[1].memory < 0.0);
        state.strain.processor = 0.4;
        assert!(state.lines(&Choices::default(), false, false)[1].share.abs() < 0.001);
    }
}
