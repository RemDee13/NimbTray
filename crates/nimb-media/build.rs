//! Builds the macOS media helper, a library that is loaded into the system Perl binary. It is
//! never linked into the application.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::{env, fs};

const LIBRARY: &str = "libnimb_media_helper.dylib";
const ADAPTER: &str = "vendor/mediaremote-adapter";

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rerun-if-changed=helper");
    println!("cargo::rerun-if-changed=vendor");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos")
        && let Err(error) = build_helper()
    {
        println!("cargo::error=Cannot build the media helper: {error}");
    }
}

fn build_helper() -> Result<(), String> {
    let root = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").ok_or("no manifest folder")?);
    let out = PathBuf::from(env::var_os("OUT_DIR").ok_or("no output folder")?);
    let adapter = root.join(ADAPTER);
    let library = out.join(LIBRARY);

    let mut sources = vec![root.join("helper/host.m")];
    for folder in ["adapter", "private", "utility"] {
        sources.extend(objective_c_files(&adapter.join("src").join(folder))?);
    }

    let mut clang = Command::new("xcrun");
    // Both architectures, because the system decides which half of Perl it starts.
    clang.args(["clang", "-dynamiclib", "-arch", "arm64", "-arch", "x86_64"]);
    clang.args(["-mmacosx-version-min=14.0", "-Os", "-DNDEBUG", "-fobjc-arc"]);
    // Keeps the builder's folder names out of the binary.
    clang.arg(format!("-ffile-prefix-map={}=.", root.display()));
    clang.arg("-I").arg(adapter.join("include")).arg("-I").arg(adapter.join("src"));
    clang.args(&sources);
    for framework in ["Foundation", "AppKit", "ImageIO", "UniformTypeIdentifiers"] {
        clang.args(["-framework", framework]);
    }
    clang.arg("-install_name").arg(format!("@rpath/{LIBRARY}")).arg("-o").arg(&library);
    let result = clang.output().map_err(|error| format!("xcrun: {error}"))?;
    if !result.status.success() {
        return Err(String::from_utf8_lossy(&result.stderr).replace('\n', " "));
    }

    // Put it next to the program, where the application looks for it.
    let profile = out
        .ancestors()
        .find(|folder| folder.ends_with("build"))
        .and_then(Path::parent)
        .ok_or("unexpected output folder")?;
    let installed = profile.join(LIBRARY);
    // A new file, because macOS stops programs whose loaded library is overwritten.
    let _ = fs::remove_file(&installed);
    fs::copy(&library, &installed).map_err(|error| format!("{}: {error}", installed.display()))?;
    Ok(())
}

fn objective_c_files(folder: &Path) -> Result<Vec<PathBuf>, String> {
    let entries = fs::read_dir(folder).map_err(|error| format!("{}: {error}", folder.display()))?;
    let mut files: Vec<_> = entries
        .filter_map(|entry| Some(entry.ok()?.path()))
        .filter(|path| path.extension().is_some_and(|extension| extension == "m"))
        .collect();
    files.sort();
    Ok(files)
}
