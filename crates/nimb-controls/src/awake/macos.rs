//! An IOKit power assertion. `pmset -g assertions` lists it under our name.

use nimb_core::support::Support;
use objc2_core_foundation::CFString;
use objc2_io_kit::{
    IOPMAssertionCreateWithName, IOPMAssertionID, IOPMAssertionRelease, kIOPMAssertionLevelOn,
};

use super::Scope;
use crate::{Error, Result};

pub(super) fn support() -> Support {
    Support::Full
}

pub(super) struct Backend(IOPMAssertionID);

impl Backend {
    pub(super) fn new(scope: Scope) -> Result<Self> {
        // The values of `kIOPMAssertPreventUserIdle...Sleep` from IOPMLib.h.
        let kind = CFString::from_static_str(match scope {
            Scope::System => "PreventUserIdleSystemSleep",
            Scope::Display => "PreventUserIdleDisplaySleep",
        });
        let name = CFString::from_static_str("NimbTray keep awake");
        let mut id = 0;
        // SAFETY: both strings and `id` outlive the call.
        let code = unsafe {
            IOPMAssertionCreateWithName(Some(&kind), kIOPMAssertionLevelOn, Some(&name), &mut id)
        };
        if code != 0 {
            return Err(Error::Os { call: "IOPMAssertionCreateWithName", code });
        }
        Ok(Self(id))
    }
}

impl Drop for Backend {
    fn drop(&mut self) {
        IOPMAssertionRelease(self.0);
    }
}
