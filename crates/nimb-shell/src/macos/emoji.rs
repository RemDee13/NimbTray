//! Pictures of emoji, straight from the font of the system.
//!
//! Drawing text would be simpler, but the system then keeps every emoji that was ever shown in the
//! memory of the application: 55 MB after a look at all of them. The font file holds a finished
//! picture for each size. The system says which picture belongs to an emoji, and only that one is
//! read.

use std::{fs::File, io, os::unix::fs::FileExt, ptr::NonNull};

use objc2_core_foundation::{
    CFAttributedString, CFBoolean, CFDictionary, CFRange, CFRetained, CFString, CFType, CGPoint,
};
use objc2_core_graphics::{CGContext, CGGlyph};
use objc2_core_text::{
    CTFont, CTLine, CTRun, kCTFontAttributeName, kCTForegroundColorFromContextAttributeName,
};
use slint::{Rgba8Pixel, SharedPixelBuffer};

use super::picture::{canvas, thumbnail};

const FILE: &str = "/System/Library/Fonts/Apple Color Emoji.ttc";
const NAME: &str = "AppleColorEmoji";
/// Any size. The pictures come from the file.
const SIZE: f64 = 40.0;
/// No picture that is shown here is nearly as long.
const LONGEST: u32 = 1024 * 1024;

pub const DRAWS_EMOJI: bool = true;

/// Belongs to the thread that has opened it.
pub struct EmojiFont {
    file: File,
    /// Pixels of a picture and where the table for this size begins, the smallest first.
    sizes: Vec<(u32, u64)>,
    font: CFRetained<CTFont>,
}

impl EmojiFont {
    /// `None` if the font is not where it has always been.
    pub fn open() -> Option<Self> {
        let file = File::open(FILE).ok()?;
        let sizes = sizes(&file).ok().filter(|sizes| !sizes.is_empty())?;
        // SAFETY: a missing matrix means that nothing is changed.
        let font = unsafe { CTFont::with_name(&CFString::from_str(NAME), SIZE, std::ptr::null()) };
        is_emoji(&font).then_some(Self { file, sizes, font })
    }

    /// The system has this emoji, and as one picture.
    pub fn knows(&self, emoji: &str) -> bool {
        self.line(emoji).is_some_and(|line| glyphs(&line).is_some_and(|all| all.len() == 1))
    }

    /// `side` pixels wide and high, premultiplied.
    pub fn draw(&self, emoji: &str, side: u32) -> Option<SharedPixelBuffer<Rgba8Pixel>> {
        let line = self.line(emoji)?;
        let picture = match glyphs(&line)?[..] {
            [glyph] => self.picture(glyph, side),
            _ => None,
        };
        picture.or_else(|| compose(&line, side))
    }

    fn line(&self, emoji: &str) -> Option<CFRetained<CTLine>> {
        // SAFETY: the constants are set by the system before any code runs.
        let names = unsafe { [kCTFontAttributeName, kCTForegroundColorFromContextAttributeName] };
        let (font, yes): (&CFType, &CFType) = (&self.font, CFBoolean::new(true));
        let attributes = CFDictionary::<CFString, CFType>::from_slices(&names, &[font, yes]);
        // SAFETY: the dictionary has the documented keys with values of their types.
        unsafe {
            let text = CFAttributedString::new(
                None,
                Some(&CFString::from_str(emoji)),
                Some(attributes.as_opaque()),
            )?;
            Some(CTLine::with_attributed_string(&text))
        }
    }

    fn picture(&self, glyph: CGGlyph, side: u32) -> Option<SharedPixelBuffer<Rgba8Pixel>> {
        // Not every size has every picture. A larger one is made smaller.
        let enough = self.sizes.partition_point(|(pixels, _)| *pixels < side);
        let (small, large) = self.sizes.split_at(enough);
        let mut tables = large.iter().chain(small.iter().rev()).map(|(_, table)| *table);
        tables.find_map(|table| self.picture_in(table, glyph, side))
    }

    fn picture_in(
        &self,
        table: u64,
        glyph: CGGlyph,
        side: u32,
    ) -> Option<SharedPixelBuffer<Rgba8Pixel>> {
        let (kind, bytes) = self.entry(table, glyph).ok()??;
        match &kind {
            b"png " => thumbnail(&bytes, side),
            // The same emoji looks in the other direction.
            b"flip" => {
                let other = CGGlyph::from_be_bytes(bytes.get(..2)?.try_into().ok()?);
                let (_, bytes) = self.entry(table, other).ok()??;
                let mut picture = thumbnail(&bytes, side)?;
                let width = picture.width() as usize;
                picture.make_mut_slice().chunks_exact_mut(width).for_each(<[_]>::reverse);
                Some(picture)
            }
            _ => None,
        }
    }

    /// The kind of a picture and its bytes. Nothing for a glyph that has none.
    fn entry(&self, table: u64, glyph: CGGlyph) -> io::Result<Option<([u8; 4], Vec<u8>)>> {
        // Behind the size and the resolution there is a list of beginnings, one more than glyphs.
        let at = table + 4 + 4 * u64::from(glyph);
        let (from, to) = (u32_at(&self.file, at)?, u32_at(&self.file, at + 4)?);
        // The place of the picture and its kind come first.
        let length = to.saturating_sub(from).saturating_sub(8);
        if length == 0 || length > LONGEST {
            return Ok(None);
        }
        let from = table + u64::from(from);
        let (mut kind, mut bytes) = ([0; 4], vec![0; length as usize]);
        self.file.read_exact_at(&mut kind, from + 4)?;
        self.file.read_exact_at(&mut bytes, from + 8)?;
        Ok(Some((kind, bytes)))
    }
}

fn u32_at(file: &File, at: u64) -> io::Result<u32> {
    let mut bytes = [0; 4];
    file.read_exact_at(&mut bytes, at)?;
    Ok(u32::from_be_bytes(bytes))
}

fn u16_at(file: &File, at: u64) -> io::Result<u16> {
    let mut bytes = [0; 2];
    file.read_exact_at(&mut bytes, at)?;
    Ok(u16::from_be_bytes(bytes))
}

/// The sizes of the pictures in the first font of the collection.
fn sizes(file: &File) -> io::Result<Vec<(u32, u64)>> {
    let font = u64::from(u32_at(file, 12)?);
    for number in 0..u64::from(u16_at(file, font + 4)?) {
        let record = font + 12 + 16 * number;
        if u32_at(file, record)? != u32::from_be_bytes(*b"sbix") {
            continue;
        }
        let table = u64::from(u32_at(file, record + 8)?);
        let size = |number: u64| {
            let start = table + u64::from(u32_at(file, table + 8 + 4 * number)?);
            Ok((u16_at(file, start)?.into(), start))
        };
        let count = u32_at(file, table + 4)?.min(64);
        let mut sizes = (0..u64::from(count)).map(size).collect::<io::Result<Vec<_>>>()?;
        sizes.sort_unstable();
        return Ok(sizes);
    }
    Ok(Vec::new())
}

fn is_emoji(font: &CTFont) -> bool {
    // SAFETY: the font is valid as long as it is borrowed.
    unsafe { font.post_script_name() }.to_string() == NAME
}

/// What the font puts together for this line. `None` if another font had to help, which means that
/// the system does not know the emoji.
fn glyphs(line: &CTLine) -> Option<Vec<CGGlyph>> {
    let mut all = Vec::new();
    // SAFETY: a line holds runs, and nothing else.
    let runs = unsafe { line.glyph_runs().cast_unchecked::<CTRun>().to_vec() };
    for run in runs {
        // SAFETY: the attributes of a run have names as keys, and the one for the font belongs to
        // a font. The list is as long as the system says.
        unsafe {
            let attributes = run.attributes();
            let attributes = attributes.cast_unchecked::<CFString, CFType>();
            let font = attributes.get(kCTFontAttributeName)?;
            if !is_emoji(font.downcast_ref::<CTFont>()?) {
                return None;
            }
            let mut some = vec![0; usize::try_from(run.glyph_count()).ok()?];
            if let Some(start) = NonNull::new(some.as_mut_ptr()).filter(|_| !some.is_empty()) {
                run.glyphs(CFRange { location: 0, length: 0 }, start);
            }
            all.append(&mut some);
        }
    }
    // The end of an emoji that belongs to the part before it.
    all.retain(|glyph| *glyph != CGGlyph::MAX);
    (!all.is_empty()).then_some(all)
}

/// For those that consist of several pictures, and for the few that are only an outline, such as the
/// sign for female.
fn compose(line: &CTLine, side: u32) -> Option<SharedPixelBuffer<Rgba8Pixel>> {
    canvas(side as usize, side as usize, |context| {
        // SAFETY: the line and the context are valid, and nothing is drawn yet.
        unsafe {
            let bounds = line.image_bounds(Some(context));
            let longest = bounds.size.width.max(bounds.size.height).max(1.0);
            let scale = f64::from(side) / longest;
            CGContext::scale_ctm(Some(context), scale, scale);
            let middle = |length: f64, start: f64| (longest - length) / 2.0 - start;
            let start = CGPoint::new(
                middle(bounds.size.width, bounds.origin.x),
                middle(bounds.size.height, bounds.origin.y),
            );
            // Visible on a dark and on a light window.
            CGContext::set_gray_fill_color(Some(context), 0.56, 1.0);
            CGContext::set_text_position(Some(context), start.x, start.y);
            line.draw(context);
        }
    })
}

#[cfg(test)]
mod tests {
    use nimb_core::emoji::{List, Tone, samples};

    use super::*;

    #[test]
    fn every_emoji_of_this_system_has_a_picture() {
        let font = EmojiFont::open().expect("the font of the system");
        let version =
            samples().iter().find(|(_, text)| font.knows(text)).map(|(version, _)| *version);
        let version = version.expect("the system draws some emoji");
        assert!(version >= 140, "{version}");
        let list = List::read(version);
        let empty = |text: &str| {
            font.draw(text, 52).is_none_or(|picture| {
                picture.width().max(picture.height()) != 52
                    || picture.as_slice().iter().all(|pixel| pixel.a == 0)
            })
        };
        let missing: Vec<_> = list.emoji.iter().filter(|one| empty(one.text)).collect();
        assert!(missing.is_empty(), "{} without a picture: {missing:?}", missing.len());
        let toned = list.emoji.iter().filter(|one| one.has_tones()).step_by(7);
        for one in toned {
            assert!(!empty(&one.with(Tone::Medium)), "{one:?}");
        }
    }

    #[test]
    fn a_mirrored_picture_looks_the_other_way() {
        let font = EmojiFont::open().expect("the font of the system");
        let (left, right) = (font.draw("🏃", 52), font.draw("🏃‍➡️", 52));
        let (left, mut right) = (left.expect("a picture"), right.expect("a picture"));
        assert_ne!(left.as_bytes(), right.as_bytes());
        let width = right.width() as usize;
        right.make_mut_slice().chunks_exact_mut(width).for_each(<[_]>::reverse);
        assert_eq!(left.as_bytes(), right.as_bytes());
    }

    #[test]
    fn a_text_is_not_an_emoji() {
        let font = EmojiFont::open().expect("the font of the system");
        assert!(!font.knows("word"));
        assert!(font.draw("Ж", 52).is_none());
        assert!(font.draw("", 52).is_none());
    }
}
