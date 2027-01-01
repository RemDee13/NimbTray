//! Temperatures from the drivers of the kernel, each of which has a folder with a name.

use std::{
    fs,
    path::{Path, PathBuf},
};

/// The processors of Intel and AMD, and the small ones of ARM.
const CPU: [&str; 5] = ["coretemp", "k10temp", "zenpower", "k8temp", "cpu_thermal"];
/// The driver of NVIDIA itself has none here.
const GPU: [&str; 4] = ["amdgpu", "nouveau", "xe", "i915"];
/// It can be higher than the real one on purpose, to make the fan turn faster.
const FOR_THE_FAN: &str = "Tctl";
const REAL: &str = "Tdie";

#[derive(Default)]
pub struct Sensors {
    cpu: Vec<PathBuf>,
    gpu: Vec<Card>,
}

struct Card {
    folder: PathBuf,
    files: Vec<PathBuf>,
}

impl Sensors {
    pub fn find(folder: &Path) -> Self {
        let mut sensors = Self::default();
        for folder in fs::read_dir(folder).into_iter().flatten().flatten().map(|d| d.path()) {
            let name = fs::read_to_string(folder.join("name")).unwrap_or_default();
            if CPU.contains(&name.trim()) {
                sensors.cpu.extend(files(&folder));
            } else if GPU.contains(&name.trim()) {
                let files = files(&folder);
                if !files.is_empty() {
                    sensors.gpu.push(Card { folder, files });
                }
            }
        }
        sensors
    }

    pub fn has_cpu(&self) -> bool {
        !self.cpu.is_empty()
    }

    pub fn has_gpu(&self) -> bool {
        !self.gpu.is_empty()
    }

    pub fn cpu(&self) -> Option<f32> {
        hottest(&self.cpu)
    }

    /// A card that sleeps is left alone, because the question could wake it up.
    pub fn gpu(&self) -> Option<f32> {
        let sleeps = |card: &&Card| {
            let status = fs::read_to_string(card.folder.join("device/power/runtime_status"));
            status.is_ok_and(|status| status.trim() == "suspended")
        };
        let cards = self.gpu.iter().filter(|card| !sleeps(card));
        cards.filter_map(|card| hottest(&card.files)).reduce(f32::max)
    }
}

fn files(folder: &Path) -> Vec<PathBuf> {
    let all = fs::read_dir(folder).into_iter().flatten().flatten();
    let inputs = all.filter_map(|file| {
        let name = file.file_name().into_string().ok()?;
        let number = name.strip_prefix("temp")?.strip_suffix("_input")?;
        let label = fs::read_to_string(folder.join(format!("temp{number}_label")));
        Some((file.path(), label.unwrap_or_default().trim().to_owned()))
    });
    let mut inputs: Vec<_> = inputs.collect();
    if inputs.iter().any(|(_, label)| label == REAL) {
        inputs.retain(|(_, label)| label != FOR_THE_FAN);
    }
    inputs.into_iter().map(|(file, _)| file).collect()
}

fn hottest(files: &[PathBuf]) -> Option<f32> {
    let read = |file: &PathBuf| fs::read_to_string(file).ok()?.trim().parse::<f32>().ok();
    // Thousandths of a degree. A sensor that is off says zero or something impossible.
    let degrees = files.iter().filter_map(read).map(|value| value / 1000.0);
    degrees.filter(|degrees| (1.0..150.0).contains(degrees)).reduce(f32::max)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn the_hottest_point_counts() {
        let name = format!("nimbtray-sensors-{}", std::process::id());
        let all = std::env::temp_dir().join(name);
        let write = |place: &str, text: &str| {
            let file = all.join(place);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, format!("{text}\n")).unwrap();
        };
        write("hwmon0/name", "nvme");
        write("hwmon0/temp1_input", "90000");
        assert!(!Sensors::find(&all).has_cpu());
        write("hwmon1/name", "k10temp");
        write("hwmon1/temp1_label", "Tctl");
        write("hwmon1/temp1_input", "80000");
        write("hwmon1/temp2_label", "Tdie");
        write("hwmon1/temp2_input", "60500");
        write("hwmon1/temp3_label", "Tccd1");
        write("hwmon1/temp3_input", "0");
        write("hwmon2/name", "amdgpu");
        write("hwmon2/temp1_input", "44000");
        let sensors = Sensors::find(&all);
        assert_eq!((sensors.cpu(), sensors.gpu()), (Some(60.5), Some(44.0)));
        write("hwmon2/device/power/runtime_status", "suspended");
        assert!(sensors.has_gpu());
        assert_eq!(sensors.gpu(), None, "nobody wakes it up");
        fs::remove_dir_all(&all).unwrap();
    }
}
