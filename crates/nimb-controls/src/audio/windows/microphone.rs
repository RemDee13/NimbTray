//! All microphones at once, because an application can use another one than the system does.

use nimb_core::support::Support;
use windows::Win32::{
    Media::Audio::{
        DEVICE_STATE_ACTIVE, Endpoints::IAudioEndpointVolume, IMMDeviceEnumerator,
        MMDeviceEnumerator, eCapture,
    },
    System::Com::{CLSCTX_ALL, CoCreateInstance},
};

use crate::{
    Callback, Error, Result,
    audio::Microphones,
    com::{Com, os},
};

pub(in crate::audio) fn support() -> Support {
    Support::Full
}

/// Changes by other applications are not followed. The state is read whenever it is needed.
pub(in crate::audio) struct Backend;

impl Backend {
    pub(in crate::audio) fn new(_on_change: Callback<Microphones>) -> Self {
        Self
    }

    pub(in crate::audio) fn resume(_kept: &str, on_change: Callback<Microphones>) -> Self {
        Self::new(on_change)
    }

    /// Every one of them has a switch, so there is nothing to remember.
    pub(in crate::audio) fn kept(&self) -> String {
        String::new()
    }

    pub(in crate::audio) fn state(&self) -> Result<Microphones> {
        apart(|| known(&endpoints()?))
    }

    pub(in crate::audio) fn turn(&self, on: bool) -> Result<Microphones> {
        apart(move || {
            let endpoints = endpoints()?;
            let mut done = Ok(());
            for endpoint in &endpoints {
                // SAFETY: a valid interface and no event context.
                let one = unsafe { endpoint.SetMute(!on, std::ptr::null()) };
                done = done.and(one.map_err(os("SetMute")));
            }
            done.and_then(|()| known(&endpoints))
        })
    }
}

/// The thread of the caller may have COM ready in another way, so this uses one of its own.
fn apart(work: impl FnOnce() -> Result<Microphones> + Send) -> Result<Microphones> {
    std::thread::scope(|scope| {
        let thread = scope.spawn(|| {
            let _com = Com::new()?;
            work()
        });
        thread.join().unwrap_or_else(|_| Err(Error::unavailable("the microphones do not answer")))
    })
}

fn known(endpoints: &[IAudioEndpointVolume]) -> Result<Microphones> {
    if endpoints.is_empty() {
        return Ok(Microphones::Missing);
    }
    for endpoint in endpoints {
        // SAFETY: a valid interface.
        if !unsafe { endpoint.GetMute() }.map_err(os("GetMute"))?.as_bool() {
            return Ok(Microphones::On);
        }
    }
    Ok(Microphones::Off)
}

fn endpoints() -> Result<Vec<IAudioEndpointVolume>> {
    // SAFETY: COM is ready on this thread.
    let enumerator: IMMDeviceEnumerator =
        unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }
            .map_err(os("CoCreateInstance(MMDeviceEnumerator)"))?;
    // SAFETY: a valid interface.
    let devices = unsafe { enumerator.EnumAudioEndpoints(eCapture, DEVICE_STATE_ACTIVE) }
        .map_err(os("EnumAudioEndpoints"))?;
    // SAFETY: a valid interface.
    let count = unsafe { devices.GetCount() }.map_err(os("IMMDeviceCollection::GetCount"))?;
    (0..count)
        .map(|index| {
            // SAFETY: a valid interface and an index below the count.
            let device = unsafe { devices.Item(index) }.map_err(os("Item"))?;
            // SAFETY: a valid interface. This activation takes no parameters.
            unsafe { device.Activate(CLSCTX_ALL, None) }.map_err(os("IMMDevice::Activate"))
        })
        .collect()
}
