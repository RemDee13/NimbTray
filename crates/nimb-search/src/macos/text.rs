//! The text of a document, for the line in which a word was found.

use std::path::Path;

use nimb_core::search::fit::{Excerpt, Wanted, excerpt};
use objc2::{AnyThread, rc::autoreleasepool};
use objc2_app_kit::NSAttributedStringDocumentFormats;
use objc2_foundation::{NSAttributedString, NSDictionary, NSString, NSURL};
use objc2_pdf_kit::PDFDocument;

/// Documents of an office. Web pages are not among them, because the system reads those only on
/// the main thread.
const RICH: &[&str] = &["doc", "docx", "rtf", "odt", "rtfd", "wordml"];
/// Longer books are searched page by page only to here.
const MOST_PAGES: usize = 400;

/// The place in the document, and the number of the page if it has pages.
pub fn find(path: &Path, wanted: &Wanted) -> Option<(Excerpt, Option<u32>)> {
    let end = path.extension()?.to_str()?.to_lowercase();
    autoreleasepool(|_| {
        if end == "pdf" {
            return in_pages(path, wanted);
        }
        if !RICH.contains(&end.as_str()) {
            return None;
        }
        let address = NSURL::from_file_path(path)?;
        let nothing = NSDictionary::new();
        // SAFETY: no options, and nobody asks for the attributes.
        let text = unsafe {
            NSAttributedString::initWithURL_options_documentAttributes_error(
                NSAttributedString::alloc(),
                &address,
                &nothing,
                None,
            )
        };
        let text = text.ok()?.string().to_string();
        Some((excerpt(&text, wanted)?, None))
    })
}

fn in_pages(path: &Path, wanted: &Wanted) -> Option<(Excerpt, Option<u32>)> {
    let address = NSURL::from_file_path(path)?;
    // SAFETY: a document of our own that only this thread has.
    let document = unsafe { PDFDocument::initWithURL(PDFDocument::alloc(), &address) }?;
    // SAFETY: as above.
    let count = unsafe { document.pageCount() }.min(MOST_PAGES);
    let mut best: Option<(usize, Excerpt, Option<u32>)> = None;
    for index in 0..count {
        // SAFETY: the page is there, because the index is below their number.
        let text = unsafe { document.pageAtIndex(index).and_then(|page| page.string()) };
        let text = text.map(|text: objc2::rc::Retained<NSString>| text.to_string());
        let Some(found) = text.as_deref().and_then(|text| excerpt(text, wanted)) else { continue };
        let whole = format!("{}{}{}", found.before, found.found, found.after);
        let words = nimb_core::search::fit::places(&whole, wanted).len();
        if best.as_ref().is_none_or(|best| words > best.0) {
            best = Some((words, found, u32::try_from(index + 1).ok()));
        }
        if words >= wanted.words().len() {
            break;
        }
    }
    best.map(|(_, found, page)| (found, page))
}
