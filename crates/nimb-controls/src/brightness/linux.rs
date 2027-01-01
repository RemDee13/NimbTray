//! The kernel has a folder for each display whose light it can change. Everybody may read there, and
//! logind writes for the one who sits at the computer.

use std::{
    fs::{self, File},
    io::{self, PipeWriter, Read, Seek},
    os::fd::AsRawFd,
    path::{Path, PathBuf},
    thread::{self, JoinHandle},
};

use nimb_core::support::Support;

use crate::{Callback, Error, Result, bus::system, logind};

const FOLDER: &str = "/sys/class/backlight";
/// Whatever session of the user the question comes from.
const SESSION: &str = "/org/freedesktop/login1/session/auto";

pub(super) fn support() -> Support {
    match Light::find(Path::new(FOLDER)) {
        Some(_) => Support::Full,
        None => Support::Unavailable("This computer has no display with a light of its own".into()),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Light {
    folder: PathBuf,
    name: String,
    least: u32,
    most: u32,
}

impl Light {
    /// The firmware knows its display best, and a driver for one graphics card least.
    fn find(folder: &Path) -> Option<Self> {
        let lights = fs::read_dir(folder).ok()?.flatten().filter_map(|entry| {
            let folder = entry.path();
            let name = entry.file_name().into_string().ok()?;
            let most = number(&folder.join("max_brightness")).filter(|most| *most > 0)?;
            let kind = fs::read_to_string(folder.join("type")).unwrap_or_default();
            let (place, is_raw) = match kind.trim() {
                "firmware" => (0, false),
                "platform" => (1, false),
                _ => (2, true),
            };
            // With two graphics cards only one of them drives the display.
            let enabled = fs::read_to_string(folder.join("device/enabled"));
            let is_dark = enabled.is_ok_and(|enabled| enabled.trim() != "enabled");
            // With many steps the lowest one of a driver turns the light off altogether.
            let least = if is_raw && most > 99 { (most / 100).max(1) } else { 0 };
            Some(((place, is_dark, name.clone()), Self { folder, name, least, most }))
        });
        lights.min_by(|(one, _), (other, _)| one.cmp(other)).map(|(_, light)| light)
    }

    fn level(&self) -> Option<f32> {
        let value = number(&self.folder.join("brightness"))?;
        let room = (self.most - self.least).max(1);
        Some((value.saturating_sub(self.least) as f32 / room as f32).min(1.0))
    }

    fn value(&self, level: f32) -> u32 {
        let room = (self.most - self.least) as f32;
        self.least + (level * room).round() as u32
    }
}

fn number(file: &Path) -> Option<u32> {
    fs::read_to_string(file).ok()?.trim().parse().ok()
}

pub(super) struct Backend {
    light: Light,
    /// The thread ends when this is gone.
    stop: Option<PipeWriter>,
    thread: Option<JoinHandle<()>>,
}

impl Backend {
    pub(super) fn new(on_change: Callback<f32>) -> Result<Self> {
        let light = Light::find(Path::new(FOLDER))
            .ok_or_else(|| Error::unavailable("no display has a light of its own"))?;
        let (stop, thread) = match watch(light.clone(), on_change) {
            Ok((stop, thread)) => (Some(stop), Some(thread)),
            Err(_) => (None, None),
        };
        Ok(Self { light, stop, thread })
    }

    pub(super) fn level(&self) -> Result<f32> {
        self.light.level().ok_or_else(|| Error::unavailable("the display is gone"))
    }

    pub(super) fn set_level(&self, level: f32) -> Result<()> {
        let words = ("backlight", &*self.light.name, self.light.value(level));
        let interface = Some("org.freedesktop.login1.Session");
        let service = Some(logind::SERVICE);
        system()?.call_method(service, SESSION, interface, "SetBrightness", &words)?;
        Ok(())
    }

    pub(super) fn reports_changes(&self) -> bool {
        self.thread.is_some()
    }
}

impl Drop for Backend {
    fn drop(&mut self) {
        drop(self.stop.take());
        if let Some(thread) = self.thread.take()
            // A callback may drop its own handle. The thread then ends by itself.
            && thread.thread().id() != thread::current().id()
        {
            let _ = thread.join();
        }
    }
}

/// The kernel wakes up whoever waits for this file, whoever has changed the light: a program, the
/// keys or the firmware.
fn watch(light: Light, on_change: Callback<f32>) -> io::Result<(PipeWriter, JoinHandle<()>)> {
    let mut file = File::open(light.folder.join("actual_brightness"))?;
    let (end, stop) = io::pipe()?;
    let work = move || {
        let mut last = light.level();
        loop {
            // Without reading it again the next wait would end at once.
            let mut text = String::new();
            if file.rewind().and_then(|()| file.read_to_string(&mut text)).is_err() {
                return;
            }
            let level = light.level();
            if level != last {
                last = level;
                if let Some(level) = level {
                    on_change(level);
                }
            }
            let mut wait = [
                libc::pollfd { fd: file.as_raw_fd(), events: libc::POLLPRI, revents: 0 },
                libc::pollfd { fd: end.as_raw_fd(), events: libc::POLLIN, revents: 0 },
            ];
            // SAFETY: both files are open as long as the call lasts, and the length is right.
            let count = unsafe { libc::poll(wait.as_mut_ptr(), wait.len() as libc::nfds_t, -1) };
            let is_interrupted =
                count < 0 && io::Error::last_os_error().kind() == io::ErrorKind::Interrupted;
            if wait[1].revents != 0 || (count < 0 && !is_interrupted) {
                return;
            }
        }
    };
    let thread = thread::Builder::new().name("brightness".into()).spawn(work)?;
    Ok((stop, thread))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let name = format!("nimbtray-light-{name}-{}", std::process::id());
        std::env::temp_dir().join(name)
    }

    fn light(folder: &Path, name: &str, kind: &str, most: u32, now: u32) {
        let inside = folder.join(name);
        fs::create_dir_all(&inside).unwrap();
        for (file, text) in [
            ("type", kind.to_owned()),
            ("max_brightness", most.to_string()),
            ("brightness", now.to_string()),
        ] {
            fs::write(inside.join(file), text + "\n").unwrap();
        }
    }

    #[test]
    fn the_light_of_the_firmware_comes_first() {
        let folder = folder("order");
        assert_eq!(Light::find(&folder), None);
        light(&folder, "intel_backlight", "raw", 96_000, 48_480);
        light(&folder, "another", "raw", 255, 255);
        fs::create_dir_all(folder.join("another/device")).unwrap();
        fs::write(folder.join("another/device/enabled"), "disabled\n").unwrap();
        let driver = Light::find(&folder).unwrap();
        assert_eq!((&*driver.name, driver.least), ("intel_backlight", 960));
        assert!((driver.level().unwrap() - 0.5).abs() < 0.001);
        light(&folder, "acpi_video0", "firmware", 15, 15);
        let firmware = Light::find(&folder).unwrap();
        assert_eq!((&*firmware.name, firmware.least), ("acpi_video0", 0));
        assert_eq!(firmware.level(), Some(1.0));
        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn the_lowest_level_is_not_dark() {
        let light = Light { folder: PathBuf::new(), name: String::new(), least: 960, most: 96_000 };
        assert_eq!((light.value(0.0), light.value(0.5), light.value(1.0)), (960, 48_480, 96_000));
    }
}
