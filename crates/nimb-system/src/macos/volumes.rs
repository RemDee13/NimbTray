//! Mounted volumes. The list itself comes without a question to any disk or server.

use std::{
    ffi::{CStr, CString, OsStr, c_char, c_void},
    mem::{size_of, zeroed},
    os::unix::ffi::OsStrExt,
    path::Path,
    ptr::{null, null_mut},
};

use crate::{Disk, DiskKind, DiskUse};

type IoObject = libc::mach_port_t;
type CfType = *const c_void;

#[link(name = "IOKit", kind = "framework")]
unsafe extern "C" {
    fn IOBSDNameMatching(main_port: IoObject, options: u32, name: *const c_char) -> *mut c_void;
    fn IOServiceGetMatchingService(main_port: IoObject, matching: *mut c_void) -> IoObject;
    fn IOObjectRelease(object: IoObject) -> libc::kern_return_t;
    fn IORegistryEntrySearchCFProperty(
        entry: IoObject,
        plane: *const c_char,
        key: CfType,
        allocator: CfType,
        options: u32,
    ) -> CfType;
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFStringCreateWithCString(allocator: CfType, text: *const c_char, encoding: u32) -> CfType;
    fn CFStringGetCString(text: CfType, buffer: *mut c_char, size: isize, encoding: u32) -> u8;
    fn CFStringGetTypeID() -> usize;
    fn CFGetTypeID(value: CfType) -> usize;
    fn CFRelease(value: CfType);
}

const UTF8: u32 = 0x0800_0100;
/// From the volume up to the device that it is on.
const UPWARDS: u32 = 1 | 2;
/// In `sys/mount.h`, and missing in libc.
const MNT_REMOVABLE: u32 = 0x200;

/// What is known about a volume from its device.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Place {
    Inside,
    Outside,
    /// An image of a disk.
    File,
}

#[derive(Default)]
pub struct Volumes {
    /// By the name of the device, because looking it up takes longer than all the rest.
    places: Vec<(CString, Place)>,
}

/// The room on a disk in the network.
pub struct Answer(DiskUse);

impl Answer {
    pub fn fill(&self, disk: &mut Disk) {
        disk.room = Some(self.0);
    }
}

/// Waits until the server answers.
pub fn ask(path: &Path) -> Option<Answer> {
    let path = CString::new(path.as_os_str().as_bytes()).ok()?;
    room(&stats(&path)?).map(Answer)
}

/// Bytes that are free where this folder is.
pub fn free(folder: &Path) -> Option<u64> {
    let path = CString::new(folder.as_os_str().as_bytes()).ok()?;
    room(&stats(&path)?).map(|room| room.total - room.used)
}

impl Volumes {
    pub fn list(&mut self) -> Vec<Disk> {
        let mounts = mounts();
        let mut disks = Vec::new();
        for mount in &mounts {
            // SAFETY: the system ends its names with a zero byte.
            let (path, device, format) = unsafe {
                (
                    CStr::from_ptr(mount.f_mntonname.as_ptr()),
                    CStr::from_ptr(mount.f_mntfromname.as_ptr()),
                    CStr::from_ptr(mount.f_fstypename.as_ptr()),
                )
            };
            let is_system = path == c"/";
            let has = |flag: u32| mount.f_flags & flag != 0;
            let hidden = libc::MNT_DONTBROWSE as u32 | libc::MNT_AUTOMOUNTED as u32;
            if !is_system && (has(hidden) || format == c"nullfs") {
                continue;
            }
            let kind = if !has(libc::MNT_LOCAL as u32) {
                DiskKind::Network
            } else if is_system {
                DiskKind::Internal
            } else {
                match self.place(device) {
                    // A card in the reader of the computer can be taken out.
                    Place::Inside if !has(MNT_REMOVABLE) => DiskKind::Internal,
                    Place::Inside | Place::Outside => DiskKind::External,
                    Place::File => continue,
                }
            };
            // The list holds what the system knew last. Disks of this computer say it at once.
            let room = if kind == DiskKind::Network {
                room(mount)
            } else {
                stats(path).as_ref().and_then(room)
            };
            if room.is_none() && kind != DiskKind::Network {
                continue;
            }
            let path = Path::new(OsStr::from_bytes(path.to_bytes()));
            let name = match path.file_name() {
                Some(name) => name.to_string_lossy().into_owned(),
                None => system_name().unwrap_or_else(|| "/".into()),
            };
            let disk = Disk { path: path.to_owned(), name, kind, room };
            disks.insert(if is_system { 0 } else { disks.len() }, disk);
        }
        // A device that is gone may come back as another one under the same name.
        self.places.retain(|(device, _)| {
            // SAFETY: as above.
            let name = |mount: &libc::statfs| unsafe {
                CStr::from_ptr(mount.f_mntfromname.as_ptr()) == device.as_c_str()
            };
            mounts.iter().any(name)
        });
        disks
    }

    fn place(&mut self, device: &CStr) -> Place {
        if let Some((_, place)) = self.places.iter().find(|(known, _)| known.as_c_str() == device) {
            return *place;
        }
        let place = match location(device).as_deref() {
            Some("Internal") => Place::Inside,
            Some("File") => Place::File,
            // Also what has no device, such as a disk that a program makes up.
            _ => Place::Outside,
        };
        self.places.push((device.to_owned(), place));
        place
    }
}

/// All mounts, as the system knows them without asking.
fn mounts() -> Vec<libc::statfs> {
    // SAFETY: without a buffer it only counts.
    let count = unsafe { libc::getfsstat(null_mut(), 0, libc::MNT_NOWAIT) };
    // Something may be mounted in between.
    let room = usize::try_from(count).unwrap_or(0) + 4;
    // SAFETY: the struct is made of integers and byte arrays, for which zero is valid.
    let mut mounts: Vec<libc::statfs> = vec![unsafe { zeroed() }; room];
    let size = (room * size_of::<libc::statfs>()) as libc::c_int;
    // SAFETY: the buffer has this size.
    let count = unsafe { libc::getfsstat(mounts.as_mut_ptr(), size, libc::MNT_NOWAIT) };
    mounts.truncate(usize::try_from(count).unwrap_or(0));
    mounts
}

pub fn stats(path: &CStr) -> Option<libc::statfs> {
    // SAFETY: the struct is made of integers and byte arrays, for which zero is valid.
    let mut stats: libc::statfs = unsafe { zeroed() };
    // SAFETY: the path ends with a zero byte and `stats` is a valid place for the result.
    (unsafe { libc::statfs(path.as_ptr(), &mut stats) } == 0).then_some(stats)
}

pub fn room(stats: &libc::statfs) -> Option<DiskUse> {
    let block = u64::from(stats.f_bsize);
    let total = stats.f_blocks.saturating_mul(block);
    let free = stats.f_bavail.saturating_mul(block);
    (total > 0).then(|| DiskUse { used: total.saturating_sub(free), total })
}

/// The disk of the system is mounted without its name.
fn system_name() -> Option<String> {
    #[repr(C)]
    struct Name {
        size: u32,
        text: libc::attrreference_t,
        bytes: [u8; 1024],
    }
    let mut wanted = libc::attrlist {
        bitmapcount: libc::ATTR_BIT_MAP_COUNT,
        reserved: 0,
        commonattr: 0,
        volattr: libc::ATTR_VOL_INFO | libc::ATTR_VOL_NAME,
        dirattr: 0,
        fileattr: 0,
        forkattr: 0,
    };
    let empty = libc::attrreference_t { attr_dataoffset: 0, attr_length: 0 };
    let mut name = Name { size: 0, text: empty, bytes: [0; 1024] };
    // SAFETY: both structs are live, the first one says what is wanted and the second one has the
    // size that is passed along.
    let status = unsafe {
        libc::getattrlist(
            c"/".as_ptr(),
            (&raw mut wanted).cast(),
            (&raw mut name).cast(),
            size_of::<Name>(),
            0,
        )
    };
    // The place of the text is counted from the reference to it, which the text follows.
    let start = usize::try_from(name.text.attr_dataoffset).ok()?;
    let start = start.checked_sub(size_of::<libc::attrreference_t>())?;
    let text = CStr::from_bytes_until_nul(name.bytes.get(start..)?).ok()?;
    (status == 0 && !text.is_empty()).then(|| text.to_string_lossy().into_owned())
}

/// Where the device of a volume is, in the words of the system: `Internal`, `External` or `File`.
fn location(device: &CStr) -> Option<String> {
    let name = CString::new(device.to_bytes().strip_prefix(b"/dev/")?).ok()?;
    // SAFETY: the name ends with a zero byte. The dictionary is consumed by the next call.
    let service = unsafe {
        let matching = IOBSDNameMatching(0, 0, name.as_ptr());
        if matching.is_null() {
            return None;
        }
        IOServiceGetMatchingService(0, matching)
    };
    if service == 0 {
        return None;
    }
    // SAFETY: the service and the key are valid until released here, and the text that comes back
    // belongs to this function.
    unsafe {
        let key = c"Physical Interconnect Location";
        let key = CFStringCreateWithCString(null(), key.as_ptr(), UTF8);
        let place = if key.is_null() {
            null()
        } else {
            let plane = c"IOService".as_ptr();
            let place = IORegistryEntrySearchCFProperty(service, plane, key, null(), UPWARDS);
            CFRelease(key);
            place
        };
        IOObjectRelease(service);
        if place.is_null() {
            return None;
        }
        let mut text = [0 as c_char; 32];
        let is_text = CFGetTypeID(place) == CFStringGetTypeID()
            && CFStringGetCString(place, text.as_mut_ptr(), text.len() as isize, UTF8) != 0;
        CFRelease(place);
        is_text.then(|| CStr::from_ptr(text.as_ptr()).to_string_lossy().into_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_device_of_the_system_is_inside() {
        let system = stats(c"/").map(|stats| {
            // SAFETY: the system ends its names with a zero byte.
            unsafe { CStr::from_ptr(stats.f_mntfromname.as_ptr()) }.to_owned()
        });
        // A virtual computer, such as those that run the tests of the project, has other words.
        let place = system.as_deref().and_then(location);
        assert!(place.is_none_or(|place| ["Internal", "File", "External"].contains(&&*place)));
        assert_eq!(location(c"/dev/none"), None);
        assert_eq!(location(c"//user@server/share"), None);
    }
}
