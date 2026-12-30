//! The disks on the page with the readings. A press opens one, and a button lets go of those that
//! can be pulled out.

use std::{
    cell::{Cell, RefCell},
    path::PathBuf,
    rc::Rc,
    time::Duration,
};

use nimb_core::settings::Disks as Choices;
use nimb_shell::Ejected;
use nimb_system::{Disk, DiskKind, DiskUse, Disks};
use nimb_ui::{DiskKind as Kind, DiskLine, DiskState, Panel, System as Page};
use slint::{ComponentHandle, Model, Timer, VecModel};

use crate::readings::{DISK_GIGABYTE, room};

/// How long the page says that a disk is still in use.
const TELL_FOR: Duration = Duration::from_secs(4);

pub struct DiskList {
    lines: Rc<VecModel<DiskLine>>,
    choices: RefCell<Choices>,
    /// Gigabytes that should be left.
    limit: Cell<u32>,
    /// Only while the page is in front.
    disks: RefCell<Option<Disks>>,
    shown: RefCell<Vec<Disk>>,
    /// Disks that are leaving, or that could not leave a moment ago.
    states: RefCell<Vec<(PathBuf, DiskState)>>,
}

impl DiskList {
    pub fn new(panel: &Panel) -> Rc<Self> {
        let this = Rc::new(Self {
            lines: Rc::default(),
            choices: RefCell::default(),
            limit: Cell::default(),
            disks: RefCell::default(),
            shown: RefCell::default(),
            states: RefCell::default(),
        });
        let page = panel.global::<Page>();
        page.set_disks(this.lines.clone().into());
        let weak = Rc::downgrade(&this);
        page.on_open_disk(move |index| {
            let disk = weak.upgrade().and_then(|this| this.at(index));
            if let Some(disk) = disk
                && !nimb_shell::open_file(&disk.path)
            {
                nimb_core::log_error!("cannot open a disk");
            }
        });
        let weak = Rc::downgrade(&this);
        page.on_eject_disk(move |index| {
            if let Some(this) = weak.upgrade() {
                this.eject(index);
            }
        });
        this
    }

    pub fn apply(&self, choices: &Choices) {
        if *self.choices.borrow() != *choices {
            self.choices.replace(choices.clone());
            if self.disks.borrow().is_some() {
                self.look(self.limit.get());
            }
        }
    }

    pub fn look(&self, limit: u32) {
        self.limit.set(limit);
        let disks = {
            let choices = self.choices.borrow();
            let mut disks = self.disks.borrow_mut();
            wanted(disks.get_or_insert_default(), &choices)
        };
        self.states.borrow_mut().retain(|(path, _)| disks.iter().any(|disk| disk.path == *path));
        self.shown.replace(disks);
        self.show();
    }

    /// Nothing is kept while nobody looks.
    pub fn clear(&self) {
        self.disks.take();
        self.shown.take();
        self.show();
    }

    fn at(&self, index: i32) -> Option<Disk> {
        self.shown.borrow().get(usize::try_from(index).ok()?).cloned()
    }

    fn show(&self) {
        let (shown, states) = (self.shown.borrow(), self.states.borrow());
        let lines = shown.iter().map(|disk| {
            let state = states.iter().find(|(path, _)| *path == disk.path);
            let state = state.map_or(DiskState::Ready, |(_, state)| *state);
            line(disk, state, self.limit.get())
        });
        let lines: Vec<_> = lines.collect();
        if lines.len() != self.lines.row_count() {
            return self.lines.set_vec(lines);
        }
        for (index, line) in lines.into_iter().enumerate() {
            if self.lines.row_data(index).as_ref() != Some(&line) {
                self.lines.set_row_data(index, line);
            }
        }
    }

    fn eject(self: &Rc<Self>, index: i32) {
        let Some(disk) = self.at(index) else { return };
        let is_leaving = |(path, state): &(PathBuf, DiskState)| {
            *path == disk.path && *state == DiskState::Leaving
        };
        if self.states.borrow().iter().any(is_leaving) {
            return;
        }
        self.set_state(&disk.path, DiskState::Leaving);
        let (weak, path) = (Rc::downgrade(self), disk.path.clone());
        nimb_shell::eject(&disk.path, disk.kind == DiskKind::External, move |answer| {
            let Some(this) = weak.upgrade() else { return };
            let state = match answer {
                Ejected::Done => DiskState::Ready,
                Ejected::Busy => DiskState::Busy,
                Ejected::Failed => DiskState::Failed,
            };
            this.set_state(&path, state);
            if state == DiskState::Ready {
                if this.disks.borrow().is_some() {
                    this.look(this.limit.get());
                }
                return;
            }
            Timer::single_shot(TELL_FOR, move || {
                if let Some(this) = weak.upgrade()
                    && !this.states.borrow().contains(&(path.clone(), DiskState::Leaving))
                {
                    this.set_state(&path, DiskState::Ready);
                }
            });
        });
    }

    fn set_state(&self, path: &PathBuf, state: DiskState) {
        {
            let mut states = self.states.borrow_mut();
            states.retain(|(known, _)| known != path);
            if state != DiskState::Ready {
                states.push((path.clone(), state));
            }
        }
        self.show();
    }
}

/// What the user has not hidden.
pub fn wanted(disks: &mut Disks, choices: &Choices) -> Vec<Disk> {
    let mut disks = disks.list(choices.network);
    disks.retain(|disk| !choices.hides(&disk.name));
    disks
}

/// The limit of the user counts for the disk of the system. A stick of 32 GB would always be
/// below it, so any other disk is low when a tenth is left, or earlier if it is a large one.
pub fn is_low(disk: &Disk, limit: u32) -> bool {
    disk.room.is_some_and(|space| is_short(space, is_system(disk), limit))
}

/// The same for somebody who only knows how full it is.
pub fn is_short(space: DiskUse, system: bool, limit: u32) -> bool {
    space.total > 0 && room(space) < limit_for(space.total, system, limit)
}

pub fn limit_of(disk: &Disk, limit: u32) -> f32 {
    limit_for(disk.room.map_or(0, |space| space.total), is_system(disk), limit)
}

fn limit_for(total: u64, system: bool, limit: u32) -> f32 {
    let tenth = (total as f64 / DISK_GIGABYTE / 10.0) as f32;
    if system { limit as f32 } else { (limit as f32).min(tenth) }
}

/// It is the only one that is always there and has no name in the notifications.
pub fn is_system(disk: &Disk) -> bool {
    disk.kind == DiskKind::Internal && disk.path.parent().is_none()
}

pub fn kind(kind: DiskKind) -> Kind {
    match kind {
        DiskKind::Internal => Kind::Internal,
        DiskKind::External => Kind::External,
        DiskKind::Network => Kind::Network,
    }
}

fn line(disk: &Disk, state: DiskState, limit: u32) -> DiskLine {
    // The page shows no more than one digit behind the point.
    let gigabytes = |bytes: u64| ((bytes as f64 / DISK_GIGABYTE * 10.0).round() / 10.0) as f32;
    let DiskUse { used, total } = disk.room.unwrap_or(DiskUse { used: 0, total: 0 });
    DiskLine {
        name: disk.name.as_str().into(),
        kind: kind(disk.kind),
        used: gigabytes(used),
        total: gigabytes(total),
        low: is_low(disk, limit),
        state,
        leaves: nimb_shell::EJECTS && disk.kind != DiskKind::Internal,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GB: u64 = 1_000_000_000;

    fn disk(path: &str, kind: DiskKind, free: u64, total: u64) -> Disk {
        let room = DiskUse { used: (total - free) * GB, total: total * GB };
        Disk { path: path.into(), name: "Disk".into(), kind, room: Some(room) }
    }

    #[test]
    fn a_disk_is_low_below_the_limit_of_the_user() {
        let system = |free, total| disk("/", DiskKind::Internal, free, total);
        assert!(is_low(&system(20, 500), 25));
        assert!(is_low(&system(0, 500), 25));
        assert!(!is_low(&system(42, 494), 25));
        assert!(is_low(&system(42, 494), 50));
        assert!(!is_low(&Disk { room: None, ..system(1, 1) }, 25), "nothing is known");
    }

    #[test]
    fn a_small_stick_is_not_always_low() {
        let stick = |free, total| disk("/Volumes/Stick", DiskKind::External, free, total);
        assert!(!is_low(&stick(20, 32), 25));
        assert!(is_low(&stick(3, 32), 25));
        assert!(is_low(&stick(18, 1000), 25), "a large one keeps to the limit");
        assert!(!is_low(&stick(40, 1000), 25));
    }
}
