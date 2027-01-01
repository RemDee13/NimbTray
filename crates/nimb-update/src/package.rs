//! Downloads the package of a release. What is in it is used only after its signature is checked.

use std::{fs::File, io, path::Path, time::Duration};

use nimb_core::files;

use crate::{Problem, Release, Updates, fetch, signature};

/// Our release blocker is 30 MB. No signed list should make anybody download more than this.
const LARGEST: u64 = 100_000_000;
/// Enough for a slow connection.
const DOWNLOAD_PATIENCE: Duration = Duration::from_secs(15 * 60);

impl Updates {
    /// Downloads the package into `archive` and checks it. Returns the name of the folder in it.
    pub(crate) fn download<'a>(
        &self,
        release: &'a Release,
        archive: &Path,
    ) -> Result<&'a str, Problem> {
        let package = release.package.as_ref().ok_or(Problem::NotInstalled)?;
        if package.size > LARGEST {
            return Err(Problem::NotVerified);
        }
        let path = format!("releases/download/v{}/{}", release.version, package.file);
        files::remove_if_exists(archive).map_err(not_installed)?;
        let mut file = files::ensure_private_file(archive).map_err(not_installed)?;
        fetch::file(&self.source, &path, package.size, DOWNLOAD_PATIENCE, &mut file)?;
        drop(file);
        let mut file = File::open(archive).map_err(not_installed)?;
        signature::check(&self.source.keys, &package.signature, &mut file)?;
        // The archive has one folder with its own name.
        Ok(package.file.strip_suffix(".zip").unwrap_or(&package.file))
    }
}

pub(crate) fn not_installed(error: io::Error) -> Problem {
    nimb_core::log_error!("cannot prepare the update: {error}");
    Problem::NotInstalled
}
