//! Builds the small Swift program that asks macOS for translations. Swift is the only language
//! that the system offers them to.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::{env, fs, thread};

const HELPER: &str = "nimbtray-translate";
/// The oldest system of the application. The program itself asks for what came later.
const SINCE: &str = "14.0";
/// Both, as the media helper is, so that one file fits every package.
const PROCESSORS: [&str; 2] = ["arm64", "x86_64"];

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rerun-if-changed=helper");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos")
        && let Err(error) = build()
    {
        println!("cargo::error=Cannot build the helper for translations: {error}");
    }
}

fn build() -> Result<(), String> {
    let root = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").ok_or("no manifest folder")?);
    let out = PathBuf::from(env::var_os("OUT_DIR").ok_or("no output folder")?);
    let parts = PROCESSORS.map(|processor| (processor, out.join(format!("{HELPER}-{processor}"))));
    thread::scope(|scope| {
        let builds = parts.each_ref().map(|(processor, part)| {
            let mut swift = compiler(&root, processor, part);
            scope.spawn(move || check(swift.output()))
        });
        builds.into_iter().try_for_each(|build| build.join().map_err(|_| "a thread has failed")?)
    })?;

    // Put it next to the application, which looks for it there.
    let profile = out
        .ancestors()
        .find(|folder| folder.ends_with("build"))
        .and_then(Path::parent)
        .ok_or("unexpected output folder")?;
    let helper = out.join(HELPER);
    let parts = parts.iter().map(|(_, part)| part);
    check(Command::new("lipo").arg("-create").args(parts).arg("-output").arg(&helper).output())?;
    let installed = profile.join(HELPER);
    // A new file, because macOS stops running programs that are overwritten.
    let _ = fs::remove_file(&installed);
    fs::copy(&helper, &installed).map_err(|error| format!("{}: {error}", installed.display()))?;
    Ok(())
}

fn compiler(root: &Path, processor: &str, part: &Path) -> Command {
    let mut swift = Command::new("xcrun");
    swift.args(["swiftc", "-emit-executable", "-parse-as-library", "-O", "-swift-version", "6"]);
    swift.args(["-module-name", "NimbTranslate"]);
    swift.arg("-target").arg(format!("{processor}-apple-macos{SINCE}"));
    // Keeps the builder's folder names out of the binary.
    swift.arg("-file-prefix-map").arg(format!("{}=.", root.display()));
    swift.args(["-Xlinker", "-x"]);
    // An older system starts it without this part.
    swift.args(["-Xlinker", "-weak_framework", "-Xlinker", "Translation"]);
    swift.arg(root.join("helper/translate.swift")).arg("-o").arg(part);
    // The application is for older systems too, and its limit would be taken for this program.
    swift.env_remove("MACOSX_DEPLOYMENT_TARGET");
    swift
}

fn check(result: std::io::Result<Output>) -> Result<(), String> {
    let result = result.map_err(|error| error.to_string())?;
    if result.status.success() {
        return Ok(());
    }
    Err(String::from_utf8_lossy(&result.stderr).replace('\n', " "))
}
