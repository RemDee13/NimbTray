//! Developer tasks.
//!
//! - `cargo xtask budget [seconds]` measures idle cost on macOS.
//! - `cargo xtask package [target]` builds the archive that people download.
//! - `cargo xtask dmg` makes the disk image from the macOS packages in `dist/`.
//! - `cargo xtask installer` makes the installer for Windows from the package in `dist/`.
//! - `cargo xtask linux PROGRAM VERSION` packs a built program for a trial on Linux.
//! - `cargo xtask npm` and `cargo xtask cask` write the files for npm and Homebrew from `dist/`.
//! - `cargo xtask sign FOLDER` signs the files of a draft release for the updater.
//! - `cargo xtask third-party [--check]` writes `THIRD-PARTY.md`, or checks that it is up to date.

mod channels;
#[cfg(target_os = "macos")]
mod dmg;
#[cfg(target_os = "macos")]
mod ds_store;
#[cfg(windows)]
mod installer;
#[cfg(any(target_os = "linux", all(unix, test)))]
#[cfg_attr(not(target_os = "linux"), allow(dead_code, reason = "only the tests use it here"))]
mod linux;
mod package;
mod third_party;
mod update_list;

use std::{
    error::Error,
    fs,
    path::Path,
    process::{Child, Command, Stdio},
    thread::sleep,
    time::Duration,
};

type Result<T> = std::result::Result<T, Box<dyn Error>>;

/// Long enough for the open panel to ask every AI service once.
const SETTLE: Duration = Duration::from_secs(25);
const CPU_TARGET: f64 = 0.1;
const CLOSED_MEMORY_TARGET_MB: f64 = 30.0;
const OPEN_MEMORY_TARGET_MB: f64 = 60.0;
const USAGE: &str = "usage: cargo xtask budget [seconds] | package [target] | dmg | installer | linux PROGRAM VERSION | npm [--incomplete] | cask | sign FOLDER | third-party [--check]";

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["budget"] => budget(40),
        ["budget", seconds] => budget(seconds.parse()?),
        ["package"] => package::build(None),
        ["package", target] => package::build(Some(target)),
        #[cfg(target_os = "macos")]
        ["dmg"] => dmg::build(),
        #[cfg(windows)]
        ["installer"] => installer::build(),
        #[cfg(target_os = "linux")]
        ["linux", program, version] => linux::try_out(Path::new(program), version),
        ["npm"] => channels::npm(false),
        ["npm", "--incomplete"] => channels::npm(true),
        ["cask"] => channels::cask(),
        ["sign", folder] => update_list::sign(Path::new(folder)),
        ["third-party"] => third_party::run(false),
        ["third-party", "--check"] => third_party::run(true),
        _ => Err(USAGE.into()),
    }
}

/// The folder of the repository. Written without `..`, because it is also searched for in packages.
fn root() -> &'static Path {
    let own = Path::new(env!("CARGO_MANIFEST_DIR"));
    own.parent().unwrap_or(own)
}

/// Stops the measured process even when a later step fails.
struct Running(&'static str, Child);

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.1.kill();
        let _ = self.1.wait();
    }
}

/// Measures a closed and an open panel at the same time, each as its own process. All modules
/// run on real data, and the helper of the music module is counted in.
fn budget(seconds: u64) -> Result<()> {
    if !cfg!(target_os = "macos") {
        return Err("the budget task supports only macOS for now".into());
    }
    if seconds == 0 {
        return Err("the measurement needs at least one second".into());
    }
    run(Command::new("cargo").args(["build", "--release", "-p", "nimb-app"]))?;

    let folder = std::env::temp_dir().join("nimbtray-budget");
    let mut running = Vec::new();
    for (name, extra) in [("closed", None), ("open", Some("--keep-open"))] {
        let data = folder.join(name);
        fs::create_dir_all(&data)?;
        // The question about the keys is only for the first starts, so it is not measured.
        fs::write(data.join("keys-asked"), "")?;
        let child = Command::new("target/release/nimbtray")
            .arg("--data-dir")
            .arg(data)
            .args(extra)
            // Beside the screen, where nobody presses anything and nothing is in the way.
            .args(["--shift", "10000"])
            .stdout(Stdio::null())
            .spawn()?;
        running.push(Running(name, child));
    }
    sleep(SETTLE);
    let groups = running.iter().map(|r| with_children(r.1.id())).collect::<Result<Vec<_>>>()?;
    let before = groups.iter().map(|pids| sum(pids, cpu_seconds)).collect::<Result<Vec<_>>>()?;
    sleep(Duration::from_secs(seconds));

    println!("panel    cpu %    memory MB   result");
    for ((process, pids), start) in running.iter().zip(&groups).zip(before) {
        let cpu = (sum(pids, cpu_seconds)? - start) / seconds as f64 * 100.0;
        let memory = sum(pids, footprint_mb)?;
        // The targets are in docs/performance.md. An open panel has no processor target.
        let within = match process.0 {
            "closed" => cpu <= CPU_TARGET && memory <= CLOSED_MEMORY_TARGET_MB,
            _ => memory <= OPEN_MEMORY_TARGET_MB,
        };
        let verdict = if within { "pass" } else { "over target" };
        println!("{:<8} {cpu:<8.3} {memory:<11.1} {verdict}", process.0);
    }
    Ok(())
}

fn sum(pids: &[u32], measure: fn(u32) -> Result<f64>) -> Result<f64> {
    pids.iter().map(|pid| measure(*pid)).sum()
}

fn with_children(pid: u32) -> Result<Vec<u32>> {
    let table = output("ps", &["-axo", "pid=,ppid="])?;
    let children = table.lines().filter_map(|line| {
        let (child, parent) = line.trim().split_once(char::is_whitespace)?;
        (parent.trim().parse() == Ok(pid)).then(|| child.parse().ok())?
    });
    Ok(std::iter::once(pid).chain(children).collect())
}

/// Accumulated CPU time. macOS `ps` prints it as `minutes:seconds.hundredths`.
fn cpu_seconds(pid: u32) -> Result<f64> {
    let text = output("ps", &["-o", "time=", "-p", &pid.to_string()])?;
    let mut total = 0.0;
    for part in text.trim().split(':') {
        total = total * 60.0 + part.parse::<f64>()?;
    }
    Ok(total)
}

/// Physical footprint, the number Activity Monitor shows as Memory.
fn footprint_mb(pid: u32) -> Result<f64> {
    let text = output("footprint", &["-f", "bytes", "-p", &pid.to_string()])?;
    let line = text
        .lines()
        .find(|l| l.trim_start().starts_with("phys_footprint:"))
        .ok_or("footprint printed no total")?;
    let bytes: f64 = line.split_whitespace().nth(1).ok_or("footprint printed no value")?.parse()?;
    Ok(bytes / 1024.0 / 1024.0)
}

/// Runs a program that talks to the user directly.
fn run(command: &mut Command) -> Result<()> {
    let status = command.status()?;
    if !status.success() {
        return Err(format!("{}: {status}", command.get_program().to_string_lossy()).into());
    }
    Ok(())
}

fn output(program: &str, args: &[&str]) -> Result<String> {
    let result = Command::new(program).args(args).current_dir(root()).output()?;
    if !result.status.success() {
        return Err(format!("{program}: {}", String::from_utf8_lossy(&result.stderr)).into());
    }
    Ok(String::from_utf8(result.stdout)?)
}
