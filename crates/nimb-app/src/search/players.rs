//! Opens a video at a time, in the application that the user has for it.

use std::{path::Path, process::Command, thread};

use crate::modules::report;

/// Those that take a time, and how they want it, in seconds.
const PLAYERS: [(&str, &str); 3] = [
    ("com.colliderli.iina", "--mpv-start="),
    ("org.videolan.vlc", "--start-time="),
    ("io.mpv", "--start="),
];

fn word(id: &str) -> Option<&'static str> {
    PLAYERS.iter().find(|(own, _)| own.eq_ignore_ascii_case(id)).map(|(_, word)| *word)
}

/// Whether the application for this video can begin at a time.
pub fn takes_time(path: &Path) -> bool {
    let id = nimb_shell::app_for(path).and_then(|app| nimb_shell::bundle_id(&app));
    id.is_some_and(|id| word(&id).is_some())
}

/// False if the application of the user cannot do it.
pub fn open_at(path: &Path, second: u32) -> bool {
    let Some(app) = nimb_shell::app_for(path) else { return false };
    let Some(word) = nimb_shell::bundle_id(&app).and_then(|id| word(&id)) else { return false };
    let mut open = Command::new("/usr/bin/open");
    // Another one, because the one that is open already does not hear the words.
    open.arg("-n").arg("-a").arg(app).arg("--args").arg(format!("{word}{second}")).arg(path);
    let open = move || report("open the video", open.status());
    report("open the video", thread::Builder::new().name("open".into()).spawn(open)).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_known_players_take_a_time() {
        assert_eq!(word("org.videolan.VLC"), Some("--start-time="));
        assert_eq!(word("com.apple.QuickTimePlayerX"), None);
    }
}
