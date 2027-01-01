//! The keys of KDE. Its service gives them to everybody who asks, also on Wayland, and shows them in
//! the settings of the system. Its portal would only open these settings, in most versions.

use nimb_core::shortcut::Shortcut;
use zbus::{Message, zvariant::OwnedObjectPath};

use super::{
    linux_desk,
    linux_keys::{self, Known},
};

/// Whoever has this name knows the keys.
pub const SERVICE: &str = "org.kde.kglobalaccel";
const PATH: &str = "/kglobalaccel";
const INTERFACE: &str = "org.kde.KGlobalAccel";
pub const COMPONENT: &str = "org.kde.kglobalaccel.Component";

/// What the service knows this program by.
const OWN: &str = "nimbtray";

/// The keys work from now on.
const PRESENT: u32 = 2;
/// These keys, and not the ones from the time before.
const NEW: u32 = 4;

/// The service tells keys with the numbers of Qt. A sequence has four of them.
type Sequence = (Vec<i32>,);

fn code(keys: &Shortcut) -> Option<i32> {
    const SHIFT: i32 = 0x0200_0000;
    const CONTROL: i32 = 0x0400_0000;
    const ALT: i32 = 0x0800_0000;
    const META: i32 = 0x1000_0000;
    /// The first one of those without a letter.
    const OTHERS: i32 = 0x0100_0000;

    let symbol = keys.key.symbol();
    let function = || symbol.strip_prefix('F')?.parse::<i32>().ok();
    let key = match symbol.as_str() {
        "space" => b' '.into(),
        "Tab" => OTHERS + 0x01,
        "Return" => OTHERS + 0x04,
        "Delete" => OTHERS + 0x07,
        "Home" => OTHERS + 0x10,
        "End" => OTHERS + 0x11,
        "Left" => OTHERS + 0x12,
        "Up" => OTHERS + 0x13,
        "Right" => OTHERS + 0x14,
        "Down" => OTHERS + 0x15,
        "Page_Up" => OTHERS + 0x16,
        "Page_Down" => OTHERS + 0x17,
        _ => match function() {
            Some(number) => OTHERS + 0x2F + number,
            // As it is written on the key.
            None => u32::from(keys.key.letter()?.to_ascii_uppercase()).try_into().ok()?,
        },
    };
    let held =
        [(keys.control, CONTROL), (keys.option, ALT), (keys.shift, SHIFT), (keys.command, META)];
    Some(held.iter().filter(|(on, _)| *on).fold(key, |all, (_, one)| all | one))
}

/// The id of an action, and its words for the user.
fn names(known: &Known) -> Option<[&str; 4]> {
    let purpose = known.purpose.as_ref()?;
    Some([OWN, purpose.id, "NimbTray", &purpose.text])
}

/// False if another program has the keys.
pub fn register(known: &Known) -> bool {
    let ask = || -> zbus::Result<bool> {
        let nobody = || zbus::Error::Failure("nobody knows the keys".into());
        let connection = linux_desk::session().ok_or_else(nobody)?;
        let (names, code) = names(known).zip(code(&known.keys)).ok_or_else(nobody)?;
        let names = names.to_vec();
        connection.call_method(Some(SERVICE), PATH, Some(INTERFACE), "doRegister", &names)?;
        let keys: Vec<Sequence> = vec![(vec![code, 0, 0, 0],)];
        let about = (names, keys, PRESENT | NEW);
        let answer = connection.call_method(
            Some(SERVICE),
            PATH,
            Some(INTERFACE),
            "setShortcutKeys",
            &about,
        )?;
        let given: Vec<Sequence> = answer.body().deserialize()?;
        let component =
            connection.call_method(Some(SERVICE), PATH, Some(INTERFACE), "getComponent", &OWN)?;
        let path: OwnedObjectPath = component.body().deserialize()?;
        linux_desk::listen_once(&format!(
            "type='signal',interface='{COMPONENT}',member='globalShortcutPressed',path='{}'",
            path.as_str()
        ))?;
        linux_desk::listen_once(&linux_desk::life_of(SERVICE))?;
        Ok(given.iter().any(|(keys,)| keys.first() == Some(&code)))
    };
    ask().unwrap_or_else(|error| {
        nimb_core::log_error!("KDE does not take the keys: {error}");
        false
    })
}

/// The settings of the system do not show the keys any more.
pub fn unregister(known: &Known) {
    if let (Some(connection), Some([own, id, ..])) = (linux_desk::session(), names(known)) {
        let about = (own, id);
        // The service may have ended before this program.
        let _ = connection.call_method(Some(SERVICE), PATH, Some(INTERFACE), "unregister", &about);
    }
}

/// The service has started again and knows nothing of this program.
pub fn again() {
    // Fails only when the event loop has ended.
    let _ = slint::invoke_from_event_loop(|| {
        linux_keys::with_all(|all| {
            all.iter().for_each(|known| _ = register(known));
        });
    });
}

/// Somebody has pressed keys that KDE knows.
pub fn told(message: &Message) -> Option<()> {
    let body = message.body();
    let (component, id, _): (String, String, i64) = body.deserialize().ok()?;
    if component == OWN {
        let _ = slint::invoke_from_event_loop(move || {
            let number = linux_keys::with_all(|all| {
                let is_it =
                    |known: &&Known| known.purpose.as_ref().is_some_and(|purpose| purpose.id == id);
                all.iter().find(is_it).map(|known| known.number)
            });
            if let Some(number) = number {
                linux_keys::pressed(number);
            }
        });
    }
    Some(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn keys_have_the_numbers_of_qt() {
        let code = |text: &str| code(&text.parse().unwrap()).unwrap();
        assert_eq!(code("ctrl+alt+Space"), 0x0C00_0020);
        assert_eq!(code("cmd+A"), 0x1000_0041);
        assert_eq!(code("shift+cmd+F12"), 0x1300_003B);
        assert_eq!(code("ctrl+;"), 0x0400_003B);
        assert_eq!(code("alt+Left"), 0x0900_0012);
        assert_eq!(code("ctrl+F"), 0x0400_0046);
    }
}
