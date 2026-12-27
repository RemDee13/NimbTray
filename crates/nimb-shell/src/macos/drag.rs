//! Drag and drop between the panel and other applications.

use std::path::Path;

use nimb_core::link;
use objc2::{AnyThread, ClassType, rc::Retained, runtime::ProtocolObject};
use objc2_app_kit::{
    NSDraggingItem, NSPasteboard, NSPasteboardTypeFileURL, NSPasteboardTypeString,
    NSPasteboardTypeURL, NSPasteboardURLReadingFileURLsOnlyKey, NSPasteboardWriting, NSWorkspace,
};
use objc2_foundation::{NSArray, NSDictionary, NSNumber, NSPoint, NSRect, NSSize, NSString, NSURL};

use crate::DragItem;

const ICON_SIDE: f64 = 48.0;
/// The name of the address that is dragged with it.
const URL_NAME: &str = "public.url-name";

/// What the panel accepts, best first.
pub(super) fn accepted_types() -> Retained<NSArray<NSString>> {
    // SAFETY: the constants are set by AppKit before any code runs.
    unsafe {
        NSArray::from_slice(&[NSPasteboardTypeFileURL, NSPasteboardTypeURL, NSPasteboardTypeString])
    }
}

/// Files if there are any, otherwise addresses, otherwise text.
pub(super) fn read(board: &NSPasteboard) -> Vec<DragItem> {
    let files: Vec<_> = urls(board, true)
        .iter()
        .filter_map(|url| url.path())
        .map(|path| DragItem::File(path.to_string().into()))
        .collect();
    if !files.is_empty() {
        return files;
    }
    let links: Vec<_> = urls(board, false)
        .iter()
        .filter_map(|url| url.absoluteString())
        .map(|address| address.to_string())
        .map(|a| if link::is_web(&a) { DragItem::Link(a, None) } else { DragItem::Text(a) })
        .collect();
    if let [DragItem::Link(address, _)] = &*links {
        return vec![DragItem::Link(address.clone(), link_name(board))];
    }
    if !links.is_empty() {
        return links;
    }
    // SAFETY: the constant is set by AppKit before any code runs.
    let text = board.stringForType(unsafe { NSPasteboardTypeString }).map(|text| text.to_string());
    text.filter(|text| !text.trim().is_empty()).map(DragItem::Text).into_iter().collect()
}

/// Browsers add the title of the page, or the words of the link.
fn link_name(board: &NSPasteboard) -> Option<String> {
    let name = board.stringForType(&NSString::from_str(URL_NAME))?.to_string();
    let name = name.trim();
    // Many only repeat the address.
    (!name.is_empty() && link::typed(name).is_none()).then(|| name.to_owned())
}

fn urls(board: &NSPasteboard, files_only: bool) -> Vec<Retained<NSURL>> {
    let classes = NSArray::from_slice(&[NSURL::class()]);
    // SAFETY: the constant is set by AppKit before any code runs.
    let key = unsafe { NSPasteboardURLReadingFileURLsOnlyKey };
    let value = NSNumber::new_bool(files_only);
    let options = NSDictionary::from_slices(&[key], &[value.as_ref()]);
    // SAFETY: the key is documented for this method, and its value is a boolean number.
    let found = unsafe { board.readObjectsForClasses_options(&classes, Some(&options)) };
    let objects = found.map(|array| array.to_vec()).unwrap_or_default();
    objects.into_iter().filter_map(|object| object.downcast::<NSURL>().ok()).collect()
}

/// The item with a picture that follows the pointer.
pub(super) fn dragging_item(item: &DragItem, centre: NSPoint) -> Retained<NSDraggingItem> {
    let workspace = NSWorkspace::sharedWorkspace();
    let (writer, icon): (Retained<ProtocolObject<dyn NSPasteboardWriting>>, _) = match item {
        DragItem::File(path) => (
            ProtocolObject::from_retained(file_url(path)),
            workspace.iconForFile(&NSString::from_str(&path.to_string_lossy())),
        ),
        DragItem::Link(text, _) | DragItem::Text(text) => {
            let url = matches!(item, DragItem::Link(..))
                .then(|| NSURL::URLWithString(&NSString::from_str(text)))
                .flatten();
            let writer = match url {
                Some(url) => ProtocolObject::from_retained(url),
                None => ProtocolObject::from_retained(NSString::from_str(text)),
            };
            #[allow(deprecated, reason = "the replacement needs one more system framework")]
            let icon = workspace.iconForFileType(&NSString::from_str("txt"));
            (writer, icon)
        }
    };
    let dragging = NSDraggingItem::initWithPasteboardWriter(NSDraggingItem::alloc(), &writer);
    let origin = NSPoint::new(centre.x - ICON_SIDE / 2.0, centre.y - ICON_SIDE / 2.0);
    let frame = NSRect::new(origin, NSSize::new(ICON_SIDE, ICON_SIDE));
    // SAFETY: an image is a documented type for the contents.
    unsafe { dragging.setDraggingFrame_contents(frame, Some(&icon)) };
    dragging
}

pub(super) fn file_url(path: &Path) -> Retained<NSURL> {
    NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Runs in one test, because pasteboards must not be used by several threads at once.
    #[test]
    fn dropped_items_are_recognised() {
        let board = NSPasteboard::pasteboardWithUniqueName();
        let put = |writers: &[Retained<ProtocolObject<dyn NSPasteboardWriting>>]| {
            board.clearContents();
            assert!(board.writeObjects(&NSArray::from_retained_slice(writers)));
            read(&board)
        };
        let files = put(&[
            ProtocolObject::from_retained(file_url(Path::new("/tmp/one file.txt"))),
            ProtocolObject::from_retained(file_url(Path::new("/tmp/Два.png"))),
        ]);
        assert_eq!(
            files,
            [DragItem::File("/tmp/one file.txt".into()), DragItem::File("/tmp/Два.png".into())]
        );
        let address = |text: &str| {
            let url = NSURL::URLWithString(&NSString::from_str(text));
            put(&[ProtocolObject::from_retained(url.expect("a valid address"))])
        };
        let link = "https://example.com/a?b=1";
        assert_eq!(address(link), [DragItem::Link(link.into(), None)]);
        let named = |name: &str| {
            address(link);
            let kind = NSString::from_str(URL_NAME);
            assert!(board.setString_forType(&NSString::from_str(name), &kind));
            read(&board)
        };
        let expected = DragItem::Link(link.into(), Some("A page about rain".into()));
        assert_eq!(named(" A page about rain "), [expected]);
        assert_eq!(named(link), [DragItem::Link(link.into(), None)], "only the address again");
        // Opening these could start a program, so they stay texts.
        for other in ["ssh://server", "x-apple.systempreferences:com.apple.a", "mailto:a@b.c"] {
            let items = address(other);
            assert!(items == [DragItem::Text(other.into())], "{other}: {items:?}");
        }
        let texts = put(&[ProtocolObject::from_retained(NSString::from_str("some words"))]);
        assert_eq!(texts, [DragItem::Text("some words".into())]);
        assert!(put(&[ProtocolObject::from_retained(NSString::from_str("  \n"))]).is_empty());
        board.clearContents();
    }
}
