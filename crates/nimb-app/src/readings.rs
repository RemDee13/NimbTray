//! Processor, memory, disk, network and temperatures.
//!
//! The row at the top of the panel needs only the processor and the memory. The rest is read
//! while the page is in front. A closed panel has no sampler and no graphs.

use std::{
    cell::{Cell, RefCell},
    thread,
};

use nimb_core::settings::System as Choices;
use nimb_system::{DiskUse, Group, History, MemoryPressure, Sampler, Snapshot, Temperatures};
use nimb_ui::{Panel, Pressure, Readouts, System as Page};
use slint::{ComponentHandle, ModelRc};

use crate::modules::percent;

/// More than the widest graph can show.
const KEPT: usize = 120;
const UNKNOWN: &str = "–";
/// Slower traffic than this, in bytes per second, does not fill the graph.
const QUIET: f32 = 20_000.0;

/// Memory comes in powers of two.
const GIBIBYTE: f64 = (1_u64 << 30) as f64;
/// Disks are counted as the system's own file manager does it.
const DISK_GIGABYTE: f64 = if cfg!(windows) { GIBIBYTE } else { 1e9 };

#[derive(Default)]
struct Graphs {
    load: History<KEPT>,
    received: History<KEPT>,
    sent: History<KEPT>,
}

pub struct Readings {
    panel: slint::Weak<Panel>,
    enabled: Cell<bool>,
    choices: Cell<Choices>,
    open: Cell<bool>,
    /// The page is in front.
    shown: Cell<bool>,
    sampler: RefCell<Option<Sampler>>,
    graphs: RefCell<Graphs>,
}

impl Readings {
    pub fn new(panel: &Panel) -> Self {
        Self {
            panel: panel.as_weak(),
            enabled: Cell::new(false),
            choices: Cell::default(),
            open: Cell::new(false),
            shown: Cell::new(false),
            sampler: RefCell::default(),
            graphs: RefCell::default(),
        }
    }

    pub fn enabled(&self) -> bool {
        self.enabled.get()
    }

    /// Seconds between two samples.
    pub fn every(&self) -> u32 {
        self.choices.get().refresh.max(1)
    }

    pub fn apply(&self, enabled: bool, choices: Choices) {
        self.enabled.set(enabled);
        let changed = self.choices.replace(choices) != choices;
        self.follow();
        if changed
            && self.sampler.borrow().is_some()
            && let Some(panel) = self.panel.upgrade()
        {
            if self.shown.get() {
                self.prepare(&panel);
            } else {
                self.sample(&panel);
            }
        }
    }

    pub fn set_open(&self, open: bool) {
        self.open.set(open);
        self.follow();
    }

    /// Returns true when the page has just come to the front. Its rates need a second sample
    /// soon.
    pub fn set_shown(&self, shown: bool) -> bool {
        if self.shown.replace(shown) == shown {
            return false;
        }
        let Some(panel) = self.panel.upgrade() else { return false };
        if shown {
            self.prepare(&panel);
        } else {
            clear(&panel);
        }
        shown && self.sampler.borrow().is_some()
    }

    /// Takes one sample and moves the graphs.
    pub fn tick(&self) {
        let Some(panel) = self.panel.upgrade() else { return };
        let Some(snapshot) = self.sample(&panel) else { return };
        let mut graphs = self.graphs.borrow_mut();
        graphs.load.push(snapshot.cpu.map_or(f32::NAN, |cpu| cpu.total));
        let rate = snapshot.network;
        graphs.received.push(rate.map_or(f32::NAN, |rate| rate.received as f32));
        graphs.sent.push(rate.map_or(f32::NAN, |rate| rate.sent as f32));
        if self.shown.get() {
            show_graphs(&panel, &graphs);
        }
    }

    /// Readings exist only while they can be seen.
    fn follow(&self) {
        let Some(panel) = self.panel.upgrade() else { return };
        let enabled = self.enabled.get();
        let page = panel.global::<Page>();
        page.set_enabled(enabled);
        page.set_fahrenheit(self.choices.get().fahrenheit);
        if !enabled || !self.open.get() {
            self.sampler.take();
            self.graphs.take();
            let readouts = panel.global::<Readouts>();
            let shown = enabled && self.choices.get().processor;
            readouts.set_processor(if shown { UNKNOWN } else { "" }.into());
            if !enabled {
                readouts.set_memory("".into());
            }
        } else if self.sampler.borrow().is_none() {
            let sampler = Sampler::new();
            // Known only after the second sample.
            let shown = self.choices.get().processor && sampler.support(Group::Cpu).is_available();
            let processor = if shown { UNKNOWN } else { "" };
            panel.global::<Readouts>().set_processor(processor.into());
            self.sampler.replace(Some(sampler));
            if self.shown.get() {
                self.prepare(&panel);
            } else {
                self.sample(&panel);
            }
        }
    }

    /// Shows what is known at once, and leaves room for what follows with the second sample.
    fn prepare(&self, panel: &Panel) {
        let page = panel.global::<Page>();
        {
            let sampler = self.sampler.borrow();
            let Some(sampler) = &*sampler else { return };
            if sampler.support(Group::Cpu).is_available() {
                let cores = thread::available_parallelism().map_or(0, usize::from);
                page.set_cores(ModelRc::from(&*vec![0.0; cores]));
            }
            let network = self.choices.get().network;
            page.set_network(network && sampler.support(Group::Network).is_available());
        }
        self.sample(panel);
        show_graphs(panel, &self.graphs.borrow());
    }

    fn sample(&self, panel: &Panel) -> Option<Snapshot> {
        let mut sampler = self.sampler.borrow_mut();
        let sampler = sampler.as_mut()?;
        let (shown, choices) = (self.shown.get(), self.choices.get());
        let mut snapshot = if !shown {
            sampler.sample_load()
        } else if choices.disk || choices.temperatures {
            sampler.sample()
        } else {
            sampler.sample_brief()
        };
        leave_out(&mut snapshot, &choices);
        show_load(panel, &snapshot, &choices);
        if shown {
            show_details(panel, &snapshot, &choices);
        }
        Some(snapshot)
    }
}

/// What the user does not want to see looks like what is not known.
fn leave_out(snapshot: &mut Snapshot, choices: &Choices) {
    if !choices.processor {
        snapshot.cpu = None;
    }
    if !choices.memory {
        snapshot.memory = None;
    }
    if !choices.disk {
        snapshot.disk = None;
    }
    if !choices.network {
        snapshot.network = None;
    }
    if !choices.temperatures {
        snapshot.temperatures = Temperatures::default();
    }
}

fn show_load(panel: &Panel, snapshot: &Snapshot, choices: &Choices) {
    let readouts = panel.global::<Readouts>();
    if let Some(cpu) = &snapshot.cpu {
        readouts.set_processor(percent(cpu.total).into());
    } else if !choices.processor {
        readouts.set_processor("".into());
    } else if readouts.get_processor().is_empty() && snapshot.memory.is_some() {
        // It has just been chosen, and is known after the next sample.
        readouts.set_processor(UNKNOWN.into());
    }
    let memory = snapshot
        .memory
        .filter(|memory| memory.total > 0)
        .map(|memory| percent(memory.used as f32 / memory.total as f32));
    readouts.set_memory(memory.unwrap_or_default().into());
}

fn show_details(panel: &Panel, snapshot: &Snapshot, choices: &Choices) {
    let page = panel.global::<Page>();
    if let Some(cpu) = &snapshot.cpu {
        page.set_cores(ModelRc::from(&*cpu.cores));
    }

    let memory = snapshot.memory;
    let gibibytes = |bytes: u64| (bytes as f64 / GIBIBYTE) as f32;
    page.set_memory_used(memory.map_or(0.0, |memory| gibibytes(memory.used)));
    page.set_memory_total(memory.map_or(0.0, |memory| gibibytes(memory.total)));
    page.set_pressure(match memory.and_then(|memory| memory.pressure) {
        None => Pressure::Unknown,
        Some(MemoryPressure::Normal) => Pressure::Normal,
        Some(MemoryPressure::Warning) => Pressure::Raised,
        Some(MemoryPressure::Critical) => Pressure::High,
    });

    let gigabytes = |bytes: u64| (bytes as f64 / DISK_GIGABYTE) as f32;
    let disk = snapshot.disk.unwrap_or(DiskUse { used: 0, total: 0 });
    page.set_disk_used(gigabytes(disk.used));
    page.set_disk_total(gigabytes(disk.total));
    page.set_disk_low(is_low(disk, choices.low_disk));

    let rate = snapshot.network;
    page.set_download(rate.map_or(-1.0, |rate| rate.received as f32));
    page.set_upload(rate.map_or(-1.0, |rate| rate.sent as f32));

    let Temperatures { cpu, gpu } = snapshot.temperatures;
    let degrees = |heat| degrees(heat, choices.fahrenheit);
    let hot = |heat| heat >= choices.hot_celsius();
    page.set_processor_heat(cpu.map_or(0, degrees));
    page.set_graphics_heat(gpu.map_or(0, degrees));
    page.set_processor_hot(cpu.is_some_and(hot));
    page.set_graphics_hot(gpu.is_some_and(hot));
}

fn show_graphs(panel: &Panel, graphs: &Graphs) {
    let page = panel.global::<Page>();
    let highest = graphs.received.max().into_iter().chain(graphs.sent.max()).fold(QUIET, f32::max);
    page.set_load(newest_first(&graphs.load, 1.0));
    page.set_received(newest_first(&graphs.received, highest));
    page.set_sent(newest_first(&graphs.sent, highest));
}

/// Shares of the highest value. A gap looks like nothing.
fn newest_first(history: &History<KEPT>, highest: f32) -> ModelRc<f32> {
    let share = |value: f32| (value / highest).max(0.0);
    ModelRc::from(&*history.iter().rev().map(share).collect::<Vec<_>>())
}

/// Nothing is kept while nobody looks.
fn clear(panel: &Panel) {
    let page = panel.global::<Page>();
    for set in [Page::set_cores, Page::set_load, Page::set_received, Page::set_sent] {
        set(&page, ModelRc::default());
    }
}

/// Gigabytes that are left, as the page shows them.
pub fn room(disk: DiskUse) -> f32 {
    (disk.total.saturating_sub(disk.used) as f64 / DISK_GIGABYTE) as f32
}

/// The limit of the user counts, also when no notification is wanted.
fn is_low(disk: DiskUse, limit: u32) -> bool {
    disk.total > 0 && room(disk) < limit as f32
}

/// Zero would hide it.
fn degrees(heat: f32, fahrenheit: bool) -> i32 {
    let heat = if fahrenheit { heat.mul_add(1.8, 32.0) } else { heat };
    (heat.round() as i32).max(1)
}

pub fn heat_text(heat: f32, fahrenheit: bool) -> String {
    format!("{} {}", degrees(heat, fahrenheit), if fahrenheit { "°F" } else { "°C" })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::rc::Rc;

    use slint::{
        Model, PlatformError,
        platform::{
            Platform, WindowAdapter,
            software_renderer::{MinimalSoftwareWindow, RepaintBufferType},
        },
    };

    use super::*;

    const GB: u64 = 1_000_000_000;

    fn disk(free: u64, total: u64) -> DiskUse {
        DiskUse { used: (total - free) * GB, total: total * GB }
    }

    #[test]
    fn a_disk_is_low_below_the_limit_of_the_user() {
        assert!(is_low(disk(20, 500), 25));
        assert!(is_low(disk(0, 500), 25));
        assert!(!is_low(disk(42, 494), 25));
        assert!(is_low(disk(42, 494), 50));
        assert!(!is_low(disk(0, 0), 25), "nothing is known");
    }

    #[test]
    fn heat_comes_in_the_unit_of_the_user() {
        assert_eq!(heat_text(54.6, false), "55 °C");
        assert_eq!(heat_text(95.0, true), "203 °F");
    }

    struct TestPlatform;

    impl Platform for TestPlatform {
        fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, PlatformError> {
            Ok(MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer))
        }
    }

    #[test]
    fn a_closed_panel_keeps_nothing() {
        slint::platform::set_platform(Box::new(TestPlatform)).unwrap();
        let panel = Panel::new().unwrap();
        let page = panel.global::<Page>();
        let readings = Readings::new(&panel);
        readings.apply(true, Choices::default());
        assert!(readings.sampler.borrow().is_none(), "nothing is read before it can be seen");

        readings.set_open(true);
        readings.tick();
        assert_eq!(page.get_load().row_count(), 0, "another page is in front");
        assert!(readings.set_shown(true));
        readings.tick();
        assert_eq!(page.get_load().row_count(), 2);
        assert_eq!(page.get_received().row_count(), 2);

        readings.set_shown(false);
        readings.set_open(false);
        assert_eq!(page.get_load().row_count(), 0);
        assert_eq!(page.get_cores().row_count(), 0);
        assert!(readings.sampler.borrow().is_none());

        readings.set_open(true);
        assert!(readings.set_shown(true));
        assert_eq!(page.get_load().row_count(), 0, "the graphs start again");

        // What is not wanted goes at once.
        assert!(page.get_disk_total() > 0.0 && !panel.global::<Readouts>().get_memory().is_empty());
        let few = Choices { disk: false, memory: false, network: false, ..Choices::default() };
        readings.apply(true, few);
        assert!(!page.get_network());
        assert!(page.get_disk_total() == 0.0 && page.get_memory_total() == 0.0);
        assert!(panel.global::<Readouts>().get_memory().is_empty());

        readings.apply(false, few);
        assert!(!page.get_enabled());
        assert!(readings.sampler.borrow().is_none());
    }

    #[test]
    fn graphs_start_with_the_newest_value() {
        let mut history = History::new();
        for value in [50.0, f32::NAN, 100.0, 25.0] {
            history.push(value);
        }
        let shares: Vec<_> = newest_first(&history, 100.0).iter().collect();
        assert_eq!(shares, [0.25, 1.0, 0.0, 0.5]);
    }

    #[test]
    fn a_known_temperature_is_never_hidden() {
        assert_eq!(degrees(0.2, false), 1);
        assert_eq!(degrees(54.6, false), 55);
    }
}
