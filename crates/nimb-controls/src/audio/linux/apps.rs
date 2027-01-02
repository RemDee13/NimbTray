//! Which application a sound belongs to. The server knows processes and what they say about
//! themselves, and only the desktop knows applications.

use std::{
    collections::HashMap,
    fs,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
    sync::OnceLock,
};

use super::server::Snapshot;
use crate::audio::pulse::Stream;

/// An application as the desktop knows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct App {
    pub id: String,
    /// Its entry, or the program where it has none.
    pub path: PathBuf,
    /// It shows web pages.
    pub browses: bool,
}

/// Gets the process, if it is known, and names that the program gives itself, the best one first.
type Find = fn(Option<u32>, &[&str]) -> Option<App>;

static FIND: OnceLock<Find> = OnceLock::new();

/// Tells how to find an application. Without it every program is called like its file.
#[cfg(target_os = "linux")]
pub fn name_apps(find: Find) {
    // A second one would be the same.
    let _ = FIND.set(find);
}

/// What was found stays as long as the sound does, because looking reads files.
#[derive(Default)]
pub(super) struct Apps(HashMap<u32, Option<App>>);

impl Apps {
    /// Nothing for ourselves, for the sounds of the system, and for a program without any name.
    pub(super) fn of(&mut self, now: &Snapshot, stream: &Stream) -> Option<App> {
        self.0.entry(stream.index).or_insert_with(|| find(now, stream)).clone()
    }

    /// Forgets the sounds that have ended.
    pub(super) fn keep(&mut self, streams: &[Stream]) {
        self.0.retain(|index, _| streams.iter().any(|stream| stream.index == *index));
    }
}

/// A short sound that asks for attention, such as the one of a message.
fn is_event(now: &Snapshot, stream: &Stream) -> bool {
    now.about(stream, "media.role") == Some("event")
}

fn is_own(now: &Snapshot, stream: &Stream) -> bool {
    now.about(stream, "application.process.id") == Some(&std::process::id().to_string())
}

fn find(now: &Snapshot, stream: &Stream) -> Option<App> {
    if is_event(now, stream) || is_own(now, stream) {
        return None;
    }
    let process = processes_of(now, stream).first().copied();
    let names = NAMES.iter().filter_map(|name| now.about(stream, name));
    let names: Vec<&str> = names.filter(|name| !name.trim().is_empty()).collect();
    FIND.get().and_then(|find| find(process, &names)).or_else(|| {
        let id = names.iter().find(|name| !name.contains('/'))?;
        Some(App { id: (*id).to_owned(), path: PathBuf::from(id), browses: false })
    })
}

/// Where the name of an application can be. A sandbox says it for sure.
const NAMES: [&str; 6] = [
    "pipewire.access.portal.app_id",
    "application.id",
    "application.desktop",
    "application.process.binary",
    "application.icon_name",
    "application.name",
];

/// The processes behind a sound. A program in a sandbox knows itself by another number.
pub(super) fn processes_of(now: &Snapshot, stream: &Stream) -> Vec<u32> {
    let said = now.about(stream, "application.process.id").and_then(|id| id.parse().ok());
    let binary = now.about(stream, "application.process.binary");
    let binary = binary.and_then(|path| Path::new(path).file_name()?.to_str());
    let is_it = |process: &u32| binary.is_none_or(|binary| runs(*process, binary));
    match said.filter(is_it) {
        Some(process) => vec![process],
        None => binary.map(running).unwrap_or_default(),
    }
}

fn runs(process: u32, binary: &str) -> bool {
    let Ok(path) = fs::read_link(format!("/proc/{process}/exe")) else { return false };
    let name = path.file_name().and_then(|name| name.to_str()).unwrap_or_default();
    // An update has replaced its file.
    name.strip_suffix(" (deleted)").unwrap_or(name) == binary
}

/// Those of this user that run this program.
fn running(binary: &str) -> Vec<u32> {
    let Ok(own) = fs::metadata("/proc/self") else { return Vec::new() };
    let entries = fs::read_dir("/proc").into_iter().flatten().flatten();
    let ours = entries.filter(|entry| entry.metadata().is_ok_and(|about| about.uid() == own.uid()));
    let processes = ours.filter_map(|entry| entry.file_name().to_str()?.parse().ok());
    processes.filter(|process| runs(*process, binary)).collect()
}
