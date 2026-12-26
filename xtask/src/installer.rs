//! Builds the installer for Windows with Inno Setup.

use std::{env, path::PathBuf, process::Command};

use crate::package::{self, VERSION};
use crate::{Result, root, run};

/// Packs what `cargo xtask package` has built. What the installer does is in
/// `packaging/windows/nimbtray.iss`.
pub fn build() -> Result<()> {
    let dist = root().join("dist");
    let source = dist.join(format!("NimbTray-{VERSION}-windows-x64"));
    if !source.join("NimbTray.exe").exists() {
        return Err("no program in dist/, run `cargo xtask package` first".into());
    }
    let name = format!("NimbTray-{VERSION}-windows-x64-setup");
    run(Command::new(compiler()?)
        .arg("/Q")
        .arg(format!("/DVersion={VERSION}"))
        .arg(format!("/DSource={}", source.display()))
        .arg(format!("/DOutput={}", dist.display()))
        .arg(format!("/DName={name}"))
        .arg(root().join("packaging/windows/nimbtray.iss")))?;
    package::finish(&dist.join(format!("{name}.exe")))
}

fn compiler() -> Result<PathBuf> {
    let programs = env::var_os("ProgramFiles(x86)").ok_or("no folder for programs")?;
    let compiler = PathBuf::from(programs).join("Inno Setup 6/ISCC.exe");
    if compiler.exists() { Ok(compiler) } else { Err("Inno Setup 6 is not installed".into()) }
}
