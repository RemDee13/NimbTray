//! Downloads with the `curl` that belongs to the system.

use std::{
    io::{self, Read, Write},
    path::PathBuf,
    process::{Child, Command, Stdio},
    time::Duration,
};

use crate::{Problem, Source};

const CONNECT: &str = "10";
/// `curl` ends with this when the file is larger than allowed.
const TOO_LARGE: i32 = 63;

/// Downloads a small text.
pub(crate) fn text(
    source: &Source,
    path: &str,
    limit: u64,
    patience: Duration,
) -> Result<String, Problem> {
    let mut bytes = Vec::new();
    file(source, path, limit, patience, &mut bytes)?;
    String::from_utf8(bytes).map_err(|_| Problem::NotVerified)
}

/// Downloads a file of our repository into `sink`. Fails if it is larger than `limit`.
pub(crate) fn file(
    source: &Source,
    path: &str,
    limit: u64,
    patience: Duration,
    sink: &mut dyn Write,
) -> Result<(), Problem> {
    let address = format!("{}/{path}", source.repository);
    let mut child = Running(command(source, &address, limit, patience)?.spawn().map_err(report)?);
    let stdout = child.0.stdout.take().ok_or(Problem::NoAnswer)?;
    // Older versions of `curl` keep the limit only if the server names the size.
    let copied = io::copy(&mut stdout.take(limit + 1), sink).map_err(report)?;
    let status = if copied > limit { None } else { Some(child.0.wait().map_err(report)?) };
    let Some(status) = status.filter(|status| status.code() != Some(TOO_LARGE)) else {
        nimb_core::log_error!("the download is larger than expected: {address}");
        return Err(Problem::NotVerified);
    };
    if !status.success() {
        nimb_core::log_error!("cannot download {address}: curl ended with {status}");
        return Err(Problem::NoAnswer);
    }
    Ok(())
}

fn command(
    source: &Source,
    address: &str,
    limit: u64,
    patience: Duration,
) -> Result<Command, Problem> {
    let mut command = Command::new(curl().ok_or(Problem::NoAnswer)?);
    command
        // First, so that no settings file of the user is read.
        .arg("-q")
        .args(["--silent", "--fail", "--location", "--max-redirs", "5", "--tlsv1.2"])
        .args(["--proto", source.protocol, "--proto-redir", source.protocol])
        .args(["--connect-timeout", CONNECT, "--max-time", &patience.as_secs().to_string()])
        .args(["--max-filesize", &limit.to_string(), "--user-agent", "NimbTray", "--url", address])
        // Neither a proxy nor anything else from the environment of the user.
        .env_clear()
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        std::os::windows::process::CommandExt::creation_flags(&mut command, CREATE_NO_WINDOW);
        // Without it Windows cannot open a connection.
        command.envs(std::env::var_os("SystemRoot").map(|root| ("SystemRoot", root)));
    }
    Ok(command)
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
    match error.kind() {
        // The server has nothing to do with a full disk.
        io::ErrorKind::StorageFull => Problem::NotInstalled,
        _ => Problem::NoAnswer,
    }
}

/// Ends the download when nobody waits for it any more.
struct Running(Child);

impl Drop for Running {
    fn drop(&mut self) {
        // Both fail only when the process has already ended.
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}
