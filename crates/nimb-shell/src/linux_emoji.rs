//! Draws emoji with the libraries that every desktop has for its texts. They are opened only when
//! somebody wants to see emoji, and NimbTray runs without them as well.

use std::{
    ffi::{CStr, c_char, c_int, c_void},
    mem::transmute,
    ptr::null_mut,
    sync::OnceLock,
};

use slint::{Rgba8Pixel, SharedPixelBuffer};

/// It brings the others along.
const LIBRARY: &CStr = c"libpangocairo-1.0.so.0";
/// Whatever font of this kind the user has. The size is only a beginning.
const FONT: &CStr = c"emoji 64px";
/// Every font of this kind has it.
const USUAL: &str = "😀";
/// Alpha first in a number of 32 bits, premultiplied.
const ARGB: c_int = 0;

type Thing = *mut c_void;

#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
struct Extent {
    x: c_int,
    y: c_int,
    width: c_int,
    height: c_int,
}

impl Extent {
    fn side(self) -> f64 {
        self.width.max(self.height).into()
    }

    fn middle(self) -> (f64, f64) {
        let middle = |from: c_int, length: c_int| f64::from(from) + f64::from(length) / 2.0;
        (middle(self.x, self.width), middle(self.y, self.height))
    }
}

macro_rules! functions {
    ($($name:ident: ($($kind:ty),*) $(-> $result:ty)?;)*) => {
        #[derive(Clone, Copy)]
        struct Functions {
            $($name: unsafe extern "C" fn($($kind),*) $(-> $result)?,)*
        }

        impl Functions {
            fn load() -> Option<Self> {
                // SAFETY: the name ends with a zero. The library stays open until the end, so its
                // functions stay where they are.
                let library = unsafe { libc::dlopen(LIBRARY.as_ptr(), libc::RTLD_LAZY) };
                if library.is_null() {
                    return None;
                }
                Some(Self {
                    $($name: {
                        let name = concat!(stringify!($name), "\0");
                        // SAFETY: the library is open, and the name ends with a zero.
                        let found = unsafe { libc::dlsym(library, name.as_ptr().cast()) };
                        if found.is_null() {
                            return None;
                        }
                        // SAFETY: the function of this name has these arguments in the documents of
                        // the library, and its main version is part of the name of the file.
                        unsafe {
                            transmute::<Thing, unsafe extern "C" fn($($kind),*) $(-> $result)?>(
                                found,
                            )
                        }
                    },)*
                })
            }
        }
    };
}

functions! {
    cairo_image_surface_create: (c_int, c_int, c_int) -> Thing;
    cairo_image_surface_get_data: (Thing) -> *mut u8;
    cairo_image_surface_get_stride: (Thing) -> c_int;
    cairo_surface_flush: (Thing);
    cairo_surface_destroy: (Thing);
    cairo_create: (Thing) -> Thing;
    cairo_destroy: (Thing);
    cairo_scale: (Thing, f64, f64);
    cairo_move_to: (Thing, f64, f64);
    pango_cairo_create_layout: (Thing) -> Thing;
    pango_cairo_show_layout: (Thing, Thing);
    pango_layout_set_font_description: (Thing, Thing);
    pango_layout_set_text: (Thing, *const c_char, c_int);
    pango_layout_get_extents: (Thing, *mut Extent, *mut Extent);
    pango_layout_get_unknown_glyphs_count: (Thing) -> c_int;
    pango_font_description_from_string: (*const c_char) -> Thing;
    pango_font_description_free: (Thing);
    g_object_unref: (Thing);
}

/// A text on a picture, both only as long as this lives.
struct Drawing {
    all: Functions,
    surface: Thing,
    context: Thing,
    layout: Thing,
    font: Thing,
}

impl Drawing {
    fn new(all: Functions, text: &str, side: u32) -> Option<Self> {
        let (side, length) = (side.try_into().ok()?, text.len().try_into().ok()?);
        // SAFETY: each object is made of the one before it. Where that fails, the libraries give
        // back an object that does nothing. The text is as long as they are told, and they copy it.
        unsafe {
            let surface = (all.cairo_image_surface_create)(ARGB, side, side);
            let context = (all.cairo_create)(surface);
            let layout = (all.pango_cairo_create_layout)(context);
            let font = (all.pango_font_description_from_string)(FONT.as_ptr());
            (all.pango_layout_set_font_description)(layout, font);
            (all.pango_layout_set_text)(layout, text.as_ptr().cast(), length);
            Some(Self { all, surface, context, layout, font })
        }
    }

    /// Of the ink, and of the place for it. In 1024 parts of a pixel.
    fn extents(&self) -> (Extent, Extent) {
        let (mut ink, mut place) = (Extent::default(), Extent::default());
        // SAFETY: the layout lives, and both places have the form that the library fills.
        unsafe { (self.all.pango_layout_get_extents)(self.layout, &mut ink, &mut place) };
        (ink, place)
    }

    /// No font has something for it.
    fn is_unknown(&self) -> bool {
        // SAFETY: the layout lives.
        unsafe { (self.all.pango_layout_get_unknown_glyphs_count)(self.layout) != 0 }
    }
}

impl Drop for Drawing {
    fn drop(&mut self) {
        // SAFETY: each of them was made above and is given back once.
        unsafe {
            (self.all.g_object_unref)(self.layout);
            (self.all.pango_font_description_free)(self.font);
            (self.all.cairo_destroy)(self.context);
            (self.all.cairo_surface_destroy)(self.surface);
        }
    }
}

/// Belongs to the thread that has opened it.
pub struct EmojiFont {
    all: Functions,
    /// How much room the usual one takes. All others have as much.
    ink: Extent,
    width: c_int,
}

impl EmojiFont {
    /// `None` without the libraries, or without a font that has colours.
    pub fn open() -> Option<Self> {
        static ALL: OnceLock<Option<Functions>> = OnceLock::new();

        let all = (*ALL.get_or_init(Functions::load))?;
        let (ink, place) = {
            let drawing = Drawing::new(all, USUAL, 1)?;
            if drawing.is_unknown() {
                return None;
            }
            drawing.extents()
        };
        if ink.side() <= 0.0 {
            return None;
        }
        let this = Self { all, ink, width: place.width };
        let has_colours = |pixel: &Rgba8Pixel| pixel.r.abs_diff(pixel.b) > 40;
        this.draw(USUAL, 32)?.as_slice().iter().any(has_colours).then_some(this)
    }

    /// The font has this emoji, and as one picture. One that it does not know falls into its parts.
    pub fn knows(&self, emoji: &str) -> bool {
        Drawing::new(self.all, emoji, 1)
            .is_some_and(|drawing| !drawing.is_unknown() && self.is_one(drawing.extents().1))
    }

    fn is_one(&self, place: Extent) -> bool {
        place.width > 0 && place.width <= self.width + self.width / 2
    }

    /// `side` pixels wide and high, premultiplied.
    pub fn draw(&self, emoji: &str, side: u32) -> Option<SharedPixelBuffer<Rgba8Pixel>> {
        /// Parts of a pixel in the library.
        const PARTS: f64 = 1024.0;

        let drawing = Drawing::new(self.all, emoji, side)?;
        let (ink, place) = drawing.extents();
        // Several ones beside each other get smaller.
        let ink = if self.is_one(place) { self.ink } else { ink };
        if ink.side() <= 0.0 {
            return None;
        }
        let scale = f64::from(side) * PARTS / ink.side();
        let (x, y) = ink.middle();
        let edge = |middle: f64| f64::from(side) / 2.0 / scale - middle / PARTS;
        let all = &self.all;
        // SAFETY: the objects live until the end of this function.
        let (data, stride) = unsafe {
            (all.cairo_scale)(drawing.context, scale, scale);
            (all.cairo_move_to)(drawing.context, edge(x), edge(y));
            (all.pango_cairo_show_layout)(drawing.context, drawing.layout);
            (all.cairo_surface_flush)(drawing.surface);
            let data = (all.cairo_image_surface_get_data)(drawing.surface);
            (data, (all.cairo_image_surface_get_stride)(drawing.surface))
        };
        if data == null_mut() {
            return None;
        }
        let stride = usize::try_from(stride).ok()?;
        // SAFETY: the picture has this many rows of this length, and nobody draws on it any more.
        let points = unsafe { std::slice::from_raw_parts(data, stride * side as usize) };
        let mut picture = SharedPixelBuffer::<Rgba8Pixel>::new(side, side);
        let rows = picture.make_mut_slice().chunks_exact_mut(side as usize);
        for (to, from) in rows.zip(points.chunks_exact(stride)) {
            for (to, from) in to.iter_mut().zip(from.as_chunks::<4>().0) {
                let [alpha, red, green, blue] = u32::from_ne_bytes(*from).to_be_bytes();
                *to = Rgba8Pixel::new(red, green, blue, alpha);
            }
        }
        Some(picture)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "needs a font with emoji"]
    fn emoji_have_colours_and_fill_their_place() {
        let font = EmojiFont::open().unwrap();
        for known in ["😀", "❤️", "👨‍👩‍👧", "👍🏽", "🇹🇭", "1️⃣"] {
            assert!(font.knows(known), "{known}");
            let picture = font.draw(known, 64).unwrap();
            let seen = picture.as_slice().iter().filter(|pixel| pixel.a > 128).count();
            assert!(seen > 64 * 64 / 4, "{known} has only {seen} pixels");
        }
        // Two that nobody has joined, and a letter of nobody.
        for unknown in ["😀😀", "🐙\u{200d}🚀", "\u{10fffd}"] {
            assert!(!font.knows(unknown), "{unknown}");
        }
        let wide = font.draw("😀😀", 64).unwrap();
        assert_eq!(wide.as_slice()[0].a, 0, "both fit, so there is room above them");
    }
}
