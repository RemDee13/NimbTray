//! Decides who may end the application.
//!
//! Services of macOS open an application in the background to look something up, and ask it to
//! quit half a minute later. They take a panel without an icon in the Dock for one that nobody
//! uses, also when the user had it open long before.

use std::{ffi::OsStr, os::unix::ffi::OsStrExt, path::Path};

use objc2::{
    MainThreadMarker, MainThreadOnly, define_class, msg_send, rc::Retained, runtime::ProtocolObject,
};
use objc2_app_kit::{NSApplication, NSApplicationDelegate, NSApplicationTerminateReply};
use objc2_foundation::{NSAppleEventDescriptor, NSAppleEventManager, NSObject, NSObjectProtocol};

/// Nothing in there speaks for the user. Shutting down comes from the login window, and a script
/// from the tool that runs it.
const SERVICES: &str = "/usr/libexec";
/// `keySenderPIDAttr`, the process that has sent an event.
const SENDER: u32 = u32::from_be_bytes(*b"spid");

define_class!(
    // SAFETY: NSObject has no rules for its subclasses, and this one has nothing to drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "NimbApplicationDelegate"]
    pub(super) struct Delegate;

    // SAFETY: the protocol has no rules of its own.
    unsafe impl NSObjectProtocol for Delegate {}

    // SAFETY: the methods have the types that the protocol asks for.
    unsafe impl NSApplicationDelegate for Delegate {
        #[unsafe(method(applicationShouldTerminate:))]
        fn should_terminate(&self, _app: &NSApplication) -> NSApplicationTerminateReply {
            match sender() {
                Some(sender) if is_service(&sender) => {
                    nimb_core::log_event!("{} has asked to quit, and is refused", sender.display());
                    NSApplicationTerminateReply::TerminateCancel
                }
                sender => {
                    if let Some(sender) = sender {
                        nimb_core::log_event!("{} has asked to quit", sender.display());
                    }
                    NSApplicationTerminateReply::TerminateNow
                }
            }
        }

        /// Without an answer AppKit complains at every start.
        #[unsafe(method(applicationSupportsSecureRestorableState:))]
        fn restores_securely(&self, _app: &NSApplication) -> bool {
            true
        }
    }
);

impl Delegate {
    /// The application does not keep it, so the caller has to.
    pub(super) fn set(mtm: MainThreadMarker) -> Retained<Self> {
        let delegate = Self::alloc(mtm).set_ivars(());
        // SAFETY: `init` of NSObject takes nothing and always succeeds.
        let delegate: Retained<Self> = unsafe { msg_send![super(delegate), init] };
        NSApplication::sharedApplication(mtm)
            .setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
        delegate
    }
}

/// The program behind the event that is being handled. `None` if there is no event, as with our
/// own menu, or if the program has ended.
fn sender() -> Option<Box<Path>> {
    let event = NSAppleEventManager::sharedAppleEventManager().currentAppleEvent()?;
    // SAFETY: the method takes a code of four letters, and gives back a descriptor or nothing.
    let process: Option<Retained<NSAppleEventDescriptor>> =
        unsafe { msg_send![&event, attributeDescriptorForKeyword: SENDER] };
    let process = process?.int32Value();
    let mut path = [0_u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
    // SAFETY: `path` has room for as many bytes as the call is told.
    let length =
        unsafe { libc::proc_pidpath(process, path.as_mut_ptr().cast(), path.len() as u32) };
    let length = usize::try_from(length).ok().filter(|length| *length > 0)?;
    Some(Path::new(OsStr::from_bytes(path.get(..length)?)).into())
}

fn is_service(program: &Path) -> bool {
    program.starts_with(SERVICES)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_services_are_refused() {
        assert!(is_service(Path::new("/usr/libexec/linkd")));
        for program in [
            "/System/Library/CoreServices/loginwindow.app/Contents/MacOS/loginwindow",
            "/System/Applications/System Settings.app/Contents/MacOS/System Settings",
            "/System/Library/CoreServices/Finder.app/Contents/MacOS/Finder",
            "/usr/bin/osascript",
            "/usr/libexecutor/tool",
        ] {
            assert!(!is_service(Path::new(program)), "{program}");
        }
    }

    #[test]
    fn without_an_event_nobody_has_asked() {
        assert_eq!(sender(), None);
    }
}
