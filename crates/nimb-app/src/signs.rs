//! The signs that the user has chosen for the buttons of the wheel.

use std::{
    fs,
    path::{Path, PathBuf},
};

use nimb_clipboard::from_premultiplied;
use nimb_core::{
    files, icons,
    wheel::{Button, Sign, Wheel},
};
use nimb_shell::EmojiFont;
use slint::{Image, Rgba8Pixel, SharedPixelBuffer};

use crate::modules::report;

/// Pixels of a picture on a button.
const SIDE: u32 = 72;
/// Pixels of a picture that is kept, enough for a larger button on a sharper display.
const KEPT_SIDE: u32 = 192;
/// Anything larger is no picture for a button.
const LARGEST_FILE: u64 = 64 * 1024 * 1024;
/// In the folder of the settings.
const FOLDER: &str = "signs";

/// The pictures that the user has chosen, as small copies in the folder of the program.
#[derive(Debug, Clone)]
pub struct Signs {
    folder: Option<PathBuf>,
}

/// What stands on a button instead of its usual icon.
#[derive(Default)]
pub struct Look {
    pub outline: &'static str,
    pub picture: Image,
}

impl Signs {
    /// `data_dir` holds the settings. Without it nothing is kept.
    pub fn new(data_dir: Option<PathBuf>) -> Self {
        Self { folder: data_dir.map(|folder| folder.join(FOLDER)) }
    }

    /// Empty if there is nothing special, or if it cannot be read any more.
    pub fn look(&self, sign: Option<&Sign>) -> Look {
        let picture = match sign {
            None => None,
            Some(Sign::Icon(name)) => {
                let outline = icons::outline(name).unwrap_or_default();
                return Look { outline, ..Look::default() };
            }
            Some(Sign::Emoji(text)) => EmojiFont::open().and_then(|font| font.draw(text, SIDE)),
            Some(Sign::File(name)) => self.read(name),
        };
        let picture = picture.map(Image::from_rgba8_premultiplied).unwrap_or_default();
        Look { picture, ..Look::default() }
    }

    fn read(&self, name: &str) -> Option<SharedPixelBuffer<Rgba8Pixel>> {
        // Without the file the button gets its usual icon back.
        let bytes = fs::read(self.folder.as_ref()?.join(name)).ok()?;
        nimb_shell::thumbnail(&bytes, SIDE)
    }

    /// Keeps a small copy, so the original can go.
    pub fn keep(&self, path: &Path) -> Option<Sign> {
        let folder = self.folder.as_ref()?;
        let size = report("read the picture", fs::metadata(path))?.len();
        if size > LARGEST_FILE {
            nimb_core::log_error!("the picture is too large");
            return None;
        }
        let bytes = report("read the picture", fs::read(path))?;
        let Some(small) = nimb_shell::thumbnail(&bytes, KEPT_SIDE) else {
            nimb_core::log_error!("cannot understand the picture");
            return None;
        };
        let png = from_premultiplied(small.width(), small.height(), small.as_bytes())?;
        report("make the folder for pictures", files::create_private_dir(folder))?;
        // The first free number.
        let mut names = (1_u32..).map(|number| format!("sign-{number}.png"));
        let name = names.find(|name| !folder.join(name).exists())?;
        report("keep the picture", files::write_atomic(&folder.join(&name), &png))?;
        Some(Sign::File(name))
    }

    /// Removes the pictures that no button has any more.
    pub fn tidy(&self, wheel: &Wheel) {
        let Some(folder) = &self.folder else { return };
        // Without the folder there is nothing to remove.
        let Ok(entries) = fs::read_dir(folder) else { return };
        let used: Vec<_> = all(wheel).filter_map(|button| button.sign.as_ref()).collect();
        for entry in entries.flatten() {
            let Ok(name) = entry.file_name().into_string() else { continue };
            // Nothing else belongs to us.
            let ours = name.starts_with("sign-") && name.ends_with(".png");
            if ours && !used.contains(&&Sign::File(name)) {
                report("remove a picture", fs::remove_file(entry.path()));
            }
        }
    }
}

/// Every button, also those in folders.
fn all(wheel: &Wheel) -> impl Iterator<Item = &Button> {
    wheel.items.iter().chain(wheel.items.iter().flat_map(Button::inside))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use nimb_core::wheel::Item;

    use super::*;

    #[test]
    fn own_pictures_come_and_go() {
        let folder = std::env::temp_dir().join(format!("nimb-signs-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let original = folder.join("logo.png");
        let pixels = [200, 100, 50, 255].repeat(400 * 200);
        fs::write(&original, from_premultiplied(400, 200, &pixels).unwrap()).unwrap();
        let signs = Signs::new(Some(folder.clone()));
        let (first, second) = (signs.keep(&original), signs.keep(&original));
        if !nimb_shell::READS_PICTURES {
            assert_eq!(first, None);
            return;
        }
        assert_eq!(first, Some(Sign::File("sign-1.png".into())));
        assert_eq!(second, Some(Sign::File("sign-2.png".into())));
        let size = signs.look(first.as_ref()).picture.size();
        assert_eq!((size.width, size.height), (72, 36));
        fs::remove_file(&original).unwrap();
        assert!(signs.keep(&original).is_none());
        fs::write(&original, "no picture").unwrap();
        assert!(signs.keep(&original).is_none());

        // The second one is in a folder on the wheel.
        let inside = Button { sign: second.clone(), ..Item::Timer.into() };
        let wheel = Wheel { items: vec![Item::Folder(vec![inside]).into()], ..Wheel::default() };
        fs::write(folder.join(FOLDER).join("other.txt"), "").unwrap();
        signs.tidy(&wheel);
        assert_eq!(signs.look(first.as_ref()).picture.size().width, 0);
        assert_eq!(signs.look(second.as_ref()).picture.size().width, 72);
        assert!(folder.join(FOLDER).join("other.txt").exists());
        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn an_icon_has_an_outline() {
        let signs = Signs::new(None);
        assert!(!signs.look(Some(&Sign::Icon("house".into()))).outline.is_empty());
        assert!(signs.look(Some(&Sign::Icon("gone".into()))).outline.is_empty());
        assert!(signs.look(Some(&Sign::File("gone.png".into()))).outline.is_empty());
    }
}
