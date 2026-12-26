//! Builds the archives that people download, into `dist/`.

use std::{
    env::{self, consts},
    fs,
    path::Path,
    process::Command,
};

use crate::{Result, output, root, run, third_party};

/// The same prefix as our mark on the clipboard. macOS ties granted permissions to this name.
const BUNDLE_ID: &str = "io.github.remdee13.nimbtray";
const VERSION: &str = env!("CARGO_PKG_VERSION");
/// See "Supported systems" in docs/stack.md.
const MACOS_MINIMUM: &str = "14.0";
/// The release blocker in docs/performance.md.
const LARGEST_MB: f64 = 30.0;

pub struct Package {
    pub target: &'static str,
    pub system: &'static str,
    name: &'static str,
}

pub const PACKAGES: &[Package] = &[
    Package { target: "aarch64-apple-darwin", system: "macOS", name: "macos-apple-silicon" },
    Package { target: "x86_64-apple-darwin", system: "macOS", name: "macos-intel" },
    Package { target: "x86_64-pc-windows-msvc", system: "Windows", name: "windows-x64" },
];

/// Without a target, the package is for this computer.
pub fn build(target: Option<&str>) -> Result<()> {
    let wanted = target.map_or_else(host, str::to_owned);
    let known = || PACKAGES.iter().map(|package| package.target).collect::<Vec<_>>().join(", ");
    let package = PACKAGES
        .iter()
        .find(|package| package.target == wanted)
        .ok_or_else(|| format!("no package for `{wanted}`, expected one of {}", known()))?;

    compile(package)?;
    let built = root().join("target").join(package.target).join("release");
    let name = format!("NimbTray-{VERSION}-{}", package.name);
    let dist = root().join("dist");
    let folder = dist.join(&name);
    if folder.exists() {
        fs::remove_dir_all(&folder)?;
    }
    fs::create_dir_all(&folder)?;
    if package.system == "macOS" {
        bundle(&built, &folder.join("NimbTray.app"))?;
    } else {
        fs::copy(built.join("nimbtray.exe"), folder.join("NimbTray.exe"))?;
    }
    // With an extension, a double click opens it on Windows.
    fs::copy(root().join("LICENSE"), folder.join("LICENSE.txt"))?;
    fs::copy(root().join(third_party::FILE), folder.join(third_party::FILE))?;

    let archive = format!("{name}.zip");
    pack(&dist, &name, &archive)?;
    let size = fs::metadata(dist.join(&archive))?.len() as f64 / 1e6;
    if size > LARGEST_MB {
        return Err(format!("{archive} has {size:.1} MB, the limit is {LARGEST_MB} MB").into());
    }
    let hash = sha256(&dist.join(&archive))?;
    // The format of `shasum -c`.
    fs::write(dist.join(format!("{archive}.sha256")), format!("{hash}  {archive}\n"))?;
    println!("dist/{archive}, {size:.1} MB\nSHA-256 {hash}");
    Ok(())
}

fn host() -> String {
    let system = if cfg!(windows) { "pc-windows-msvc" } else { "apple-darwin" };
    format!("{}-{system}", consts::ARCH)
}

fn compile(package: &Package) -> Result<()> {
    // The program must not contain the folder names of the person who built it.
    let mut flags = Vec::new();
    let home = env::home_dir().ok_or("no home folder")?;
    flags.push(format!("--remap-path-prefix={}=~", home.display()));
    if package.system == "Windows" {
        // Otherwise the program asks for a runtime that Windows does not include.
        flags.push("-Ctarget-feature=+crt-static".into());
    }
    let mut cargo = Command::new("cargo");
    cargo
        .args(["build", "--release", "--locked", "--package=nimb-app", "--target", package.target])
        .arg("--target-dir")
        .arg(root().join("target"))
        .current_dir(root())
        .env("CARGO_ENCODED_RUSTFLAGS", flags.join("\x1f"))
        .env("MACOSX_DEPLOYMENT_TARGET", MACOS_MINIMUM);
    run(&mut cargo)
}

/// Makes the application bundle. Its signature names nobody, it only lets macOS notice damage.
fn bundle(built: &Path, app: &Path) -> Result<()> {
    let contents = app.join("Contents");
    let helper = contents.join("Frameworks/libnimb_media_helper.dylib");
    for folder in ["MacOS", "Frameworks"] {
        fs::create_dir_all(contents.join(folder))?;
    }
    fs::write(contents.join("Info.plist"), info_plist())?;
    fs::copy(built.join("nimbtray"), contents.join("MacOS/nimbtray"))?;
    fs::copy(built.join("libnimb_media_helper.dylib"), &helper)?;
    // From the inside out, because the signature of the bundle covers the one of the helper.
    for part in [&helper, app] {
        run(Command::new("codesign").args(["--force", "--sign", "-"]).arg(part))?;
    }
    run(Command::new("codesign").args(["--verify", "--deep", "--strict"]).arg(app))
}

fn info_plist() -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>CFBundleDevelopmentRegion</key>
	<string>en</string>
	<key>CFBundleExecutable</key>
	<string>nimbtray</string>
	<key>CFBundleIdentifier</key>
	<string>{BUNDLE_ID}</string>
	<key>CFBundleInfoDictionaryVersion</key>
	<string>6.0</string>
	<key>CFBundleLocalizations</key>
	<array>
		<string>en</string>
		<string>ru</string>
	</array>
	<key>CFBundleName</key>
	<string>NimbTray</string>
	<key>CFBundlePackageType</key>
	<string>APPL</string>
	<key>CFBundleShortVersionString</key>
	<string>{VERSION}</string>
	<key>CFBundleVersion</key>
	<string>{VERSION}</string>
	<key>LSApplicationCategoryType</key>
	<string>public.app-category.utilities</string>
	<key>LSMinimumSystemVersion</key>
	<string>{MACOS_MINIMUM}</string>
	<key>LSUIElement</key>
	<true/>
	<key>NSHighResolutionCapable</key>
	<true/>
	<key>NSHumanReadableCopyright</key>
	<string>Copyright 2026 RemDee13. GPL-3.0-or-later.</string>
</dict>
</plist>
"#
    )
}

/// Both systems include the same `tar`, which also writes zip archives.
fn pack(dist: &Path, name: &str, archive: &str) -> Result<()> {
    // By its full path, because developer shells on Windows put another `tar` first.
    let tar = match env::var_os("SystemRoot") {
        Some(system) if cfg!(windows) => Path::new(&system).join("System32/tar.exe"),
        _ => "/usr/bin/tar".into(),
    };
    let archive = dist.join(archive);
    if archive.exists() {
        fs::remove_file(&archive)?;
    }
    let mut command = Command::new(tar);
    if cfg!(target_os = "macos") {
        // Attributes of this computer do not belong into the archive.
        command.args(["--no-mac-metadata", "--no-xattrs"]);
    }
    run(command.args(["-a", "-c", "-f"]).arg(archive).arg("-C").arg(dist).arg(name))
}

fn sha256(file: &Path) -> Result<String> {
    let file = file.to_str().ok_or("the path is not valid text")?;
    let answer = if cfg!(windows) {
        output("certutil", &["-hashfile", file, "SHA256"])?
    } else {
        output("shasum", &["-a", "256", file])?
    };
    Ok(find_hash(&answer).ok_or("no hash in the answer")?.to_owned())
}

/// `shasum` puts the name of the file behind the hash, `certutil` puts text above and below it.
fn find_hash(answer: &str) -> Option<&str> {
    let is_hash = |word: &&str| word.len() == 64 && word.bytes().all(|b| b.is_ascii_hexdigit());
    answer.split_whitespace().find(is_hash)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hashes_are_found_in_both_formats() {
        let hash = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";
        let mac = format!("{hash}  dist/a.zip\n");
        let windows = format!("SHA256 hash of dist\\a.zip:\r\n{hash}\r\nCertUtil: done.\r\n");
        assert_eq!(find_hash(&mac), Some(hash));
        assert_eq!(find_hash(&windows), Some(hash));
        assert_eq!(find_hash("CertUtil: file not found"), None);
    }
}
