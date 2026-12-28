//! Prints the programs that make a sound or use the microphone, then every change.
//!
//! `cargo run -p nimb-controls --example programs -- 20` runs for 20 seconds and changes nothing.
//! With `<identifier> <percent> [<device>]` behind the seconds it also changes one program, and on
//! macOS the system then asks for a permission.

use std::{sync::mpsc, time::Duration};

use nimb_controls::audio::{self, AudioControl, DeviceId, ProgramChange, ProgramMixer, Wish};

fn main() {
    let mut words = std::env::args().skip(1);
    let seconds = words.next().and_then(|seconds| seconds.parse().ok()).unwrap_or(10);
    println!("programs: {:?}, {:?}", audio::programs_support(), audio::program_powers());
    if let Ok(outputs) = AudioControl::new(|_| {}).and_then(|audio| audio.outputs()) {
        for output in outputs {
            let carries = audio::carries_programs(&output.id);
            println!("  {} ({}), carries programs: {carries}", output.name, output.id.as_str());
        }
    }
    let (sender, changes) = mpsc::channel();
    let mixer = match ProgramMixer::new(move |change| drop(sender.send(change))) {
        Ok(mixer) => mixer,
        Err(error) => return println!("{error}"),
    };
    if let (Some(id), Some(percent)) = (words.next(), words.next()) {
        let gain = percent.parse::<f32>().unwrap_or(100.0) / 100.0;
        mixer.set(vec![Wish { id, gain, muted: false, output: words.next().map(DeviceId::new) }]);
    }
    let end = std::time::Instant::now() + Duration::from_secs(seconds);
    while let Ok(change) =
        changes.recv_timeout(end.saturating_duration_since(std::time::Instant::now()))
    {
        match change {
            ProgramChange::Access(access) => println!("access: {access:?}"),
            ProgramChange::Programs(programs) => {
                println!("programs:");
                for one in programs {
                    let (plays, listens) = (one.plays, one.listens);
                    println!("  {} plays: {plays}, listens: {listens}", one.id);
                }
            }
        }
    }
}
