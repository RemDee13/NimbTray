//! A small process that holds programs back, and lets them go again whatever happens to the app.
//!
//! A program that is held back would stay so after a crash, and one that is paused would hang. So
//! neither is done by the app itself. This process waits for the end of the app and then takes
//! everything back. Without a program that gets a share it never wakes up in between.
//!
//! Each line that it reads is everything that is wanted from now on.

use std::{
    fs::{self, File},
    io::{self, BufRead, BufReader, Read, Seek, Write},
    path::Path,
    process::{ChildStdin, Command, Stdio},
    sync::mpsc::{self, Receiver, RecvTimeoutError},
    thread,
    time::{Duration, Instant, SystemTime},
};

use nimb_core::{
    files,
    load::{Id, Limit, left_behind},
};

use crate::programs::{self, Programs};

/// The first argument of the process. The folder follows.
pub const ARGUMENT: &str = "--hold-back";
/// Names what is held, also after a crash of both.
const FILE: &str = "held-back";
/// Short enough that a program that is paused in between still looks alive.
const PERIOD: Duration = Duration::from_millis(100);
/// While a program needs less than it may have, a look now and then is enough.
const QUIET_PERIOD: Duration = Duration::from_millis(500);
/// The part of a period in which a program works at least.
const LEAST: f32 = 0.02;

/// What to do with one process.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Order {
    pub id: Id,
    pub limit: Limit,
    /// Processes with the same number share one share.
    pub program: u32,
}

/// Programs are held back while this lives.
pub struct Holder {
    /// It ends by itself when nobody can write to it any more.
    input: ChildStdin,
    told: Vec<Order>,
}

impl Holder {
    /// Starts `program`, which has to call [`hold`]. `ended` is called on another thread if the
    /// process ends, also when nobody wanted it to.
    pub fn new(
        program: &Path,
        folder: &Path,
        ended: impl FnOnce() + Send + 'static,
    ) -> io::Result<Self> {
        let mut command = Command::new(program);
        command.arg(ARGUMENT).arg(folder).stdin(Stdio::piped()).stdout(Stdio::piped());
        // What ends the group of the app must not end the one that cleans up after it.
        #[cfg(unix)]
        std::os::unix::process::CommandExt::process_group(&mut command, 0);
        let mut child = command.spawn()?;
        let (input, output) = (child.stdin.take(), child.stdout.take());
        let input = input.ok_or(io::ErrorKind::BrokenPipe)?;
        thread::Builder::new().name("holder".into()).stack_size(64 * 1024).spawn(move || {
            // It never writes, so this waits for its end.
            if let Some(mut output) = output {
                let _ = output.read(&mut [0]);
            }
            let _ = child.wait();
            ended();
        })?;
        Ok(Self { input, told: Vec::new() })
    }

    /// From now on exactly this is held back.
    pub fn set(&mut self, orders: &[Order]) -> io::Result<()> {
        if self.told == orders {
            return Ok(());
        }
        self.input.write_all(write(orders).as_bytes())?;
        self.told = orders.to_vec();
        Ok(())
    }

    /// Everything that it was told last.
    pub fn told(&self) -> &[Order] {
        &self.told
    }
}

fn write(orders: &[Order]) -> String {
    let word = |order: &Order| {
        let Order { id, limit, program } = order;
        format!("{}:{}:{}:{program}", id.number, id.started, u32::from(*limit))
    };
    orders.iter().map(word).collect::<Vec<_>>().join(" ") + "\n"
}

fn read(line: &str) -> Vec<Order> {
    let order = |word: &str| {
        let mut numbers = word.split(':');
        Some(Order {
            id: Id {
                number: numbers.next()?.parse().ok()?,
                started: numbers.next()?.parse().ok()?,
            },
            limit: numbers.next()?.parse::<u32>().ok()?.into(),
            program: numbers.next()?.parse().ok()?,
        })
    };
    line.split_whitespace().filter_map(order).collect()
}

/// An earlier run has ended together with its process, so nobody has cleaned up.
pub fn is_left_over(folder: &Path) -> bool {
    File::open(folder.join(FILE)).is_ok_and(|file| {
        file.metadata().is_ok_and(|file| file.len() > 0) && file.try_lock().is_ok()
    })
}

/// Lets go what `orders` name, and their children. For an app whose process has ended too early.
pub fn release(orders: &[Order]) {
    let held: Vec<_> = orders.iter().map(|order| order.id).collect();
    go_on(&paused(orders).collect::<Vec<_>>());
    let since = held.iter().map(|id| id.started).min().unwrap_or(u64::MAX);
    sweep(&held, since, &[]);
}

/// The whole life of the second process. `folder` holds its list.
pub fn hold(folder: &Path) -> io::Result<()> {
    #[cfg(target_os = "macos")]
    for signal in [libc::SIGTERM, libc::SIGINT, libc::SIGHUP] {
        // SAFETY: no handler of ours runs. A signal to all processes with our name ends the app,
        // and then this one has work to do.
        unsafe { libc::signal(signal, libc::SIG_IGN) };
    }
    files::ensure_private_dir(folder)?;
    let cores = thread::available_parallelism().map_or(1, usize::from);
    Keeper::new(&folder.join(FILE), cores)?.run(io::stdin())
}

struct Keeper {
    list: File,
    cores: usize,
    /// When the first program was held back, in microseconds since 1970.
    since: Option<u64>,
    /// All that were ever held.
    held: Vec<Id>,
    /// Those of them that had to stop now and then. The others are stopped only if the user did it.
    paused: Vec<Id>,
    wanted: Vec<Order>,
    shares: Vec<Share>,
}

/// Processes that together get a part of the processor.
struct Share {
    program: u32,
    /// Of the whole processor, from 0 to 1.
    goal: f32,
    members: Vec<Id>,
    /// The part of a period in which they work.
    run: f32,
    worked: Option<(Instant, Duration)>,
}

impl Keeper {
    fn new(path: &Path, cores: usize) -> io::Result<Self> {
        let list = files::ensure_private_file(path)?;
        // The one before may still be letting its programs go.
        list.lock()?;
        let mut this = Self {
            list,
            cores,
            since: None,
            held: Vec::new(),
            paused: Vec::new(),
            wanted: Vec::new(),
            shares: Vec::new(),
        };
        let text = fs::read_to_string(path)?;
        let (since, left) = text.split_once('\n').unwrap_or_default();
        if let Ok(since) = since.parse() {
            let left = read(left);
            this.held = left.iter().map(|order| order.id).collect();
            this.paused = paused(&left).collect();
            this.since = Some(since);
            this.let_go()?;
        }
        Ok(this)
    }

    fn run(mut self, input: impl Read + Send + 'static) -> io::Result<()> {
        let (sender, orders) = mpsc::channel();
        thread::Builder::new().name("orders".into()).stack_size(64 * 1024).spawn(move || {
            for line in BufReader::new(input).lines().map_while(Result::ok) {
                if sender.send(read(&line)).is_err() {
                    break;
                }
            }
        })?;
        loop {
            let next = if self.shares.is_empty() {
                orders.recv().map_err(|_| RecvTimeoutError::Disconnected)
            } else {
                self.period(&orders)
            };
            match next {
                Ok(orders) => self.obey(orders)?,
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return self.let_go(),
            }
        }
    }

    fn obey(&mut self, orders: Vec<Order>) -> io::Result<()> {
        let is_new = |order: &&Order| !self.held.contains(&order.id);
        let new: Vec<_> = orders.iter().filter(is_new).map(|order| order.id).collect();
        let stops: Vec<_> = paused(&orders).filter(|id| !self.paused.contains(id)).collect();
        if !new.is_empty() || !stops.is_empty() {
            for (all, new) in [(&mut self.held, new), (&mut self.paused, stops)] {
                all.retain(|id| programs::is_alive(*id));
                all.extend(new);
            }
            // Before anything happens to them, or a crash in between would leave them so.
            self.remember()?;
        }
        let eases = |orders: &[Order], id: Id| {
            orders.iter().any(|order| order.id == id && order.limit == Limit::Ease)
        };
        for order in &orders {
            if order.limit == Limit::Ease && !eases(&self.wanted, order.id) {
                // It may have ended, or belong to somebody else. The app sees what has happened.
                let _ = programs::ease(order.id, true);
            }
        }
        let gone = self.wanted.iter().any(|order| !eases(&orders, order.id));
        self.wanted = orders;
        if gone {
            let eased = self.wanted.iter().filter(|order| order.limit == Limit::Ease);
            let eased: Vec<_> = eased.map(|order| order.id).collect();
            sweep(&self.held, self.since.unwrap_or(u64::MAX), &eased);
        }
        let mut shares: Vec<Share> = Vec::new();
        for order in &self.wanted {
            let Limit::Share(percent) = order.limit else { continue };
            let known = shares.iter_mut().find(|share| share.program == order.program);
            if let Some(share) = known {
                share.members.push(order.id);
                continue;
            }
            let goal = percent as f32 / 100.0;
            let before = self.shares.iter().find(|share| share.program == order.program);
            // Somewhere to begin. It takes some periods to find the right part.
            let run = before.map_or(0.5, |share| share.run);
            let members = vec![order.id];
            shares.push(Share { program: order.program, goal, members, run, worked: None });
        }
        self.shares = shares;
        if self.wanted.is_empty() {
            self.let_go()?;
        }
        Ok(())
    }

    /// Everybody works for a part of it. Returns early with a new order.
    fn period(&mut self, orders: &Receiver<Vec<Order>>) -> Result<Vec<Order>, RecvTimeoutError> {
        for share in &mut self.shares {
            share.adjust(self.cores);
        }
        let start = Instant::now();
        let wait = |until: Duration| orders.recv_timeout(until.saturating_sub(start.elapsed()));
        if self.shares.iter().all(|share| share.run >= 1.0) {
            return wait(QUIET_PERIOD);
        }
        self.shares.sort_by(|one, other| one.run.total_cmp(&other.run));
        let mut paused = Paused(Vec::new());
        for share in self.shares.iter().filter(|share| share.run < 1.0) {
            match wait(PERIOD.mul_f32(share.run)) {
                Err(RecvTimeoutError::Timeout) => {}
                next => return next,
            }
            for id in &share.members {
                paused.0.push(*id);
                let _ = programs::pause(*id, true);
            }
        }
        let next = wait(PERIOD);
        drop(paused);
        next
    }

    fn remember(&mut self) -> io::Result<()> {
        let since = *self.since.get_or_insert_with(now);
        let limit =
            |id: &Id| if self.paused.contains(id) { Limit::Share(100) } else { Limit::Ease };
        let order = |id: &Id| Order { id: *id, limit: limit(id), program: 0 };
        let orders: Vec<_> = self.held.iter().map(order).collect();
        self.forget()?;
        self.list.write_all(format!("{since}\n{}", write(&orders)).as_bytes())?;
        self.list.sync_data()
    }

    fn forget(&mut self) -> io::Result<()> {
        self.list.set_len(0)?;
        self.list.rewind()
    }

    fn let_go(&mut self) -> io::Result<()> {
        go_on(&self.paused);
        if let Some(since) = self.since.take() {
            sweep(&self.held, since, &[]);
        }
        self.held.clear();
        self.paused.clear();
        self.wanted.clear();
        self.shares.clear();
        self.forget()
    }
}

impl Share {
    fn adjust(&mut self, cores: usize) {
        let worked = self.members.iter().filter_map(|id| programs::worked(*id)).sum();
        let now = Instant::now();
        let Some((at, before)) = self.worked.replace((now, worked)) else { return };
        let elapsed = now.saturating_duration_since(at).as_secs_f32() * cores as f32;
        // Less than before: one of them has ended.
        let share = worked.saturating_sub(before).as_secs_f32() / elapsed.max(f32::EPSILON);
        let step = if share > 0.0 { (self.goal / share).clamp(0.5, 2.0) } else { 2.0 };
        self.run = (self.run * step).clamp(LEAST, 1.0);
    }
}

/// Those that have to stop now and then.
fn paused(orders: &[Order]) -> impl Iterator<Item = Id> {
    orders.iter().filter(|order| order.limit != Limit::Ease).map(|order| order.id)
}

fn go_on(ids: &[Id]) {
    for id in ids {
        let _ = programs::pause(*id, false);
    }
}

/// They go on when this ends, whatever it ends from.
struct Paused(Vec<Id>);

impl Drop for Paused {
    fn drop(&mut self) {
        go_on(&self.0);
    }
}

/// Takes the background from everything that has it because of us.
fn sweep(held: &[Id], since: u64, wanted: &[Id]) {
    // Children may be born while this looks.
    for _ in 0..3 {
        let left = left_behind(&Programs::new().look(), since, held, wanted);
        if left.is_empty() {
            break;
        }
        for id in left {
            let _ = programs::ease(id, false);
        }
    }
}

fn now() -> u64 {
    let time = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default();
    time.as_micros().try_into().unwrap_or(u64::MAX)
}

#[cfg(all(test, target_os = "macos"))]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::{io::pipe, path::PathBuf, process::Child};

    use super::*;
    use crate::programs::Process;

    struct Ends(Child);

    impl Drop for Ends {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    fn start(script: &str) -> (Ends, Id) {
        let child = Command::new("/bin/sh").args(["-c", script]).spawn().unwrap();
        thread::sleep(Duration::from_millis(100));
        let id = find(child.id()).unwrap().id;
        (Ends(child), id)
    }

    fn find(number: u32) -> Option<Process> {
        Programs::new().look().into_iter().find(|process| process.id.number == number)
    }

    fn folder(name: &str) -> PathBuf {
        let name = format!("nimbtray-holder-{name}-{}", std::process::id());
        let folder = std::env::temp_dir().join(name);
        fs::create_dir_all(&folder).unwrap();
        folder
    }

    fn ease(id: Id) -> Order {
        Order { id, limit: Limit::Ease, program: 1 }
    }

    #[test]
    fn orders_survive_the_way() {
        let id = Id { number: 7, started: 1_766_000_000_000_001 };
        let orders = [ease(id), Order { id, limit: Limit::Share(25), program: 2 }];
        assert_eq!(read(&write(&orders)), orders);
        assert!(read(&write(&[])).is_empty());
        assert!(read("1:2 x:y:z:1 3").is_empty());
    }

    #[test]
    fn everything_is_let_go_at_the_end_of_the_app() {
        let folder = folder("end");
        // The child is born after its parent was eased.
        let (parent, id) = start("sleep 0.4; sleep 20 & wait");
        let (reader, mut writer) = pipe().unwrap();
        let keeper = Keeper::new(&folder.join(FILE), 8).unwrap();
        let running = thread::spawn(move || keeper.run(reader));
        writer.write_all(write(&[ease(id)]).as_bytes()).unwrap();
        let ours = |process: &Process| process.id == id || process.parent == id.number;
        let eased = || {
            let all = Programs::new().look();
            let ours: Vec<_> = all.into_iter().filter(ours).collect();
            (ours.len(), ours.iter().filter(|process| process.eased).count())
        };
        // Both are slower than usual, because they are held back.
        let begun = Instant::now();
        while eased() != (2, 2) && begun.elapsed() < Duration::from_secs(8) {
            thread::sleep(Duration::from_millis(100));
        }
        assert_eq!(eased(), (2, 2));
        assert!(fs::read_to_string(folder.join(FILE)).unwrap().contains(&id.started.to_string()));
        drop(writer);
        running.join().unwrap().unwrap();
        assert_eq!(eased(), (2, 0));
        assert_eq!(fs::metadata(folder.join(FILE)).unwrap().len(), 0);
        let _ = Command::new("/usr/bin/pkill").args(["-P", &id.number.to_string()]).status();
        drop(parent);
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_crash_of_both_is_cleaned_up_at_the_next_start() {
        let folder = folder("crash");
        let (_child, id) = start("sleep 20 & wait");
        let mut keeper = Keeper::new(&folder.join(FILE), 8).unwrap();
        let share = Order { id, limit: Limit::Share(25), program: 2 };
        keeper.obey(vec![ease(id), share]).unwrap();
        programs::pause(id, true).unwrap();
        // Nothing of it runs any more, and nothing was taken back.
        drop(keeper);
        assert!(find(id.number).unwrap().eased);
        assert!(is_left_over(&folder));
        drop(Keeper::new(&folder.join(FILE), 8).unwrap());
        assert!(!find(id.number).unwrap().eased);
        assert!(!is_left_over(&folder));
        let _ = Command::new("/usr/bin/pkill").args(["-P", &id.number.to_string()]).status();
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_share_is_kept() {
        let folder = folder("share");
        let (child, id) = start("while :; do :; done");
        let (reader, mut writer) = pipe().unwrap();
        // As if the computer had two cores: a quarter of them is half of one.
        let keeper = Keeper::new(&folder.join(FILE), 2).unwrap();
        let running = thread::spawn(move || keeper.run(reader));
        let order = Order { id, limit: Limit::Share(25), program: 1 };
        writer.write_all(write(&[order]).as_bytes()).unwrap();
        thread::sleep(Duration::from_millis(800));
        let (start, before) = (Instant::now(), programs::worked(id).unwrap());
        thread::sleep(Duration::from_millis(1500));
        let worked = programs::worked(id).unwrap() - before;
        let share = worked.as_secs_f32() / start.elapsed().as_secs_f32();
        assert!((0.35..0.65).contains(&share), "{share}");
        drop(writer);
        running.join().unwrap().unwrap();
        let before = programs::worked(id).unwrap();
        thread::sleep(Duration::from_millis(200));
        assert!(programs::worked(id).unwrap() > before, "it goes on");
        drop(child);
        fs::remove_dir_all(folder).unwrap();
    }
}
