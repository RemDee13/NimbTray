//! The readings beside the icon in the menu bar: who looks, when, and what is shown.
//!
//! One timer serves all of them. It waits for the next measurement or for the next minute of a
//! clock, whatever comes first, and only what is switched on is measured. The battery, the timer,
//! the limits and "Keep awake" come with their events. While the display is asleep or locked,
//! nothing runs at all.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::{Duration, Instant, SystemTime},
};

use nimb_controls::battery::{self, Battery, ChargeState, PowerMonitor};
use nimb_core::{
    bar::{Bar as Rules, Charge, Clock, Lasting, Reading, Value, Words},
    look::Look,
    settings::{Settings, System},
};
use nimb_limits::{Service, Status};
use nimb_shell::{BarItem, BarPress, QuietWatch};
use nimb_system::{DiskUse, Disks, Group, MemoryPressure, NetworkRate, Sampler, Snapshot};
use nimb_ui::{BarReading, BarWords, PageKind, Panel};
use slint::{ComponentHandle, Timer, TimerMode};

use crate::{
    awake::Awake,
    countdown::{Countdown, State},
    disks::is_short,
    limits::{self, AFTER_WORK, Limits},
    modules::report,
    readings::{DISK_GIGABYTE, degrees, room},
    tray,
};

/// Loads and rates need two samples, so the second one comes soon after the first.
const SECOND_LOOK: Duration = Duration::from_millis(400);
/// A timer may ring a little too early, and must not look twice then.
const EARLY: Duration = Duration::from_millis(20);
/// Makes sure that the moment has passed when a clock shows something else.
const LATE: Duration = Duration::from_millis(50);
const SECOND: Duration = Duration::from_secs(1);
/// A processor is hot for a moment whenever a program starts.
const HOT_FOR: Duration = Duration::from_secs(10);

/// What the user has chosen, here and on the pages about the same things.
#[derive(Debug, Clone, Default, PartialEq)]
struct Choices {
    bar: Rules,
    system: System,
    /// Disks in the network are asked too.
    network_disks: bool,
    /// Percent that are left of a limit.
    warn_below: u32,
    show_used: bool,
    /// From left to right.
    wanted: Vec<Reading>,
}

/// The last numbers that were measured. They stay while a rate is not known yet.
#[derive(Debug, Default)]
struct Seen {
    load: Option<f32>,
    memory: Option<f32>,
    short: bool,
    disk: Option<DiskUse>,
    rates: Option<NetworkRate>,
    heat: Option<f32>,
    busy: bool,
    hot: bool,
    busy_since: Lasting,
    hot_since: Lasting,
}

impl Seen {
    /// `now` is the time of any clock that only goes forward.
    fn take(&mut self, snapshot: &Snapshot, choices: &Choices, now: Duration) {
        if let Some(cpu) = &snapshot.cpu {
            self.load = Some(cpu.total);
            let needed = Duration::from_secs(choices.bar.busy_for.into());
            let holds = cpu.total * 100.0 > choices.bar.busy as f32;
            self.busy = self.busy_since.step(holds, now, needed);
        }
        if let Some(memory) = snapshot.memory.filter(|memory| memory.total > 0) {
            self.memory = Some(memory.used as f32 / memory.total as f32);
            self.short = memory.pressure == Some(MemoryPressure::Critical);
        }
        if let Some(heat) = snapshot.temperatures.cpu {
            self.heat = Some(heat);
            let holds = heat > choices.system.hot_celsius();
            self.hot = self.hot_since.step(holds, now, HOT_FOR);
        }
        self.disk = snapshot.disk.or(self.disk);
        self.rates = snapshot.network.or(self.rates);
    }

    /// Nobody has looked for a while, so nothing is known to have lasted.
    fn pause(&mut self) {
        (self.busy_since, self.hot_since) = Default::default();
    }

    fn value(&self, reading: Reading, choices: &Choices) -> Option<Value> {
        Some(match reading {
            Reading::Processor => Value::Processor { share: self.load, busy: self.busy },
            Reading::Memory => Value::Memory { share: self.memory, short: self.short },
            Reading::Temperature => {
                let degrees = self.heat.map(|heat| degrees(heat, choices.system.fahrenheit) as f32);
                Value::Temperature { degrees, hot: self.hot }
            }
            Reading::Network => {
                Value::Network { rates: self.rates.map(|rates| (rates.received, rates.sent)) }
            }
            Reading::Disk => {
                let disk = self.disk?;
                Value::Disk {
                    free: room(disk).into(),
                    total: disk.total as f64 / DISK_GIGABYTE,
                    text: choices.bar.disk,
                    low: is_short(disk, choices.bar.disk_name.is_empty(), choices.system.low_disk),
                }
            }
            _ => return None,
        })
    }
}

fn group(reading: Reading) -> Option<Group> {
    match reading {
        Reading::Processor => Some(Group::Cpu),
        Reading::Memory => Some(Group::Memory),
        Reading::Temperature => Some(Group::CpuTemperature),
        Reading::Network => Some(Group::Network),
        Reading::Disk => Some(Group::Disk),
        Reading::Battery | Reading::Limits | Reading::Timer | Reading::Awake => None,
    }
}

fn battery_value(battery: Battery, choices: &Choices) -> Value {
    Value::Battery {
        share: battery.charge,
        charge: match battery.state {
            ChargeState::Charging => Charge::Charging,
            ChargeState::Discharging => Charge::Discharging,
            ChargeState::Full | ChargeState::Paused => Charge::Resting,
        },
        left: battery.time_remaining,
        text: choices.bar.battery,
        low: choices.bar.battery_low,
    }
}

/// The limit that will stop the user first, and when it starts over. An old reading still counts
/// until then: without work of the tool, nothing changes.
fn limit_value(status: Option<&Status>, choices: &Choices, now: SystemTime) -> (Value, Next) {
    let reading = status.and_then(|status| status.reading.as_ref());
    let tightest = reading.and_then(|reading| limits::tightest(reading, now));
    let used = tightest.map(|window| (window.used_percent / 100.0) as f32);
    let almost = 100_u32.saturating_sub(choices.warn_below);
    let value = Value::Limits {
        plan: choices.bar.plan,
        share: used.map(|used| if choices.show_used { used } else { 1.0 - used }),
        short: tightest.is_some_and(|window| window.used_percent >= almost.into()),
    };
    let resets = reading.into_iter().flat_map(|reading| &reading.windows);
    let next = resets.filter_map(|window| window.resets_at).filter(|at| *at > now).min();
    (value, next.and_then(|at| at.duration_since(now).ok()).map(|left| left + SECOND))
}

/// Until it shows something else by itself.
type Next = Option<Duration>;

/// Only while there is something to see: a timer or a stopwatch that runs or waits, or one that
/// has just ended.
fn timer_value(state: State, now: SystemTime) -> Option<(Value, Next)> {
    let up = matches!(state, State::Counting { .. } | State::Stopped { .. });
    let seconds = state.seconds(now).try_into().unwrap_or(0);
    let clock = Clock { seconds, up };
    if state == State::Idle {
        return None;
    }
    let over = matches!(state, State::Finished { .. });
    let next = state.next_second(now).map(|next| next + after(clock));
    Some((Value::Timer { clock, over }, next))
}

/// Only while the computer is kept awake.
fn awake_value(end: Option<SystemTime>, now: SystemTime) -> (Value, Next) {
    let left = end.map(|end| end.duration_since(now).unwrap_or_default());
    let whole = |left: Duration| left.as_secs() + u64::from(left.subsec_nanos() > 0);
    let clock = left.map(|left| Clock::down(whole(left)));
    let next = left.zip(clock).filter(|(left, _)| !left.is_zero()).map(|(left, clock)| {
        let part = Duration::from_nanos(left.subsec_nanos().into());
        (if part.is_zero() { SECOND } else { part }) + after(clock)
    });
    (Value::Awake { left: clock }, next)
}

/// What comes after the next full second until the text is another one.
fn after(clock: Clock) -> Duration {
    Duration::from_secs(clock.changes_in().saturating_sub(1)) + LATE
}

/// The page of the panel with more about a reading.
pub fn page(reading: Reading) -> PageKind {
    match reading {
        Reading::Processor
        | Reading::Memory
        | Reading::Temperature
        | Reading::Network
        | Reading::Disk => PageKind::System,
        Reading::Limits => PageKind::Limits,
        Reading::Timer => PageKind::Timer,
        Reading::Battery | Reading::Awake => PageKind::Home,
    }
}

pub fn kind(reading: Reading) -> BarReading {
    match reading {
        Reading::Processor => BarReading::Processor,
        Reading::Memory => BarReading::Memory,
        Reading::Temperature => BarReading::Temperature,
        Reading::Battery => BarReading::Battery,
        Reading::Network => BarReading::Network,
        Reading::Disk => BarReading::Disk,
        Reading::Limits => BarReading::Limits,
        Reading::Timer => BarReading::Timer,
        Reading::Awake => BarReading::Awake,
    }
}

fn words(page: &BarWords<'_>) -> Words {
    let name = |reading| page.invoke_name(kind(reading)).into();
    Words {
        point: page.get_point().chars().next().unwrap_or('.'),
        kilobytes: page.get_kilobytes().into(),
        megabytes: page.get_megabytes().into(),
        gigabytes: page.get_gigabytes().into(),
        terabytes: page.get_terabytes().into(),
        minutes: page.get_minutes().into(),
        seconds: page.get_seconds().into(),
        processor: name(Reading::Processor),
        memory: name(Reading::Memory),
        temperature: name(Reading::Temperature),
        battery: name(Reading::Battery),
        network: name(Reading::Network),
        disk: name(Reading::Disk),
        timer: name(Reading::Timer),
        awake: name(Reading::Awake),
    }
}

pub struct Bar {
    panel: slint::Weak<Panel>,
    limits: Rc<Limits>,
    countdown: Rc<Countdown>,
    awake: Rc<Awake>,
    choices: RefCell<Choices>,
    words: RefCell<Option<Words>>,
    signs: RefCell<Vec<(Reading, String)>>,
    item: RefCell<Option<BarItem>>,
    /// The new version that the icon tells of, and the colours of its dot.
    news: RefCell<(String, Look)>,
    sampler: RefCell<Option<Sampler>>,
    /// Only while the bar shows another disk than that of the system.
    disks: RefCell<Option<Disks>>,
    seen: RefCell<Seen>,
    /// The beginning of the clock for what has to last.
    start: Instant,
    /// When something is measured the next time.
    due: Cell<Option<Instant>>,
    /// The last sample had no rates, and another one comes soon.
    hurries: Cell<bool>,
    power: RefCell<Option<PowerMonitor>>,
    charge: Cell<Option<Battery>>,
    /// The end of the limit that was asked for last because it had started over.
    asked: Cell<Option<SystemTime>>,
    quiet: RefCell<Option<QuietWatch>>,
    next: Timer,
}

impl Bar {
    pub fn new(
        panel: &Panel,
        limits: Rc<Limits>,
        countdown: Rc<Countdown>,
        awake: Rc<Awake>,
    ) -> Rc<Self> {
        let this = Rc::new(Self {
            panel: panel.as_weak(),
            limits,
            countdown: countdown.clone(),
            awake: awake.clone(),
            choices: RefCell::default(),
            words: RefCell::default(),
            signs: RefCell::default(),
            item: RefCell::default(),
            news: RefCell::default(),
            sampler: RefCell::default(),
            disks: RefCell::default(),
            seen: RefCell::default(),
            start: Instant::now(),
            due: Cell::default(),
            hurries: Cell::default(),
            power: RefCell::default(),
            charge: Cell::default(),
            asked: Cell::default(),
            quiet: RefCell::default(),
            next: Timer::default(),
        });
        let weak = Rc::downgrade(&this);
        let look = move || {
            if let Some(this) = weak.upgrade() {
                this.look();
            }
        };
        countdown.on_change({
            let look = look.clone();
            move |_| look()
        });
        awake.on_change(move |_| look());
        let weak = Rc::downgrade(&this);
        panel.global::<BarWords>().on_outdated(move || {
            if let Some(this) = weak.upgrade() {
                this.look_at_power();
                this.look();
            }
        });
        this
    }

    /// Our place in the menu bar comes or goes.
    pub fn set_icon(self: &Rc<Self>, shown: bool, on_press: impl Fn(BarPress) + 'static) {
        if !shown {
            self.item.take();
        } else if self.item.borrow().is_none() {
            let (version, look) = self.news.borrow().clone();
            let icons = tray::icons(&look, !version.is_empty());
            self.item.replace(BarItem::new(icons, on_press));
            self.look();
        }
    }

    /// The icon gets a dot while there is a new version. It is empty without one.
    pub fn set_news(&self, version: &str, look: &Look) {
        let news = (version.to_owned(), *look);
        if self.news.replace(news.clone()) == news {
            return;
        }
        let Some(panel) = self.panel.upgrade() else { return };
        if let Some(item) = &*self.item.borrow() {
            let words = match version {
                "" => String::new(),
                _ => panel.global::<BarWords>().invoke_news(version.into()).into(),
            };
            item.set_icons(tray::icons(look, !version.is_empty()), &words);
        }
    }

    pub fn hide(&self) {
        self.next.stop();
        self.item.take();
    }

    pub fn apply(self: &Rc<Self>, settings: &Settings) {
        let Some(panel) = self.panel.upgrade().filter(|_| nimb_shell::HOLDS_READINGS) else {
            return;
        };
        let choices = Choices {
            wanted: settings.bar_readings(),
            bar: settings.bar.clone(),
            system: settings.system,
            network_disks: settings.disks.network,
            warn_below: settings.limits.warn_below,
            show_used: settings.limits.show_used,
        };
        let wants = |reading| choices.wanted.contains(&reading);
        // The language may have changed as well.
        let page = panel.global::<BarWords>();
        self.words.replace(Some(words(&page)));
        let sign = |reading: &Reading| (*reading, page.invoke_sign(kind(*reading)).into());
        self.signs.replace(choices.wanted.iter().map(sign).collect());

        if wants(Reading::Battery) != self.power.borrow().is_some() {
            let panel = self.panel.clone();
            let outdated = move |_| {
                // Fails only when the event loop has ended.
                let _ = panel.upgrade_in_event_loop(|panel| {
                    panel.global::<BarWords>().invoke_outdated();
                });
            };
            let monitor = wants(Reading::Battery).then(|| PowerMonitor::new(outdated));
            self.power.replace(monitor.and_then(|monitor| report("follow the battery", monitor)));
            self.look_at_power();
        }
        if choices.wanted.is_empty() {
            self.quiet.take();
        } else if self.quiet.borrow().is_none() {
            let weak = Rc::downgrade(self);
            self.quiet.replace(Some(nimb_shell::watch_quiet(move || {
                if let Some(this) = weak.upgrade() {
                    this.look();
                }
            })));
        }
        let plan = wants(Reading::Limits).then_some(choices.bar.plan);
        let before = self.choices.replace(choices);
        let measured = |choices: &Choices| {
            let groups: Vec<_> =
                choices.wanted.iter().filter_map(|reading| group(*reading)).collect();
            (choices.bar.refresh, groups, choices.bar.disk_name.clone(), choices.network_disks)
        };
        if measured(&before) != measured(&self.choices.borrow()) {
            self.due.set(None);
        }
        if let Some(plan) = plan
            && (before.bar.plan != plan || !before.wanted.contains(&Reading::Limits))
        {
            self.limits.ask_after_work(&[limits::service(plan)]);
        }
        self.look();
    }

    /// These tools have done something, so their numbers are different now.
    pub fn answered(&self, services: &[Service]) {
        let service = self.service();
        if let Some(service) = service.filter(|service| services.contains(service)) {
            self.limits.ask_after_work(&[service]);
        }
    }

    /// Whose limit stands in the bar.
    fn service(&self) -> Option<Service> {
        let choices = self.choices.borrow();
        let shown = choices.wanted.contains(&Reading::Limits);
        shown.then(|| limits::service(choices.bar.plan))
    }

    fn look_at_power(&self) {
        let status = self.power.borrow().is_some().then(battery::status);
        self.charge.set(status.and_then(Result::ok).and_then(|status| status.battery));
    }

    /// Measures what is due, shows what is new, and waits until something changes again.
    pub fn look(self: &Rc<Self>) {
        let choices = self.choices.borrow();
        if choices.wanted.is_empty() || self.item.borrow().is_none() {
            self.next.stop();
            self.sampler.take();
            self.disks.take();
            self.seen.take();
            self.due.set(None);
            if let Some(item) = &*self.item.borrow() {
                item.show(Vec::new());
            }
            return;
        }
        if nimb_shell::is_unseen() {
            // An event follows when somebody is back.
            self.next.stop();
            self.seen.borrow_mut().pause();
            return;
        }
        let measured = self.measure(&choices);
        let mut next = measured;
        let mut wait = |after: Next| {
            next = [next, after].into_iter().flatten().min();
        };
        let now = SystemTime::now();
        let mut values = Vec::with_capacity(choices.wanted.len());
        for reading in &choices.wanted {
            let (value, after) = match reading {
                Reading::Battery => {
                    (self.charge.get().map(|battery| battery_value(battery, &choices)), None)
                }
                Reading::Limits => {
                    let (value, after) = self.limit(&choices, now);
                    (Some(value), after)
                }
                Reading::Timer => {
                    let (value, after) = timer_value(self.countdown.state(), now).unzip();
                    (value, after.flatten())
                }
                Reading::Awake if self.awake.is_on() => {
                    let (value, after) = awake_value(self.awake.end(), now);
                    (Some(value), after)
                }
                Reading::Awake => (None, None),
                measured => (self.seen.borrow().value(*measured, &choices), None),
            };
            wait(after);
            values.extend(value);
        }
        self.show(&values, &choices);
        let Some(next) = next else {
            self.next.stop();
            return;
        };
        let weak = Rc::downgrade(self);
        self.next.start(TimerMode::SingleShot, next, move || {
            if let Some(this) = weak.upgrade() {
                this.look();
            }
        });
    }

    /// Takes a sample if it is time for one, and tells when the next one is due.
    fn measure(&self, choices: &Choices) -> Next {
        let groups: Vec<_> = choices.wanted.iter().filter_map(|reading| group(*reading)).collect();
        if groups.is_empty() {
            self.sampler.take();
            self.disks.take();
            self.due.set(None);
            return None;
        }
        let now = Instant::now();
        if let Some(due) = self.due.get().filter(|due| *due > now + EARLY) {
            return Some(due - now);
        }
        let snapshot = {
            let mut sampler = self.sampler.borrow_mut();
            sampler.get_or_insert_with(Sampler::new).sample_only(&groups)
        };
        self.seen.borrow_mut().take(&snapshot, choices, self.start.elapsed());
        if !choices.bar.disk_name.is_empty() && groups.contains(&Group::Disk) {
            // One that was pulled out leaves the bar until it is back.
            self.seen.borrow_mut().disk = self.named_disk(choices);
        } else {
            self.disks.take();
        }
        let misses = |group, known: bool| groups.contains(&group) && !known;
        let misses = misses(Group::Cpu, snapshot.cpu.is_some())
            || misses(Group::Network, snapshot.network.is_some());
        // Once, because some computers never tell.
        let hurries = misses && !self.hurries.get();
        self.hurries.set(hurries);
        let every = Duration::from_secs(choices.bar.refresh.max(1).into());
        let next = if hurries { SECOND_LOOK } else { every };
        self.due.set(Some(now + next));
        Some(next)
    }

    fn named_disk(&self, choices: &Choices) -> Option<DiskUse> {
        let mut disks = self.disks.borrow_mut();
        let list = disks.get_or_insert_default().list(choices.network_disks);
        list.into_iter().find(|disk| disk.name == choices.bar.disk_name)?.room
    }

    fn limit(&self, choices: &Choices, now: SystemTime) -> (Value, Next) {
        let service = limits::service(choices.bar.plan);
        let statuses = self.limits.statuses();
        let status = statuses.iter().find(|status| status.service == service);
        // One of its limits has started over since, so the number is another one now.
        let reading = status.and_then(|status| status.reading.as_ref());
        let over = reading.and_then(|reading| {
            let ends = reading.windows.iter().filter_map(|window| window.resets_at);
            ends.filter(|at| *at > reading.read_at && *at <= now).max()
        });
        let (value, mut next) = limit_value(status, choices, now);
        if let Some(reading) = reading.filter(|_| over.is_some() && self.asked.get() != over) {
            // Not right after the last answer, like everything that asks by itself.
            let age = now.duration_since(reading.read_at).unwrap_or_default();
            if age >= AFTER_WORK {
                self.asked.set(over);
                self.limits.ask_after_work(&[service]);
            } else {
                next = next.into_iter().chain([AFTER_WORK - age + SECOND]).min();
            }
        }
        (value, next)
    }

    fn show(&self, values: &[Value], choices: &Choices) {
        let (words, signs) = (self.words.borrow(), self.signs.borrow());
        let Some(words) = &*words else { return };
        let part = |value: &Value| {
            let reading = value.reading();
            let sign = signs.iter().find(|(other, _)| *other == reading);
            let sign = sign.map_or("", |(_, sign)| sign);
            value.face(words).part(reading, choices.bar.look, sign)
        };
        if let Some(item) = &*self.item.borrow() {
            item.show(values.iter().map(part).collect());
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use nimb_core::bar::BatteryText;
    use nimb_limits::{Reading as Answer, Source, Window};
    use nimb_system::{CpuUse, MemoryUse, Temperatures};

    use super::*;
    use crate::countdown::Part;

    const MINUTE: Duration = Duration::from_secs(60);
    const HOUR: Duration = Duration::from_secs(3600);

    fn now() -> SystemTime {
        SystemTime::UNIX_EPOCH + 500_000 * HOUR
    }

    fn choices() -> Choices {
        Choices { warn_below: 20, system: Settings::default().system, ..Choices::default() }
    }

    fn load(total: f32) -> Snapshot {
        Snapshot { cpu: Some(CpuUse { total, cores: Vec::new() }), ..Snapshot::default() }
    }

    #[test]
    fn a_short_load_is_no_reason_to_look() {
        let (choices, mut seen) = (choices(), Seen::default());
        let mut busy = |total, second| {
            seen.take(&load(total), &choices, Duration::from_secs(second));
            seen.value(Reading::Processor, &choices).unwrap()
        };
        assert_eq!(busy(0.95, 0), Value::Processor { share: Some(0.95), busy: false });
        assert_eq!(busy(0.95, 8), Value::Processor { share: Some(0.95), busy: false });
        assert_eq!(busy(0.95, 10), Value::Processor { share: Some(0.95), busy: true });
        assert_eq!(busy(0.40, 12), Value::Processor { share: Some(0.40), busy: false });
        assert_eq!(busy(0.95, 14), Value::Processor { share: Some(0.95), busy: false });
        seen.pause();
        seen.take(&load(0.95), &choices, Duration::from_secs(900));
        assert!(!seen.busy, "nobody knows what was in between");
    }

    #[test]
    fn the_last_rate_stays_until_there_is_a_new_one() {
        let (choices, mut seen) = (choices(), Seen::default());
        let network = |seen: &Seen| seen.value(Reading::Network, &choices).unwrap();
        assert_eq!(network(&seen), Value::Network { rates: None });
        let rates = Some(NetworkRate { received: 5.0, sent: 3.0 });
        seen.take(&Snapshot { network: rates, ..load(0.3) }, &choices, Duration::ZERO);
        seen.take(&Snapshot::default(), &choices, HOUR);
        assert_eq!(network(&seen), Value::Network { rates: Some((5.0, 3.0)) });
        assert_eq!(seen.load, Some(0.3));
    }

    #[test]
    fn the_other_limits_are_those_of_the_system_page() {
        let (mut choices, mut seen) = (choices(), Seen::default());
        choices.system.set_fahrenheit(true);
        choices.system.hot = 203;
        choices.system.low_disk = 50;
        assert_eq!(seen.value(Reading::Disk, &choices), None, "nothing is known yet");
        let snapshot = |pressure| Snapshot {
            memory: Some(MemoryUse { used: 6, total: 8, pressure: Some(pressure) }),
            disk: Some(DiskUse { used: 460_000_000_000, total: 500_000_000_000 }),
            temperatures: Temperatures { cpu: Some(96.0), gpu: None },
            ..Snapshot::default()
        };
        seen.take(&snapshot(MemoryPressure::Warning), &choices, Duration::ZERO);
        let memory = |short| Some(Value::Memory { share: Some(0.75), short });
        assert_eq!(seen.value(Reading::Memory, &choices), memory(false));
        assert!(matches!(
            seen.value(Reading::Disk, &choices),
            Some(Value::Disk { low: true, free, .. }) if (39.0..41.0).contains(&free) || cfg!(windows)
        ));
        seen.take(&snapshot(MemoryPressure::Critical), &choices, HOT_FOR);
        assert_eq!(seen.value(Reading::Memory, &choices), memory(true));
        let heat = Value::Temperature { degrees: Some(205.0), hot: true };
        assert_eq!(seen.value(Reading::Temperature, &choices), Some(heat));
    }

    #[test]
    fn the_battery_tells_what_the_system_knows() {
        let value = |state, minutes: Option<u32>| {
            let time_remaining = minutes.map(|minutes| minutes * MINUTE);
            battery_value(Battery { charge: Some(0.61), state, time_remaining }, &choices())
        };
        let expected = |charge, left: Option<u32>| Value::Battery {
            share: Some(0.61),
            charge,
            left: left.map(|minutes| minutes * MINUTE),
            text: BatteryText::Left,
            low: choices().bar.battery_low,
        };
        let left = value(ChargeState::Discharging, Some(222));
        assert_eq!(left, expected(Charge::Discharging, Some(222)));
        assert_eq!(value(ChargeState::Paused, None), expected(Charge::Resting, None));
        assert_eq!(value(ChargeState::Full, None), expected(Charge::Resting, None));
    }

    #[test]
    fn a_limit_counts_until_it_starts_over() {
        let window = |used, hours: u32| Window {
            length: Some(5 * HOUR),
            resets_at: Some(now() + hours * HOUR),
            ..Window::new(used)
        };
        let answer = Answer {
            plan: None,
            windows: vec![window(30.0, 90), window(85.0, 2)],
            read_at: now() - 3 * HOUR,
            source: Source::Tool,
        };
        let status =
            Status { service: Service::Claude, reading: Some(answer), problem: None, busy: false };
        let limit = |choices: &Choices, at| match limit_value(Some(&status), choices, at) {
            (Value::Limits { share, short, .. }, next) => {
                ((share.unwrap() * 100.0).round(), short, next)
            }
            other => panic!("{other:?}"),
        };
        // An old answer is better than none, because nothing was used since.
        let soon = Some(2 * HOUR + SECOND);
        assert_eq!(limit(&choices(), now()), (15.0, true, soon));
        let used = Choices { show_used: true, warn_below: 10, ..choices() };
        assert_eq!(limit(&used, now()), (85.0, false, soon));
        assert_eq!(limit(&used, now() + 3 * HOUR), (30.0, false, Some(87 * HOUR + SECOND)));
        let nothing = limit_value(None, &choices(), now());
        assert!(matches!(nothing, (Value::Limits { share: None, short: false, .. }, None)));
    }

    #[test]
    fn a_clock_is_looked_at_only_when_its_text_changes() {
        let half = Duration::from_millis(500);
        assert_eq!(timer_value(State::Idle, now()), None);
        let running = |left| State::Running { end: now() + left, part: Part::Timer };
        let (value, next) = timer_value(running(25 * MINUTE), now()).unwrap();
        assert_eq!(value, Value::Timer { clock: Clock::down(1500), over: false });
        assert_eq!(next, Some(MINUTE + LATE), "a new picture once a minute");
        let (value, next) = timer_value(running(30 * SECOND + half), now()).unwrap();
        assert_eq!(value, Value::Timer { clock: Clock::down(31), over: false });
        assert_eq!(next, Some(half + LATE), "the last minute counts the seconds");
        let paused = State::Paused { left: 90 * SECOND, part: Part::Timer };
        assert_eq!(timer_value(paused, now()).unwrap().1, None);
        let over = State::Finished { part: Part::Timer, end: now(), at: now() };
        let (value, next) = timer_value(over, now()).unwrap();
        assert_eq!((value, next), (Value::Timer { clock: Clock::down(0), over: true }, None));
        let counting = State::Counting { since: now() - 100 * SECOND };
        let (value, next) = timer_value(counting, now()).unwrap();
        assert_eq!(value, Value::Timer { clock: Clock { seconds: 100, up: true }, over: false });
        assert_eq!(next, Some(20 * SECOND + LATE));
    }

    #[test]
    fn keep_awake_tells_its_end_if_there_is_one() {
        assert_eq!(awake_value(None, now()), (Value::Awake { left: None }, None));
        let (value, next) = awake_value(Some(now() + 90 * MINUTE), now());
        assert_eq!(value, Value::Awake { left: Some(Clock::down(5400)) });
        assert_eq!(next, Some(MINUTE + LATE));
        let past = awake_value(Some(now()), now());
        assert_eq!(past, (Value::Awake { left: Some(Clock::down(0)) }, None));
    }

    #[test]
    fn every_reading_has_a_page() {
        for reading in Reading::ALL {
            let measured = page(reading) == PageKind::System;
            assert_eq!(measured, reading.is_measured(), "{reading:?}");
            assert_eq!(group(reading).is_some(), reading.is_measured(), "{reading:?}");
        }
    }

    #[test]
    #[ignore = "measures the time that one look takes"]
    fn one_look_is_cheap() {
        let readings = Reading::ALL.into_iter().filter(|reading| reading.is_measured());
        let groups: Vec<_> = readings.filter_map(group).collect();
        let (mut sampler, choices) = (Sampler::new(), choices());
        let mut times: Vec<_> = (0..300)
            .map(|_| {
                let start = Instant::now();
                let snapshot = sampler.sample_only(&groups);
                Seen::default().take(&snapshot, &choices, Duration::ZERO);
                start.elapsed()
            })
            .collect();
        times.sort();
        println!("{:?} in the median, {:?} at most, for {groups:?}", times[150], times[299]);
    }
}
