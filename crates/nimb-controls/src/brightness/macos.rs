//! The private DisplayServices framework. macOS has no public interface for
//! this. The framework is loaded on first use, so a system without it, or
//! without one of its functions, only loses this control.

use std::{
    ffi::{CStr, c_int, c_void},
    mem::transmute,
    sync::{Arc, Mutex, OnceLock, PoisonError},
};

use nimb_core::support::Support;
use objc2_core_graphics::{CGDirectDisplayID, CGDisplayIsBuiltin, CGError, CGGetOnlineDisplayList};

use crate::{Callback, Error, Result, registry::Registry};

const PATH: &CStr = c"/System/Library/PrivateFrameworks/DisplayServices.framework/DisplayServices";

const NO_FRAMEWORK: &str = "This version of macOS does not offer brightness control";
const NO_DISPLAY: &str = "There is no built-in display";
const NOT_ADJUSTABLE: &str = "The built-in display does not allow brightness changes";

type GetLevel = unsafe extern "C" fn(CGDirectDisplayID, *mut f32) -> c_int;
type SetLevel = unsafe extern "C" fn(CGDirectDisplayID, f32) -> c_int;
type CanChange = unsafe extern "C" fn(CGDirectDisplayID) -> bool;
type Subscribe = unsafe extern "C" fn(CGDirectDisplayID, *mut c_void, Notification) -> c_int;
type Unsubscribe = unsafe extern "C" fn(CGDirectDisplayID, *mut c_void) -> c_int;
/// `CFNotificationCallback`: center, observer, name, object, user info.
type Notification =
    unsafe extern "C" fn(*mut c_void, *mut c_void, *const c_void, *const c_void, *const c_void);

struct Api {
    get: GetLevel,
    set: SetLevel,
    can_change: CanChange,
    /// Optional, because the control still works without change events.
    events: Option<(Subscribe, Unsubscribe)>,
}

fn api() -> Result<&'static Api> {
    static API: OnceLock<Option<Api>> = OnceLock::new();
    API.get_or_init(Api::load).as_ref().ok_or_else(|| Error::unavailable(NO_FRAMEWORK))
}

impl Api {
    fn load() -> Option<Self> {
        // SAFETY: loads a system framework by its absolute path. It is never
        // unloaded, so the function pointers stay valid.
        let library = unsafe { libc::dlopen(PATH.as_ptr(), libc::RTLD_LAZY | libc::RTLD_LOCAL) };
        if library.is_null() {
            return None;
        }
        let find = |name: &CStr| {
            // SAFETY: the library handle is valid, and the name ends with a zero byte.
            let symbol = unsafe { libc::dlsym(library, name.as_ptr()) };
            (!symbol.is_null()).then_some(symbol)
        };
        let get = find(c"DisplayServicesGetBrightness")?;
        let set = find(c"DisplayServicesSetBrightness")?;
        let can_change = find(c"DisplayServicesCanChangeBrightness")?;
        let events = find(c"DisplayServicesRegisterForBrightnessChangeNotifications")
            .zip(find(c"DisplayServicesUnregisterForBrightnessChangeNotifications"));
        // SAFETY: the framework has no header. These signatures were checked by
        // calling every function on macOS 27.2, Apple Silicon.
        unsafe {
            Some(Self {
                get: transmute::<*mut c_void, GetLevel>(get),
                set: transmute::<*mut c_void, SetLevel>(set),
                can_change: transmute::<*mut c_void, CanChange>(can_change),
                events: events.map(|(subscribe, unsubscribe)| {
                    (
                        transmute::<*mut c_void, Subscribe>(subscribe),
                        transmute::<*mut c_void, Unsubscribe>(unsubscribe),
                    )
                }),
            })
        }
    }

    fn level(&self, display: CGDirectDisplayID) -> Result<f32> {
        let mut level = 0.0;
        // SAFETY: `level` outlives the call.
        let code = unsafe { (self.get)(display, &mut level) };
        check("DisplayServicesGetBrightness", code)?;
        Ok(level.clamp(0.0, 1.0))
    }
}

pub(super) fn support() -> Support {
    match find_display() {
        Ok((api, _)) if api.events.is_some() => Support::Full,
        Ok(_) => Support::Limited("Changes made outside the panel are not reported".into()),
        Err(error) => Support::Unavailable(error.to_string()),
    }
}

/// The built-in display, if it is on and adjustable.
fn find_display() -> Result<(&'static Api, CGDirectDisplayID)> {
    let api = api()?;
    let mut displays = [0; 16];
    let mut count = 0;
    // SAFETY: the array has room for the number of displays passed in.
    let code =
        unsafe { CGGetOnlineDisplayList(displays.len() as u32, displays.as_mut_ptr(), &mut count) };
    if code != CGError::Success {
        return Err(Error::Os { call: "CGGetOnlineDisplayList", code: code.0 });
    }
    let display = displays
        .into_iter()
        .take(count as usize)
        .find(|display| CGDisplayIsBuiltin(*display))
        .ok_or_else(|| Error::unavailable(NO_DISPLAY))?;
    // SAFETY: takes a display id and has no other requirements.
    if !unsafe { (api.can_change)(display) } {
        return Err(Error::unavailable(NOT_ADJUSTABLE));
    }
    Ok((api, display))
}

pub(super) struct Backend {
    api: &'static Api,
    display: CGDirectDisplayID,
    /// Id in `OBSERVERS` and the function that ends the subscription.
    subscription: Option<(usize, Unsubscribe)>,
}

struct Observer {
    api: &'static Api,
    display: CGDirectDisplayID,
    on_change: Callback<f32>,
    /// `None` once the handle is closed.
    last: Mutex<Option<f32>>,
}

static OBSERVERS: Registry<Observer> = Registry::new();

impl Backend {
    pub(super) fn new(on_change: Callback<f32>) -> Result<Self> {
        let (api, display) = find_display()?;
        let last = Mutex::new(Some(api.level(display)?));
        let subscription = api.events.and_then(|(subscribe, unsubscribe)| {
            let id = OBSERVERS.insert(Arc::new(Observer { api, display, on_change, last }));
            // SAFETY: the observer is only a number that comes back in
            // `brightness_changed`. Nothing dereferences it.
            let code = unsafe { subscribe(display, id as *mut c_void, brightness_changed) };
            if code != 0 {
                OBSERVERS.remove(id);
                return None;
            }
            Some((id, unsubscribe))
        });
        Ok(Self { api, display, subscription })
    }

    pub(super) fn level(&self) -> Result<f32> {
        self.api.level(self.display)
    }

    pub(super) fn set_level(&self, level: f32) -> Result<()> {
        // SAFETY: takes a display id and a number from 0.0 to 1.0.
        let code = unsafe { (self.api.set)(self.display, level) };
        check("DisplayServicesSetBrightness", code)
    }

    pub(super) fn reports_changes(&self) -> bool {
        self.subscription.is_some()
    }
}

impl Drop for Backend {
    fn drop(&mut self) {
        let Some((id, unsubscribe)) = self.subscription else { return };
        // SAFETY: the same display and observer were registered in `new`.
        unsafe { unsubscribe(self.display, id as *mut c_void) };
        if let Some(observer) = OBSERVERS.remove(id) {
            *observer.last.lock().unwrap_or_else(PoisonError::into_inner) = None;
        }
    }
}

/// Runs on a system thread.
unsafe extern "C" fn brightness_changed(
    _center: *mut c_void,
    observer: *mut c_void,
    _name: *const c_void,
    _object: *const c_void,
    _info: *const c_void,
) {
    let Some(observer) = OBSERVERS.get(observer as usize) else { return };
    let Ok(level) = observer.api.level(observer.display) else { return };
    {
        let mut last = observer.last.lock().unwrap_or_else(PoisonError::into_inner);
        if last.is_none_or(|last| last == level) {
            return;
        }
        *last = Some(level);
    }
    (observer.on_change)(level);
}

fn check(call: &'static str, code: c_int) -> Result<()> {
    if code == 0 { Ok(()) } else { Err(Error::Os { call, code }) }
}
