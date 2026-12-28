//! Decodes pictures with the system, so the application needs no decoders of its own.

use std::{ffi::c_void, path::Path, ptr::NonNull, time::Duration};

use objc2::rc::autoreleasepool;
use objc2_app_kit::NSWorkspace;
use objc2_core_foundation::{
    CFBoolean, CFData, CFDictionary, CFNumber, CFRetained, CFString, CFType, CGPoint, CGRect,
    CGSize,
};
use objc2_core_graphics::{
    CGBitmapContextCreate, CGColorSpace, CGContext, CGImage, CGImageAlphaInfo,
    CGInterpolationQuality, CGPath, kCGColorSpaceSRGB,
};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};
use slint::{Rgba8Pixel, SharedPixelBuffer};

// A few symbols do not justify another crate.
#[link(name = "ImageIO", kind = "framework")]
unsafe extern "C" {
    static kCGImageSourceCreateThumbnailFromImageAlways: &'static CFString;
    static kCGImageSourceCreateThumbnailWithTransform: &'static CFString;
    static kCGImageSourceShouldCache: &'static CFString;
    static kCGImageSourceThumbnailMaxPixelSize: &'static CFString;
    static kCGImagePropertyGIFDictionary: &'static CFString;
    static kCGImagePropertyGIFUnclampedDelayTime: &'static CFString;

    fn CGImageSourceCreateWithData(
        data: &CFData,
        options: *const c_void,
    ) -> Option<NonNull<CFType>>;
    fn CGImageSourceCreateThumbnailAtIndex(
        source: &CFType,
        index: usize,
        options: &CFDictionary,
    ) -> Option<NonNull<CGImage>>;
    fn CGImageSourceGetCount(source: &CFType) -> usize;
    fn CGImageSourceCopyPropertiesAtIndex(
        source: &CFType,
        index: usize,
        options: *const c_void,
    ) -> Option<NonNull<CFDictionary>>;
}

/// Whether [`thumbnail`] works.
pub const READS_PICTURES: bool = true;

/// Decodes a picture and scales it down to at most `side` pixels, premultiplied.
///
/// Safe to call on any thread. The full-size picture is never kept in memory.
pub fn thumbnail(encoded: &[u8], side: u32) -> Option<SharedPixelBuffer<Rgba8Pixel>> {
    let image = Source::open(encoded)?.image(0, side)?;
    let (width, height) = size(&image);
    draw(&image, width, height)
}

/// Decodes a picture so that it fills `width` by `height` pixels, with round corners.
///
/// What does not fit is cut off on both sides alike. Safe to call on any thread.
pub fn cover(
    encoded: &[u8],
    size: (u32, u32),
    radius: f64,
) -> Option<SharedPixelBuffer<Rgba8Pixel>> {
    let source = Source::open(encoded)?;
    let image = source.image(0, source.side_to_cover(size)?)?;
    fill(&image, size, radius)
}

/// Decodes a moving picture over and over, one frame after the other, as [`cover`] does. `show`
/// gets each frame and how long it stays, and says whether to go on. False for a picture that does
/// not move.
///
/// Only the frame in work is in memory.
pub fn animate(
    encoded: &[u8],
    size: (u32, u32),
    radius: f64,
    mut show: impl FnMut(SharedPixelBuffer<Rgba8Pixel>, Duration) -> bool,
) -> bool {
    let Some(source) = Source::open(encoded) else { return false };
    // SAFETY: the source is an image source.
    let count = unsafe { CGImageSourceGetCount(&source.0) };
    let Some(side) = source.side_to_cover(size).filter(|_| count > 1) else { return false };
    loop {
        for index in 0..count {
            let frame = autoreleasepool(|_| {
                let image = source.image(index, side)?;
                fill(&image, size, radius)
            });
            let Some(frame) = frame else { return false };
            if !show(frame, source.delay(index)) {
                return true;
            }
        }
    }
}

/// An encoded picture, or several of them.
struct Source(CFRetained<CFType>);

impl Source {
    fn open(encoded: &[u8]) -> Option<Self> {
        let data = CFData::from_bytes(encoded);
        // SAFETY: options may be null, and the function returns an object that the caller owns.
        let source =
            unsafe { CFRetained::from_raw(CGImageSourceCreateWithData(&data, std::ptr::null())?) };
        Some(Self(source))
    }

    /// At most `side` pixels wide and high.
    fn image(&self, index: usize, side: u32) -> Option<CFRetained<CGImage>> {
        let yes: &CFType = CFBoolean::new(true);
        let no: &CFType = CFBoolean::new(false);
        let limit = CFNumber::new_i32(i32::try_from(side).ok()?);
        // SAFETY: the constants are set by the system before any code runs.
        let keys: [&CFString; 4] = unsafe {
            [
                kCGImageSourceCreateThumbnailFromImageAlways,
                kCGImageSourceCreateThumbnailWithTransform,
                kCGImageSourceShouldCache,
                kCGImageSourceThumbnailMaxPixelSize,
            ]
        };
        let options = CFDictionary::<CFString, CFType>::from_slices(&keys, &[yes, yes, no, &limit]);
        // SAFETY: the source is an image source, the options have the documented keys and value
        // types, and the function returns an object that the caller owns.
        let image =
            unsafe { CGImageSourceCreateThumbnailAtIndex(&self.0, index, options.as_opaque())? };
        // SAFETY: as above.
        Some(unsafe { CFRetained::from_raw(image) })
    }

    /// The longer side of the picture when it is just large enough to fill `size`.
    fn side_to_cover(&self, (width, height): (u32, u32)) -> Option<u32> {
        // Small, because only its shape counts.
        let (own_width, own_height) = self::size(&*self.image(0, 64)?);
        let (own_width, own_height) = (own_width as f64, own_height as f64);
        let scale = (f64::from(width) / own_width).max(f64::from(height) / own_height);
        // The shape of a small picture is not exact.
        Some((own_width.max(own_height) * scale * 1.02).ceil().min(4096.0) as u32)
    }

    /// How long a frame stays, as browsers do it.
    fn delay(&self, index: usize) -> Duration {
        const USUAL: Duration = Duration::from_millis(100);
        let seconds = || {
            // SAFETY: the source is an image source, options may be null, and the function returns
            // an object that the caller owns.
            let all = unsafe {
                let all = CGImageSourceCopyPropertiesAtIndex(&self.0, index, std::ptr::null())?;
                CFRetained::from_raw(all)
            };
            // SAFETY: the constants are set by the system before any code runs.
            let (kind, delay) =
                unsafe { (kCGImagePropertyGIFDictionary, kCGImagePropertyGIFUnclampedDelayTime) };
            // SAFETY: the system documents texts as the keys here.
            let all = unsafe { all.cast_unchecked::<CFString, CFType>() };
            let gif = all.get(kind)?.downcast::<CFDictionary>().ok()?;
            // SAFETY: as above.
            let gif = unsafe { gif.cast_unchecked::<CFString, CFType>() };
            gif.get(delay)?.downcast::<CFNumber>().ok()?.as_f64()
        };
        // Many files name no time or next to none, and mean the usual one.
        match seconds() {
            Some(seconds) if seconds > 0.015 => Duration::from_secs_f64(seconds.min(10.0)),
            _ => USUAL,
        }
    }
}

fn size(image: &CGImage) -> (usize, usize) {
    (CGImage::width(Some(image)), CGImage::height(Some(image)))
}

/// Draws the middle of a picture over the whole area.
pub(super) fn fill(
    image: &CGImage,
    (width, height): (u32, u32),
    radius: f64,
) -> Option<SharedPixelBuffer<Rgba8Pixel>> {
    let (own_width, own_height) = size(image);
    let (own_width, own_height) = (own_width as f64, own_height as f64);
    let area = CGSize::new(width.into(), height.into());
    let scale = (area.width / own_width).max(area.height / own_height);
    let (wide, high) = (own_width * scale, own_height * scale);
    canvas(width as usize, height as usize, |context| {
        let radius = radius.min(area.width / 2.0).min(area.height / 2.0);
        let whole = CGRect::new(CGPoint::ZERO, area);
        // SAFETY: the transform may be missing, and the radius is at most half of each side.
        let shape = unsafe { CGPath::with_rounded_rect(whole, radius, radius, std::ptr::null()) };
        CGContext::add_path(Some(context), Some(&shape));
        CGContext::clip(Some(context));
        CGContext::set_interpolation_quality(Some(context), CGInterpolationQuality::High);
        let place = CGPoint::new((area.width - wide) / 2.0, (area.height - high) / 2.0);
        CGContext::draw_image(
            Some(context),
            CGRect::new(place, CGSize::new(wide, high)),
            Some(image),
        );
    })
}

/// The icon that the system shows for a file or a folder, `side` pixels wide and premultiplied.
///
/// It comes from the type of the file, so the contents are not read.
pub fn file_icon(path: &Path, side: u32) -> Option<SharedPixelBuffer<Rgba8Pixel>> {
    let path = NSString::from_str(path.to_str()?);
    let icon = NSWorkspace::sharedWorkspace().iconForFile(&path);
    let mut area = NSRect::new(NSPoint::ZERO, NSSize::new(side.into(), side.into()));
    // SAFETY: the area is a valid rectangle, and both other arguments may be missing.
    let image = unsafe { icon.CGImageForProposedRect_context_hints(&raw mut area, None, None) }?;
    draw(&image, side as usize, side as usize)
}

fn draw(image: &CGImage, width: usize, height: usize) -> Option<SharedPixelBuffer<Rgba8Pixel>> {
    canvas(width, height, |context| {
        let area = CGRect::new(CGPoint::ZERO, CGSize::new(width as f64, height as f64));
        CGContext::draw_image(Some(context), area, Some(image));
    })
}

/// A new transparent picture, premultiplied, and what `paint` puts on it.
pub(super) fn canvas(
    width: usize,
    height: usize,
    paint: impl FnOnce(&CGContext),
) -> Option<SharedPixelBuffer<Rgba8Pixel>> {
    let mut buffer = SharedPixelBuffer::new(width.try_into().ok()?, height.try_into().ok()?);
    // SAFETY: the constant is set by the system before any code runs.
    let space = CGColorSpace::with_name(Some(unsafe { kCGColorSpaceSRGB }))?;
    let pixels: *mut [Rgba8Pixel] = buffer.make_mut_slice();
    // SAFETY: the buffer holds exactly `height` rows of `width` four-byte pixels and stays
    // alive longer than the context.
    let context = unsafe {
        CGBitmapContextCreate(
            pixels.cast(),
            width,
            height,
            8,
            width * 4,
            Some(&space),
            CGImageAlphaInfo::PremultipliedLast.0,
        )
    }?;
    paint(&context);
    drop(context);
    Some(buffer)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two by one pixels, red then half-transparent blue.
    const SAMPLE: &[u8] = b"\x89PNG\r\n\x1a\n\
          \0\0\0\rIHDR\0\0\0\x02\0\0\0\x01\x08\x06\0\0\0\xf4\"\x7f\x8a\
          \0\0\0\x14IDATx\x01\x01\x09\0\xf6\xff\0\xff\0\0\xff\0\0\xff\x80\x0fz\x03~Jnp\x0c\
          \0\0\0\0IEND\xaeB`\x82";

    #[test]
    fn a_picture_becomes_premultiplied_pixels() {
        let picture = thumbnail(SAMPLE, 64).expect("a valid picture");
        assert_eq!((picture.width(), picture.height()), (2, 1));
        let pixels = picture.as_slice();
        assert_eq!((pixels[0].r, pixels[0].g, pixels[0].b, pixels[0].a), (255, 0, 0, 255));
        assert_eq!(pixels[1].a, 128);
        assert!(pixels[1].b <= 128, "not premultiplied: {:?}", pixels[1]);
    }

    /// Two frames of one pixel, red for 50 ms and blue for no time at all.
    const MOVING: &[u8] = b"GIF89a\x01\0\x01\0\x80\0\0\xff\0\0\0\0\xff\
          !\xf9\x04\0\x05\0\0\0,\0\0\0\0\x01\0\x01\0\0\x02\x02D\x01\0\
          !\xf9\x04\0\0\0\0\0,\0\0\0\0\x01\0\x01\0\0\x02\x02L\x01\0;";

    #[test]
    fn a_picture_fills_its_place() {
        let picture = cover(SAMPLE, (40, 40), 10.0).expect("a valid picture");
        assert_eq!((picture.width(), picture.height()), (40, 40));
        let pixel = |x: usize, y: usize| picture.as_slice()[y * 40 + x];
        assert_eq!(pixel(0, 0).a, 0, "a round corner");
        assert_eq!((pixel(1, 20).r, pixel(1, 20).a), (255, 255));
        assert_eq!(pixel(20, 0).a.min(pixel(20, 39).a), pixel(20, 20).a, "up to the edges");
        assert!(cover(b"not a picture", (40, 40), 10.0).is_none());
    }

    #[test]
    fn a_moving_picture_goes_on() {
        let mut seen = Vec::new();
        let moves = animate(MOVING, (8, 8), 0.0, |frame, stays| {
            let pixel = frame.as_slice()[0];
            seen.push((pixel.r > pixel.b, stays.as_millis()));
            seen.len() < 3
        });
        assert!(moves);
        assert_eq!(seen, [(true, 50), (false, 100), (true, 50)]);
        assert!(!animate(SAMPLE, (8, 8), 0.0, |_, _| panic!("it does not move")));
    }

    #[test]
    fn a_folder_has_an_icon() {
        let icon = file_icon(Path::new("/tmp"), 32).expect("an icon");
        assert_eq!((icon.width(), icon.height()), (32, 32));
        assert!(icon.as_slice().iter().any(|pixel| pixel.a > 0), "the icon is empty");
    }

    #[test]
    fn damaged_data_gives_no_picture() {
        assert!(thumbnail(b"not a picture", 64).is_none());
        assert!(thumbnail(&[], 64).is_none());
    }
}
