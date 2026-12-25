//! Prints every change of the "now playing" state.
//!
//! Type `p` to play or pause, `n` for next, `b` for previous, `s 42` to seek to 42 seconds and
//! `q` to quit.

use std::io;
use std::time::{Duration, Instant};

use nimb_media::{Command, MediaService, MediaState};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    println!("before start: {:?}", nimb_media::support());
    let started = Instant::now();
    let service = MediaService::start(move |state| print_state(started, state))?;

    for line in io::stdin().lines() {
        let line = line?;
        let command = match line.trim() {
            "p" => Command::PlayPause,
            "n" => Command::Next,
            "b" => Command::Previous,
            "?" => {
                println!("{:?}", service.support());
                continue;
            }
            "q" => break,
            other => match other.strip_prefix("s ").and_then(|seconds| seconds.parse().ok()) {
                Some(seconds) => Command::Seek(Duration::from_secs(seconds)),
                None => {
                    println!("commands: p, n, b, s <seconds>, ?, q");
                    continue;
                }
            },
        };
        if let Err(error) = service.send(command) {
            println!("{command:?}: {error}");
        }
    }

    let stopping = Instant::now();
    drop(service);
    println!("stopped in {:?}", stopping.elapsed());
    Ok(())
}

fn print_state(started: Instant, state: Option<MediaState>) {
    print!("[{:7.3}] ", started.elapsed().as_secs_f64());
    let Some(state) = state else {
        println!("nothing is playing");
        return;
    };
    println!(
        "{} {:?} / {:?} / {:?}, {:.1?} of {:.1?} at {}x, {:?}, {}",
        if state.playing { "playing" } else { "paused " },
        state.title,
        state.artist,
        state.album,
        state.position.unwrap_or_default(),
        state.duration.unwrap_or_default(),
        state.rate,
        state.artwork,
        state.source_app,
    );
}
