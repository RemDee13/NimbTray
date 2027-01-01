//! Notifications of the kernel. They are for single folders, so each folder inside gets its own, also
//! one that comes later. Nothing runs until something is written.

use std::{
    collections::HashMap,
    ffi::CString,
    fs::{self, File},
    io::{self, PipeReader, PipeWriter, Read},
    os::{
        fd::{AsRawFd, FromRawFd},
        unix::ffi::OsStrExt,
    },
    path::{Path, PathBuf},
    sync::Arc,
    thread::{self, JoinHandle},
    time::Duration,
};

use super::OnChange;

/// During which further changes are reported together.
const LATENCY: Duration = Duration::from_secs(3);
/// The tools put a few folders into each other. A link could lead around in a circle.
const DEPTH: usize = 8;
const NEWS: u32 = libc::IN_CREATE | libc::IN_MODIFY | libc::IN_MOVED_TO | libc::IN_DELETE;
/// Before the name in each notification.
const HEAD: usize = size_of::<libc::inotify_event>();

pub(super) struct Watch {
    /// The thread ends when this is gone.
    stop: Option<PipeWriter>,
    thread: Option<JoinHandle<()>>,
}

/// A folder that does not exist cannot be followed and is left out.
pub(super) fn watch(folders: &[PathBuf], on_change: &OnChange) -> Vec<Watch> {
    let mut news = match News::new() {
        Ok(news) => news,
        Err(error) => {
            nimb_core::log_error!("the folders of the AI tools cannot be followed: {error}");
            return Vec::new();
        }
    };
    for folder in folders {
        news.follow(folder, DEPTH);
    }
    if news.folders.is_empty() {
        return Vec::new();
    }
    Watch::new(news, Arc::clone(on_change)).into_iter().collect()
}

impl Watch {
    fn new(mut news: News, on_change: OnChange) -> io::Result<Self> {
        let (end, stop) = io::pipe()?;
        let work = move || {
            while news.wait(&end, None) {
                // The first change is told at once, and what follows in a moment goes together.
                if news.read() {
                    on_change();
                    if !news.rest(&end) {
                        return;
                    }
                }
            }
        };
        let thread = thread::Builder::new().name("nimbtray-news".into()).spawn(work)?;
        Ok(Self { stop: Some(stop), thread: Some(thread) })
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        drop(self.stop.take());
        if let Some(thread) = self.thread.take()
            // A callback may drop its own watch. The thread then ends by itself.
            && thread.thread().id() != thread::current().id()
        {
            let _ = thread.join();
        }
    }
}

struct News {
    file: File,
    folders: HashMap<i32, (PathBuf, usize)>,
}

impl News {
    fn new() -> io::Result<Self> {
        // SAFETY: a plain system call.
        let file = unsafe { libc::inotify_init1(libc::IN_CLOEXEC | libc::IN_NONBLOCK) };
        if file < 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: the file was just opened, and nobody else has it.
        let file = unsafe { File::from_raw_fd(file) };
        Ok(Self { file, folders: HashMap::new() })
    }

    fn follow(&mut self, folder: &Path, depth: usize) {
        let Ok(path) = CString::new(folder.as_os_str().as_bytes()) else { return };
        let what = NEWS | libc::IN_ONLYDIR | libc::IN_DONT_FOLLOW;
        // SAFETY: the path ends with a zero and lives until the call returns.
        let id = unsafe { libc::inotify_add_watch(self.file.as_raw_fd(), path.as_ptr(), what) };
        if id < 0 {
            // It is not there, or the user follows too many folders already.
            return;
        }
        self.folders.insert(id, (folder.to_owned(), depth));
        let inside = fs::read_dir(folder).into_iter().flatten().flatten().filter(|_| depth > 0);
        for entry in inside.filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir())) {
            self.follow(&entry.path(), depth - 1);
        }
    }

    /// Sleeps until there is something to read. `false` if the watch is over.
    fn wait(&self, end: &PipeReader, longest: Option<Duration>) -> bool {
        let longest = longest.map_or(-1, |longest| longest.as_millis().try_into().unwrap_or(-1));
        loop {
            let mut wait = [
                libc::pollfd { fd: end.as_raw_fd(), events: libc::POLLIN, revents: 0 },
                libc::pollfd { fd: self.file.as_raw_fd(), events: libc::POLLIN, revents: 0 },
            ];
            // After a change only the end matters for a moment.
            let count = if longest < 0 { 2 } else { 1 };
            // SAFETY: both files are open as long as the call lasts, and the length is right.
            let found = unsafe { libc::poll(wait.as_mut_ptr(), count, longest) };
            if found >= 0 {
                return wait[0].revents == 0;
            }
            if io::Error::last_os_error().kind() != io::ErrorKind::Interrupted {
                return false;
            }
        }
    }

    fn rest(&self, end: &PipeReader) -> bool {
        self.wait(end, Some(LATENCY))
    }

    /// Takes everything that has happened, and follows the new folders. Whether it matters.
    fn read(&mut self) -> bool {
        let mut buffer = [0_u8; 4096];
        let mut matters = false;
        while let Ok(length @ 1..) = self.file.read(&mut buffer) {
            let mut rest = &buffer[..length];
            while let Some((head, after)) = rest.split_at_checked(HEAD) {
                let number = |at: usize| {
                    let bytes = head[at..at + 4].try_into().unwrap_or_default();
                    u32::from_ne_bytes(bytes)
                };
                // The folder, what has happened, a number for renaming, the length of the name.
                let (id, what, room) = (number(0).cast_signed(), number(4), number(12) as usize);
                let Some((name, after)) = after.split_at_checked(room) else { break };
                rest = after;
                if what & libc::IN_IGNORED != 0 {
                    self.folders.remove(&id);
                    continue;
                }
                matters = true;
                let is_new = what & (libc::IN_CREATE | libc::IN_MOVED_TO) != 0;
                if is_new && what & libc::IN_ISDIR != 0 {
                    let end = name.iter().position(|byte| *byte == 0).unwrap_or(name.len());
                    let name = Path::new(std::ffi::OsStr::from_bytes(&name[..end]));
                    let above = self.folders.get(&id).filter(|(_, depth)| *depth > 0);
                    if let Some((folder, depth)) =
                        above.map(|(folder, depth)| (folder.join(name), depth - 1))
                    {
                        self.follow(&folder, depth);
                    }
                }
            }
        }
        matters
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::sync::mpsc;

    use super::*;

    #[test]
    fn a_folder_that_comes_later_is_followed() {
        let folder = std::env::temp_dir().join(format!("nimb-news-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let (sender, changes) = mpsc::channel();
        let change: OnChange = Arc::new(move || {
            let _ = sender.send(());
        });
        let watches = watch(std::slice::from_ref(&folder), &change);

        let deep = folder.join("project/session");
        fs::create_dir_all(&deep).unwrap();
        changes.recv_timeout(Duration::from_secs(10)).unwrap();
        // What belongs to the new folders is over by then.
        thread::sleep(2 * LATENCY);
        while changes.try_recv().is_ok() {}

        fs::write(deep.join("log"), "1").unwrap();
        changes.recv_timeout(Duration::from_secs(10)).unwrap();
        drop(watches);
        fs::remove_dir_all(&folder).unwrap();
    }
}
