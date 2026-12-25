//! Finds and starts the helper process.

use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::thread;
use std::time::Duration;
use std::{env, io};

const PERL: &str = "/usr/bin/perl";
const LIBRARY: &str = "libnimb_media_helper.dylib";

/// Loads the library and calls into it. The exit codes are explained by [`exit_reason`].
const LOADER: &str = r#"
my $library = DynaLoader::dl_load_file($ARGV[0], 0) or exit 3;
my $symbol = DynaLoader::dl_find_symbol($library, "nimb_media_run") or exit 4;
DynaLoader::dl_install_xsub("main::run", $symbol);
run();
"#;

/// Checks the files the helper needs and returns the path of the library.
pub fn locate() -> Result<PathBuf, String> {
    if !Path::new(PERL).exists() {
        return Err("macOS no longer includes the system Perl that media control needs".into());
    }
    let executable = env::current_exe()
        .and_then(|path| path.canonicalize())
        .map_err(|error| format!("Cannot find the application folder: {error}"))?;
    candidates(&executable)
        .into_iter()
        .find(|path| path.exists())
        .ok_or_else(|| format!("{LIBRARY} is missing from the application"))
}

/// In an application bundle the library is in `Contents/Frameworks`. In a Cargo build it is next
/// to the program, or one folder up for examples.
fn candidates(executable: &Path) -> Vec<PathBuf> {
    let mut folders = Vec::new();
    if let Some(folder) = executable.parent() {
        if folder.ends_with("Contents/MacOS") {
            folders.push(folder.with_file_name("Frameworks"));
        }
        folders.push(folder.to_owned());
        if folder.ends_with("examples") {
            folders.extend(folder.parent().map(Path::to_owned));
        }
    }
    // Test programs are deep inside Cargo's build folder. Released programs must not search
    // folders outside their own bundle.
    if cfg!(debug_assertions) {
        let build = executable.ancestors().find(|folder| folder.ends_with("build"));
        folders.extend(build.and_then(Path::parent).map(Path::to_owned));
    }
    folders.into_iter().map(|folder| folder.join(LIBRARY)).collect()
}

pub fn spawn(library: &Path) -> io::Result<Child> {
    Command::new(PERL)
        .args(["-MDynaLoader", "-e", LOADER])
        .arg(library)
        // Perl options from the user's shell must not reach the helper.
        .env_clear()
        .env("MEDIAREMOTEADAPTER_OPTION_micros", "")
        // A track change comes as a burst of small updates. This joins them.
        .env("MEDIAREMOTEADAPTER_OPTION_debounce", "100")
        .current_dir("/")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        // The adapter's messages can contain track names, which must not get into any log.
        .stderr(Stdio::null())
        .spawn()
}

/// Waits for a helper that is already exiting, and stops it if it does not.
pub fn reap(mut child: Child) -> io::Result<ExitStatus> {
    drop(child.stdin.take());
    for _ in 0..50 {
        if let Some(status) = child.try_wait()? {
            return Ok(status);
        }
        thread::sleep(Duration::from_millis(10));
    }
    child.kill()?;
    child.wait()
}

/// Explains exit codes after which another attempt makes no sense.
pub fn exit_reason(status: ExitStatus) -> Option<&'static str> {
    match status.code()? {
        1 | 5 => Some("This macOS version changed the private interface that media control uses"),
        2..=4 => Some("macOS did not load the media helper"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundles_and_cargo_builds_are_both_covered() {
        let folders = |executable: &str| -> Vec<_> {
            candidates(Path::new(executable))
                .iter()
                .filter_map(|path| path.parent()?.to_str().map(str::to_owned))
                .collect()
        };
        assert_eq!(
            folders("/A/NimbTray.app/Contents/MacOS/nimbtray"),
            ["/A/NimbTray.app/Contents/Frameworks", "/A/NimbTray.app/Contents/MacOS"]
        );
        assert_eq!(folders("/t/debug/nimbtray"), ["/t/debug"]);
        assert_eq!(folders("/t/debug/examples/watch"), ["/t/debug/examples", "/t/debug"]);
        assert_eq!(folders("/t/debug/build/x/out/test"), ["/t/debug/build/x/out", "/t/debug"]);
    }
}
