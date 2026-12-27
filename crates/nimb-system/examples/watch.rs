//! Prints a line per second: `cargo run -p nimb-system --example watch -- [seconds]`.

use std::thread::sleep;
use std::time::{Duration, Instant};

use nimb_system::{Disks, Group, History, Sampler, Snapshot};

fn main() {
    let seconds = std::env::args().nth(1).and_then(|text| text.parse().ok()).unwrap_or(5);

    let start = Instant::now();
    let mut sampler = Sampler::new();
    println!("opened in {:.2} ms", milliseconds(start.elapsed()));
    for group in Group::ALL {
        println!("{group:?}: {:?}", sampler.support(group));
    }

    let mut disks = Disks::new();
    for disk in disks.list(true) {
        println!("{disk:?}");
    }
    let start = Instant::now();
    disks.list(true);
    println!("disks listed again in {:.2} ms", milliseconds(start.elapsed()));

    let mut cpu_history = History::<60>::new();
    let mut times = Vec::new();
    for second in 0..=seconds {
        if second > 0 {
            sleep(Duration::from_secs(1));
        }
        let start = Instant::now();
        let snapshot = sampler.sample();
        let time = milliseconds(start.elapsed());
        times.push(time);
        if let Some(cpu) = &snapshot.cpu {
            cpu_history.push(cpu.total);
        }
        println!("{} | sampled in {time:.2} ms", line(&snapshot));
    }

    times.sort_by(f64::total_cmp);
    println!(
        "sample(): median {:.2} ms, longest {:.2} ms; highest CPU use {}",
        times[times.len() / 2],
        times[times.len() - 1],
        cpu_history.max().map_or("unknown".into(), percent),
    );
}

fn line(snapshot: &Snapshot) -> String {
    let cpu = snapshot.cpu.as_ref().map(|cpu| {
        let cores: Vec<_> = cpu.cores.iter().map(|&core| percent(core)).collect();
        format!("{} [{}]", percent(cpu.total), cores.join(" "))
    });
    let memory = snapshot.memory.map(|memory| {
        let pressure = memory.pressure.map_or("unknown".into(), |level| format!("{level:?}"));
        format!("{:.2}/{:.2} GiB, {pressure}", gib(memory.used), gib(memory.total))
    });
    let disk =
        snapshot.disk.map(|disk| format!("{:.1}/{:.1} GiB", gib(disk.used), gib(disk.total)));
    let network = snapshot.network.map(|rate| {
        format!("in {:.1} out {:.1} KiB/s", rate.received / 1024.0, rate.sent / 1024.0)
    });
    let degrees = |value: Option<f32>| value.map(|value| format!("{value:.1} C"));
    let fields = [
        ("CPU", cpu),
        ("memory", memory),
        ("disk", disk),
        ("network", network),
        ("CPU temp", degrees(snapshot.temperatures.cpu)),
        ("GPU temp", degrees(snapshot.temperatures.gpu)),
    ];
    fields
        .map(|(name, value)| format!("{name} {}", value.unwrap_or_else(|| "-".into())))
        .join(" | ")
}

fn percent(share: f32) -> String {
    format!("{:.0}%", share * 100.0)
}

fn gib(bytes: u64) -> f64 {
    bytes as f64 / f64::from(1 << 30)
}

fn milliseconds(time: Duration) -> f64 {
    time.as_secs_f64() * 1000.0
}
