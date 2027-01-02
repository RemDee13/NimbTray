//! Builds the archives that people download, into `dist/`.

use std::{
    env::{self, consts},
    ffi::OsString,
    fs,
    path::Path,
    process::Command,
};

use crate::{Result, output, root, run, third_party};

/// The same prefix as our mark on the clipboard. macOS ties granted permissions to this name.
const BUNDLE_ID: &str = "io.github.remdee13.nimbtray";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
/// See "Supported systems" in docs/stack.md.
pub const MACOS_MINIMUM: &str = "14.0";
pub const WINDOWS_MINIMUM: &str = "10.0.19045";
/// The version of the GNU C library, which every program for Linux needs.
pub const LINUX_MINIMUM: &str = "2.35";
/// The release blocker in docs/performance.md.
const LARGEST_MB: f64 = 30.0;

/// What macOS shows when it asks for a permission: the key, and why in English and in Russian.
const QUESTIONS: [(&str, &str, &str); 2] = [
    (
        "NSAudioCaptureUsageDescription",
        "To change the volume of each program. The sound is not kept and never leaves this Mac.",
        "Чтобы менять громкость каждой программы. Звук не сохраняется и никуда не уходит.",
    ),
    (
        "NSCalendarsFullAccessUsageDescription",
        "Your events are shown on the calendar page and reminded of in time.",
        "События показываются на странице календаря, и о них приходит напоминание.",
    ),
];
/// With the hardened runtime macOS refuses the calendars without asking, unless the signature of
/// the program names them. The sound of programs needs no such thing, only the microphone does.
const ENTITLEMENTS: &str = "assets/macos/entitlements.plist";
/// The parts of the application bundle that hold machine code, from the inside out.
pub const PROGRAMS: [&str; 3] = [
    "Contents/Frameworks/libnimb_media_helper.dylib",
    "Contents/Helpers/nimbtray-translate",
    "Contents/MacOS/nimbtray",
];
/// What a built program shows instead of the folder of the repository.
const PROJECT: &str = "/nimbtray";

pub struct Package {
    pub target: &'static str,
    pub system: &'static str,
    pub name: &'static str,
}

impl Package {
    /// The file that installed copies download.
    pub fn file(&self) -> String {
        let ending = if self.system == "Linux" { "AppImage" } else { "zip" };
        format!("NimbTray-{VERSION}-{}.{ending}", self.name)
    }

    /// The oldest system that can run it, as the program looks at it.
    pub fn minimum(&self) -> &'static str {
        match self.system {
            "macOS" => MACOS_MINIMUM,
            "Windows" => WINDOWS_MINIMUM,
            _ => LINUX_MINIMUM,
        }
    }
}

pub const PACKAGES: &[Package] = &[
    Package { target: "aarch64-apple-darwin", system: "macOS", name: "macos-apple-silicon" },
    Package { target: "x86_64-apple-darwin", system: "macOS", name: "macos-intel" },
    Package { target: "x86_64-pc-windows-msvc", system: "Windows", name: "windows-x64" },
    Package { target: "x86_64-unknown-linux-gnu", system: "Linux", name: "linux-x64" },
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
    } else if package.system == "Linux" {
        #[cfg(target_os = "linux")]
        crate::linux::fill(&folder, &built.join("nimbtray"))?;
    } else {
        fs::copy(built.join("nimbtray.exe"), folder.join("NimbTray.exe"))?;
        // With an extension, a double click opens it.
        fs::copy(root().join("LICENSE"), folder.join("LICENSE.txt"))?;
        fs::copy(root().join(third_party::FILE), folder.join(third_party::FILE))?;
    }
    let home = env::home_dir().ok_or("no home folder")?;
    let user = env::var(if cfg!(windows) { "USERNAME" } else { "USER" }).ok();
    refuse_traces(&folder, &traces(&home, root(), user.as_deref()))?;

    #[cfg(target_os = "linux")]
    if package.system == "Linux" {
        return crate::linux::pack(&dist, &name, VERSION)?.iter().try_for_each(|file| finish(file));
    }
    let archive = package.file();
    pack(&dist, &name, &archive)?;
    finish(&dist.join(archive))
}

/// Checks the size of a file that people download, and writes its checksum beside it.
pub fn finish(file: &Path) -> Result<()> {
    let name = file.file_name().and_then(|name| name.to_str()).ok_or("the file has no name")?;
    let size = fs::metadata(file)?.len() as f64 / 1e6;
    if size > LARGEST_MB {
        return Err(format!("{name} has {size:.1} MB, the limit is {LARGEST_MB} MB").into());
    }
    let hash = sha256(file)?;
    // The format of `shasum -c`.
    fs::write(file.with_file_name(format!("{name}.sha256")), format!("{hash}  {name}\n"))?;
    println!("dist/{name}, {size:.1} MB\nSHA-256 {hash}");
    Ok(())
}

fn host() -> String {
    let system = if cfg!(windows) {
        "pc-windows-msvc"
    } else if cfg!(target_os = "linux") {
        "unknown-linux-gnu"
    } else {
        "apple-darwin"
    };
    format!("{}-{system}", consts::ARCH)
}

fn compile(package: &Package) -> Result<()> {
    let home = env::home_dir().ok_or("no home folder")?;
    let mut flags = hide_folders(&home, root()).to_vec();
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
        .env("MACOSX_DEPLOYMENT_TARGET", MACOS_MINIMUM)
        // It would make the program take updates from somewhere else, see crates/nimb-update.
        .env_remove("NIMBTRAY_TRIAL_UPDATES");
    run(&mut cargo)
}

/// The program must not contain the folder names of the person who built it. The last flag that
/// fits a path wins, and the repository is usually inside the home folder, so it comes second.
fn hide_folders(home: &Path, project: &Path) -> [String; 2] {
    [(home, "~"), (project, PROJECT)]
        .map(|(folder, shown)| format!("--remap-path-prefix={}={shown}", folder.display()))
}

/// Texts that would tell who built a package and where, in the form of [`plain`].
///
/// A user name counts only as the name of a folder. On its own it can be an ordinary word, on
/// GitHub it is `runner`.
fn traces(home: &Path, project: &Path, user: Option<&str>) -> Vec<Vec<u8>> {
    let mut texts = vec![home.display().to_string(), project.display().to_string()];
    if let Ok(inside) = project.strip_prefix(home) {
        texts.push(format!("~/{}", inside.display()));
    }
    for user in user.into_iter().filter(|user| !user.is_empty()) {
        texts.extend(["/Users/", "/home/"].map(|folder| format!("{folder}{user}")));
    }
    texts.iter().map(|text| plain(text.as_bytes())).collect()
}

/// Windows writes one path in several ways, so letters and separators are made equal.
fn plain(bytes: &[u8]) -> Vec<u8> {
    let equal = |byte: &u8| if *byte == b'\\' { b'/' } else { byte.to_ascii_lowercase() };
    bytes.iter().map(equal).collect()
}

/// Stops when a file in `folder` contains one of the traces.
fn refuse_traces(folder: &Path, traces: &[Vec<u8>]) -> Result<()> {
    for entry in fs::read_dir(folder)? {
        let path = entry?.path();
        if path.is_dir() {
            refuse_traces(&path, traces)?;
        } else if let Some(trace) = find_trace(&fs::read(&path)?, traces) {
            return Err(format!("{} names a private folder: {trace}", path.display()).into());
        }
    }
    Ok(())
}

/// The first trace with the text around it, up to the end of the path.
fn find_trace(contents: &[u8], traces: &[Vec<u8>]) -> Option<String> {
    let contents = plain(contents);
    let continues = |byte: &u8| byte.is_ascii_alphanumeric() || b"-_".contains(byte);
    traces.iter().find_map(|trace| {
        let mut places = contents.windows(trace.len()).enumerate();
        // `/Users/ann` is not a part of `/Users/anna`.
        let (start, _) = places.find(|(start, text)| {
            text == trace && !contents.get(start + trace.len()).is_some_and(continues)
        })?;
        let shown = contents[start..].iter().take(200).take_while(|byte| byte.is_ascii_graphic());
        Some(shown.map(|byte| char::from(*byte)).collect())
    })
}

/// Makes the application bundle. The licences are inside, because people keep only this part.
fn bundle(built: &Path, app: &Path) -> Result<()> {
    let contents = app.join("Contents");
    for folder in ["MacOS", "Frameworks", "Helpers", "Resources"] {
        fs::create_dir_all(contents.join(folder))?;
    }
    fs::write(contents.join("Info.plist"), info_plist())?;
    for program in PROGRAMS {
        let name = Path::new(program).file_name().ok_or("the program has no name")?;
        fs::copy(built.join(name), app.join(program))?;
    }
    let resources = contents.join("Resources");
    let english = QUESTIONS.map(|(key, english, _)| (key, english));
    let russian = QUESTIONS.map(|(key, _, russian)| (key, russian));
    for (language, questions) in [("en", english), ("ru", russian)] {
        let folder = resources.join(format!("{language}.lproj"));
        fs::create_dir_all(&folder)?;
        let lines = questions.map(|(key, text)| format!("{key} = \"{text}\";\n"));
        fs::write(folder.join("InfoPlist.strings"), lines.concat())?;
    }
    fs::copy(root().join("assets/icon/nimbtray.icns"), resources.join("NimbTray.icns"))?;
    fs::copy(root().join("LICENSE"), resources.join("LICENSE.txt"))?;
    fs::copy(root().join(third_party::FILE), resources.join(third_party::FILE))?;
    sign(app)
}

/// Signs the bundle again after a change.
///
/// Releases are signed with the certificate of the project, whose name or hash is in
/// `NIMBTRAY_SIGN_AS`. macOS then sees every version as the same program and keeps the permissions
/// that the user granted. Without it the signature names nobody and only shows damage.
pub fn sign(app: &Path) -> Result<()> {
    let identity = env::var("NIMBTRAY_SIGN_AS").unwrap_or_else(|_| "-".into());
    // From the inside out, because the signature of the bundle covers those of the helpers. With
    // the hardened runtime macOS refuses to load foreign code into the program.
    let entitlements = [OsString::from("--entitlements"), root().join(ENTITLEMENTS).into()];
    let [media, translate, _] = PROGRAMS.map(|part| app.join(part));
    let parts = [(media, None), (translate, None), (app.to_owned(), Some(&entitlements))];
    for (part, may) in parts {
        let options = ["--force", "--options", "runtime", "--timestamp=none", "--sign", &identity];
        run(Command::new("codesign").args(options).args(may.into_iter().flatten()).arg(part))?;
    }
    run(Command::new("codesign").args(["--verify", "--deep", "--strict"]).arg(app))
}

fn info_plist() -> String {
    let questions = QUESTIONS
        .map(|(key, english, _)| format!("\t<key>{key}</key>\n\t<string>{english}</string>\n"));
    let questions = questions.concat();
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>CFBundleDevelopmentRegion</key>
	<string>en</string>
	<key>CFBundleExecutable</key>
	<string>nimbtray</string>
	<key>CFBundleIconFile</key>
	<string>NimbTray</string>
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
	<key>LSEnvironment</key>
	<dict>
		<key>MallocSpaceEfficient</key>
		<string>1</string>
	</dict>
	<key>LSMinimumSystemVersion</key>
	<string>{MACOS_MINIMUM}</string>
	<key>LSUIElement</key>
	<true/>
{questions}	<key>NSHighResolutionCapable</key>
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

pub fn sha256(file: &Path) -> Result<String> {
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
#[allow(clippy::unwrap_used)]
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

    #[test]
    fn the_repository_is_hidden_after_the_home_folder() {
        let flags = hide_folders(Path::new("/Users/ann"), Path::new("/Users/ann/Code/Tray"));
        assert_eq!(
            flags,
            [
                "--remap-path-prefix=/Users/ann=~",
                "--remap-path-prefix=/Users/ann/Code/Tray=/nimbtray"
            ]
        );
        assert!(root().join("Cargo.lock").exists());
        assert!(!root().to_string_lossy().contains(".."));
    }

    #[test]
    fn private_folders_are_found() {
        let find = |home: &str, project: &str, user: &str, contents: &str| {
            let traces = traces(Path::new(home), Path::new(project), Some(user));
            find_trace(contents.as_bytes(), &traces)
        };
        let mac = |contents| find("/Users/ann", "/Users/ann/Code/Tray", "ann", contents);
        // Folders of the system, of the program itself, and a public name that begins alike.
        for clean in [
            "~/.cargo/registry/src/a.rs\0/nimbtray/crates/a.rs\0/rustc/1a2b/library/std",
            "io.github.ann13.tray\0https://github.com/Ann13/Tray\0/Users/anna/a",
            "ann\0~/Code\0~/Code/Tray-2",
        ] {
            assert_eq!(mac(clean), None, "{clean}");
        }
        for (contents, found) in [
            ("x\0/Users/ann/Code/Tray/a.rs\0y", "/users/ann/code/tray/a.rs"),
            ("x\0/Users/ann", "/users/ann"),
            // The home folder is hidden, but what is inside it still tells something.
            ("x\0~/Code/Tray/copies/one/a.rs\0", "~/code/tray/copies/one/a.rs"),
            ("/Volumes/Data/Users/ann/a", "/users/ann/a"),
        ] {
            assert_eq!(mac(contents).as_deref(), Some(found), "{contents}");
        }

        // The folders of the runners on GitHub. The second system knows its paths in two forms.
        let runner = ("/Users/runner", "/Users/runner/work/Tray/Tray");
        let ci = |contents| find(runner.0, runner.1, "runner", contents);
        assert_eq!(ci("a test runner /nimbtray/a.rs ~/.cargo/a.rs"), None);
        assert!(ci("~/work/Tray/Tray/target/a.rs").is_some());
        assert!(ci("/Users/runner/.cargo/a.rs").is_some());
        let windows = |contents| find(r"C:\Users\builder", r"D:\a\Tray\Tray", "builder", contents);
        assert_eq!(windows(r"/nimbtray\crates\a.rs C:\Windows\a.dll"), None);
        assert!(windows(r"D:\a\Tray\Tray\crates\a.rs").is_some());
        assert!(windows("d:/a/Tray/Tray/crates/a.rs").is_some());
        assert!(windows(r"c:\users\builder\.cargo\a.rs").is_some());
    }

    #[test]
    fn a_package_with_a_private_folder_is_refused() {
        let folder = env::temp_dir().join(format!("nimb-package-{}", std::process::id()));
        fs::create_dir_all(folder.join("Contents/MacOS")).unwrap();
        fs::write(folder.join("LICENSE.txt"), "free").unwrap();
        let program = folder.join("Contents/MacOS/program");
        let traces = traces(Path::new("/Users/ann"), Path::new("/src/Tray"), None);
        fs::write(&program, b"\xff\0/nimbtray/a.rs\0").unwrap();
        refuse_traces(&folder, &traces).unwrap();
        fs::write(&program, b"\xff\0/Users/ann/a.rs\0").unwrap();
        let error = refuse_traces(&folder, &traces).unwrap_err().to_string();
        assert!(error.contains("program names a private folder: /users/ann/a.rs"), "{error}");
        fs::remove_dir_all(folder).unwrap();
    }
}
