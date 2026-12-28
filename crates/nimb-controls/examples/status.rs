//! Prints the current values, then every change the system reports.
//!
//! `cargo run -p nimb-controls --example status` runs until Ctrl-C. A number
//! after `--` is a time limit in seconds. The example changes nothing.

use std::{
    fmt::Debug,
    sync::mpsc::{self, Receiver},
    time::{Duration, Instant},
};

use nimb_controls::{
    audio::{self, AudioControl, Change, Level},
    awake,
    battery::{self, PowerMonitor},
    brightness::{self, Brightness},
};

fn main() {
    let limit = std::env::args().nth(1).and_then(|seconds| seconds.parse().ok());
    let (sender, changes) = mpsc::channel();

    println!("audio: {:?}, switching: {:?}", audio::support(), audio::switch_support());
    let send = sender.clone();
    let audio = report(AudioControl::new(move |change| {
        let _ = send.send(match change {
            Change::Level(level) => describe_level(level),
            Change::Output(Some(device)) => format!("output is now {}", device.name),
            Change::Output(None) => "there is no output device".into(),
            Change::Outputs(devices) => format!("outputs: {}", names(&devices)),
        });
    }));
    if let Some(audio) = &audio {
        if let Some(level) = report(audio.level()) {
            println!("  {}", describe_level(level));
        }
        if let Some(Some(device)) = report(audio.output()) {
            println!("  output: {}", device.name);
        }
        if let Some(devices) = report(audio.outputs()) {
            println!("  outputs: {}", names(&devices));
        }
    }

    if let Some(microphone) = report(AudioControl::for_inputs(|_| {})) {
        let name = report(microphone.output()).flatten().map(|device| device.name);
        let level = report(microphone.level()).map(describe_level);
        let others = report(microphone.outputs()).map(|devices| names(&devices));
        println!("microphone: {name:?}, {level:?}, of {others:?}");
    }

    println!("brightness: {:?}", brightness::support());
    let send = sender.clone();
    let brightness = report(Brightness::new(move |level| {
        let _ = send.send(format!("brightness {}", percent(level)));
    }));
    if let Some(level) = brightness.as_ref().and_then(|control| report(control.level())) {
        println!("  {}", percent(level));
    }

    println!("battery: {:?}", battery::support());
    if let Some(status) = report(battery::status()) {
        println!("  {status:?}");
    }
    let _monitor = report(PowerMonitor::new(move |status| {
        let _ = sender.send(format!("power {status:?}"));
    }));

    println!("keep awake: {:?}", awake::support());

    println!("waiting for changes");
    print_changes(&changes, limit.map(Duration::from_secs));
}

/// Sleeps on the channel, so the process uses no CPU between changes.
fn print_changes(changes: &Receiver<String>, limit: Option<Duration>) {
    let started = Instant::now();
    loop {
        let change = match limit {
            Some(limit) => changes.recv_timeout(limit.saturating_sub(started.elapsed())).ok(),
            None => changes.recv().ok(),
        };
        let Some(change) = change else { return };
        println!("{:>7.2} s  {change}", started.elapsed().as_secs_f32());
    }
}

fn report<T, E: Debug>(result: Result<T, E>) -> Option<T> {
    result.inspect_err(|error| println!("  {error:?}")).ok()
}

fn describe_level(level: Level) -> String {
    let volume = level.volume.map_or("not adjustable".into(), percent);
    let muted = match level.muted {
        Some(true) => ", muted",
        Some(false) => "",
        None => ", no mute control",
    };
    format!("volume {volume}{muted}")
}

fn percent(level: f32) -> String {
    format!("{:.0}%", level * 100.0)
}

fn names(devices: &[audio::OutputDevice]) -> String {
    devices.iter().map(|device| device.name.as_str()).collect::<Vec<_>>().join(", ")
}
