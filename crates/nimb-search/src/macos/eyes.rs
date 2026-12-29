//! Sees what is on a picture with what macOS brings along. Nothing leaves this computer.

use std::{ffi::c_void, path::Path, ptr, ptr::NonNull};

use nimb_core::search::{
    alike::{self, Pixels},
    looking::SIDE,
};
use objc2::{
    AnyThread,
    rc::{Retained, autoreleasepool},
};
use objc2_av_foundation::{AVAsset, AVAssetImageGenerator, AVURLAsset};
use objc2_core_foundation::{
    CFBoolean, CFDictionary, CFNumber, CFRetained, CFString, CFType, CFURL, CGPoint, CGRect, CGSize,
};
use objc2_core_graphics::{
    CGBitmapContextCreate, CGColorSpace, CGContext, CGImage, CGImageAlphaInfo,
    CGInterpolationQuality,
};
use objc2_core_media::CMTime;
use objc2_foundation::{NSArray, NSDictionary, NSString, NSURL};
use objc2_vision::{
    VNClassifyImageRequest, VNDetectHumanRectanglesRequest, VNImageRequestHandler,
    VNRecognizeTextRequest, VNRequest, VNRequestTextRecognitionLevel,
};

use crate::{
    look::{Eyes, Frame, Video, View},
    seen::Part,
};

// A few symbols do not justify another crate.
#[link(name = "ImageIO", kind = "framework")]
unsafe extern "C" {
    static kCGImageSourceCreateThumbnailFromImageAlways: &'static CFString;
    static kCGImageSourceCreateThumbnailWithTransform: &'static CFString;
    static kCGImageSourceShouldCache: &'static CFString;
    static kCGImageSourceThumbnailMaxPixelSize: &'static CFString;

    fn CGImageSourceCreateWithURL(
        address: &CFURL,
        options: *const c_void,
    ) -> Option<NonNull<CFType>>;
    fn CGImageSourceCreateThumbnailAtIndex(
        source: &CFType,
        index: usize,
        options: &CFDictionary,
    ) -> Option<NonNull<CGImage>>;
}

/// The longer side of a picture, in pixels. Small letters can still be read then.
const PICTURE: i32 = 2560;
/// The same if only the model wants to see it.
const FOR_NUMBERS: i32 = 1280;
const FRAME: f64 = 960.0;
/// A part of the shorter side. Three times two parts that overlap show the small things.
const PART: f64 = 0.55;
/// The model misses small people, so it also gets each of them alone, but not a whole crowd.
const MOST_PEOPLE: usize = 6;
/// The square around somebody, compared with the longer side of what was found.
const AROUND: f64 = 1.25;
/// In pixels. Of less nobody can tell what it is.
const SMALLEST: f64 = 24.0;
/// A square that is nearly as large as the picture shows nothing new.
const LARGEST: f64 = 0.8;
/// The times of a video, in parts of a second.
const SCALE: i32 = 600;

pub struct Mac {
    /// Codes of the languages of the user, the first one first.
    languages: Vec<String>,
}

impl Mac {
    pub fn new(languages: Vec<String>) -> Self {
        Self { languages }
    }
}

impl Eyes for Mac {
    fn picture(&self, path: &Path, part: Part) -> Option<View> {
        let side = if part.has_words() { PICTURE } else { FOR_NUMBERS };
        autoreleasepool(|_| view(&*open(path, side)?, &self.languages, part, true))
    }

    fn video(&self, path: &Path) -> Option<Box<dyn Video>> {
        autoreleasepool(|_| {
            let address = NSURL::from_file_path(path)?;
            // SAFETY: the address is that of a file, and the asset is asked only on this thread.
            let (asset, seconds) = unsafe {
                let asset = AVURLAsset::assetWithURL(&address);
                let seconds = asset.duration().seconds();
                (asset, seconds)
            };
            // Neither a file without an end nor one that cannot be opened.
            if !seconds.is_finite() || seconds <= 0.0 {
                return None;
            }
            let film = Film {
                pictures: pictures(&asset),
                length: seconds.ceil().min(f64::from(u32::MAX)) as u32,
                languages: self.languages.clone(),
            };
            // There can be sound only.
            film.frame(0)?;
            Some(Box::new(film) as Box<dyn Video>)
        })
    }
}

fn pictures(asset: &AVAsset) -> Retained<AVAssetImageGenerator> {
    // SAFETY: the values are plain numbers, and nobody else has the generator yet.
    unsafe {
        let pictures = AVAssetImageGenerator::assetImageGeneratorWithAsset(asset);
        pictures.setMaximumSize(CGSize::new(FRAME, FRAME));
        pictures.setAppliesPreferredTrackTransform(true);
        // Nobody needs the exact picture, and a near one costs much less.
        let near = CMTime::with_seconds(0.5, SCALE);
        pictures.setRequestedTimeToleranceBefore(near);
        pictures.setRequestedTimeToleranceAfter(near);
        pictures
    }
}

struct Film {
    pictures: Retained<AVAssetImageGenerator>,
    length: u32,
    languages: Vec<String>,
}

struct Still {
    picture: Retained<CGImage>,
    languages: Vec<String>,
}

impl Video for Film {
    fn length(&self) -> u32 {
        self.length
    }

    fn frame(&self, second: u32) -> Option<Box<dyn Frame>> {
        autoreleasepool(|_| {
            // SAFETY: nobody wants to know the exact time.
            let picture = unsafe {
                let time = CMTime::with_seconds(second.into(), SCALE);
                // The newer way answers on another thread, and here it would only be waited for.
                #[allow(deprecated)]
                self.pictures.copyCGImageAtTime_actualTime_error(time, ptr::null_mut())
            };
            let languages = self.languages.clone();
            Some(Box::new(Still { picture: picture.ok()?, languages }) as Box<dyn Frame>)
        })
    }
}

impl Frame for Still {
    fn signature(&self) -> Vec<u8> {
        signature(&self.picture).unwrap_or_default()
    }

    fn view(&self, part: Part) -> View {
        autoreleasepool(|_| view(&self.picture, &self.languages, part, false)).unwrap_or_default()
    }
}

/// The picture, turned as its camera was held, and at most `side` pixels wide and high.
fn open(path: &Path, side: i32) -> Option<CFRetained<CGImage>> {
    let address = CFURL::from_file_path(path)?;
    let (yes, no) = (CFBoolean::new(true), CFBoolean::new(false));
    let side = CFNumber::new_i32(side);
    // SAFETY: the constants are set by the system before any code runs.
    let keys: [&CFString; 4] = unsafe {
        [
            kCGImageSourceCreateThumbnailFromImageAlways,
            kCGImageSourceCreateThumbnailWithTransform,
            kCGImageSourceShouldCache,
            kCGImageSourceThumbnailMaxPixelSize,
        ]
    };
    let options = CFDictionary::<CFString, CFType>::from_slices(&keys, &[yes, yes, no, &side]);
    // SAFETY: options may be null for the source, the options of the picture have the documented
    // keys and value types, and both functions return an object that the caller owns.
    unsafe {
        let source = CGImageSourceCreateWithURL(&address, ptr::null())?;
        let source = CFRetained::from_raw(source);
        let picture = CGImageSourceCreateThumbnailAtIndex(&source, 0, options.as_opaque())?;
        Some(CFRetained::from_raw(picture))
    }
}

/// `closely` also looks at the parts, because a small thing is lost in a large picture.
fn view(picture: &CGImage, languages: &[String], part: Part, closely: bool) -> Option<View> {
    let mut view =
        if part.has_words() { words(picture, languages, closely)? } else { View::default() };
    if part.has_numbers() {
        view.pixels.extend(pixels(picture));
        for place in people(picture) {
            let own = CGImage::with_image_in_rect(Some(picture), place);
            view.pixels.extend(own.and_then(|own| pixels(&own)));
        }
    }
    Some(view)
}

/// What the system has a word for, and the text.
fn words(picture: &CGImage, languages: &[String], closely: bool) -> Option<View> {
    let mut things = Vec::new();
    let mut requests: Vec<Retained<VNRequest>> = Vec::new();
    for part in parts(picture).into_iter().take(if closely { 7 } else { 1 }) {
        // SAFETY: the part lies inside of the picture.
        let request = unsafe {
            let request = VNClassifyImageRequest::new();
            request.setRegionOfInterest(part);
            request
        };
        requests.push(Retained::into_super(Retained::into_super(request.clone())));
        things.push(request);
    }
    let text = VNRecognizeTextRequest::new();
    text.setRecognitionLevel(VNRequestTextRecognitionLevel::Accurate);
    text.setUsesLanguageCorrection(true);
    text.setAutomaticallyDetectsLanguage(true);
    if !languages.is_empty() {
        let languages: Vec<_> = languages.iter().map(|code| NSString::from_str(code)).collect();
        text.setRecognitionLanguages(&NSArray::from_retained_slice(&languages));
    }
    requests.push(Retained::into_super(Retained::into_super(text.clone())));
    perform(picture, &requests)?;

    let mut view = View::default();
    for request in things {
        // SAFETY: the request has finished.
        for thing in unsafe { request.results() }.iter().flatten() {
            // SAFETY: the same.
            let (name, sure) = unsafe { (thing.identifier(), thing.confidence()) };
            // There are more than a thousand answers, and nearly all of them are "no".
            if sure < 0.05 {
                continue;
            }
            let name = name.to_string();
            match view.things.iter_mut().find(|(known, _)| *known == name) {
                Some((_, known)) => *known = known.max(sure),
                None => view.things.push((name, sure)),
            }
        }
    }
    let lines = text.results();
    let lines = lines.iter().flatten();
    let line = |line: Retained<objc2_vision::VNRecognizedTextObservation>| {
        Some(line.topCandidates(1).firstObject()?.string().to_string())
    };
    view.lines = lines.filter_map(line).collect();
    Some(view)
}

/// Waits until the system has answered all of them. `None` if it cannot.
fn perform(picture: &CGImage, requests: &[Retained<VNRequest>]) -> Option<()> {
    // SAFETY: there are no options.
    let handler = unsafe {
        let handler = VNImageRequestHandler::alloc();
        VNImageRequestHandler::initWithCGImage_options(handler, picture, &NSDictionary::new())
    };
    handler.performRequests_error(&NSArray::from_retained_slice(requests)).ok()
}

/// Squares around people, in pixels from the upper left corner. The largest ones come first.
fn people(picture: &CGImage) -> Vec<CGRect> {
    // SAFETY: nobody else has the request yet.
    let request = unsafe { VNDetectHumanRectanglesRequest::new() };
    let one: Retained<VNRequest> = Retained::into_super(Retained::into_super(request.clone()));
    if perform(picture, &[one]).is_none() {
        return Vec::new();
    }
    // SAFETY: the request has finished.
    let found = unsafe { request.results() };
    // SAFETY: the same.
    let found = found.iter().flatten().map(|human| unsafe { human.boundingBox() });
    let (width, height) =
        (CGImage::width(Some(picture)) as f64, CGImage::height(Some(picture)) as f64);
    let mut squares: Vec<_> =
        found.filter_map(|shares| around(shares, CGSize::new(width, height))).collect();
    squares.sort_by(|one, other| other.size.width.total_cmp(&one.size.width));
    squares.truncate(MOST_PEOPLE);
    squares
}

/// `shares` are parts of the sides, from the lower left corner.
fn around(shares: CGRect, picture: CGSize) -> Option<CGRect> {
    let (width, height) = (shares.size.width * picture.width, shares.size.height * picture.height);
    let long = width.max(height);
    let side = (long * AROUND).min(picture.width).min(picture.height);
    if long < SMALLEST || side >= picture.width.max(picture.height) * LARGEST {
        return None;
    }
    let x = shares.origin.x * picture.width + width / 2.0 - side / 2.0;
    let from_top = 1.0 - shares.origin.y - shares.size.height;
    let y = from_top * picture.height + height / 2.0 - side / 2.0;
    let x = x.clamp(0.0, picture.width - side);
    let y = y.clamp(0.0, picture.height - side);
    Some(CGRect::new(CGPoint::new(x, y), CGSize::new(side, side)))
}

/// The whole picture as the model wants it, without regard to its proportions.
fn pixels(picture: &CGImage) -> Option<Pixels> {
    const SIDE: usize = alike::SIDE;
    // White is behind a picture that lets something through.
    let mut points = vec![255_u8; SIDE * SIDE * 4];
    let space = CGColorSpace::new_device_rgb()?;
    let row = SIDE * 4;
    // SAFETY: the points have exactly the size that is told, and they outlive the context.
    let context = unsafe {
        let info = CGImageAlphaInfo::NoneSkipLast.0;
        CGBitmapContextCreate(points.as_mut_ptr().cast(), SIDE, SIDE, 8, row, Some(&space), info)
    }?;
    CGContext::set_interpolation_quality(Some(&context), CGInterpolationQuality::High);
    let all = CGRect::new(CGPoint::new(0.0, 0.0), CGSize::new(SIDE as f64, SIDE as f64));
    CGContext::draw_image(Some(&context), all, Some(picture));
    CGContext::flush(Some(&context));
    drop(context);
    Some(Pixels(points))
}

/// The whole picture and six parts of it, as shares of its sides.
fn parts(picture: &CGImage) -> Vec<CGRect> {
    let picture = Some(picture);
    let (width, height) = (CGImage::width(picture) as f64, CGImage::height(picture) as f64);
    let mut parts = vec![CGRect::new(CGPoint::new(0.0, 0.0), CGSize::new(1.0, 1.0))];
    let side = width.min(height) * PART;
    if side < 64.0 {
        return parts;
    }
    let size = CGSize::new(side / width, side / height);
    let long = width >= height;
    let (columns, rows) = if long { (3, 2) } else { (2, 3) };
    for column in 0..columns {
        for row in 0..rows {
            let place = |index: i32, count: i32, size: f64| {
                (1.0 - size) * f64::from(index) / f64::from(count - 1)
            };
            let x = place(column, columns, size.width);
            let y = place(row, rows, size.height);
            parts.push(CGRect::new(CGPoint::new(x, y), size));
        }
    }
    parts
}

fn signature(picture: &CGImage) -> Option<Vec<u8>> {
    let mut points = vec![0_u8; SIDE * SIDE];
    let space = CGColorSpace::new_device_gray()?;
    // SAFETY: the points have exactly the size that is told, and they outlive the context.
    let context = unsafe {
        let info = CGImageAlphaInfo::None.0;
        CGBitmapContextCreate(points.as_mut_ptr().cast(), SIDE, SIDE, 8, SIDE, Some(&space), info)
    }?;
    let all = CGRect::new(CGPoint::new(0.0, 0.0), CGSize::new(SIDE as f64, SIDE as f64));
    CGContext::draw_image(Some(&context), all, Some(picture));
    CGContext::flush(Some(&context));
    drop(context);
    Some(points)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn rect(x: f64, y: f64, width: f64, height: f64) -> CGRect {
        CGRect::new(CGPoint::new(x, y), CGSize::new(width, height))
    }

    #[test]
    fn a_square_stays_inside_of_the_picture() {
        let picture = CGSize::new(1000.0, 500.0);
        // Somebody in the middle, 40 wide and 200 high, whose feet are 100 above the lower side.
        let square = around(rect(0.48, 0.2, 0.04, 0.4), picture).unwrap();
        assert_eq!(square, rect(375.0, 175.0, 250.0, 250.0));
        // In the lower left corner.
        let square = around(rect(0.0, 0.0, 0.04, 0.4), picture).unwrap();
        assert_eq!(square, rect(0.0, 250.0, 250.0, 250.0));
        assert_eq!(around(rect(0.5, 0.5, 0.01, 0.04), picture), None, "too small");
        assert_eq!(around(rect(0.0, 0.0, 1.0, 1.0), CGSize::new(500.0, 500.0)), None);
    }

    #[test]
    fn the_model_gets_the_colours_in_order() {
        // Red above, blue below.
        let mut points = [[255_u8, 0, 0, 255]; 8].concat();
        points.extend([[0_u8, 0, 255, 255]; 8].concat());
        let space = CGColorSpace::new_device_rgb().unwrap();
        // SAFETY: four rows of four points with four bytes each, and they outlive the context.
        let picture = unsafe {
            let info = CGImageAlphaInfo::NoneSkipLast.0;
            let own = points.as_mut_ptr().cast();
            let context = CGBitmapContextCreate(own, 4, 4, 8, 16, Some(&space), info).unwrap();
            objc2_core_graphics::CGBitmapContextCreateImage(Some(&context)).unwrap()
        };
        let Pixels(seen) = pixels(&picture).unwrap();
        assert_eq!(seen.len(), 4 * alike::SIDE * alike::SIDE);
        let is = |point: &[u8], red: bool| (point[0] > 200) == red && (point[2] > 200) != red;
        assert!(is(&seen[..4], true) && is(&seen[seen.len() - 4..], false));
    }
}
