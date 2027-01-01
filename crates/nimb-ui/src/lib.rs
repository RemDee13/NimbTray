//! Compiled Slint interface.

use slint::Model;

slint::include_modules!();

/// Adds and removes conditional elements now.
///
/// Slint does this just before drawing or handling an event. Without it, a size read right
/// after a property change still describes the old layout.
pub fn settle(window: &slint::Window) {
    // An exit event has no other effect, because the next movement restores hover.
    let _ = window.dispatch_event_with_result(slint::platform::WindowEvent::PointerExited);
}

/// The pages of the settings window in the order of its list, with their names on the command line.
pub const SETTINGS_PAGES: [(&str, SettingsPage); 30] = [
    ("general", SettingsPage::General),
    ("appearance", SettingsPage::Appearance),
    ("panel", SettingsPage::Panel),
    ("quick", SettingsPage::Quick),
    ("capsule", SettingsPage::Capsule),
    ("bar", SettingsPage::Bar),
    ("notices", SettingsPage::Notices),
    ("search", SettingsPage::Search),
    ("files", SettingsPage::Looking),
    ("translation", SettingsPage::Translation),
    ("shortcuts", SettingsPage::Shortcuts),
    ("permissions", SettingsPage::Permissions),
    ("awake", SettingsPage::Awake),
    ("sound", SettingsPage::Sound),
    ("windows", SettingsPage::Windows),
    ("music", SettingsPage::Music),
    ("system", SettingsPage::System),
    ("cleaning", SettingsPage::Cleaning),
    ("presenting", SettingsPage::Presenting),
    ("limits", SettingsPage::Limits),
    ("timer", SettingsPage::Timer),
    ("wheel", SettingsPage::Wheel),
    ("emoji", SettingsPage::Picker),
    ("clipboard", SettingsPage::Clipboard),
    ("shelf", SettingsPage::Shelf),
    ("notes", SettingsPage::Notes),
    ("world", SettingsPage::World),
    ("calendar", SettingsPage::Calendar),
    ("calculator", SettingsPage::Calculator),
    ("about", SettingsPage::About),
];

/// Lets the search in the list of settings compare texts, which Slint cannot do.
pub fn connect_search(options: &Options<'_>) {
    options.on_matches(|text, query| matches(&text, &query));
    options.on_find(|links, query| {
        let find = |found: fn(&PageLink, &str) -> bool| {
            links.iter().position(|link| !link.hidden && found(&link, &query))
        };
        // A page of this name comes before a page that only mentions it.
        let found = find(|link, query| matches(&link.name, query)).or_else(|| {
            find(|link, query| matches(&format!("{} {}", link.name, link.words), query))
        });
        found.and_then(|index| index.try_into().ok()).unwrap_or(-1)
    });
}

/// Every word that was typed is somewhere in the text.
pub fn matches(text: &str, query: &str) -> bool {
    let text = text.to_lowercase();
    query.to_lowercase().split_whitespace().all(|word| text.contains(word))
}
