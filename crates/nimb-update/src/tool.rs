//! Runs a program of the system, or a new version on trial, and takes its answer.

use std::{
    io::{self, Read},
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

const PATIENCE: Duration = Duration::from_secs(30);
/// Every answer is short enough to wait in the pipe until the tool has ended.
const LONGEST: u64 = 4096;

/// Returns what the program says, or an error if it cannot start, fails or takes too long.
pub(crate) fn answer(command: &mut Command) -> io::Result<String> {
    let mut child = command.stdout(Stdio::piped()).stderr(Stdio::null()).spawn()?;
    let deadline = Instant::now() + PATIENCE;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Ok(status),
            Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(10)),
            Ok(None) => break Err(io::ErrorKind::TimedOut.into()),
            Err(error) => break Err(error),
        }
    };
    if status.is_err() {
        // Fails only when the tool has ended by now.
        let _ = child.kill();
        let _ = child.wait();
    }
    let status = status?;
    if !status.success() {
        return Err(io::Error::other(format!("it ended with {status}")));
    }
    let mut text = String::new();
    let stdout = child.stdout.take().ok_or(io::ErrorKind::BrokenPipe)?;
    stdout.take(LONGEST).read_to_string(&mut text)?;
    Ok(text)
}
