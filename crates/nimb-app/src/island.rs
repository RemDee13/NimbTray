//! What the resting island shows beside the camera or in the capsule.
//!
//! While something is going on, its sign is on the left and one short value on the right: what is
//! left of the timer, how long an AI tool has been working or how many tokens it has written, that
//! music plays, or how full the battery is when the charger comes. The user decides what is more
//! important than what.
//! Otherwise each side shows what the user has chosen. Only what is shown costs something: a
//! running clock one look a second, the time one alarm a minute, the battery and the AI tools
//! nothing but their events, the load and the network one sample every two seconds or as often as
//! the user wants it.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::{Duration, SystemTime},
};

use nimb_controls::{
    alarm::Alarm,
    battery::{self, ChargeState, PowerMonitor, PowerSource},
};
use nimb_core::{
    bar,
    layout::ShellStyle,
    notice::Size,
    settings::{Happening, Hover, Island as Choices, Order, Settings, Side, Spot, Work},
};
use nimb_limits::{Activity, Finished, Service, Status, Task, usage::local_offset};
use nimb_shell::QuietWatch;
use nimb_system::{Sampler, Snapshot};
use nimb_ui::{
    Island as Page, IslandEvent, IslandRow, LevelKind, Media, Panel, Rest, Slot, SlotKind,
};
use slint::{ComponentHandle, Model, ModelRc, Timer, TimerMode, VecModel};

use crate::{
    awake::{has_battery, minute_of_day},
    countdown::{Countdown, State},
    limits::{self, Limits},
    modules::report,
};

type OnFinished = Box<dyn Fn(&[Finished])>;
/// Told whether one of the tools works on a question.
type OnWork = Box<dyn Fn(bool)>;
/// Told whose numbers have changed.
type OnAnswers = Box<dyn Fn(&[Service])>;

const SECOND: Duration = Duration::from_secs(1);
const MINUTE: Duration = Duration::from_secs(60);
const HOUR: Duration = Duration::from_secs(60 * 60);
/// The memory alone changes slowly.
const MEMORY_EVERY: Duration = Duration::from_secs(10);
/// Makes sure that the moment has passed when a timer ends.
const LATE: Duration = Duration::from_millis(50);
/// Players stop for a moment between two tracks.
const PAUSE: Duration = Duration::from_secs(4);
/// Long enough to press a key again, short enough not to be in the way.
const LEVEL: Duration = Duration::from_millis(1600);
/// Somebody has just plugged it in and wants to know whether it charges.
const CHARGER: Duration = Duration::from_secs(4);
/// Share of the charge.
const LOW_BATTERY: f32 = 0.2;
/// More signs would push the value away from the camera.
const SIGNS: usize = 2;
/// Room below the island. The oldest questions come first.
const TASKS: usize = 4;

/// The tools that work on their own for a long time.
const CODERS: [Service; 2] = [Service::Claude, Service::ChatGpt];

const EMPTY: Choices = Choices {
    work: Work::Nothing,
    music: false,
    levels: false,
    hide_system_levels: false,
    charger: false,
    order: Order::USUAL,
    left: Side::Nothing,
    right: Side::Nothing,
    hide_idle: false,
    hide_full_screen: false,
    spot: Spot::Centre,
    hover: Hover::Work,
};

pub struct Island {
    panel: slint::Weak<Panel>,
    rest: slint::Weak<Rest>,
    limits: Rc<Limits>,
    countdown: Rc<Countdown>,
    /// The style has room for values.
    visible: Cell<bool>,
    choices: Cell<Choices>,
    /// Keeping awake is shown like everything else, not only as a small sign.
    shows_awake: Cell<bool>,
    /// While the computer is kept awake, with the end if there is one.
    awake: Cell<Option<Option<SystemTime>>>,
    /// Notifications that nobody has seen yet.
    messages: Cell<u32>,
    services: RefCell<Vec<Service>>,
    /// Those of them that the island and the notifications tell about.
    shown: RefCell<Vec<Service>>,
    activity: RefCell<Option<Activity>>,
    finished: RefCell<Option<OnFinished>>,
    /// One of the tools works on a question.
    working: Cell<bool>,
    on_work: RefCell<Option<OnWork>>,
    on_answers: RefCell<Option<OnAnswers>>,
    level_shown: RefCell<Option<Box<dyn Fn()>>>,
    signs: Rc<VecModel<Slot>>,
    events: Rc<VecModel<IslandEvent>>,
    /// The kinds of what goes on.
    running: RefCell<Vec<Happening>>,
    /// The pointer is over the island.
    near: Cell<bool>,
    /// The details are in sight.
    detailed: Cell<bool>,
    /// The panel is open and has the levels itself.
    open: Cell<bool>,
    level: Timer,
    /// Music plays, or it stopped a moment ago.
    music: Cell<bool>,
    clock: RefCell<Option<Alarm>>,
    power: RefCell<Option<PowerMonitor>>,
    charge: Cell<Option<battery::Battery>>,
    /// Whether the power came from the wall at the last look.
    mains: Cell<Option<bool>>,
    /// The charger has just come.
    plugged: Cell<bool>,
    charger: Timer,
    sampler: RefCell<Option<Sampler>>,
    snapshot: RefCell<Snapshot>,
    sample: Timer,
    /// A picture of the island on another display can be seen.
    elsewhere: Cell<bool>,
    /// Tells when somebody can see the values again.
    watch: RefCell<Option<QuietWatch>>,
    /// Seconds between two samples.
    every: Cell<u32>,
    quiet: Timer,
    second: Timer,
    pause: Timer,
}

impl Island {
    pub fn new(
        panel: &Panel,
        rest: &Rest,
        limits: Rc<Limits>,
        countdown: Rc<Countdown>,
    ) -> Rc<Self> {
        let this = Rc::new(Self {
            panel: panel.as_weak(),
            rest: rest.as_weak(),
            limits,
            countdown: countdown.clone(),
            visible: Cell::new(false),
            choices: Cell::new(EMPTY),
            shows_awake: Cell::new(false),
            awake: Cell::new(None),
            messages: Cell::default(),
            services: RefCell::default(),
            shown: RefCell::default(),
            activity: RefCell::default(),
            finished: RefCell::default(),
            working: Cell::new(false),
            on_work: RefCell::default(),
            on_answers: RefCell::default(),
            level_shown: RefCell::default(),
            signs: Rc::default(),
            events: Rc::default(),
            running: RefCell::default(),
            near: Cell::new(false),
            detailed: Cell::new(false),
            open: Cell::new(false),
            level: Timer::default(),
            music: Cell::new(false),
            clock: RefCell::default(),
            power: RefCell::default(),
            charge: Cell::new(None),
            mains: Cell::new(None),
            plugged: Cell::new(false),
            charger: Timer::default(),
            sampler: RefCell::default(),
            snapshot: RefCell::default(),
            sample: Timer::default(),
            elsewhere: Cell::default(),
            watch: RefCell::default(),
            every: Cell::default(),
            quiet: Timer::default(),
            second: Timer::default(),
            pause: Timer::default(),
        });
        let page = rest.global::<Page>();
        page.set_signs(this.signs.clone().into());
        page.set_events(this.events.clone().into());
        let weak = Rc::downgrade(&this);
        countdown.on_change(move |_| {
            if let Some(this) = weak.upgrade() {
                this.refresh();
            }
        });
        let weak = Rc::downgrade(&this);
        page.on_outdated(move || {
            if let Some(this) = weak.upgrade() {
                this.refresh();
            }
        });
        let weak = Rc::downgrade(&this);
        page.on_level_changed(move |kind, share| {
            if let Some(this) = weak.upgrade() {
                this.show_level(kind, share);
            }
        });
        this
    }

    pub fn apply(self: &Rc<Self>, settings: &Settings) {
        // The other styles have no room for values, so nothing runs for them.
        self.visible.set(settings.style == ShellStyle::Island);
        let choices = if self.visible.get() { settings.island } else { EMPTY };
        self.choices.set(choices);
        self.shows_awake.set(self.visible.get() && settings.awake.on_island);
        self.every.set(settings.system.refresh);
        // Notifications about the work of the tools come in every style.
        let notices = &settings.notices;
        let told = notices.size != Size::Off && (notices.ai_finished || notices.limit_almost_used);
        let watched = choices.work != Work::Nothing || told;
        let shown = if watched && settings.modules.limits {
            limits::services(&settings.limits)
        } else {
            Vec::new()
        };
        let mut services = shown.clone();
        if settings.awake.while_ai_works {
            services.extend(CODERS.into_iter().filter(|coder| !shown.contains(coder)));
        }
        // The limit in the menu bar is asked for only after some work.
        if nimb_shell::HOLDS_READINGS && settings.bar_readings().contains(&bar::Reading::Limits) {
            let service = limits::service(settings.bar.plan);
            services.extend((!services.contains(&service)).then_some(service));
        }
        self.shown.replace(shown);
        if *self.services.borrow() != services {
            let activity = !services.is_empty();
            let activity = activity.then(|| Activity::new(&services, self.outdated()));
            self.activity.replace(activity);
            self.services.replace(services);
        }
        let battery = [choices.left, choices.right].contains(&Side::Battery)
            || (choices.charger && has_battery());
        if battery != self.power.borrow().is_some() {
            self.mains.set(None);
            let outdated = self.outdated();
            let monitor = battery.then(|| PowerMonitor::new(move |_| outdated()));
            self.power.replace(monitor.and_then(|monitor| report("follow the battery", monitor)));
        }
        self.refresh();
    }

    /// Tells whether one of the tools works on a question, whenever that changes.
    pub fn on_work(&self, listener: impl Fn(bool) + 'static) {
        self.on_work.replace(Some(Box::new(listener)));
    }

    /// Calls back with every tool that has answered a question, also one that is not shown here.
    pub fn on_answers(&self, listener: impl Fn(&[Service]) + 'static) {
        self.on_answers.replace(Some(Box::new(listener)));
    }

    /// Calls back with the questions that were answered.
    pub fn on_finished(&self, listener: impl Fn(&[Finished]) + 'static) {
        self.finished.replace(Some(Box::new(listener)));
    }

    /// Calls back whenever a changed level comes into sight.
    pub fn on_level(&self, listener: impl Fn() + 'static) {
        self.level_shown.replace(Some(Box::new(listener)));
    }

    /// There is a new reading.
    pub fn limits_changed(&self) {
        if self.detailed.get() {
            self.show_limits();
        }
    }

    /// The details are about to be seen, or gone.
    pub fn set_detailed(self: &Rc<Self>, detailed: bool) {
        if self.detailed.replace(detailed) == detailed {
            return;
        }
        if detailed {
            self.show_limits();
            // The numbers should be fresh when somebody looks at them.
            self.limits.look();
        }
        self.refresh();
    }

    pub fn set_open(self: &Rc<Self>, open: bool) {
        let before = self.open.replace(open);
        if open {
            self.hide_level();
        }
        if before != open && self.choices.get().hide_idle {
            self.refresh();
        }
    }

    /// The pointer has come to the island or left it.
    pub fn set_near(self: &Rc<Self>, near: bool) {
        if self.near.replace(near) != near && self.choices.get().hide_idle {
            self.refresh();
        }
    }

    /// `None` while the computer may sleep, and otherwise the end if there is one.
    pub fn set_awake(self: &Rc<Self>, awake: Option<Option<SystemTime>>) {
        if self.awake.replace(awake) != awake && self.shows_awake.get() {
            self.refresh();
        }
    }

    pub fn set_messages(self: &Rc<Self>, new: u32) {
        if self.messages.replace(new) != new && self.visible.get() {
            self.refresh();
        }
    }

    /// Whether a level would be seen, and nothing more important is there.
    pub fn has_room_for_level(&self) -> bool {
        let choices = self.choices.get();
        let first = |other: &Happening| choices.order.puts_first(*other, Happening::Levels);
        choices.levels && !self.running.borrow().iter().any(first)
    }

    /// Shows a level that has just been changed, until nobody has touched it for a moment.
    fn show_level(self: &Rc<Self>, kind: LevelKind, share: f32) {
        let Some(rest) = self.rest.upgrade() else { return };
        let page = rest.global::<Page>();
        match kind {
            LevelKind::Volume => page.set_volume(share),
            LevelKind::Brightness => page.set_brightness(share),
            LevelKind::None => return,
        }
        if self.has_room_for_level() && !self.open.get() {
            page.set_level(kind);
            self.later(&self.level, Some(LEVEL), |this| this.hide_level());
            if let Some(listener) = &*self.level_shown.borrow() {
                listener();
            }
        }
    }

    fn hide_level(&self) {
        self.level.stop();
        if let Some(rest) = self.rest.upgrade() {
            rest.global::<Page>().set_level(LevelKind::None);
        }
    }

    /// Asks the interface thread to look again. Runs on any thread.
    fn outdated(&self) -> impl Fn() + Send + Sync + 'static {
        let rest = self.rest.clone();
        move || {
            // Fails only when the event loop has ended.
            let _ = rest.upgrade_in_event_loop(|rest| rest.global::<Page>().invoke_outdated());
        }
    }

    fn refresh(self: &Rc<Self>) {
        let Some(rest) = self.rest.upgrade() else { return };
        let working = self.activity.borrow().as_ref().is_some_and(|now| !now.tasks().is_empty());
        if self.working.replace(working) != working
            && let Some(listener) = &*self.on_work.borrow()
        {
            listener(working);
        }
        let answers = self.activity.borrow().as_ref().map(|activity| {
            let mut answers = activity.take_finished();
            if let Some(listener) =
                self.on_answers.borrow().as_ref().filter(|_| !answers.is_empty())
            {
                listener(&answers.iter().map(|answer| answer.task.service).collect::<Vec<_>>());
            }
            answers.retain(|answer| self.shown.borrow().contains(&answer.task.service));
            answers
        });
        if let (Some(answers), Some(finished)) = (answers, &*self.finished.borrow())
            && !answers.is_empty()
        {
            finished(&answers);
        }
        self.look_at_power();
        self.show_events();
        let until_quiet = self.activity.borrow().as_ref().and_then(Activity::until_quiet);
        self.later(&self.quiet, until_quiet.map(|left| left + LATE), Self::refresh);

        let choices = self.choices.get();
        let idle = self.signs.row_count() == 0;
        // What nobody can see does not have to be measured either.
        let seen = !choices.hide_idle || self.near.get() || self.open.get();
        let shown = if idle && seen { [choices.left, choices.right] } else { [Side::Nothing; 2] };
        let now = SystemTime::now();
        self.follow_clock(shown.contains(&Side::Time), now);
        self.follow_load(shown);
        let page = rest.global::<Page>();
        let values = [self.value(shown[0], now), self.value(shown[1], now)];
        if values != [page.get_left(), page.get_right()] {
            let [left, right] = values;
            page.set_left(left);
            page.set_right(right);
            // While there was nothing to show, the last picture did not look at them, so they
            // alone do not ask for a new one.
            rest.window().request_redraw();
        }
    }

    /// What the tools that the user wants to see are working on.
    fn tasks(&self) -> Vec<Task> {
        let mut tasks = self.activity.borrow().as_ref().map(Activity::tasks).unwrap_or_default();
        tasks.retain(|task| self.shown.borrow().contains(&task.service));
        tasks
    }

    fn look_at_power(self: &Rc<Self>) {
        if self.power.borrow().is_none() {
            return;
        }
        let Ok(status) = battery::status() else { return };
        self.charge.set(status.battery);
        let mains = status.source == PowerSource::Mains;
        let came = self.mains.replace(Some(mains)) == Some(false) && mains;
        if came && self.choices.get().charger && status.battery.is_some() {
            self.plugged.set(true);
            self.later(&self.charger, Some(CHARGER), |this| {
                this.plugged.set(false);
                this.refresh();
            });
        } else if !mains {
            self.plugged.set(false);
        }
    }

    /// What is going on, and again when its clock shows something else.
    fn show_events(self: &Rc<Self>) {
        let now = SystemTime::now();
        let Choices { work, order, .. } = self.choices.get();
        // Each with the moment when its clock shows something else.
        let (mut events, mut looks, mut running) = (Vec::new(), Vec::new(), Vec::new());
        for what in order.iter() {
            let before = events.len();
            for (event, look) in self.events_of(what, now) {
                events.push(event);
                looks.push(look);
            }
            // A state and not news, so the levels do not wait for it.
            if events.len() > before && what != Happening::Awake {
                running.push(what);
            }
        }
        self.running.replace(running);
        if !self.has_room_for_level() {
            self.hide_level();
        }
        let signs = signs(&events, work);
        // Below the island each event has its clock, in the island only the first one.
        let ticks = |slot: &Slot| slot.seconds >= 0 || slot.kind == SlotKind::Awake;
        let next = if self.detailed.get() {
            looks.into_iter().flatten().min()
        } else {
            let first = lead(&events).filter(|_| signs.first().is_some_and(ticks));
            first.and_then(|first| looks[first])
        };
        update(&self.signs, signs);
        // The buttons for the music already say what plays.
        let player = self.rest.upgrade().is_some_and(|rest| rest.global::<Media>().get_strip());
        let mut events = events;
        events.retain(|event| !(player && event.slot.kind == SlotKind::Music));
        update(&self.events, events);
        self.later(&self.second, next, Self::show_events);
    }

    fn events_of(
        self: &Rc<Self>,
        what: Happening,
        now: SystemTime,
    ) -> Vec<(IslandEvent, Option<Duration>)> {
        match what {
            // They have a look of their own, see `show_level`.
            Happening::Levels => Vec::new(),
            Happening::Charger => {
                let charge = self.charge.get().filter(|_| self.plugged.get());
                let charge = charge.and_then(|battery| battery.charge);
                let event = |charge| IslandEvent {
                    slot: Slot { on: true, ..slot(SlotKind::Charger, charge) },
                    ..IslandEvent::default()
                };
                charge.map(|charge| (event(charge), None)).into_iter().collect()
            }
            Happening::Timer => {
                let shown = self.visible.get() && self.countdown.choices().on_island;
                let event = shown.then(|| countdown_event(self.countdown.state(), now)).flatten();
                event.into_iter().collect()
            }
            Happening::Work if self.choices.get().work == Work::Nothing => Vec::new(),
            Happening::Work => {
                let tasks = self.tasks();
                let event = |task| (task_event(task, now), Some(next_look(now, task.started)));
                tasks.iter().take(TASKS).map(event).collect()
            }
            Happening::Messages => {
                let new = Some(self.messages.get()).filter(|new| *new > 0 && self.visible.get());
                let event = |new| IslandEvent {
                    slot: slot(SlotKind::Message, new as f32),
                    ..IslandEvent::default()
                };
                new.map(|new| (event(new), None)).into_iter().collect()
            }
            Happening::Music => self.music_event().map(|event| (event, None)).into_iter().collect(),
            Happening::Awake => {
                let awake = self.awake.get().filter(|_| self.shows_awake.get());
                awake.map(|end| awake_event(end, now)).into_iter().collect()
            }
        }
    }

    fn music_event(self: &Rc<Self>) -> Option<IslandEvent> {
        let panel = self.panel.upgrade().filter(|_| self.choices.get().music)?;
        let media = panel.global::<Media>();
        if media.get_available() && media.get_playing() {
            self.pause.stop();
            self.music.set(true);
        } else if self.music.get() && !self.pause.running() {
            self.later(&self.pause, Some(PAUSE), |this| {
                this.music.set(false);
                this.refresh();
            });
        }
        let event = || IslandEvent {
            slot: slot(SlotKind::Music, -1.0),
            title: media.get_title(),
            note: media.get_artist(),
        };
        self.music.get().then(event)
    }

    fn show_limits(&self) {
        let Some(rest) = self.rest.upgrade() else { return };
        let working: Vec<_> = { self.tasks().iter().map(|task| task.service).collect() };
        let rows = rows(&self.limits.statuses(), &working, SystemTime::now());
        rest.global::<Page>().set_rows(ModelRc::from(&*rows));
    }

    /// Looks once more after a while, or no longer.
    fn later(self: &Rc<Self>, timer: &Timer, after: Option<Duration>, look: fn(&Rc<Self>)) {
        let Some(after) = after else {
            timer.stop();
            return;
        };
        let weak = Rc::downgrade(self);
        timer.start(TimerMode::SingleShot, after, move || {
            if let Some(this) = weak.upgrade() {
                look(&this);
            }
        });
    }

    fn follow_clock(&self, shown: bool, now: SystemTime) {
        let alarm = shown.then(|| Alarm::new(next_minute(now), self.outdated()));
        self.clock.replace(alarm.and_then(|alarm| report("follow the time", alarm)));
    }

    fn follow_load(self: &Rc<Self>, shown: [Side; 2]) {
        let shows = |side| shown.contains(&side);
        let every = if shows(Side::Network) || shows(Side::Processor) {
            Duration::from_secs(self.every.get().max(1).into())
        } else if shows(Side::Memory) {
            MEMORY_EVERY
        } else {
            self.sample.stop();
            self.sampler.take();
            self.snapshot.take();
            self.watch.take();
            return;
        };
        if !self.is_seen() {
            return self.sample.stop();
        }
        if self.sample.running() && self.sample.interval() == every {
            return;
        }
        self.measure();
        let weak = Rc::downgrade(self);
        self.sample.start(TimerMode::Repeated, every, move || {
            let Some(this) = weak.upgrade() else { return };
            if !this.is_seen() {
                return this.sample.stop();
            }
            this.measure();
            if let Some(rest) = this.rest.upgrade() {
                let page = rest.global::<Page>();
                let (now, choices) = (SystemTime::now(), this.choices.get());
                page.set_left(this.value(choices.left, now));
                page.set_right(this.value(choices.right, now));
            }
        });
    }

    /// An event follows when somebody is back, see [`Self::look`].
    fn is_seen(self: &Rc<Self>) -> bool {
        self.watch.borrow_mut().get_or_insert_with(|| {
            let weak = Rc::downgrade(self);
            nimb_shell::watch_quiet(move || {
                let weak = weak.clone();
                // Later, because looking can end this watch.
                Timer::single_shot(Duration::ZERO, move || {
                    if let Some(this) = weak.upgrade() {
                        this.look();
                    }
                });
            })
        });
        let shown = self.rest.upgrade().is_some_and(|rest| {
            let uncovered = rest.global::<Page>().get_seen() || self.elsewhere.get();
            rest.window().is_visible() && uncovered
        });
        shown && !nimb_shell::is_unseen()
    }

    /// The same after a window has covered it or gone. A picture of it can be seen `elsewhere`.
    pub fn look_at(self: &Rc<Self>, elsewhere: bool) {
        self.elsewhere.set(elsewhere);
        self.look();
    }

    /// Goes on with the values if somebody can see them again.
    pub fn look(self: &Rc<Self>) {
        if self.watch.borrow().is_some() && !self.sample.running() {
            self.refresh();
        }
    }

    fn measure(&self) {
        let mut sampler = self.sampler.borrow_mut();
        let sampler = sampler.get_or_insert_with(Sampler::new);
        let choices = self.choices.get();
        let network = [choices.left, choices.right].contains(&Side::Network);
        let snapshot = if network { sampler.sample_brief() } else { sampler.sample_load() };
        self.snapshot.replace(snapshot);
    }

    fn value(&self, side: Side, now: SystemTime) -> Slot {
        let snapshot = self.snapshot.borrow();
        match side {
            Side::Nothing => slot(SlotKind::Nothing, -1.0),
            Side::Time => {
                let minute = minute_of_day(now, local_offset).try_into().unwrap_or(-1);
                Slot { seconds: minute, ..slot(SlotKind::Time, -1.0) }
            }
            Side::Battery => self.charge.get().map_or(slot(SlotKind::Nothing, -1.0), charge_slot),
            Side::Processor => {
                slot(SlotKind::Processor, snapshot.cpu.as_ref().map_or(-1.0, |cpu| cpu.total))
            }
            Side::Memory => {
                let memory = snapshot.memory.filter(|memory| memory.total > 0);
                let used = memory.map(|memory| memory.used as f32 / memory.total as f32);
                slot(SlotKind::Memory, used.unwrap_or(-1.0))
            }
            Side::Network => {
                let rate = snapshot.network;
                let upload = rate.is_some_and(|rate| rate.sent > rate.received);
                let bytes = rate.map_or(-1.0, |rate| rate.sent.max(rate.received) as f32);
                Slot { on: upload, ..slot(SlotKind::Network, bytes) }
            }
        }
    }
}

fn slot(kind: SlotKind, amount: f32) -> Slot {
    Slot { kind, seconds: -1, amount, ..Slot::default() }
}

/// The timer with the moment when it shows something else. A paused one stands still.
fn countdown_event(state: State, now: SystemTime) -> Option<(IslandEvent, Option<Duration>)> {
    if state == State::Idle {
        return None;
    }
    let seconds = state.seconds(now);
    let look = if let State::Counting { since } = state {
        Some(next_look(now, since))
    } else {
        state.next_second(now).map(|next| {
            // Only the minutes are shown while there are hours.
            let hidden = if seconds >= HOUR.as_secs() as i32 { seconds % 60 } else { 0 };
            next + Duration::from_secs(hidden.unsigned_abs().into()) + LATE
        })
    };
    let slot = Slot {
        seconds,
        on: matches!(state, State::Running { .. } | State::Counting { .. }),
        warning: matches!(state, State::Finished { .. }),
        ..slot(SlotKind::Timer, -1.0)
    };
    Some((IslandEvent { slot, ..IslandEvent::default() }, look))
}

/// For how many minutes the computer stays awake, or below 0 without an end.
fn awake_event(end: Option<SystemTime>, now: SystemTime) -> (IslandEvent, Option<Duration>) {
    let left = end.map(|end| end.duration_since(now).unwrap_or_default());
    let minutes = left.map_or(-1.0, |left| left.as_secs_f64().div_euclid(60.0) as f32 + 1.0);
    let look = left.map(|left| {
        let past = Duration::from_nanos((left.as_nanos() % MINUTE.as_nanos()) as u64);
        past + LATE
    });
    let slot = Slot { on: true, ..slot(SlotKind::Awake, minutes) };
    (IslandEvent { slot, ..IslandEvent::default() }, look)
}

fn task_event(task: &Task, now: SystemTime) -> IslandEvent {
    let runs = now.duration_since(task.started).unwrap_or_default().as_secs();
    let slot = Slot {
        service: limits::kind(task.service),
        seconds: runs.try_into().unwrap_or(i32::MAX),
        ..slot(SlotKind::Task, task.output.map_or(-1.0, |output| output as f32))
    };
    IslandEvent { slot, title: (&*task.project).into(), note: Default::default() }
}

fn is_awake(event: &IslandEvent) -> bool {
    event.slot.kind == SlotKind::Awake
}

/// Which one has the island. Keep awake is a state that may last for days: the values stay, with
/// a cup beside them. Only the time that is left goes before something less important.
fn lead(events: &[IslandEvent]) -> Option<usize> {
    let other = events.iter().position(|event| !is_awake(event))?;
    let ends = events[..other].iter().position(|event| event.slot.amount >= 0.0);
    Some(ends.unwrap_or(other))
}

/// The first of what is going on, and the sign of something else beside it.
fn signs(events: &[IslandEvent], work: Work) -> Vec<Slot> {
    let mut signs: Vec<Slot> = Vec::with_capacity(SIGNS);
    let lead = lead(events);
    for (index, event) in events.iter().enumerate() {
        let known =
            |sign: &Slot| (sign.kind, sign.service) == (event.slot.kind, event.slot.service);
        let placed = Some(index) == lead || !is_awake(event);
        if placed && signs.len() < SIGNS && !signs.iter().any(known) {
            signs.push(event.slot.clone());
        }
    }
    for (index, sign) in signs.iter_mut().enumerate() {
        // Not every tool tells its tokens, and without a value nothing has to be drawn again.
        if index > 0 || (work == Work::Tokens && sign.amount >= 0.0) {
            sign.seconds = -1;
        }
    }
    signs
}

/// The next full second, or the next full minute once seconds are no longer shown.
fn next_look(now: SystemTime, started: SystemTime) -> Duration {
    let runs = now.duration_since(started).unwrap_or_default();
    let step = if runs < HOUR { SECOND } else { MINUTE };
    let past = Duration::from_nanos((runs.as_nanos() % step.as_nanos()) as u64);
    step - past + LATE
}

/// Changes only what is different, so the rest is not drawn again.
pub fn update<T: Clone + PartialEq + 'static>(model: &VecModel<T>, rows: Vec<T>) {
    if model.row_count() != rows.len() {
        model.set_vec(rows);
        return;
    }
    for (index, row) in rows.into_iter().enumerate() {
        if model.row_data(index).as_ref() != Some(&row) {
            model.set_row_data(index, row);
        }
    }
}

fn charge_slot(battery: battery::Battery) -> Slot {
    let Some(charge) = battery.charge else { return slot(SlotKind::Nothing, -1.0) };
    Slot {
        on: battery.state == ChargeState::Charging,
        warning: battery.state == ChargeState::Discharging && charge <= LOW_BATTERY,
        ..slot(SlotKind::Battery, charge)
    }
}

/// The limits below the island: of the services that work, or of all when none does.
fn rows(statuses: &[Status], working: &[Service], now: SystemTime) -> Vec<IslandRow> {
    let of = |wanted: &dyn Fn(Service) -> bool| -> Vec<IslandRow> {
        let known = statuses.iter().filter(|status| wanted(status.service));
        known
            .filter_map(|status| Some((limits::kind(status.service), limits::recent(status, now)?)))
            .flat_map(|(kind, reading)| {
                let current = reading.windows.iter();
                let current = current.filter(|window| window.is_current(reading.read_at, now));
                current.enumerate().map(move |(index, window)| IslandRow {
                    kind,
                    first: index == 0,
                    window: limits::row(window, reading.read_at, now),
                })
            })
            .collect()
    };
    let rows = of(&|service| working.contains(&service));
    if rows.is_empty() { of(&|_| true) } else { rows }
}

/// Time zones differ by whole minutes, so this is a full minute everywhere.
fn next_minute(now: SystemTime) -> SystemTime {
    let since = now.duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default();
    SystemTime::UNIX_EPOCH + MINUTE * u32::try_from(since.as_secs() / 60 + 1).unwrap_or(u32::MAX)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use nimb_limits::{Reading, Source, Window};

    use super::*;
    use crate::countdown::Part;

    fn now() -> SystemTime {
        SystemTime::UNIX_EPOCH + 30_000_000 * MINUTE + Duration::from_secs(20)
    }

    fn status(service: Service, used: &[f64], age: Duration) -> Status {
        let window = |used: &f64| Window {
            length: Some(300 * MINUTE),
            resets_at: Some(now() + 200 * MINUTE),
            ..Window::new(*used)
        };
        let windows = used.iter().map(window).collect();
        let reading = Reading { plan: None, windows, read_at: now() - age, source: Source::Tool };
        Status { service, reading: Some(reading), problem: None, busy: false }
    }

    fn event(service: Service, runs: Duration, output: Option<u64>) -> IslandEvent {
        let task = Task { service, project: "Garden".into(), started: now() - runs, output };
        task_event(&task, now())
    }

    #[test]
    fn the_first_question_has_its_value_on_the_right() {
        let events = [
            event(Service::Claude, 27 * MINUTE + 13 * SECOND, Some(12_300)),
            event(Service::Claude, MINUTE, Some(400)),
            event(Service::ChatGpt, MINUTE, Some(70)),
            IslandEvent { slot: slot(SlotKind::Music, -1.0), ..IslandEvent::default() },
        ];
        let signs_of = |work| -> Vec<_> {
            let signs = signs(&events, work);
            signs.iter().map(|sign| (sign.service, sign.seconds, sign.amount)).collect()
        };
        let second = (limits::kind(Service::ChatGpt), -1, 70.0);
        let first = |seconds| (limits::kind(Service::Claude), seconds, 12_300.0);
        assert_eq!(signs_of(Work::Time), [first(27 * 60 + 13), second]);
        assert_eq!(signs_of(Work::Tokens), [first(-1), second]);
        assert_eq!(signs(&[], Work::Time), []);
        // Antigravity tells no tokens, so its time is shown instead.
        let silent = signs(&[event(Service::Gemini, MINUTE, None)], Work::Tokens);
        assert_eq!(silent[0].seconds, 60);
    }

    #[test]
    fn a_countdown_comes_first_and_stands_still_while_paused() {
        let left = |seconds: u64| now() + Duration::from_secs(seconds);
        let look = |state| countdown_event(state, now() + Duration::from_millis(300));
        let after = |seconds| {
            look(State::Running { end: left(seconds), part: Part::Timer }).and_then(|(_, at)| at)
        };
        assert_eq!(after(90), Some(Duration::from_millis(700) + LATE));
        // One hour, one minute and five seconds: the minute goes after six seconds.
        assert_eq!(after(3665), Some(Duration::from_millis(5700) + LATE));
        assert_eq!(after(3600), Some(Duration::from_millis(700) + LATE));
        assert_eq!(look(State::Idle), None);
        let (paused, at) =
            look(State::Paused { left: 90 * SECOND, part: Part::Focus(1) }).unwrap_or_default();
        assert_eq!((paused.slot.seconds, paused.slot.on, at), (90, false, None));
        let over = State::Finished { part: Part::Timer, end: now(), at: now() };
        let (over, at) = look(over).unwrap_or_default();
        assert_eq!((over.slot.seconds, over.slot.warning, at), (0, true, None));
        // A stopwatch goes up. After an hour only its minutes are shown.
        let (watch, at) = look(State::Counting { since: now() - 90 * SECOND }).unwrap_or_default();
        assert_eq!((watch.slot.seconds, watch.slot.on), (90, true));
        assert_eq!(at, Some(Duration::from_millis(700) + LATE));
        let (_, at) =
            look(State::Counting { since: now() - HOUR - 5 * SECOND }).unwrap_or_default();
        assert_eq!(at, Some(Duration::from_millis(54_700) + LATE));
        let (watch, at) = look(State::Stopped { passed: 90 * SECOND }).unwrap_or_default();
        assert_eq!((watch.slot.seconds, watch.slot.on, at), (90, false, None));
        let events = [paused, event(Service::Claude, MINUTE, None)];
        let kinds: Vec<_> = signs(&events, Work::Time).iter().map(|sign| sign.kind).collect();
        assert_eq!(kinds, [SlotKind::Timer, SlotKind::Task]);
    }

    #[test]
    fn the_time_to_stay_awake_is_shown_in_minutes() {
        let look = |seconds: u64| {
            let end = now() + Duration::from_millis(seconds * 1000 + 300);
            let (event, at) = awake_event(Some(end), now());
            assert_eq!(event.slot.seconds, -1, "seconds would be drawn again and again");
            (event.slot.amount, at.unwrap())
        };
        assert_eq!(look(3600), (61.0, Duration::from_millis(300) + LATE));
        assert_eq!(look(3599), (60.0, Duration::from_millis(59_300) + LATE));
        assert_eq!(look(20), (1.0, Duration::from_millis(20_300) + LATE));
        let (event, at) = awake_event(None, now());
        assert_eq!((event.slot.kind, event.slot.amount, at), (SlotKind::Awake, -1.0, None));
    }

    #[test]
    fn keeping_awake_leaves_the_values_where_they_are() {
        let awake = |minutes: Option<u32>| {
            awake_event(minutes.map(|minutes| now() + minutes * MINUTE), now()).0
        };
        let task = || event(Service::Claude, MINUTE, None);
        let kinds = |events: &[IslandEvent]| -> Vec<_> {
            assert_eq!(lead(events).is_some(), !signs(events, Work::Time).is_empty());
            signs(events, Work::Time).iter().map(|sign| sign.kind).collect()
        };
        assert_eq!(kinds(&[awake(None)]), [], "the time and the battery stay");
        assert_eq!(kinds(&[awake(Some(60))]), []);
        assert_eq!(kinds(&[awake(None), task()]), [SlotKind::Task]);
        assert_eq!(lead(&[awake(None), task()]), Some(1), "the clock of the task goes on");
        assert_eq!(kinds(&[task(), awake(Some(60))]), [SlotKind::Task]);
        // Somebody has moved it up, and there is a time to tell.
        assert_eq!(kinds(&[awake(Some(60)), task()]), [SlotKind::Awake, SlotKind::Task]);
    }

    #[test]
    fn a_clock_is_looked_at_when_it_changes() {
        let after = |runs| next_look(now() + Duration::from_millis(300), now() - runs);
        assert_eq!(after(MINUTE), Duration::from_millis(700) + LATE);
        assert_eq!(after(HOUR + 20 * SECOND), Duration::from_millis(39_700) + LATE);
        assert_eq!(next_look(now(), now() + MINUTE), SECOND + LATE, "the clock was set back");
    }

    #[test]
    fn the_rows_belong_to_those_who_work() {
        let statuses = [
            status(Service::Claude, &[38.0, 71.0], MINUTE),
            status(Service::ChatGpt, &[5.0], MINUTE),
        ];
        let firsts = |working: &[Service]| -> Vec<_> {
            rows(&statuses, working, now()).iter().map(|row| row.first).collect()
        };
        assert_eq!(firsts(&[Service::Claude]), [true, false]);
        assert_eq!(firsts(&[]), [true, false, true]);
        let old = [status(Service::Claude, &[40.0], 90 * MINUTE)];
        assert_eq!(rows(&old, &[Service::Claude], now()), []);
    }

    #[test]
    fn a_low_battery_warns_only_without_power() {
        let battery = |charge, state| {
            charge_slot(battery::Battery { charge: Some(charge), state, time_remaining: None })
        };
        assert!(battery(0.15, ChargeState::Discharging).warning);
        assert!(!battery(0.15, ChargeState::Charging).warning);
        assert!(battery(0.15, ChargeState::Charging).on);
        assert!(!battery(0.8, ChargeState::Discharging).warning);
    }

    #[test]
    fn the_clock_rings_at_full_minutes() {
        let next = next_minute(now());
        assert_eq!(next.duration_since(now()).unwrap(), Duration::from_secs(40));
        assert_eq!(next_minute(next).duration_since(next).unwrap(), MINUTE);
    }
}
