//! Disks with a letter.

use std::{
    os::windows::ffi::OsStrExt,
    path::{Path, PathBuf},
};

use windows::{
    Win32::{
        Storage::FileSystem::{
            GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDrives, GetVolumeInformationW,
        },
        System::WindowsProgramming::{DRIVE_FIXED, DRIVE_REMOTE, DRIVE_REMOVABLE},
    },
    core::PCWSTR,
};

use crate::{Disk, DiskKind, DiskUse};

#[derive(Default)]
pub struct Volumes;

/// What a disk in the network says about itself.
pub struct Answer {
    label: Option<String>,
    room: DiskUse,
}

impl Answer {
    pub fn fill(&self, disk: &mut Disk) {
        disk.room = Some(self.room);
        if let Some(label) = &self.label {
            disk.name.clone_from(label);
        }
    }
}

/// Waits until the server answers.
pub fn ask(path: &Path) -> Option<Answer> {
    let root: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    Some(Answer { room: room(&root)?, label: label(&root) })
}

impl Volumes {
    pub fn list(&mut self) -> Vec<Disk> {
        // SAFETY: takes no arguments.
        let letters = unsafe { GetLogicalDrives() };
        let mut disks: Vec<Disk> =
            (0..26).filter(|index| letters & (1 << index) != 0).filter_map(disk).collect();
        // The letter of the system is nearly always C, and says so itself where it is not.
        let system = std::env::var_os("SystemDrive").unwrap_or_else(|| "C:".into());
        let is_system = |disk: &Disk| {
            disk.path.as_os_str().to_string_lossy().starts_with(&*system.to_string_lossy())
        };
        disks.sort_by_key(|disk| !is_system(disk));
        disks
    }
}

fn disk(index: u8) -> Option<Disk> {
    let letter = char::from(b'A' + index);
    let path = format!("{letter}:\\");
    let root: Vec<u16> = path.encode_utf16().chain([0]).collect();
    // SAFETY: the path ends with a zero.
    let kind = match unsafe { GetDriveTypeW(PCWSTR(root.as_ptr())) } {
        DRIVE_FIXED => DiskKind::Internal,
        DRIVE_REMOVABLE => DiskKind::External,
        DRIVE_REMOTE => DiskKind::Network,
        _ => return None,
    };
    let path = PathBuf::from(path);
    if kind == DiskKind::Network {
        return Some(Disk { path, name: format!("{letter}:"), kind, room: None });
    }
    // A reader without a card has a letter and no room.
    let room = Some(room(&root)?);
    let name = label(&root).unwrap_or_else(|| format!("{letter}:"));
    Some(Disk { path, name, kind, room })
}

/// For a folder that ends with a zero.
pub fn room(folder: &[u16]) -> Option<DiskUse> {
    debug_assert_eq!(folder.last(), Some(&0));
    let (mut total, mut free) = (0, 0);
    let folder = PCWSTR(folder.as_ptr());
    // SAFETY: the path ends with a zero, and both results point to live variables.
    unsafe { GetDiskFreeSpaceExW(folder, None, Some(&mut total), Some(&mut free)) }.ok()?;
    (total > 0).then(|| DiskUse { used: total.saturating_sub(free), total })
}

/// Bytes that are free where this folder is.
pub fn free(folder: &Path) -> Option<u64> {
    let folder: Vec<u16> = folder.as_os_str().encode_wide().chain([0]).collect();
    room(&folder).map(|room| room.total - room.used)
}

/// `Data (D:)`, as the file manager writes it.
fn label(root: &[u16]) -> Option<String> {
    let mut label = [0; 261];
    // SAFETY: the path ends with a zero, and the buffer carries its own length.
    let answer = unsafe {
        GetVolumeInformationW(PCWSTR(root.as_ptr()), Some(&mut label), None, None, None, None)
    };
    answer.ok()?;
    let length = label.iter().position(|unit| *unit == 0)?;
    let label = String::from_utf16_lossy(&label[..length]);
    let letter = char::from_u32((*root.first()?).into())?;
    (!label.is_empty()).then(|| format!("{label} ({letter}:)"))
}
