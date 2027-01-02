//! Writes the files for the package managers from what is in `dist/`. Nothing is published.

use std::{fs, path::Path};

use crate::package::{PACKAGES, VERSION};
use crate::{Result, root};

/// The package on npm, the name of its system there, and the name in our own packages. npm refused
/// `nimbtray-win32-x64` as spam, so that one belongs to our account. `nimbtray.js` has the same names.
const NPM: [(&str, &str, &str, &str); 3] = [
    ("nimbtray-darwin-arm64", "darwin", "arm64", "macos-apple-silicon"),
    ("nimbtray-darwin-x64", "darwin", "x64", "macos-intel"),
    ("@remdee1396/nimbtray-win32-x64", "win32", "x64", "windows-x64"),
];

/// Makes one package that starts NimbTray and one with the program for each system. npm installs
/// only the program that fits. With `incomplete`, systems that are missing in `dist/` are left out,
/// so that one computer can try its own.
pub fn npm(incomplete: bool) -> Result<()> {
    let ours = PACKAGES.iter().filter(|package| package.system != "Linux").count();
    assert_eq!(NPM.len(), ours, "every package is also on npm, except that for Linux");
    let dist = root().join("dist");
    let target = dist.join("npm");
    if target.exists() {
        fs::remove_dir_all(&target)?;
    }
    let mut programs = Vec::new();
    for (name, system, processor, ours) in NPM {
        let built = dist.join(format!("NimbTray-{VERSION}-{ours}"));
        if !built.exists() {
            if incomplete {
                continue;
            }
            return Err(format!("{} is missing", built.display()).into());
        }
        let folder = target.join(format!("nimbtray-{system}-{processor}"));
        copy(&built, &folder)?;
        fs::write(folder.join("package.json"), program_json(name, system, processor))?;
        fs::write(
            folder.join("README.md"),
            format!(
                "# {name}\n\nThe program for {system} {processor}. Install [nimbtray](https://www.npmjs.com/package/nimbtray) instead.\n"
            ),
        )?;
        fs::copy(root().join("LICENSE"), folder.join("LICENSE"))?;
        programs.push(name);
    }
    if programs.is_empty() {
        return Err("no program in dist/, run `cargo xtask package` first".into());
    }

    let folder = target.join("nimbtray");
    fs::create_dir_all(&folder)?;
    for file in ["nimbtray.js", "README.md"] {
        fs::copy(root().join("packaging/npm").join(file), folder.join(file))?;
    }
    fs::copy(root().join("LICENSE"), folder.join("LICENSE"))?;
    fs::write(folder.join("package.json"), launcher_json(&programs))?;
    println!("dist/npm: nimbtray, {}", programs.join(", "));
    Ok(())
}

const COMMON: &str = r#""license": "GPL-3.0-or-later",
  "homepage": "https://github.com/RemDee13/NimbTray",
  "repository": { "type": "git", "url": "git+https://github.com/RemDee13/NimbTray.git" },
  "bugs": "https://github.com/RemDee13/NimbTray/issues""#;

fn launcher_json(programs: &[&str]) -> String {
    // Exactly the same version, because both parts come from one release.
    let programs: Vec<_> =
        programs.iter().map(|name| format!("    \"{name}\": \"{VERSION}\"")).collect();
    format!(
        r#"{{
  "name": "nimbtray",
  "version": "{VERSION}",
  "description": "A light panel at the top edge of the screen: AI plan limits, music, timers, clipboard history and more",
  "keywords": ["macos", "windows", "panel", "claude", "chatgpt", "gemini", "limits", "clipboard", "rust"],
  {COMMON},
  "bin": {{ "nimbtray": "nimbtray.js" }},
  "files": ["nimbtray.js"],
  "engines": {{ "node": ">=18" }},
  "optionalDependencies": {{
{}
  }}
}}
"#,
        programs.join(",\n")
    )
}

fn program_json(name: &str, system: &str, processor: &str) -> String {
    let files =
        if system == "darwin" { "NimbTray.app" } else { "NimbTray.exe\", \"*.txt\", \"*.md" };
    format!(
        r#"{{
  "name": "{name}",
  "version": "{VERSION}",
  "description": "NimbTray for {system} {processor}, installed by the package nimbtray",
  {COMMON},
  "os": ["{system}"],
  "cpu": ["{processor}"],
  "files": ["{files}"]
}}
"#
    )
}

/// Programs keep the right to run.
fn copy(from: &Path, to: &Path) -> Result<()> {
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let place = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy(&entry.path(), &place)?;
        } else {
            fs::copy(entry.path(), place)?;
        }
    }
    Ok(())
}

/// Fills in the cask for our Homebrew tap with the version and the checksum of the disk image.
pub fn cask() -> Result<()> {
    let dist = root().join("dist");
    let image = format!("NimbTray-{VERSION}-macos-universal.dmg");
    let sum = fs::read_to_string(dist.join(format!("{image}.sha256")))
        .map_err(|_| format!("dist/{image}.sha256 is missing, run `cargo xtask dmg` first"))?;
    let sum = sum.split_whitespace().next().ok_or("the checksum is empty")?;
    let cask = fs::read_to_string(root().join("packaging/homebrew/nimbtray.rb"))?;
    fs::write(dist.join("nimbtray.rb"), filled(&cask, sum))?;
    println!("dist/nimbtray.rb");
    Ok(())
}

/// Only the line of the version. In the address, `#{version}` is for Homebrew itself.
fn filled(cask: &str, sum: &str) -> String {
    cask.replace("\"{version}\"", &format!("\"{VERSION}\"")).replace("{sha256}", sum)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn homebrew_fills_in_the_address_itself() {
        let cask = filled(include_str!("../../packaging/homebrew/nimbtray.rb"), "0123abcd");
        assert!(cask.contains(&format!("version \"{VERSION}\"")));
        assert!(cask.contains("sha256 \"0123abcd\""));
        assert!(cask.contains("/v#{version}/NimbTray-#{version}-macos-universal.dmg\""));
        assert!(!cask.contains("\"{"), "something is not filled in");
    }
}
