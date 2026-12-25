//! Decodes pictures with the system, so the application needs no decoders of its own.

use std::{ffi::c_void, path::Path, ptr::NonNull};

use objc2_app_kit::NSWorkspace;
use objc2_core_foundation::{
    CFBoolean, CFData, CFDictionary, CFNumber, CFRetained, CFString, CFType, CGPoint, CGRect,
    CGSize,
};
use objc2_core_graphics::{
    CGBitmapContextCreate, CGColorSpace, CGContext, CGImage, CGImageAlphaInfo, kCGColorSpaceSRGB,
};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};
use slint::{Rgba8Pixel, SharedPixelBuffer};

// Four symbols do not justify another crate.
#[link(name = "ImageIO", kind = "framework")]
unsafe extern "C" {
    static kCGImageSourceCreateThumbnailFromImageAlways: &'static CFString;
    static kCGImageSourceCreateThumbnailWithTransform: &'static CFString;
    static kCGImageSourceShouldCache: &'static CFString;
    static kCGImageSourceThumbnailMaxPixelSize: &'static CFString;

    fn CGImageSourceCreateWithData(
        data: &CFData,
        options: *const c_void,
    ) -> Option<NonNull<CFType>>;
    fn CGImageSourceCreateThumbnailAtIndex(
        source: &CFType,
        index: usize,
        options: &CFDictionary,
    ) -> Option<NonNull<CGImage>>;
}

/// Decodes a picture and scales it down to at most `side` pixels, premultiplied.
///
/// Safe to call on any thread. The full-size picture is never kept in memory.
pub fn thumbnail(encoded: &[u8], side: u32) -> Option<SharedPixelBuffer<Rgba8Pixel>> {
    // SAFETY: options may be null, and the function returns an object that the caller owns.
    let source: CFRetained<CFType> = unsafe {
        let data = CFData::from_bytes(encoded);
        CFRetained::from_raw(CGImageSourceCreateWithData(&data, std::ptr::null())?)
    };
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
    let image = unsafe {
        CFRetained::from_raw(CGImageSourceCreateThumbnailAtIndex(&source, 0, options.as_opaque())?)
    };

    draw(&image, CGImage::width(Some(&image)), CGImage::height(Some(&image)))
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
    let area = CGRect::new(CGPoint::ZERO, CGSize::new(width as f64, height as f64));
    CGContext::draw_image(Some(&context), area, Some(image));
    drop(context);
    Some(buffer)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two by one pixels, red then half-transparent blue, as an uncompressed 32-bit BMP.
    fn sample() -> Vec<u8> {
        let mut file = Vec::new();
        file.extend(b"BM");
        file.extend(130_u32.to_le_bytes());
        file.extend([0; 4]);
        file.extend(122_u32.to_le_bytes());
        file.extend(108_u32.to_le_bytes());
        file.extend(2_i32.to_le_bytes());
        file.extend(1_i32.to_le_bytes());
        file.extend(1_u16.to_le_bytes());
        file.extend(32_u16.to_le_bytes());
        file.extend(3_u32.to_le_bytes());
        file.extend(8_u32.to_le_bytes());
        file.extend([0; 16]);
        for mask in [0x00ff_0000_u32, 0x0000_ff00, 0x0000_00ff, 0xff00_0000] {
            file.extend(mask.to_le_bytes());
        }
        file.extend(b"BGRs");
        file.extend([0; 48]);
        file.extend([0, 0, 255, 255, 255, 0, 0, 128]);
        file
    }

    #[test]
    fn a_picture_becomes_premultiplied_pixels() {
        let picture = thumbnail(&sample(), 64).expect("a valid picture");
        assert_eq!((picture.width(), picture.height()), (2, 1));
        let pixels = picture.as_slice();
        assert_eq!((pixels[0].r, pixels[0].g, pixels[0].b, pixels[0].a), (255, 0, 0, 255));
        assert_eq!(pixels[1].a, 128);
        assert!(pixels[1].b <= 128, "not premultiplied: {:?}", pixels[1]);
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
