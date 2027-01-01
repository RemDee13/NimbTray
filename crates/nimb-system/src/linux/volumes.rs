//! Mounted disks. The list itself comes without a question to any disk or server.

use std::{
    collections::HashSet,
    ffi::{CString, OsStr, OsString},
    fs,
    mem::zeroed,
    os::unix::ffi::{OsStrExt, OsStringExt},
    path::{Path, PathBuf},
};

use crate::{Disk, DiskKind, DiskUse};

/// What a system keeps on partitions of its own. Discs of the user are somewhere else.
const OF_THE_SYSTEM: [&str; 17] = [
    "/boot", "/efi", "/usr", "/var", "/etc", "/root", "/opt", "/srv", "/tmp", "/dev", "/proc",
    "/sys", "/nix", "/gnu", "/snap", "/sysroot", "/ostree",
];
const SERVERS: [&str; 12] = [
    "nfs",
    "nfs4",
    "cifs",
    "smb3",
    "smbfs",
    "9p",
    "ceph",
    "glusterfs",
    "fuse.sshfs",
    "fuse.rclone",
    "fuse.davfs",
    "davfs",
];
/// A system that nobody can change lies in one of these, and is always full.
const SEALED: [&str; 4] = ["composefs", "erofs", "overlay", "squashfs"];

/// Nothing has to be remembered: all questions are short.
#[derive(Default)]
pub struct Volumes;

/// The room on a disk in the network.
pub struct Answer(DiskUse);

impl Answer {
    pub fn fill(&self, disk: &mut Disk) {
        disk.room = Some(self.0);
    }
}

/// Waits until the server answers.
pub fn ask(path: &Path) -> Option<Answer> {
    room(path).map(Answer)
}

/// Bytes that are free where this folder is.
pub fn free(folder: &Path) -> Option<u64> {
    room(folder).map(|room| room.total - room.used)
}

/// Of the disk where the system and its programs are.
pub fn system_room() -> Option<DiskUse> {
    system_room_in(&mounts())
}

fn system_room_in(mounts: &[Mount]) -> Option<DiskUse> {
    let is_sealed =
        mounts.iter().any(|mount| mount.path == Path::new("/") && SEALED.contains(&&*mount.format));
    // There what changes has a place of its own.
    let place = if is_sealed { "/var" } else { "/" };
    room(Path::new(place)).or_else(|| room(Path::new("/")))
}

fn room(path: &Path) -> Option<DiskUse> {
    let path = CString::new(path.as_os_str().as_bytes()).ok()?;
    // SAFETY: the struct is made of integers, for which zero is valid.
    let mut stats: libc::statvfs64 = unsafe { zeroed() };
    // SAFETY: the path ends with a zero, and the struct is the one that the call fills in.
    if unsafe { libc::statvfs64(path.as_ptr(), &mut stats) } != 0 || stats.f_blocks == 0 {
        return None;
    }
    // What is kept for the administrator is not free for the user.
    let (all, free) = (stats.f_blocks, stats.f_bavail.min(stats.f_blocks));
    let size = stats.f_frsize;
    Some(DiskUse { used: (all - free) * size, total: all * size })
}

impl Volumes {
    pub fn list(&mut self) -> Vec<Disk> {
        let mounts = mounts();
        let system = mounts.iter().find(|mount| mount.path == Path::new("/"));
        let mut seen: HashSet<&OsStr> = system.iter().map(|mount| mount.disk()).collect();
        let mut disks = Vec::new();
        if let Some(room) = system_room_in(&mounts) {
            let (path, name) = (PathBuf::from("/"), system_name());
            disks.push(Disk { path, name, kind: DiskKind::Internal, room: Some(room) });
        }
        for mount in mounts.iter().filter(|mount| mount.is_for_the_user()) {
            // One disk can be in several places.
            let Some(name) = mount.path.file_name().filter(|_| seen.insert(mount.disk())) else {
                continue;
            };
            let kind = mount.kind();
            let room = if kind == DiskKind::Network { None } else { room(&mount.path) };
            if room.is_none() && kind != DiskKind::Network {
                continue;
            }
            let name = name.to_string_lossy().into_owned();
            disks.push(Disk { path: mount.path.clone(), name, kind, room });
        }
        disks
    }
}

fn system_name() -> String {
    let text = fs::read_to_string("/etc/os-release").unwrap_or_default();
    let name = text.lines().find_map(|line| line.strip_prefix("NAME="));
    let name = name.map(|name| name.trim_matches(['"', '\'']).replace('/', " "));
    name.filter(|name| !name.is_empty()).unwrap_or_else(|| "Linux".into())
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Mount {
    path: PathBuf,
    format: String,
    source: OsString,
}

impl Mount {
    /// A pool of ZFS has a name instead of a device.
    fn disk(&self) -> &OsStr {
        if self.format != "zfs" {
            return &self.source;
        }
        let name = self.source.as_bytes().split(|byte| *byte == b'/').next();
        OsStr::from_bytes(name.unwrap_or_default())
    }

    fn is_for_the_user(&self) -> bool {
        let path = &self.path;
        let is_of_system = OF_THE_SYSTEM.iter().any(|folder| path.starts_with(folder))
            || path.starts_with("/run") && !path.starts_with("/run/media");
        if is_of_system || path == Path::new("/") {
            return false;
        }
        let is_device = self.source.as_bytes().starts_with(b"/dev/");
        // Images of disks, such as the programs of snap.
        let is_image = self.source.as_bytes().starts_with(b"/dev/loop");
        self.is_on_a_server() || is_device && !is_image || self.format == "zfs"
    }

    fn is_on_a_server(&self) -> bool {
        SERVERS.contains(&&*self.format)
    }

    fn kind(&self) -> DiskKind {
        if self.is_on_a_server() {
            DiskKind::Network
        } else if is_outside(Path::new("/sys/class/block"), Path::new(&self.source)) {
            DiskKind::External
        } else {
            DiskKind::Internal
        }
    }
}

/// Whether the disk can be taken away. A disk with a password is a device on top of the real one.
fn is_outside(blocks: &Path, device: &Path) -> bool {
    let device = fs::canonicalize(device).unwrap_or_else(|_| device.to_owned());
    let Some(name) = device.file_name() else { return false };
    let mut block = blocks.join(name);
    for _ in 0..8 {
        let below = fs::read_dir(block.join("slaves")).into_iter().flatten().flatten().next();
        let Some(below) = below else { break };
        block = blocks.join(below.file_name());
    }
    let Ok(place) = fs::canonicalize(block) else { return false };
    let is_usb = place.iter().any(|part| part.as_bytes().starts_with(b"usb"));
    // A partition lies inside of its disk.
    let is_removable = [Some(&*place), place.parent()].into_iter().flatten().any(|disk| {
        let says = |file: &str, word: &str| {
            fs::read_to_string(disk.join(file)).is_ok_and(|text| text.trim() == word)
        };
        says("removable", "1") || says("device/type", "SD")
    });
    is_usb || is_removable
}

fn mounts() -> Vec<Mount> {
    let text = fs::read("/proc/self/mountinfo").unwrap_or_default();
    // What is mounted over another one hides it.
    let mut mounts: Vec<Mount> = Vec::new();
    for mount in text.split(|byte| *byte == b'\n').filter_map(read) {
        mounts.retain(|other| other.path != mount.path);
        mounts.push(mount);
    }
    mounts
}

/// See `proc_pid_mountinfo`: some words, a dash, and after it the format and the source.
fn read(line: &[u8]) -> Option<Mount> {
    let mut words = line.split(|byte| *byte == b' ');
    let path = PathBuf::from(unescape(words.nth(4)?));
    let mut words = words.skip_while(|word| *word != b"-").skip(1);
    let format = String::from_utf8_lossy(words.next()?).into_owned();
    Some(Mount { path, format, source: unescape(words.next()?) })
}

/// A space is written as `\040`.
fn unescape(mut text: &[u8]) -> OsString {
    let mut bytes = Vec::with_capacity(text.len());
    while let [first, rest @ ..] = text {
        let digits = rest.get(..3).filter(|_| *first == b'\\');
        let digits = digits.and_then(|digits| std::str::from_utf8(digits).ok());
        match digits.and_then(|digits| u8::from_str_radix(digits, 8).ok()) {
            Some(byte) => {
                bytes.push(byte);
                text = &rest[3..];
            }
            None => {
                bytes.push(*first);
                text = rest;
            }
        }
    }
    OsString::from_vec(bytes)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn mount(line: &str) -> Mount {
        read(line.as_bytes()).unwrap()
    }

    #[test]
    fn a_line_about_a_disk_is_read() {
        let stick = "98 30 8:17 / /run/media/me/My\\040Stick rw,nosuid shared:5 master:1 - \
                     vfat /dev/sdb1 rw,uid=1000";
        let wanted = Mount {
            path: "/run/media/me/My Stick".into(),
            format: "vfat".into(),
            source: "/dev/sdb1".into(),
        };
        assert_eq!(mount(stick), wanted);
        assert!(wanted.is_for_the_user());
        assert_eq!(mount("30 1 0:27 / / rw - btrfs /dev/nvme0n1p2 rw").path, Path::new("/"));
        assert_eq!(read(b""), None);
        assert_eq!(read(b"30 1 0:27 / /home rw shared:1"), None);
    }

    #[test]
    fn only_disks_of_the_user_are_listed() {
        let is_listed = |path: &str, format: &str, source: &str| {
            mount(&format!("1 1 8:1 / {path} rw - {format} {source} rw")).is_for_the_user()
        };
        assert!(is_listed("/home", "ext4", "/dev/sda3"));
        assert!(is_listed("/mnt/data", "ntfs3", "/dev/sdb1"));
        assert!(is_listed("/mnt/server", "nfs4", "server:/files"));
        assert!(is_listed("/media/me/tank", "zfs", "tank/files"));
        assert!(!is_listed("/boot/efi", "vfat", "/dev/sda1"));
        assert!(!is_listed("/snap/core/1", "squashfs", "/dev/loop3"));
        assert!(!is_listed("/mnt/image", "iso9660", "/dev/loop9"));
        assert!(!is_listed("/run/user/1000/gvfs", "fuse.gvfsd-fuse", "gvfsd-fuse"));
        assert!(!is_listed("/var/home", "btrfs", "/dev/sda3"));
        assert!(!is_listed("/mnt/memory", "tmpfs", "tmpfs"));
    }

    #[test]
    fn one_pool_is_one_disk() {
        let line = |source: &str| mount(&format!("1 1 0:9 / /x rw - zfs {source} rw"));
        assert_eq!(line("tank/a").disk(), line("tank/b/c").disk());
        assert_ne!(line("tank/a").disk(), line("other").disk());
    }

    #[test]
    fn a_disk_behind_a_password_is_where_its_stick_is() {
        let name = format!("nimbtray-blocks-{}", std::process::id());
        let all = std::env::temp_dir().join(name);
        let devices = all.join("devices");
        for folder in ["pci/usb2/sdb/sdb1", "pci/nvme0n1/nvme0n1p2", "virtual/dm-0/slaves/sdb1"] {
            fs::create_dir_all(devices.join(folder)).unwrap();
        }
        let blocks = all.join("blocks");
        fs::create_dir_all(&blocks).unwrap();
        for (name, folder) in [
            ("sdb1", "pci/usb2/sdb/sdb1"),
            ("nvme0n1p2", "pci/nvme0n1/nvme0n1p2"),
            ("dm-0", "virtual/dm-0"),
        ] {
            std::os::unix::fs::symlink(devices.join(folder), blocks.join(name)).unwrap();
        }
        assert!(is_outside(&blocks, Path::new("/dev/nimbtray/sdb1")));
        assert!(is_outside(&blocks, Path::new("/dev/nimbtray/dm-0")));
        assert!(!is_outside(&blocks, Path::new("/dev/nimbtray/nvme0n1p2")));
        // A card in the reader of the computer.
        fs::write(devices.join("pci/nvme0n1/removable"), "1\n").unwrap();
        assert!(is_outside(&blocks, Path::new("/dev/nimbtray/nvme0n1p2")));
        fs::remove_dir_all(&all).unwrap();
    }
}
