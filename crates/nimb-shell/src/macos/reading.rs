//! Reads the text of a picture with what macOS brings along. The picture stays on this computer.

use nimb_core::screen_text::{LANGUAGES, Line};
use objc2::{AnyThread, rc::autoreleasepool};
use objc2_foundation::{NSArray, NSData, NSDictionary, NSLocale, NSString};
use objc2_vision::{VNImageRequestHandler, VNRecognizeTextRequest, VNRequestTextRecognitionLevel};

pub const READS_TEXT: bool = true;

/// Finds the lines of a picture, in the order of reading. `None` if it is no picture.
///
/// The system keeps what it needs for this in the memory of the process, so this belongs to a
/// process that ends soon. The first time after an installation or a new version of the system,
/// it prepares itself for about a minute.
pub fn read_text(picture: &[u8], language: Option<&str>) -> Option<Vec<Line>> {
    autoreleasepool(|_| {
        let request = VNRecognizeTextRequest::new();
        request.setRecognitionLevel(VNRequestTextRecognitionLevel::Accurate);
        request.setUsesLanguageCorrection(true);
        request.setAutomaticallyDetectsLanguage(language.is_none());
        let languages: Vec<_> = match language {
            Some(language) => vec![NSString::from_str(language)],
            None => read_languages().into_iter().map(NSString::from_str).collect(),
        };
        if !languages.is_empty() {
            request.setRecognitionLanguages(&NSArray::from_retained_slice(&languages));
        }
        let picture = NSData::with_bytes(picture);
        let handler = VNImageRequestHandler::initWithData_options(
            VNImageRequestHandler::alloc(),
            &picture,
            &NSDictionary::new(),
        );
        handler.performRequests_error(&NSArray::from_slice(&[&***request])).ok()?;
        let found = request.results()?;
        let lines = found.iter().filter_map(|line| {
            let text = line.topCandidates(1).firstObject()?.string().to_string();
            // SAFETY: the observation comes from a request that has finished.
            let place = unsafe { line.boundingBox() };
            // The system counts from the bottom.
            let top = 1.0 - place.origin.y - place.size.height;
            Some(Line {
                left: place.origin.x as f32,
                top: top as f32,
                width: place.size.width as f32,
                height: place.size.height as f32,
                text,
            })
        });
        Some(lines.collect())
    })
}

/// The languages of the user, as far as they can be read. They come first when the text is too
/// short to tell its language.
pub fn read_languages() -> Vec<&'static str> {
    let mut languages = Vec::new();
    for wanted in NSLocale::preferredLanguages().iter().map(|language| language.to_string()) {
        let known = LANGUAGES.iter().map(|(code, _)| *code);
        let same = |code: &str| code.split('-').next() == wanted.split('-').next();
        let exact = known.clone().find(|code| wanted.starts_with(code));
        if let Some(code) = exact.or_else(|| known.clone().find(|code| same(code)))
            && !languages.contains(&code)
        {
            languages.push(code);
        }
    }
    languages
}
