//! Builds the disk image for macOS, whose window shows how to install.

use std::{fs, os::unix::fs::symlink, path::Path, path::PathBuf, process::Command, thread};
use std::{process::Stdio, time::Duration};

use crate::ds_store::{self, Window};
use crate::package::{self, VERSION};
use crate::{Result, output, root, run};

/// The name of the volume, and so the title of the window.
const VOLUME: &str = "NimbTray";
const APP: &str = "NimbTray.app";
const PICTURE: &str = ".background/window.tiff";

/// The picture is `assets/dmg/window.svg`. Its size and these places belong together.
const WINDOW: Window = Window {
    size: (660, 396),
    icon_size: 112,
    text_size: 13,
    background: PICTURE,
    icons: &[
        (APP, (180, 170)),
        ("Applications", (480, 170)),
        // Seen only by people who let Finder show hidden files. Below the edge of the window.
        (".background", (100, 700)),
        (".VolumeIcon.icns", (230, 700)),
        (".DS_Store", (360, 700)),
        (".fseventsd", (490, 700)),
        (".Trashes", (620, 700)),
    ],
};

/// Puts the programs that `cargo xtask package` has built into one image. With both of them it
/// fits every Mac. With one of them it is only good for trying the window.
pub fn build() -> Result<()> {
    let dist = root().join("dist");
    let built: Vec<(&str, PathBuf)> = ["apple-silicon", "intel"]
        .map(|kind| (kind, dist.join(format!("NimbTray-{VERSION}-macos-{kind}")).join(APP)))
        .into_iter()
        .filter(|(_, app)| app.exists())
        .collect();
    let (kind, apps) = match &built[..] {
        [] => return Err("no program in dist/, run `cargo xtask package` first".into()),
        [(kind, app)] => (*kind, vec![app]),
        _ => ("universal", built.iter().map(|(_, app)| app).collect()),
    };

    let work = dist.join("dmg");
    if work.exists() {
        fs::remove_dir_all(&work)?;
    }
    let contents = work.join("contents");
    fs::create_dir_all(contents.join(".background"))?;
    let app = contents.join(APP);
    run(Command::new("ditto").arg(apps[0]).arg(&app))?;
    if apps.len() > 1 {
        for part in package::PROGRAMS {
            // The media helper is always built for both, and `lipo` refuses to join it again.
            let first = apps[0].join(part);
            if output("lipo", &["-archs", &first.to_string_lossy()])?.split_whitespace().count() > 1
            {
                continue;
            }
            let parts = apps.iter().map(|app| app.join(part));
            run(Command::new("lipo")
                .arg("-create")
                .args(parts)
                .arg("-output")
                .arg(app.join(part)))?;
        }
        package::sign(&app)?;
    }
    symlink("/Applications", contents.join("Applications"))?;
    fs::copy(root().join("assets/dmg/window.tiff"), contents.join(PICTURE))?;
    fs::copy(root().join("assets/icon/nimbtray.icns"), contents.join(".VolumeIcon.icns"))?;

    let draft = work.join("draft.dmg");
    // Room for the look of the window, which comes later.
    let size = format!("{}m", folder_size(&contents)? / 1_000_000 + 8);
    run(Command::new("hdiutil")
        .args(["create", "-quiet", "-fs", "HFS+", "-format", "UDRW", "-volname", VOLUME])
        .args(["-size", &size, "-srcfolder"])
        .args([&contents, &draft]))?;
    arrange(&draft, &work.join("volume"))?;

    let image = dist.join(format!("NimbTray-{VERSION}-macos-{kind}.dmg"));
    if image.exists() {
        fs::remove_file(&image)?;
    }
    run(Command::new("hdiutil")
        .args(["convert", "-quiet", "-format", "ULMO", "-o"])
        .args([&image, &draft]))?;
    run(Command::new("hdiutil").args(["verify", "-quiet"]).arg(&image))?;
    fs::remove_dir_all(&work)?;
    package::finish(&image)
}

/// Opens the draft where no window of Finder comes up, and writes the look of its window.
fn arrange(draft: &Path, place: &Path) -> Result<()> {
    fs::create_dir_all(place)?;
    run(Command::new("hdiutil")
        .args(["attach", "-quiet", "-nobrowse", "-noautoopen", "-noverify", "-mountpoint"])
        .args([place, draft]))?;
    let arranged = ds_store::write(place, VOLUME, &WINDOW).and_then(|()| {
        // The flag in the information for Finder that the volume has an icon of its own.
        let flags = format!("{}0400{}", "0".repeat(16), "0".repeat(44));
        run(Command::new("xattr").args(["-wx", "com.apple.FinderInfo", &flags]).arg(place))
    });
    detach(place)?;
    arranged
}

/// Spotlight and other services may look at a new volume for a moment.
fn detach(place: &Path) -> Result<()> {
    for _ in 0..10 {
        let mut hdiutil = Command::new("hdiutil");
        if hdiutil.args(["detach", "-quiet"]).arg(place).stderr(Stdio::null()).status()?.success() {
            return Ok(());
        }
        thread::sleep(Duration::from_secs(1));
    }
    run(Command::new("hdiutil").args(["detach", "-quiet", "-force"]).arg(place))
}

fn folder_size(folder: &Path) -> Result<u64> {
    let folder = folder.to_str().ok_or("the path is not valid text")?;
    let answer = output("du", &["-sk", folder])?;
    Ok(answer.split_whitespace().next().ok_or("du printed nothing")?.parse::<u64>()? * 1024)
}
