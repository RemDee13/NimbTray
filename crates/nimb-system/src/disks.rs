//! The disks that a user knows by name: inside the computer, plugged in and in the network.
//!
//! A server that does not answer can block a question about its disk for a minute. Disks in the
//! network are therefore asked by a thread of their own, and never by two at a time.

use std::{
    path::{Path, PathBuf},
    sync::{Mutex, MutexGuard, PoisonError},
    thread,
    time::{Duration, Instant},
};

use crate::{DiskUse, backend::volumes};

/// Between two questions to the servers.
const NETWORK_EVERY: Duration = Duration::from_secs(30);

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum DiskKind {
    Internal,
    External,
    Network,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Disk {
    /// Where its files are.
    pub path: PathBuf,
    pub name: String,
    pub kind: DiskKind,
    /// `None` until a disk in the network has answered.
    pub room: Option<DiskUse>,
}

/// Lists the disks when asked. What does not change is remembered between two lists.
#[derive(Default)]
pub struct Disks {
    volumes: volumes::Volumes,
}

impl Disks {
    pub fn new() -> Self {
        Self::default()
    }

    /// The disk of the system is the first one. Partitions of the system and images of disks are
    /// left out.
    pub fn list(&mut self, network: bool) -> Vec<Disk> {
        let mut disks = self.volumes.list();
        if network {
            ask_servers(&mut disks);
        } else {
            disks.retain(|disk| disk.kind != DiskKind::Network);
        }
        // The rest keeps its order when something is plugged in or renamed.
        if let [_, others @ ..] = &mut *disks {
            others.sort_by(|a, b| {
                let key = |disk: &Disk| (disk.kind, disk.name.to_lowercase());
                key(a).cmp(&key(b)).then_with(|| a.path.cmp(&b.path))
            });
        }
        disks
    }
}

/// Bytes that are free where this folder is, which has to exist.
pub fn free_space(folder: &Path) -> Option<u64> {
    volumes::free(folder)
}

#[derive(Default)]
struct Servers {
    busy: bool,
    asked: Option<Instant>,
    /// Whom, also when no answer came.
    whom: Vec<PathBuf>,
    answers: Vec<(PathBuf, volumes::Answer)>,
}

static SERVERS: Mutex<Servers> =
    Mutex::new(Servers { busy: false, asked: None, whom: Vec::new(), answers: Vec::new() });

fn servers() -> MutexGuard<'static, Servers> {
    SERVERS.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Fills in what the servers said last, and asks them again when that is old.
fn ask_servers(disks: &mut [Disk]) {
    let paths: Vec<PathBuf> = disks
        .iter()
        .filter(|disk| disk.kind == DiskKind::Network)
        .map(|disk| disk.path.clone())
        .collect();
    let mut servers = servers();
    if paths.is_empty() {
        servers.answers.clear();
        servers.whom.clear();
        return;
    }
    for disk in disks.iter_mut().filter(|disk| disk.kind == DiskKind::Network) {
        if let Some((_, answer)) = servers.answers.iter().find(|(path, _)| *path == disk.path) {
            answer.fill(disk);
        }
    }
    let is_new = paths.iter().any(|path| !servers.whom.contains(path));
    let is_old = servers.asked.is_none_or(|asked| asked.elapsed() >= NETWORK_EVERY);
    if servers.busy || !(is_old || is_new) {
        return;
    }
    servers.asked = Some(Instant::now());
    servers.whom.clone_from(&paths);
    let ask = move || {
        for path in &paths {
            keep(path, volumes::ask(path));
        }
        self::servers().busy = false;
    };
    servers.busy = thread::Builder::new().name("network disks".into()).spawn(ask).is_ok();
}

fn keep(path: &Path, answer: Option<volumes::Answer>) {
    let mut servers = servers();
    servers.answers.retain(|(known, _)| known != path);
    if let Some(answer) = answer {
        servers.answers.push((path.to_owned(), answer));
    }
}

#[cfg(all(test, any(target_os = "macos", windows)))]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::Sampler;

    #[test]
    fn the_disk_of_the_system_comes_first() {
        let mut disks = Disks::new();
        let list = disks.list(false);
        let (first, system) = (&list[0], Sampler::new().disk().unwrap());
        assert_eq!(first.kind, DiskKind::Internal);
        assert!(!first.name.is_empty() && !first.name.contains('/'), "{}", first.name);
        assert_eq!(first.room.unwrap().total, system.total);
        assert!(list.iter().all(|disk| disk.kind != DiskKind::Network));
        assert!(list.iter().all(|disk| disk.room.is_some_and(|room| room.total > 0)));
        let same = |list: &[Disk]| list.iter().map(|disk| disk.path.clone()).collect::<Vec<_>>();
        assert_eq!(same(&disks.list(false)), same(&list), "what is remembered says the same");
    }
}
