//! Signs a release and writes the list that installed copies read, see docs/updates.md.
//!
//! Only the maintainer can do this, on their own computer: the key never goes to GitHub.

use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};

use crate::package::{PACKAGES, VERSION};
use crate::{Result, output, run};

const LIST: &str = "update.toml";
/// How every signature of the current form begins. Installed copies refuse the old one.
const FORM: &str = "RUQ";

/// `folder` holds the files of the draft release.
pub fn sign(folder: &Path) -> Result<()> {
    let key = match env::var_os("NIMBTRAY_UPDATE_KEY") {
        Some(key) => PathBuf::from(key),
        None => env::home_dir().ok_or("no home folder")?.join("NimbTray-keys/update.key"),
    };
    let mut packages = Vec::new();
    for package in PACKAGES {
        let file = folder.join(package.file());
        if file.exists() {
            packages.push((package, file));
        } else if package.system == "Linux" {
            // It is not a part of every release yet.
            println!("Without {}", package.name);
        } else {
            return Err(format!("{} is missing", file.display()).into());
        }
    }
    let files: Vec<_> = packages.iter().map(|(_, file)| file.clone()).collect();
    // The draft may have been damaged on its way here.
    run(Command::new("shasum")
        .args(["-a", "256", "--check", "--strict", "SHA256SUMS"])
        .current_dir(folder))?;

    println!("Password for the packages:");
    minisign(&key, &files)?;
    let mut list = format!("format = 1\nversion = \"{VERSION}\"\n");
    for (package, file) in &packages {
        let system = package.minimum();
        let name = file.file_name().and_then(|name| name.to_str()).ok_or("no name")?;
        let size = fs::metadata(file)?.len();
        let place = signature_of(file);
        let signature = fs::read_to_string(&place)?;
        check_form(&signature)?;
        // It is a part of the list, and people only look for the two files of the list.
        fs::remove_file(place)?;
        list += &format!(
            "\n[packages.{}]\nfile = \"{name}\"\nsize = {size}\nsystem = \"{system}\"\nsignature = \"\"\"\n{signature}\"\"\"\n",
            package.name
        );
    }
    let list_file = folder.join(LIST);
    fs::write(&list_file, list)?;
    println!("Password for the list:");
    minisign(&key, std::slice::from_ref(&list_file))?;
    check_form(&fs::read_to_string(signature_of(&list_file))?)?;

    let public = fs::read_to_string(key.with_extension("pub"))?;
    let public = public.lines().last().ok_or("the public key is empty")?;
    let program = fs::read_to_string(crate::root().join("crates/nimb-update/src/lib.rs"))?;
    if !program.contains(&format!("\"{public}\"")) {
        return Err("this key is not built into the program, so nobody could update".into());
    }
    let list_file = list_file.to_str().ok_or("the path is not valid text")?;
    println!("{}", output("minisign", &["-V", "-P", public, "-m", list_file])?.trim());
    println!("Upload {LIST} and {LIST}.minisig, then publish the release.");
    Ok(())
}

/// Asks for the password in the terminal, once for all files.
fn minisign(key: &Path, files: &[PathBuf]) -> Result<()> {
    let comment = format!("NimbTray {VERSION}");
    run(Command::new("minisign")
        .arg("-S")
        .arg("-s")
        .arg(key)
        .args(["-t", &comment, "-m"])
        .args(files))
}

fn signature_of(file: &Path) -> PathBuf {
    let mut name = file.as_os_str().to_owned();
    name.push(".minisig");
    name.into()
}

fn check_form(signature: &str) -> Result<()> {
    let is_current = signature.lines().nth(1).is_some_and(|line| line.starts_with(FORM));
    if is_current { Ok(()) } else { Err("minisign made a signature of the old form".into()) }
}
