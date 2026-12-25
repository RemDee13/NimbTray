//! Finds a tool in the places where its own installer puts it.
//!
//! An application that was started from the desktop does not get the `PATH` of the terminal, so
//! that variable is of no use here.

use std::path::{Path, PathBuf};

/// Folders that begin with `~/` are inside the home folder.
pub fn all(chosen: Option<&Path>, places: &[&str]) -> Vec<PathBuf> {
    if let Some(chosen) = chosen {
        // The user's own choice is not silently replaced by something else.
        return Some(chosen)
            .filter(|path| is_program(path))
            .map(Path::to_owned)
            .into_iter()
            .collect();
    }
    let home = std::env::home_dir();
    places
        .iter()
        .filter_map(|place| match place.strip_prefix("~/") {
            Some(inside) => Some(home.as_ref()?.join(inside)),
            None => Some(PathBuf::from(place)),
        })
        .map(|path| match std::env::consts::EXE_SUFFIX {
            "" => path,
            suffix => path.with_extension(suffix.trim_start_matches('.')),
        })
        .filter(|path| is_program(path))
        .collect()
}

pub fn first(chosen: Option<&Path>, places: &[&str]) -> Option<PathBuf> {
    all(chosen, places).into_iter().next()
}

fn is_program(path: &Path) -> bool {
    path.is_absolute() && path.is_file()
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn a_wrong_choice_finds_nothing() {
        let this = std::env::current_exe().unwrap();
        let place = this.to_str().unwrap();
        assert_eq!(first(None, &["/nothing/here", place]), Some(this.clone()));
        assert_eq!(first(Some(&this), &[]), Some(this.clone()));
        assert_eq!(first(Some(Path::new("/nothing/here")), &[place]), None);
        assert_eq!(first(Some(Path::new("relative")), &[place]), None);
    }
}
