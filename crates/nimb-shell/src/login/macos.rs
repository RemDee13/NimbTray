//! `SMAppService`, the way that macOS 13 and later offer for this.

use std::io;

use objc2::{
    msg_send,
    rc::Retained,
    runtime::{AnyClass, AnyObject},
};
use objc2_foundation::{NSBundle, NSError, NSInteger};

use super::AtLogin;

// Only a class is taken from it.
#[link(name = "ServiceManagement", kind = "framework")]
unsafe extern "C" {}

/// `SMAppServiceStatusEnabled`
const ENABLED: NSInteger = 1;
/// `SMAppServiceStatusRequiresApproval`
const REQUIRES_APPROVAL: NSInteger = 2;

pub fn is_available() -> bool {
    lasts(&NSBundle::mainBundle().bundlePath().to_string())
}

/// A disk image goes away, and so does the hidden copy that macOS makes of a new application.
fn lasts(bundle: &str) -> bool {
    bundle.ends_with(".app")
        && !bundle.starts_with("/Volumes/")
        && !bundle.contains("/AppTranslocation/")
}

fn class() -> Option<&'static AnyClass> {
    AnyClass::get(c"SMAppService")
}

fn service() -> Option<Retained<AnyObject>> {
    let class = class()?;
    // SAFETY: a class property without conditions. It returns an object or nothing.
    unsafe { msg_send![class, mainAppService] }
}

pub fn state() -> AtLogin {
    let Some(service) = service() else { return AtLogin::Off };
    // SAFETY: the property is declared as `NSInteger`.
    let status: NSInteger = unsafe { msg_send![&*service, status] };
    match status {
        ENABLED => AtLogin::On,
        REQUIRES_APPROVAL => AtLogin::Blocked,
        _ => AtLogin::Off,
    }
}

pub fn set(on: bool) -> io::Result<()> {
    let service = service().ok_or(io::ErrorKind::Unsupported)?;
    // SAFETY: both methods take nothing but a place for an error and return a `BOOL`.
    let result: Result<(), Retained<NSError>> = unsafe {
        if on {
            msg_send![&*service, registerAndReturnError: _]
        } else {
            msg_send![&*service, unregisterAndReturnError: _]
        }
    };
    // Registering an application that the user has switched off is reported as an error as well.
    match result {
        Err(error) if state() != AtLogin::Blocked => {
            Err(io::Error::other(error.localizedDescription().to_string()))
        }
        _ => Ok(()),
    }
}

pub fn open_list() {
    if let Some(class) = class() {
        // SAFETY: a class method without arguments and without a result.
        let () = unsafe { msg_send![class, openSystemSettingsLoginItems] };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_an_installed_application_lasts() {
        assert!(lasts("/Applications/NimbTray.app"));
        assert!(lasts("/Users/me/Applications/NimbTray.app"));
        assert!(!lasts("/Volumes/NimbTray/NimbTray.app"));
        assert!(!lasts("/private/var/folders/x/T/AppTranslocation/1/d/NimbTray.app"));
        assert!(!lasts("/Users/me/nimbtray/target/debug"));
    }

    #[test]
    fn the_system_knows_the_class() {
        assert!(class().is_some());
    }

    /// Only an application can be registered, so put the test program into a signed bundle of its
    /// own, with an identifier that is not ours, and start it there.
    #[test]
    #[ignore = "changes the login items"]
    fn the_switch_reaches_the_system_and_back() {
        assert_eq!(state(), AtLogin::Off);
        set(true).expect("it can be registered");
        assert_eq!(state(), AtLogin::On);
        set(true).expect("twice is no mistake");
        set(false).expect("it can be removed");
        assert_eq!(state(), AtLogin::Off);
    }
}
