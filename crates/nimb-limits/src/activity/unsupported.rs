use std::path::PathBuf;

use super::OnChange;

pub(super) struct Watch;

pub(super) fn watch(_: &[PathBuf], _: &OnChange) -> Vec<Watch> {
    Vec::new()
}
