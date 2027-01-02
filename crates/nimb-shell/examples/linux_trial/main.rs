//! Uses a finished program on Linux as a person would: presses, types, and looks at which windows
//! are there. It takes the mouse and the keyboard for some minutes.
//!
//! `cargo run -p nimb-shell --example linux_trial -- nimbtray FOLDER` leaves pictures of the screen
//! in the folder, and fails if something did not go as it should. It needs `xdotool`, `xwininfo`,
//! `xterm`, and `import` for the pictures. `TRIAL_PICTURE` is another command for a picture, for a
//! compositor whose windows X11 does not see. `TRIAL_PART` is one of `basics`, `desk`, `computer`, `keys`,
//! `sound`, `words` and `pages`, so that they can run at the same time. Without it all of them run.
//! `TRIAL_WTYPE` is for a compositor that keeps from X11 who has the keyboard. There nobody asks
//! X11 about it, and `wtype` presses Escape through the compositor.
//!
//! `TRIAL_SOUND` starts and stops the server of the sound, see `trial/sound.rs`.
//!
//! `TRIAL_DESK` is the program that plays a bar with icons and a player of music, and
//! `TRIAL_BATTERY` the folder of the battery that the kernel has for tests. With `TRIAL_LID` it
//! makes a lid and closes it. Set that only where a closed lid does not put the computer to sleep.

#[cfg(target_os = "linux")]
fn main() {
    let mut arguments = std::env::args_os().skip(1).map(std::path::PathBuf::from);
    let (Some(program), Some(folder)) = (arguments.next(), arguments.next()) else {
        eprintln!("linux_trial PROGRAM FOLDER");
        std::process::exit(2);
    };
    let failed = trial::run(&program, &folder).expect("the trial can begin");
    if failed > 0 {
        eprintln!("{failed} did not go as they should");
        std::process::exit(1);
    }
}

#[cfg(not(target_os = "linux"))]
fn main() {
    eprintln!("only for Linux");
}

#[cfg(target_os = "linux")]
mod trial;
