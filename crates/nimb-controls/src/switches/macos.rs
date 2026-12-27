//! The private frameworks CoreBrightness and SkyLight. macOS has no public interface for the light
//! under the keys, for Night Shift and for its dark look.
//!
//! Each function is looked up on first use together with the types that it takes and returns. One
//! that is missing or has changed only takes its own button away.

use std::{
    cell::{Cell, OnceCell},
    ffi::{CStr, c_int, c_void},
    mem::transmute,
};

use objc2::{
    encode::{Encode, Encoding, RefEncode},
    msg_send,
    rc::Retained,
    runtime::{AnyClass, AnyObject, Bool},
    sel,
};

use super::{Function, Switches, System};

const BRIGHTNESS: &CStr =
    c"/System/Library/PrivateFrameworks/CoreBrightness.framework/CoreBrightness";
const WINDOWS: &CStr = c"/System/Library/PrivateFrameworks/SkyLight.framework/SkyLight";
/// The light of a press, if it was off since the start.
const USUAL_LIGHT: f32 = 0.5;
/// Below that nobody sees it.
const DARKEST: f32 = 0.005;

thread_local! {
    static KEYS: OnceCell<Option<KeysLight>> = const { OnceCell::new() };
    static NIGHT: OnceCell<Option<NightShift>> = const { OnceCell::new() };
    static LOOK: OnceCell<Option<Look>> = const { OnceCell::new() };
}

fn keys<T>(ask: impl FnOnce(&KeysLight) -> T) -> Option<T> {
    KEYS.with(|keys| keys.get_or_init(KeysLight::load).as_ref().map(ask))
}

fn night<T>(ask: impl FnOnce(&NightShift) -> T) -> Option<T> {
    NIGHT.with(|night| night.get_or_init(NightShift::load).as_ref().map(ask))
}

fn look<T>(ask: impl FnOnce(&Look) -> T) -> Option<T> {
    LOOK.with(|look| look.get_or_init(Look::load).as_ref().map(ask))
}

impl Switches for System {
    fn has(&self, function: Function) -> bool {
        match function {
            Function::KeysLight => keys(|_| ()).is_some(),
            Function::NightShift => night(|_| ()).is_some(),
            Function::Dark => look(|_| ()).is_some(),
            Function::Lock | Function::Screenshot | Function::Focus => false,
        }
    }

    fn is_on(&self, function: Function) -> Option<bool> {
        match function {
            Function::KeysLight => self.level(function).map(|level| level > DARKEST),
            Function::NightShift => night(NightShift::is_on)?,
            Function::Dark => look(Look::is_dark),
            Function::Lock | Function::Screenshot | Function::Focus => None,
        }
    }

    fn press(&self, function: Function) -> bool {
        match function {
            Function::KeysLight => keys(KeysLight::toggle),
            Function::NightShift => night(NightShift::toggle),
            Function::Dark => look(Look::toggle),
            Function::Lock | Function::Screenshot | Function::Focus => None,
        }
        .unwrap_or(false)
    }

    fn level(&self, function: Function) -> Option<f32> {
        match function {
            Function::KeysLight => keys(KeysLight::level),
            Function::NightShift => night(NightShift::strength)?,
            _ => None,
        }
    }

    fn set_level(&self, function: Function, level: f32) -> bool {
        if !level.is_finite() {
            return false;
        }
        let level = level.clamp(0.0, 1.0);
        match function {
            Function::KeysLight => keys(|keys| keys.set_level(level)),
            Function::NightShift => night(|night| night.set_strength(level)),
            _ => None,
        }
        .unwrap_or(false)
    }

    fn is_automatic(&self, function: Function) -> Option<bool> {
        if function == Function::KeysLight { keys(KeysLight::is_automatic)? } else { None }
    }

    fn set_automatic(&self, function: Function, on: bool) -> bool {
        function == Function::KeysLight && keys(|keys| keys.set_automatic(on)).unwrap_or(false)
    }
}

/// It is never unloaded, so what comes from it stays valid.
fn library(path: &CStr) -> Option<*mut c_void> {
    // SAFETY: loads a system framework by its absolute path.
    let library = unsafe { libc::dlopen(path.as_ptr(), libc::RTLD_LAZY | libc::RTLD_LOCAL) };
    (!library.is_null()).then_some(library)
}

fn class(name: &CStr) -> Option<&'static AnyClass> {
    library(BRIGHTNESS)?;
    AnyClass::get(name)
}

/// The light under the keys of one keyboard.
struct KeysLight {
    client: Retained<AnyObject>,
    keyboard: u64,
    /// Before a press has turned it off.
    before: Cell<f32>,
}

impl KeysLight {
    fn load() -> Option<Self> {
        let class = class(c"KeyboardBrightnessClient")?;
        let fits = class.verify_sel::<(), *mut AnyObject>(sel!(copyKeyboardBacklightIDs)).is_ok()
            && class.verify_sel::<(u64,), Bool>(sel!(isKeyboardBuiltIn:)).is_ok()
            && class.verify_sel::<(u64,), f32>(sel!(brightnessForKeyboard:)).is_ok()
            && class.verify_sel::<(f32, u64), Bool>(sel!(setBrightness:forKeyboard:)).is_ok()
            && class.verify_sel::<(u64,), Bool>(sel!(isAmbientFeatureAvailableOnKeyboard:)).is_ok()
            && class.verify_sel::<(u64,), Bool>(sel!(isAutoBrightnessEnabledForKeyboard:)).is_ok()
            && class
                .verify_sel::<(Bool, u64), Bool>(sel!(enableAutoBrightness:forKeyboard:))
                .is_ok();
        if !fits {
            return None;
        }
        // SAFETY: every class has `new`, and this one is made without anything else.
        let client: Option<Retained<AnyObject>> = unsafe { msg_send![class, new] };
        let client = client?;
        let keyboards = keyboards(&client);
        let built_in = keyboards.iter().find(|keyboard| {
            // SAFETY: the types were compared above.
            unsafe { msg_send![&*client, isKeyboardBuiltIn: **keyboard] }
        });
        let keyboard = *built_in.or(keyboards.first())?;
        Some(Self { client, keyboard, before: Cell::new(USUAL_LIGHT) })
    }

    fn level(&self) -> f32 {
        // SAFETY: the types were compared in `load`.
        let level: f32 = unsafe { msg_send![&*self.client, brightnessForKeyboard: self.keyboard] };
        level.clamp(0.0, 1.0)
    }

    fn set_level(&self, level: f32) -> bool {
        // SAFETY: the types were compared in `load`.
        unsafe { msg_send![&*self.client, setBrightness: level, forKeyboard: self.keyboard] }
    }

    fn toggle(&self) -> bool {
        let level = self.level();
        if level > DARKEST {
            self.before.set(level);
            return self.set_level(0.0);
        }
        self.set_level(self.before.get())
    }

    /// `None` without a sensor for the light in the room.
    fn is_automatic(&self) -> Option<bool> {
        // SAFETY: the types were compared in `load`.
        let can: bool =
            unsafe { msg_send![&*self.client, isAmbientFeatureAvailableOnKeyboard: self.keyboard] };
        // SAFETY: as above.
        can.then(|| unsafe {
            msg_send![&*self.client, isAutoBrightnessEnabledForKeyboard: self.keyboard]
        })
    }

    fn set_automatic(&self, on: bool) -> bool {
        // SAFETY: the types were compared in `load`.
        unsafe { msg_send![&*self.client, enableAutoBrightness: on, forKeyboard: self.keyboard] }
    }
}

/// Those that have a light.
fn keyboards(client: &AnyObject) -> Vec<u64> {
    // SAFETY: the types were compared in `load`. It is a list of numbers, or nothing.
    let list: Option<Retained<AnyObject>> = unsafe { msg_send![client, copyKeyboardBacklightIDs] };
    let Some(list) = list else { return Vec::new() };
    // SAFETY: a list knows how long it is.
    let count: usize = unsafe { msg_send![&*list, count] };
    let number = |index: usize| -> u64 {
        // SAFETY: the index is inside of the list, and all of it are numbers.
        unsafe {
            let number: Retained<AnyObject> = msg_send![&*list, objectAtIndex: index];
            msg_send![&*number, unsignedLongLongValue]
        }
    };
    (0..count).map(number).collect()
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Time {
    hour: c_int,
    minute: c_int,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Hours {
    from: Time,
    to: Time,
}

/// Only `enabled` is read. The rest is there because the system writes all of it.
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct NightStatus {
    active: Bool,
    enabled: Bool,
    by_the_sun: Bool,
    mode: c_int,
    hours: Hours,
    reasons_against: u64,
    available: Bool,
}

// SAFETY: the same fields in the same order as in the framework.
unsafe impl Encode for Time {
    const ENCODING: Encoding = Encoding::Struct("?", &[c_int::ENCODING, c_int::ENCODING]);
}

// SAFETY: as above.
unsafe impl Encode for Hours {
    const ENCODING: Encoding = Encoding::Struct("?", &[Time::ENCODING, Time::ENCODING]);
}

// SAFETY: as above.
unsafe impl Encode for NightStatus {
    const ENCODING: Encoding = Encoding::Struct(
        "?",
        &[
            Bool::ENCODING,
            Bool::ENCODING,
            Bool::ENCODING,
            c_int::ENCODING,
            Hours::ENCODING,
            u64::ENCODING,
            Bool::ENCODING,
        ],
    );
}

// SAFETY: a plain pointer to it.
unsafe impl RefEncode for NightStatus {
    const ENCODING_REF: Encoding = Encoding::Pointer(&Self::ENCODING);
}

/// The warm colours in the evening.
struct NightShift {
    client: Retained<AnyObject>,
}

impl NightShift {
    fn load() -> Option<Self> {
        let class = class(c"CBBlueLightClient")?;
        let supports = sel!(supportsBlueLightReduction);
        let fits = class.metaclass().verify_sel::<(), Bool>(supports).is_ok()
            && class.verify_sel::<(*mut NightStatus,), Bool>(sel!(getBlueLightStatus:)).is_ok()
            && class.verify_sel::<(Bool,), Bool>(sel!(setEnabled:)).is_ok()
            && class.verify_sel::<(*mut f32,), Bool>(sel!(getStrength:)).is_ok()
            && class.verify_sel::<(f32, Bool), Bool>(sel!(setStrength:commit:)).is_ok();
        // SAFETY: the types were compared just now.
        let supported: bool = fits && unsafe { msg_send![class, supportsBlueLightReduction] };
        if !supported {
            return None;
        }
        // SAFETY: every class has `new`, and this one is made without anything else.
        let client: Option<Retained<AnyObject>> = unsafe { msg_send![class, new] };
        client.map(|client| Self { client })
    }

    fn is_on(&self) -> Option<bool> {
        let mut status = NightStatus::default();
        // SAFETY: the types were compared in `load`, and the status outlives the call.
        let known: bool = unsafe { msg_send![&*self.client, getBlueLightStatus: &raw mut status] };
        known.then(|| status.enabled.as_bool())
    }

    /// Until the hours of the user turn it on or off again.
    fn toggle(&self) -> bool {
        self.is_on().is_some_and(|on| {
            // SAFETY: the types were compared in `load`.
            unsafe { msg_send![&*self.client, setEnabled: !on] }
        })
    }

    fn strength(&self) -> Option<f32> {
        let mut strength = 0.0_f32;
        // SAFETY: the types were compared in `load`, and the number outlives the call.
        let known: bool = unsafe { msg_send![&*self.client, getStrength: &raw mut strength] };
        known.then(|| strength.clamp(0.0, 1.0))
    }

    fn set_strength(&self, strength: f32) -> bool {
        // SAFETY: the types were compared in `load`.
        unsafe { msg_send![&*self.client, setStrength: strength, commit: true] }
    }
}

type IsDark = unsafe extern "C" fn() -> c_int;
type SetDark = unsafe extern "C" fn(c_int);

/// Light or dark, for all programs.
struct Look {
    is_dark: IsDark,
    set_dark: SetDark,
}

impl Look {
    fn load() -> Option<Self> {
        let library = library(WINDOWS)?;
        let find = |name: &CStr| {
            // SAFETY: the library handle is valid, and the name ends with a zero byte.
            let symbol = unsafe { libc::dlsym(library, name.as_ptr()) };
            (!symbol.is_null()).then_some(symbol)
        };
        let is_dark = find(c"SLSGetAppearanceThemeLegacy")?;
        let set_dark = find(c"SLSSetAppearanceThemeLegacy")?;
        // SAFETY: the framework has no header. The first one was checked by calling it on macOS
        // 27.2, the second one takes what the first one returns.
        unsafe {
            Some(Self {
                is_dark: transmute::<*mut c_void, IsDark>(is_dark),
                set_dark: transmute::<*mut c_void, SetDark>(set_dark),
            })
        }
    }

    fn is_dark(&self) -> bool {
        // SAFETY: takes nothing and has no requirements.
        unsafe { (self.is_dark)() != 0 }
    }

    fn toggle(&self) -> bool {
        let dark = !self.is_dark();
        // SAFETY: takes 0 or 1 and has no other requirements.
        unsafe { (self.set_dark)(dark.into()) };
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_belongs_to_others_is_not_offered() {
        for function in [Function::Lock, Function::Screenshot, Function::Focus] {
            assert!(!System.has(function) && !System.press(function), "{function:?}");
            assert!(System.is_on(function).is_none() && System.level(function).is_none());
        }
    }

    /// Reads and changes nothing. A computer without one of them is right as well.
    #[test]
    fn what_is_there_has_a_state() {
        for function in [Function::KeysLight, Function::NightShift, Function::Dark] {
            let start = std::time::Instant::now();
            let there = System.has(function);
            let first = start.elapsed();
            let state = (System.is_on(function), System.level(function));
            println!("{function:?}: {there}, {state:?}, {first:?}, {:?}", start.elapsed());
            assert!(there || state == (None, None), "{function:?}");
            assert!(state.1.is_none_or(|level| (0.0..=1.0).contains(&level)));
        }
        println!("by itself: {:?}", System.is_automatic(Function::KeysLight));
    }
}
