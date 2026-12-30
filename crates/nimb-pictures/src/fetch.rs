//! Downloads with the `curl` that belongs to the system.
//!
//! Every address goes through its standard input, because everybody on this computer can read the
//! arguments of a process, and an address can hold the key of the user.

use std::{
    io::{self, BufRead, BufReader, Write},
    path::PathBuf,
    process::{Child, ChildStdout, Command, Stdio},
    thread,
    time::{SystemTime, UNIX_EPOCH},
};

use crate::Problem;

const CONNECT: &str = "10";
/// Seconds for one file.
const PATIENCE: &str = "30";
/// So many processes download at the same time. Each keeps its connection for the next file.
pub(crate) const LANES: usize = 3;

pub(crate) struct Answer {
    pub status: u16,
    pub body: Vec<u8>,
}

pub(crate) fn ask(
    protocol: &str,
    address: &str,
    header: Option<&str>,
    limit: u64,
    heard: &dyn Fn(u64) -> bool,
) -> Result<Answer, Problem> {
    let mut stream = Stream::start(protocol, &[address], header, limit).map_err(report)?;
    let answer = stream.next(heard).map_err(report)?;
    // Zero means that there was no answer at all.
    answer.filter(|answer| answer.status != 0).ok_or(Problem::NoAnswer)
}

pub(crate) fn load(
    protocol: &str,
    addresses: &[String],
    limit: u64,
    done: &(dyn Fn(usize, Vec<u8>) -> bool + Sync),
) {
    let lane = |first: usize| -> io::Result<()> {
        let own: Vec<_> = addresses.iter().skip(first).step_by(LANES).map(|a| &**a).collect();
        if own.is_empty() {
            return Ok(());
        }
        let mut stream = Stream::start(protocol, &own, None, limit)?;
        for index in (first..).step_by(LANES).take(own.len()) {
            let Some(answer) = stream.next(&|_| true)? else { break };
            if answer.status == 200 && !done(index, answer.body) {
                break;
            }
        }
        Ok(())
    };
    thread::scope(|scope| {
        for first in 1..LANES {
            scope.spawn(move || lane(first).map_err(report));
        }
        let _ = lane(0).map_err(report);
    });
}

/// One process that downloads one file after the other. After each it writes a line that no
/// picture contains, with the status.
struct Stream {
    child: Child,
    output: BufReader<ChildStdout>,
    /// What stands between two files.
    mark: Vec<u8>,
    limit: u64,
}

impl Stream {
    fn start(
        protocol: &str,
        addresses: &[&str],
        header: Option<&str>,
        limit: u64,
    ) -> io::Result<Self> {
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
        let mark = format!("\n--nimbtray-{}-{} ", std::process::id(), now.as_nanos());
        let curl = curl().ok_or(io::ErrorKind::NotFound)?;
        let mut command = Command::new(curl);
        command
            // First, so that no settings file of the user is read.
            .arg("-q")
            .args(["--silent", "--location", "--max-redirs", "3", "--tlsv1.2"])
            .args(["--proto", protocol, "--proto-redir", protocol, "--compressed"])
            .args(["--connect-timeout", CONNECT, "--max-time", PATIENCE])
            .args(["--max-filesize", &limit.to_string(), "--user-agent", "NimbTray"])
            .args(["--write-out", &format!("{mark}%{{http_code}} %{{exitcode}}\n")])
            .args(["--config", "-"])
            // Neither a proxy nor anything else from the environment of the user.
            .env_clear()
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        #[cfg(windows)]
        {
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            std::os::windows::process::CommandExt::creation_flags(&mut command, CREATE_NO_WINDOW);
            // Without it Windows cannot open a connection.
            command.envs(std::env::var_os("SystemRoot").map(|root| ("SystemRoot", root)));
        }
        let mut child = command.spawn()?;
        let header = header.map(|header| ("header", header));
        let addresses = addresses.iter().map(|address| ("url", *address));
        let wishes: String = header
            .into_iter()
            .chain(addresses)
            .map(|(name, value)| format!("{name} = \"{}\"\n", quoted(value)))
            .collect();
        let (stdin, stdout) = (child.stdin.take(), child.stdout.take());
        let (Some(mut stdin), Some(stdout)) = (stdin, stdout) else {
            return Err(io::ErrorKind::BrokenPipe.into());
        };
        let this = Self { child, output: BufReader::new(stdout), mark: mark.into_bytes(), limit };
        // It ends here, and `curl` begins.
        stdin.write_all(wishes.as_bytes())?;
        Ok(this)
    }

    /// The next file, in the order of the addresses. `heard` can end it early.
    fn next(&mut self, heard: &dyn Fn(u64) -> bool) -> io::Result<Option<Answer>> {
        let mut body = Vec::new();
        loop {
            let there = self.output.fill_buf()?;
            if there.is_empty() {
                return Ok(None);
            }
            // The mark can begin in one piece and end in the next one.
            let before = body.len();
            body.extend_from_slice(there);
            let from = before.saturating_sub(self.mark.len());
            let mut places = body[from..].windows(self.mark.len());
            if let Some(at) = places.position(|part| part == self.mark) {
                let end = from + at + self.mark.len();
                self.output.consume(end - before);
                body.truncate(end);
                break;
            }
            self.output.consume(body.len() - before);
            // Older versions keep the limit only if the server names the size.
            if body.len() as u64 > self.limit + self.mark.len() as u64 {
                return Err(io::ErrorKind::FileTooLarge.into());
            }
            if !heard((body.len() as u64).saturating_sub(self.mark.len() as u64)) {
                return Ok(None);
            }
        }
        body.truncate(body.len() - self.mark.len());
        let mut line = String::new();
        self.output.read_line(&mut line)?;
        let mut parts = line.split_whitespace();
        let status = parts.next().and_then(|status| status.parse().ok()).unwrap_or(0);
        // A file that is too large, or that ends too early.
        let whole = parts.next().is_none_or(|code| code == "0");
        Ok(Some(Answer { status: if whole { status } else { 0 }, body }))
    }
}

/// Ends the download when nobody waits for it any more.
impl Drop for Stream {
    fn drop(&mut self) {
        // Both fail only when the process has already ended.
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// For a value between quotation marks in a settings file of `curl`.
fn quoted(value: &str) -> String {
    let plain: String = value.chars().filter(|letter| !letter.is_control()).collect();
    plain.replace('\\', "\\\\").replace('"', "\\\"")
}

/// By its full path, so that no other program can take its place.
fn curl() -> Option<PathBuf> {
    if cfg!(windows) {
        Some(PathBuf::from(std::env::var_os("SystemRoot")?).join("System32").join("curl.exe"))
    } else {
        Some("/usr/bin/curl".into())
    }
}

fn report(error: io::Error) -> Problem {
    nimb_core::log_error!("cannot download: {error}");
    Problem::NoAnswer
}
