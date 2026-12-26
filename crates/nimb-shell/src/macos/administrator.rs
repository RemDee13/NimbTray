//! The system's own question for the password of an administrator.

use objc2::{AnyThread, MainThreadMarker};
use objc2_foundation::{NSAppleScript, NSString};

/// Runs a shell script as root, if the user agrees. The password goes to the system, never to us.
/// It waits for the answer, so only a process without an interface should call it.
pub fn run_as_administrator(script: &str, prompt: &str) -> bool {
    if MainThreadMarker::new().is_none() {
        return false;
    }
    let source = format!(
        "do shell script {} with prompt {} with administrator privileges",
        quoted(script),
        quoted(prompt)
    );
    let source = NSString::from_str(&source);
    let Some(script) = NSAppleScript::initWithSource(NSAppleScript::alloc(), &source) else {
        return false;
    };
    let mut error = None;
    // SAFETY: this is the main thread, and the error is a place for one object.
    unsafe { script.executeAndReturnError(Some(&mut error)) };
    error.is_none()
}

fn quoted(text: &str) -> String {
    format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_script_stays_one_text() {
        assert_eq!(quoted(r#"printf '%s\n' "$t""#), r#""printf '%s\\n' \"$t\"""#);
    }
}
