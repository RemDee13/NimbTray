//! Reads the text of a picture with what macOS brings along. The picture stays on this computer.

use nimb_core::screen_text::{LANGUAGES, Line};
use objc2::{AnyThread, rc::autoreleasepool};
use objc2_foundation::{NSArray, NSData, NSDictionary, NSLocale, NSString};
use objc2_vision::{VNImageRequestHandler, VNRecognizeTextRequest, VNRequestTextRecognitionLevel};

pub const READS_TEXT: bool = true;

/// The system has a model of its own for each of these scripts. The first one also reads
/// Cyrillic, Chinese and Thai.
const LATIN: &[u8] = include_bytes!("../../assets/reading/latin.png");
const ARABIC: &[u8] = include_bytes!("../../assets/reading/arabic.png");
const DEVANAGARI: &[u8] = include_bytes!("../../assets/reading/devanagari.png");

/// Loads what reading takes, by reading small pictures of our own.
///
/// After an installation and after every new version of the system this takes a minute or more,
/// because the system builds the models for the chip of this computer. It keeps them, also for
/// the next version of this application. Otherwise it is a fraction of a second.
pub fn prepare_text(language: Option<&str>) {
    for picture in samples(language, &read_languages()) {
        read_text(picture, language);
    }
}

fn samples(chosen: Option<&str>, own: &[&str]) -> Vec<&'static [u8]> {
    let wants = |codes: &[&str]| {
        chosen.as_slice().iter().chain(own.iter().filter(|_| chosen.is_none())).any(|language| {
            language.split('-').next().is_some_and(|language| codes.contains(&language))
        })
    };
    let mut samples = vec![LATIN];
    samples.extend(wants(&["ar", "ars"]).then_some(ARABIC));
    // While the system detects the language, it takes this model for any line that is not clear.
    samples.extend((chosen.is_none() || wants(&["hi", "mr"])).then_some(DEVANAGARI));
    samples
}

/// Finds the lines of a picture, in the order of reading. `None` if it is no picture.
///
/// The system keeps what it needs for this in the memory of the process, so this belongs to a
/// process that ends soon. [`prepare_text`] says what the first time costs.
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_script_has_its_picture() {
        assert_eq!(samples(None, &["ru-RU", "en-US"]), [LATIN, DEVANAGARI]);
        assert_eq!(samples(None, &["en-US", "ars-SA"]), [LATIN, ARABIC, DEVANAGARI]);
        assert_eq!(samples(None, &[]), [LATIN, DEVANAGARI]);
        // Whoever has chosen a language needs no other.
        assert_eq!(samples(Some("ru-RU"), &["ar-SA", "hi-IN"]), [LATIN]);
        assert_eq!(samples(Some("mr-IN"), &["en-US"]), [LATIN, DEVANAGARI]);
        assert_eq!(samples(Some("ar-SA"), &[]), [LATIN, ARABIC]);
    }
}
