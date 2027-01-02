//! Builds the AppImage and the `.deb` for Linux. Both hold the same files, see docs/linux.md.

use std::{
    fs,
    os::unix::fs::{PermissionsExt, symlink},
    path::{Path, PathBuf},
    process::Command,
};

use crate::package::{self, LINUX_MINIMUM};
use crate::{Result, output, root, run, third_party};

/// The name of the desktop entry, of the icon and of the windows.
const ID: &str = "io.github.remdee13.nimbtray";
/// The beginning of every AppImage: it mounts the rest of the file and starts what is in it. A
/// released file never changes, and another one is refused.
const RUNTIME: &str =
    "https://github.com/AppImage/type2-runtime/releases/download/20251108/runtime-x86_64";
const RUNTIME_SUM: &str = "2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d";
/// What every desktop has. Another library here would keep NimbTray from starting somewhere.
const NEEDED: [&str; 5] =
    ["ld-linux-x86-64.so.2", "libc.so.6", "libfontconfig.so.1", "libgcc_s.so.1", "libm.so.6"];
/// What a window needs and not every desktop has, with the packages of Ubuntu that they come from.
/// The AppImage brings them along, and `nimb_system::own` takes them only where they are missing.
const LENT: [(&str, &str); 8] = [
    ("libXrender.so.1", "libxrender1"),
    ("libXfixes.so.3", "libxfixes3"),
    ("libXcursor.so.1", "libxcursor1"),
    ("libXext.so.6", "libxext6"),
    ("libXi.so.6", "libxi6"),
    ("libxkbcommon.so.0", "libxkbcommon0"),
    ("libxcb-xkb.so.1", "libxcb-xkb1"),
    ("libxkbcommon-x11.so.0", "libxkbcommon-x11-0"),
];

/// Packs a program that is already built, for a trial of another version.
pub fn try_out(program: &Path, version: &str) -> Result<()> {
    let dist = root().join("dist");
    let name = format!("NimbTray-{version}-linux-x64");
    let folder = dist.join(&name);
    if folder.exists() {
        fs::remove_dir_all(&folder)?;
    }
    fill(&folder, program)?;
    for file in pack(&dist, &name, version)? {
        println!("{}", file.display());
    }
    Ok(())
}

/// Puts the files of both packages into `folder`, at the places where they are installed.
pub fn fill(folder: &Path, program: &Path) -> Result<()> {
    check(program)?;
    let share = folder.join("usr/share");
    let (ours, icons) = (root().join("packaging/linux"), root().join("assets/icon"));
    let texts = share.join("doc/nimbtray");
    for (from, to) in [
        (program.to_owned(), folder.join("usr/bin/nimbtray")),
        (ours.join("nimbtray.desktop"), share.join(format!("applications/{ID}.desktop"))),
        (ours.join("nimbtray.metainfo.xml"), share.join(format!("metainfo/{ID}.metainfo.xml"))),
        (icons.join("nimbtray.png"), share.join(format!("icons/hicolor/512x512/apps/{ID}.png"))),
        (icons.join("nimbtray.svg"), share.join(format!("icons/hicolor/scalable/apps/{ID}.svg"))),
        (ours.join("copyright"), texts.join("copyright")),
        (root().join("LICENSE"), texts.join("LICENSE.txt")),
        (root().join(third_party::FILE), texts.join(third_party::FILE)),
    ] {
        place(&from, &to)?;
    }
    Ok(())
}

/// Makes both packages from what [`fill`] has put into the folder `name`.
pub fn pack(dist: &Path, name: &str, version: &str) -> Result<[PathBuf; 2]> {
    let work = dist.join("linux");
    if work.exists() {
        fs::remove_dir_all(&work)?;
    }
    fs::create_dir_all(&work)?;
    let files = dist.join(name);
    let image = dist.join(format!("{name}.AppImage"));
    appimage(&files, &work.join("image"), &image)?;
    let deb = dist.join(format!("{name}.deb"));
    debian(&files, &work.join("deb"), &deb, version)?;
    fs::remove_dir_all(work)?;
    Ok([image, deb])
}

fn appimage(files: &Path, folder: &Path, image: &Path) -> Result<()> {
    copy(files, folder)?;
    // What the runtime starts, and what desktops show for the file.
    symlink("usr/bin/nimbtray", folder.join("AppRun"))?;
    for (name, place) in [
        (format!("{ID}.desktop"), format!("usr/share/applications/{ID}.desktop")),
        (format!("{ID}.png"), format!("usr/share/icons/hicolor/512x512/apps/{ID}.png")),
        (".DirIcon".into(), format!("{ID}.png")),
    ] {
        symlink(place, folder.join(name))?;
    }
    for (library, package) in LENT {
        let system = Path::new("/usr/lib/x86_64-linux-gnu").join(library);
        place(&system, &folder.join("usr/lib").join(library))?;
        let licence = Path::new("/usr/share/doc").join(package).join("copyright");
        place(&licence, &folder.join("usr/share/doc").join(package).join("copyright"))?;
    }
    let disk = folder.with_extension("squashfs");
    run(Command::new("mksquashfs")
        .arg(folder)
        .arg(&disk)
        .args(["-all-root", "-no-xattrs", "-noappend", "-no-progress", "-quiet"])
        .args(["-comp", "zstd", "-Xcompression-level", "22"]))?;
    let mut whole = fs::read(runtime()?)?;
    whole.extend(fs::read(disk)?);
    fs::write(image, whole)?;
    fs::set_permissions(image, fs::Permissions::from_mode(0o755))?;
    Ok(())
}

/// Downloads the beginning of the AppImage once, and looks at it every time.
fn runtime() -> Result<PathBuf> {
    let file = root().join("target/appimage-runtime");
    if !file.exists() {
        fs::create_dir_all(root().join("target"))?;
        run(Command::new("curl")
            .args(["--silent", "--show-error", "--fail", "--location", "--proto", "=https"])
            .arg("--output")
            .arg(&file)
            .arg(RUNTIME))?;
    }
    if package::sha256(&file)? == RUNTIME_SUM {
        return Ok(file);
    }
    fs::remove_file(file)?;
    Err("the runtime of the AppImage is not the one that we know".into())
}

fn debian(files: &Path, folder: &Path, deb: &Path, version: &str) -> Result<()> {
    copy(files, folder)?;
    let control = fs::read_to_string(root().join("packaging/linux/control"))?
        .replace("{version}", version)
        .replace("{libc}", LINUX_MINIMUM)
        // In units of 1024 bytes.
        .replace("{size}", &size(folder)?.div_ceil(1024).to_string());
    fs::create_dir(folder.join("DEBIAN"))?;
    fs::write(folder.join("DEBIAN/control"), control)?;
    // Not every version of Debian reads the newer way to compress.
    run(Command::new("dpkg-deb")
        .args(["--root-owner-group", "-Zxz", "--build"])
        .arg(folder)
        .arg(deb))
}

/// Whether the program starts on the systems that we name.
fn check(program: &Path) -> Result<()> {
    let program = program.to_str().ok_or("the path is not valid text")?;
    let about = output("readelf", &["--wide", "--dynamic", "--version-info", program])?;
    if let Some(other) = needed(&about).find(|library| !NEEDED.contains(library)) {
        return Err(format!("the program needs {other}, which not every desktop has").into());
    }
    let newest = newest_libc(&about).ok_or("the program names no version of the C library")?;
    if Some(newest) > numbers(LINUX_MINIMUM) {
        let (major, minor) = newest;
        return Err(format!("the program needs glibc {major}.{minor}, not {LINUX_MINIMUM}").into());
    }
    Ok(())
}

/// From lines such as `0x0001 (NEEDED) Shared library: [libc.so.6]`.
fn needed(about: &str) -> impl Iterator<Item = &str> {
    let lines = about.lines().filter(|line| line.contains("(NEEDED)"));
    lines.filter_map(|line| line.split_once('[')?.1.split_once(']')).map(|(library, _)| library)
}

/// From lines such as `0x0010: Name: GLIBC_2.34 Flags: none Version: 5`.
fn newest_libc(about: &str) -> Option<(u32, u32)> {
    let words = about.split_whitespace().filter_map(|word| word.strip_prefix("GLIBC_"));
    words.filter_map(numbers).max()
}

fn numbers(version: &str) -> Option<(u32, u32)> {
    let (major, minor) = version.split_once('.')?;
    Some((major.parse().ok()?, minor.split('.').next()?.parse().ok()?))
}

/// Copies what a file holds, and lets everybody read it. Programs keep the right to run.
fn place(from: &Path, to: &Path) -> Result<()> {
    let wrong = |error| format!("{}: {error}", from.display());
    fs::create_dir_all(to.parent().ok_or("no folder")?)?;
    fs::write(to, fs::read(from).map_err(wrong)?)?;
    let runs = from.metadata()?.permissions().mode() & 0o100 != 0;
    fs::set_permissions(to, fs::Permissions::from_mode(if runs { 0o755 } else { 0o644 }))?;
    Ok(())
}

fn copy(from: &Path, to: &Path) -> Result<()> {
    for file in files(from)? {
        place(&file, &to.join(file.strip_prefix(from)?))?;
    }
    Ok(())
}

fn size(folder: &Path) -> Result<u64> {
    let sizes = files(folder)?.into_iter().map(|file| Ok(file.metadata()?.len()));
    sizes.sum()
}

fn files(folder: &Path) -> Result<Vec<PathBuf>> {
    let mut found = Vec::new();
    for entry in fs::read_dir(folder)? {
        let path = entry?.path();
        if path.is_dir() { found.extend(files(&path)?) } else { found.push(path) }
    }
    Ok(found)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    const ABOUT: &str = "
 0x0000000000000001 (NEEDED)             Shared library: [libfontconfig.so.1]
 0x0000000000000001 (NEEDED)             Shared library: [libc.so.6]
  0x0010:   Name: GLIBC_2.2.5  Flags: none  Version: 9
  0x0020:   Name: GLIBC_2.34  Flags: none  Version: 5
  0x0030:   Name: GLIBC_2.9  Flags: none  Version: 4
  0x0040:   Name: GCC_4.2.0  Flags: none  Version: 3";

    #[test]
    fn the_oldest_system_is_read_from_the_program() {
        assert_eq!(newest_libc(ABOUT), Some((2, 34)));
        assert_eq!(newest_libc("GCC_3.0"), None);
        assert!(numbers(LINUX_MINIMUM) > Some((2, 9)));
        assert_eq!(needed(ABOUT).collect::<Vec<_>>(), ["libfontconfig.so.1", "libc.so.6"]);
    }

    #[test]
    fn both_packages_get_the_same_files() {
        let folder = std::env::temp_dir().join(format!("nimb-linux-{}", std::process::id()));
        let (from, to) = (folder.join("from"), folder.join("to"));
        for (name, mode) in [("usr/bin/nimbtray", 0o700), ("usr/share/doc/copyright", 0o600)] {
            let file = from.join(name);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(&file, name).unwrap();
            fs::set_permissions(&file, fs::Permissions::from_mode(mode)).unwrap();
        }
        copy(&from, &to).unwrap();
        let mode = |name: &str| to.join(name).metadata().unwrap().permissions().mode() & 0o777;
        assert_eq!(mode("usr/bin/nimbtray"), 0o755);
        assert_eq!(mode("usr/share/doc/copyright"), 0o644);
        assert_eq!(size(&to).unwrap(), size(&from).unwrap());
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn the_control_file_is_filled_in() {
        let control = fs::read_to_string(root().join("packaging/linux/control")).unwrap();
        for part in ["{version}", "{libc}", "{size}"] {
            assert_eq!(control.matches(part).count(), 1, "{part}");
        }
        assert!(control.ends_with(".\n"), "dpkg wants a line break at the end");
    }
}
