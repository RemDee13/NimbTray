//! The packages on this computer: what is there, and how another one comes.
//!
//! Each package is a folder of its own. It gets its name only when all files are there and every
//! sum is right, so a download that has stopped leaves nothing that looks like a package.

use std::{
    fs::{self, File},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};

use flate2::read::GzDecoder;

use crate::{process::lock, sha256::Sha256};

const RELEASES: &str = "https://github.com/RemDee13/NimbTray/releases/download/";
/// Beside the files of a package: the name, the size and the sum of each.
const LIST: &str = "list";
/// What is not whole yet.
const NEW: &str = ".new";
/// What makes room for a newer version.
const OLD: &str = ".old";
const CONNECT: &str = "10";
/// A line that brings less than this many bytes per second for so many seconds is gone.
const SLOWEST: &str = "1000";
const SILENCE: &str = "30";
/// `curl` ends with these when it does not find the server or cannot reach it, and when the line
/// breaks.
const NO_LINE: [i32; 10] = [5, 6, 7, 16, 18, 28, 35, 52, 56, 92];

/// What belongs together, such as the files of one package. It is known by its `code`.
#[derive(Debug, PartialEq, Eq)]
pub struct Package {
    pub code: &'static str,
    pub files: Vec<Part>,
}

/// A file of a package.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Part {
    pub name: String,
    /// As it comes, in bytes.
    pub packed: u64,
    pub size: u64,
    /// SHA-256 of what is inside.
    pub sum: &'static str,
}

impl Package {
    /// How much is downloaded, in bytes.
    pub fn download(&self) -> u64 {
        self.files.iter().map(|file| file.packed).sum()
    }

    /// How much room it needs, in bytes.
    pub fn size(&self) -> u64 {
        self.files.iter().map(|file| file.size).sum()
    }
}

/// The package that this version of the program knows by this name, or by one like it.
pub type Find = fn(&str) -> Option<&'static Package>;

#[derive(Debug, Clone)]
pub struct Store {
    folder: PathBuf,
    /// Ends with a slash.
    server: String,
    find: Find,
}

/// A package on this computer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Installed {
    pub code: String,
    /// In bytes.
    pub size: u64,
    /// This version of the program knows newer files.
    pub is_old: bool,
}

/// Why a package did not come.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Trouble {
    Offline,
    /// Bytes.
    NoRoom {
        needed: u64,
        free: u64,
    },
    Failed,
    /// Nobody wants it any more.
    Stopped,
}

/// Ends a download at once, also from another thread.
#[derive(Debug, Clone, Default)]
pub struct Stop(Arc<Mutex<(bool, Option<Child>)>>);

impl Stop {
    pub fn now(&self) {
        let mut state = lock(&self.0);
        state.0 = true;
        end(&mut state.1);
    }

    fn is_now(&self) -> bool {
        lock(&self.0).0
    }

    /// Keeps the process, unless it is too late for it.
    fn keep(&self, child: Child) {
        let mut state = lock(&self.0);
        state.1 = Some(child);
        if state.0 {
            end(&mut state.1);
        }
    }

    /// How the process has ended. Its output is closed already.
    fn wait(&self) -> Option<i32> {
        lock(&self.0).1.take()?.wait().ok()?.code()
    }
}

fn end(child: &mut Option<Child>) {
    if let Some(mut child) = child.take() {
        // Both fail only when the process has already ended.
        let _ = child.kill();
        let _ = child.wait();
    }
}

impl Store {
    /// The files are in this `release` of the program.
    pub fn new(folder: PathBuf, release: &str, find: Find) -> Self {
        Self { folder, server: format!("{RELEASES}{release}/"), find }
    }

    /// Takes the files from somewhere else, for a trial. The sums stay the same.
    pub fn from(self, server: String) -> Self {
        Self { server, ..self }
    }

    pub fn folder(&self) -> &Path {
        &self.folder
    }

    /// Forgets what a download has left that did not come to its end.
    pub fn tidy(&self) {
        for entry in fs::read_dir(&self.folder).into_iter().flatten().flatten() {
            let name = entry.file_name();
            let is_rest =
                name.to_str().is_some_and(|name| [NEW, OLD].iter().any(|end| name.ends_with(end)));
            if is_rest && let Err(error) = fs::remove_dir_all(entry.path()) {
                nimb_core::log_error!("cannot remove a part of a package: {error}");
            }
        }
    }

    /// What is there, by its code.
    pub fn installed(&self) -> Vec<Installed> {
        let entries = fs::read_dir(&self.folder).into_iter().flatten().flatten();
        let codes = entries.filter_map(|entry| entry.file_name().into_string().ok());
        let mut all: Vec<_> = codes.filter_map(|code| self.look_at(code)).collect();
        all.sort_by(|one, other| one.code.cmp(&other.code));
        all
    }

    /// The folder of a package, if it is here.
    pub fn place_of(&self, code: &str) -> Option<PathBuf> {
        let code = (self.find)(code)?.code;
        self.look_at(code.to_owned()).map(|_| self.folder.join(code))
    }

    /// `None` if something is missing. The sums were checked when it came.
    fn look_at(&self, code: String) -> Option<Installed> {
        if code.ends_with(NEW) || code.ends_with(OLD) {
            return None;
        }
        let folder = self.folder.join(&code);
        let list = fs::read_to_string(folder.join(LIST)).ok()?;
        let mut size = 0;
        for line in list.lines() {
            let mut words = line.split(' ');
            let (name, length) = (words.next()?, words.next()?.parse::<u64>().ok()?);
            if fs::metadata(folder.join(name)).ok()?.len() != length {
                return None;
            }
            size += length;
        }
        let known = (self.find)(&code).filter(|package| package.code == code);
        let is_old = known.is_some_and(|package| list_of(package) != list);
        (size > 0).then_some(Installed { code, size, is_old })
    }

    pub fn remove(&self, code: &str) -> io::Result<()> {
        // Under another name first, so that nothing half removed looks like a package.
        let (folder, old) = (self.folder.join(code), self.folder.join(format!("{code}{OLD}")));
        remove(&old)?;
        fs::rename(folder, &old)?;
        remove(&old)
    }

    /// Downloads a package and tells how many bytes have come so far. It takes as long as it
    /// takes, so ask on a thread of its own.
    pub fn get(
        &self,
        package: &Package,
        stop: &Stop,
        heard: &mut dyn FnMut(u64),
    ) -> Result<(), Trouble> {
        let [new, old] = [NEW, OLD].map(|end| self.folder.join(format!("{}{end}", package.code)));
        let done = self.get_into(&new, package, stop, heard).and_then(|()| {
            let folder = self.folder.join(package.code);
            let put = || {
                remove(&old)?;
                if folder.exists() {
                    fs::rename(&folder, &old)?;
                }
                fs::rename(&new, &folder)
            };
            put().map_err(report)
        });
        for rest in [&new, &old] {
            if let Err(error) = remove(rest) {
                nimb_core::log_error!("cannot remove a part of a package: {error}");
            }
        }
        if stop.is_now() { done.map_err(|_| Trouble::Stopped) } else { done }
    }

    fn get_into(
        &self,
        folder: &Path,
        package: &Package,
        stop: &Stop,
        heard: &mut dyn FnMut(u64),
    ) -> Result<(), Trouble> {
        remove(folder).map_err(report)?;
        fs::create_dir_all(folder).map_err(report)?;
        let needed = package.size();
        let room = |needed| match nimb_system::free_space(folder) {
            Some(free) if free < needed => Err(Trouble::NoRoom { needed, free }),
            _ => Ok(()),
        };
        room(needed)?;
        let mut before = 0;
        for file in &package.files {
            if stop.is_now() {
                return Err(Trouble::Stopped);
            }
            let address = format!("{}{}-{}.gz", self.server, package.code, file.name);
            let got = self.file(&address, &folder.join(&file.name), file, stop, &mut |bytes| {
                heard(before + bytes.min(file.packed));
            });
            if let Err(trouble) = got {
                // Something else may have filled the disk meanwhile.
                room(needed)?;
                return Err(trouble);
            }
            before += file.packed;
            heard(before);
        }
        fs::write(folder.join(LIST), list_of(package)).map_err(report)
    }

    fn file(
        &self,
        address: &str,
        path: &Path,
        file: &Part,
        stop: &Stop,
        heard: &mut dyn FnMut(u64),
    ) -> Result<(), Trouble> {
        let mut child = self.curl(address)?.spawn().map_err(report)?;
        let output = child.stdout.take().ok_or(Trouble::Failed)?;
        stop.keep(child);
        let mut sink = File::create(path).map_err(report)?;
        let packed = Counted { inner: output, bytes: 0, heard };
        let unpacked = copy(GzDecoder::new(packed), &mut sink, file.size);
        let sum = match unpacked {
            Ok(sum) => sum,
            Err(error) => {
                // It has ended with a reason, or it is still sending something useless.
                let code = stop.finish();
                return Err(if code.is_some_and(|code| NO_LINE.contains(&code)) {
                    Trouble::Offline
                } else {
                    if !stop.is_now() {
                        nimb_core::log_error!("cannot download {address}: {error}, curl: {code:?}");
                    }
                    Trouble::Failed
                });
            }
        };
        match stop.wait() {
            Some(0) if sum == file.sum => sink.sync_all().map_err(report),
            Some(code) if NO_LINE.contains(&code) => Err(Trouble::Offline),
            code => {
                nimb_core::log_error!(
                    "{address} is not the file that was expected, curl: {code:?}"
                );
                Err(Trouble::Failed)
            }
        }
    }

    fn curl(&self, address: &str) -> Result<Command, Trouble> {
        let curl = if cfg!(windows) {
            let root = std::env::var_os("SystemRoot").ok_or(Trouble::Failed)?;
            PathBuf::from(root).join("System32").join("curl.exe")
        } else {
            "/usr/bin/curl".into()
        };
        let protocol = if self.server.starts_with("https:") { "=https" } else { "=file,http" };
        let mut command = Command::new(curl);
        command
            // First, so that no settings file of the user is read.
            .arg("-q")
            .args(["--silent", "--fail", "--location", "--max-redirs", "5", "--tlsv1.2"])
            .args(["--proto", protocol, "--proto-redir", protocol])
            .args(["--connect-timeout", CONNECT])
            .args(["--speed-limit", SLOWEST, "--speed-time", SILENCE])
            .args(["--user-agent", "NimbTray", "--url", address])
            // Neither a proxy nor anything else from the environment of the user.
            .env_clear()
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        #[cfg(windows)]
        crate::process::hide(&mut command);
        Ok(command)
    }
}

impl Stop {
    /// How a process has ended whose output was no use. One that still runs is ended.
    fn finish(&self) -> Option<i32> {
        // It closes its output a moment before it ends. On a busy computer that moment is long.
        let patience = Instant::now() + Duration::from_secs(3);
        loop {
            // Not for the whole time, because the user may stop it meanwhile.
            let mut state = lock(&self.0);
            let ended = state.1.as_mut().and_then(|child| child.try_wait().transpose());
            if state.1.is_none() || ended.is_some() || Instant::now() >= patience {
                end(&mut state.1);
                return ended?.ok()?.code();
            }
            drop(state);
            thread::sleep(Duration::from_millis(10));
        }
    }
}

fn remove(folder: &Path) -> io::Result<()> {
    match fs::remove_dir_all(folder) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

fn report(error: io::Error) -> Trouble {
    nimb_core::log_error!("cannot get a package: {error}");
    Trouble::Failed
}

fn list_of(package: &Package) -> String {
    let line = |file: &Part| format!("{} {} {}\n", file.name, file.size, file.sum);
    package.files.iter().map(line).collect()
}

/// Copies a file of a known size and returns its sum. More than that is another file.
fn copy(mut from: impl Read, to: &mut File, size: u64) -> io::Result<String> {
    let mut sum = Sha256::new();
    let mut buffer = vec![0; 64 * 1024];
    let mut left = size;
    loop {
        let count = match from.read(&mut buffer) {
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            count => count?,
        };
        if count == 0 {
            return Ok(sum.finish());
        }
        left = left.checked_sub(count as u64).ok_or(io::ErrorKind::FileTooLarge)?;
        sum.update(&buffer[..count]);
        to.write_all(&buffer[..count])?;
    }
}

struct Counted<'a, R> {
    inner: R,
    bytes: u64,
    heard: &'a mut dyn FnMut(u64),
}

impl<R: Read> Read for Counted<'_, R> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let count = self.inner.read(buffer)?;
        self.bytes += count as u64;
        (self.heard)(self.bytes);
        Ok(count)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::sync::{
        LazyLock,
        atomic::{AtomicU32, Ordering},
    };

    use flate2::{Compression, write::GzEncoder};

    use super::*;

    /// A folder that goes away with the test.
    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            static COUNT: AtomicU32 = AtomicU32::new(0);
            let count = COUNT.fetch_add(1, Ordering::Relaxed);
            let name = format!("nimb-extras-{}-{name}-{count}", std::process::id());
            let folder = std::env::temp_dir().join(name);
            fs::create_dir_all(&folder).unwrap();
            Self(folder)
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn sum(bytes: &[u8]) -> &'static str {
        let mut sum = Sha256::new();
        sum.update(bytes);
        sum.finish().leak()
    }

    /// What the program knows: other files than those of the tests.
    fn known(code: &str) -> Option<&'static Package> {
        static KNOWN: LazyLock<Package> =
            LazyLock::new(|| Package { code: "el", files: Vec::new() });
        ["el", "el-GR"].contains(&code).then_some(&*KNOWN)
    }

    /// A package of two small files, packed in a folder that stands for the server.
    fn publish(server: &Path, contents: [&[u8]; 2]) -> Package {
        let files = ["from-model", "to-model"].into_iter().zip(contents).map(|(name, bytes)| {
            let mut packed = GzEncoder::new(Vec::new(), Compression::default());
            packed.write_all(bytes).unwrap();
            let packed = packed.finish().unwrap();
            fs::write(server.join(format!("el-{name}.gz")), &packed).unwrap();
            let (packed, size) = (packed.len() as u64, bytes.len() as u64);
            Part { name: name.to_owned(), packed, size, sum: sum(bytes) }
        });
        Package { code: "el", files: files.collect() }
    }

    fn there(own: &Folder) -> Store {
        Store::new(own.0.join("packages"), "packages-1", known)
    }

    fn store(own: &Folder, server: &Folder) -> Store {
        let path = server.0.to_str().unwrap().replace('\\', "/");
        let path = if path.starts_with('/') { path } else { format!("/{path}") };
        there(own).from(format!("file://{path}/"))
    }

    fn names(folder: &Path) -> Vec<String> {
        let entries = fs::read_dir(folder).into_iter().flatten().flatten();
        entries.map(|entry| entry.file_name().into_string().unwrap()).collect()
    }

    #[test]
    fn a_package_comes_and_goes() {
        let (own, server) = (Folder::new("own"), Folder::new("server"));
        let store = store(&own, &server);
        assert!(store.installed().is_empty());
        let big = vec![7; 300_000];
        let package = publish(&server.0, [&big, b"two"]);
        let mut heard = Vec::new();
        assert_eq!(store.get(&package, &Stop::default(), &mut |all| heard.push(all)), Ok(()));
        assert_eq!(heard.last(), Some(&package.download()));
        assert!(heard.is_sorted());
        assert_eq!(fs::read(store.folder().join("el/from-model")).unwrap(), big);
        // The program knows other files, so this one is an old version.
        let there = Installed { code: "el".to_owned(), size: package.size(), is_old: true };
        assert_eq!(store.installed(), [there]);
        assert!(store.place_of("el-GR").is_some() && store.place_of("ru").is_none());

        // A newer version takes its place.
        let package = publish(&server.0, [b"three", b"four"]);
        assert_eq!(store.get(&package, &Stop::default(), &mut |_| {}), Ok(()));
        assert_eq!(fs::read(store.folder().join("el/to-model")).unwrap(), b"four");
        assert_eq!(names(store.folder()), ["el"]);

        store.remove("el").unwrap();
        assert!(names(store.folder()).is_empty());
        assert!(store.remove("el").is_err());
    }

    #[test]
    fn a_wrong_file_is_no_package() {
        let (own, server) = (Folder::new("own"), Folder::new("server"));
        let store = store(&own, &server);
        let good = publish(&server.0, [b"one", b"two"]);
        assert_eq!(store.get(&good, &Stop::default(), &mut |_| {}), Ok(()));
        let get = |package: &Package| store.get(package, &Stop::default(), &mut |_| {});
        // Another sum, a longer file, a file that is not packed, and none at all.
        let mut other = publish(&server.0, [b"one", b"six"]);
        other.files[1].sum = good.files[1].sum;
        assert_eq!(get(&other), Err(Trouble::Failed));
        other.files[1].size = 2;
        assert_eq!(get(&other), Err(Trouble::Failed));
        fs::write(server.0.join("el-to-model.gz"), b"not found").unwrap();
        assert_eq!(get(&other), Err(Trouble::Failed));
        fs::remove_file(server.0.join("el-to-model.gz")).unwrap();
        assert_eq!(get(&other), Err(Trouble::Failed));
        // The one from before is still whole.
        assert_eq!(names(store.folder()), ["el"]);
        assert_eq!(fs::read(store.folder().join("el/to-model")).unwrap(), b"two");
    }

    #[test]
    fn a_package_that_lost_a_file_is_gone() {
        let (own, server) = (Folder::new("own"), Folder::new("server"));
        let store = store(&own, &server);
        let package = publish(&server.0, [b"one", b"two"]);
        store.get(&package, &Stop::default(), &mut |_| {}).unwrap();
        fs::write(store.folder().join("el/to-model"), b"longer").unwrap();
        assert!(store.installed().is_empty());
        fs::create_dir_all(store.folder().join("ru.new")).unwrap();
        fs::create_dir_all(store.folder().join("de.old")).unwrap();
        store.tidy();
        assert_eq!(names(store.folder()), ["el"]);
    }

    #[test]
    fn more_than_the_disk_can_hold_is_not_begun() {
        let (own, server) = (Folder::new("own"), Folder::new("server"));
        let store = store(&own, &server);
        let mut package = publish(&server.0, [b"one", b"two"]);
        package.files[0].size = u64::MAX / 2;
        let trouble = store.get(&package, &Stop::default(), &mut |_| {}).unwrap_err();
        assert!(matches!(trouble, Trouble::NoRoom { needed, .. } if needed == package.size()));
        assert!(names(store.folder()).is_empty());
    }

    #[test]
    fn a_download_ends_at_once() {
        // It takes the connection and never says a word.
        let silent = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let (own, server) = (Folder::new("own"), Folder::new("server"));
        let package = publish(&server.0, [b"one", b"two"]);
        let address = format!("http://{}/", silent.local_addr().unwrap());
        let store = there(&own).from(address);
        let stop = Stop::default();
        let own = stop.clone();
        let ends = thread::spawn(move || {
            thread::sleep(Duration::from_millis(300));
            own.now();
        });
        let start = Instant::now();
        assert_eq!(store.get(&package, &stop, &mut |_| {}), Err(Trouble::Stopped));
        assert!(start.elapsed() < Duration::from_secs(5));
        ends.join().unwrap();
        assert!(names(store.folder()).is_empty());
        // Nor does it begin after that.
        assert_eq!(store.get(&package, &stop, &mut |_| {}), Err(Trouble::Stopped));
    }

    /// As on a computer that has much to do.
    #[cfg(unix)]
    #[test]
    fn a_process_may_take_its_time_to_end() {
        let stop = Stop::default();
        let slow = ["-c", "exec >&-; sleep 0.6; exit 7"];
        stop.keep(Command::new("/bin/sh").args(slow).spawn().unwrap());
        assert_eq!(stop.finish(), Some(7));
        assert_eq!(stop.finish(), None);
    }

    #[test]
    fn a_server_that_cannot_be_reached_is_no_internet() {
        let (own, server) = (Folder::new("own"), Folder::new("server"));
        let package = publish(&server.0, [b"one", b"two"]);
        // Nobody listens there any more.
        let closed = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap();
        let store = there(&own).from(format!("http://{closed}/"));
        let trouble = store.get(&package, &Stop::default(), &mut |_| {});
        assert_eq!(trouble, Err(Trouble::Offline));
    }
}
