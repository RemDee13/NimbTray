//! Looks after what the computer runs out of while nobody has the panel open: room on the disk,
//! memory, and a processor that is too hot.
//!
//! The system has no event for any of them. The disk fills up slowly, so one look in ten minutes
//! is enough. The other two are off until the user wants them.

use std::{
    cell::{Cell, RefCell},
    path::PathBuf,
    rc::{Rc, Weak},
    time::Duration,
};

use nimb_core::settings::{Disks as DiskChoices, System as Choices};
use nimb_system::{Disk, Disks, MemoryPressure, Sampler};
use slint::{Timer, TimerMode};

use crate::{
    disks::{is_system, limit_of, wanted},
    load::Load,
    notices::{Action, Notice, Notices, Source},
    readings::{heat_text, room},
};

const DISK_EVERY: Duration = Duration::from_secs(10 * 60);
const EVERY: Duration = Duration::from_secs(30);
/// Looks in a row. A processor is hot for a moment whenever a program starts.
const LASTING: u32 = 2;
/// Degrees Celsius below the limit. Around the limit itself it would be told again and again.
const COOLED: f32 = 10.0;

#[derive(Default)]
pub struct Guard {
    notices: RefCell<Weak<Notices>>,
    open: RefCell<Option<Action>>,
    load: RefCell<Weak<Load>>,
    choices: Cell<Option<Choices>>,
    disk_choices: RefCell<DiskChoices>,
    disks: RefCell<Disks>,
    filled: RefCell<Vec<(PathBuf, Filled)>>,
    sampler: RefCell<Option<Sampler>>,
    seen: Cell<Seen>,
    timer: Timer,
}

impl Guard {
    /// `open` shows the page with the readings. `load` knows who has the memory.
    pub fn connect(&self, notices: &Rc<Notices>, open: Action, load: &Rc<Load>) {
        self.notices.replace(Rc::downgrade(notices));
        self.load.replace(Rc::downgrade(load));
        self.open.replace(Some(open));
    }

    pub fn apply(self: &Rc<Self>, enabled: bool, choices: Choices, disks: &DiskChoices) {
        self.disk_choices.replace(disks.clone());
        let often = choices.warn_hot || choices.warn_memory;
        let wanted = (enabled && (often || choices.warn_disk)).then_some(choices);
        let before = self.choices.replace(wanted);
        if before == wanted {
            return;
        }
        let Some(choices) = wanted else {
            self.timer.stop();
            self.sampler.take();
            self.seen.take();
            return;
        };
        if before.is_some_and(|before| before.low_disk != choices.low_disk) {
            // Whoever has just chosen another limit wants to know on which side of it they are.
            for (_, filled) in &mut *self.filled.borrow_mut() {
                filled.passed = 0;
            }
        }
        self.sampler.borrow_mut().get_or_insert_with(Sampler::new);
        let every = if often { EVERY } else { DISK_EVERY };
        if !self.timer.running() || self.timer.interval() != every {
            let weak = Rc::downgrade(self);
            self.timer.start(TimerMode::Repeated, every, move || {
                if let Some(this) = weak.upgrade() {
                    this.look();
                }
            });
        }
        self.look();
    }

    fn look(&self) {
        let Some(choices) = self.choices.get() else { return };
        let mut seen = self.seen.get();
        let mut found = Vec::new();
        if choices.warn_disk {
            let disks = wanted(&mut self.disks.borrow_mut(), &self.disk_choices.borrow());
            found.extend(self.look_at(&disks, choices.low_disk));
        }
        if let Some(sampler) = &*self.sampler.borrow() {
            if choices.warn_memory
                && let Some(memory) = sampler.memory()
                && seen.memory(memory.pressure)
            {
                let load = self.load.borrow().upgrade();
                let text = load.as_ref().map(|load| load.largest(2)).unwrap_or_default();
                let share = memory.used as f32 / memory.total.max(1) as f32;
                found.push(Notice {
                    share: text.is_empty().then_some(share),
                    action: load.filter(|_| !text.is_empty()).and_then(|load| load.open(true)),
                    text,
                    ..Notice::new(Source::MemoryLow)
                });
            }
            if choices.warn_hot
                && let Some(heat) = sampler.temperatures().cpu
                && seen.heat(heat, choices.hot_celsius())
            {
                let text = heat_text(heat, choices.fahrenheit);
                found.push(Notice { text, ..Notice::new(Source::ProcessorHot) });
            }
        }
        self.seen.set(seen);
        let Some(notices) = self.notices.borrow().upgrade() else { return };
        for notice in found {
            let action = notice.action.clone().or_else(|| self.open.borrow().clone());
            notices.show(Notice { action, ..notice });
        }
    }

    /// Those that have just passed their limit.
    fn look_at(&self, disks: &[Disk], limit: u32) -> Vec<Notice> {
        let mut filled = self.filled.borrow_mut();
        // One that comes back is looked at as if for the first time.
        filled.retain(|(path, _)| disks.iter().any(|disk| disk.path == *path));
        let mut found = Vec::new();
        for disk in disks {
            let Some(free) = disk.room.map(room) else { continue };
            let index = filled.iter().position(|(path, _)| *path == disk.path);
            let index = index.unwrap_or_else(|| {
                filled.push((disk.path.clone(), Filled::default()));
                filled.len() - 1
            });
            if filled[index].1.step(free, limit_of(disk, limit)) {
                let name = if is_system(disk) { String::new() } else { disk.name.clone() };
                found.push(Notice {
                    key: name.clone(),
                    title: name,
                    minutes: Some(free.round() as u32),
                    ..Notice::new(Source::DiskLow)
                });
            }
        }
        found
    }
}

/// What was told already. Each is told once, until it is over.
#[derive(Debug, Clone, Copy, Default)]
struct Seen {
    memory: Lasting,
    heat: Lasting,
}

#[derive(Debug, Clone, Copy, Default)]
struct Filled {
    /// The first look is only where it starts from: a disk that is full at every start is no news.
    started: bool,
    /// How many of its two limits the disk has passed.
    passed: u32,
}

#[derive(Debug, Clone, Copy, Default)]
struct Lasting {
    looks: u32,
}

impl Lasting {
    /// True once, when it has lasted.
    fn step(&mut self, holds: bool, is_over: bool) -> bool {
        if holds {
            self.looks = self.looks.saturating_add(1);
            return self.looks == LASTING;
        }
        if is_over || self.looks < LASTING {
            self.looks = 0;
        }
        false
    }
}

impl Filled {
    /// Once below the limit, and once more when nearly nothing is left. In gigabytes.
    fn step(&mut self, free: f32, limit: f32) -> bool {
        let started = std::mem::replace(&mut self.started, true);
        let passed = [limit, limit / 5.0].into_iter().filter(|limit| free < *limit).count() as u32;
        if passed > self.passed {
            self.passed = passed;
            return started;
        }
        // Programs write and delete all the time, so a little more room is not the end of it.
        if free > limit * 1.1 {
            self.passed = 0;
        }
        false
    }
}

impl Seen {
    fn memory(&mut self, pressure: Option<MemoryPressure>) -> bool {
        let is_over = pressure == Some(MemoryPressure::Normal);
        self.memory.step(pressure == Some(MemoryPressure::Critical), is_over)
    }

    fn heat(&mut self, heat: f32, limit: f32) -> bool {
        self.heat.step(heat >= limit, heat < limit - COOLED)
    }
}

#[cfg(test)]
mod tests {
    use nimb_system::{DiskKind, DiskUse};

    use super::*;

    fn told(filled: &mut Filled, free: &[f32]) -> Vec<f32> {
        free.iter().copied().filter(|free| filled.step(*free, 25.0)).collect()
    }

    #[test]
    fn a_disk_is_told_at_the_limit_and_at_the_end() {
        let mut seen = Filled::default();
        assert_eq!(told(&mut seen, &[40.0, 24.0, 23.0, 26.0, 24.0, 4.0, 3.0, 6.0]), [24.0, 4.0]);
        assert_eq!(told(&mut seen, &[30.0, 20.0]), [20.0], "there was room in between");
    }

    #[test]
    fn a_disk_that_was_full_before_is_no_news() {
        assert!(told(&mut Filled::default(), &[12.0, 11.0]).is_empty());
        assert_eq!(told(&mut Filled::default(), &[12.0, 4.0]), [4.0]);
    }

    #[test]
    fn each_disk_is_told_by_its_name() {
        let guard = Guard::default();
        let disk = |path: &str, name: &str, free: u64| Disk {
            path: path.into(),
            name: name.into(),
            kind: if path == "/" { DiskKind::Internal } else { DiskKind::External },
            room: Some(DiskUse { used: (500 - free) << 30, total: 500 << 30 }),
        };
        let look = |system, desk| {
            let disks = [disk("/", "Computer", system), disk("/Volumes/Desk", "Desk", desk)];
            let found = guard.look_at(&disks, 25);
            found.into_iter().map(|notice| notice.title).collect::<Vec<_>>()
        };
        assert!(look(100, 3).is_empty(), "it was full before");
        assert_eq!(look(20, 3), [""], "the disk of the computer needs no name");
        assert!(look(20, 100).is_empty());
        assert_eq!(look(20, 10), ["Desk"]);
        assert!(guard.look_at(&[disk("/", "Computer", 20)], 25).is_empty());
        assert!(look(20, 2).is_empty(), "it was plugged in again");
    }

    #[test]
    fn heat_has_to_last() {
        let mut seen = Seen::default();
        let mut hot = |heat| seen.heat(heat, 95.0);
        assert_eq!([97.0, 60.0, 97.0].map(&mut hot), [false; 3], "only for a moment");
        assert_eq!([98.0, 99.0].map(&mut hot), [true, false]);
        assert_eq!([90.0, 96.0, 97.0].map(&mut hot), [false; 3], "it never cooled down");
        assert_eq!([84.0, 96.0, 97.0].map(&mut hot), [false, false, true]);
    }

    #[test]
    fn memory_is_told_when_the_system_runs_out_of_it() {
        let mut seen = Seen::default();
        let [normal, warning, critical] =
            [MemoryPressure::Normal, MemoryPressure::Warning, MemoryPressure::Critical];
        let mut out = |pressure| seen.memory(Some(pressure));
        assert_eq!([warning, critical, critical].map(&mut out), [false, false, true]);
        assert_eq!([warning, critical, critical].map(&mut out), [false; 3]);
        assert_eq!([normal, critical, critical].map(&mut out), [false, false, true]);
        assert!(!seen.memory(None));
    }
}
