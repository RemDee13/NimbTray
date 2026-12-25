//! Sample data for screenshots and layout checks.

use nimb_ui::{
    Clip, Clips, Controls, ItemKind, LimitWindow, Limits, Media, Notes, Panel, Readouts,
    ServiceBrief, ServiceCard, ServiceKind, Shelf, ShelfItem,
};
use slint::{ComponentHandle, ModelRc, SharedString};

pub fn fill(panel: &Panel) {
    let media = panel.global::<Media>();
    media.set_available(true);
    media.set_title("Northern Lights".into());
    media.set_artist("Sample Artist".into());
    media.set_playing(true);
    media.set_progress(0.42);
    media.set_elapsed("1:38".into());
    media.set_duration("3:54".into());
    let weak = panel.as_weak();
    media.on_toggle(move || {
        if let Some(panel) = weak.upgrade() {
            let media = panel.global::<Media>();
            media.set_playing(!media.get_playing());
        }
    });

    let controls = panel.global::<Controls>();
    controls.set_volume_available(true);
    controls.set_brightness_available(true);
    controls.set_volume(0.62);
    controls.set_brightness(0.8);

    let readouts = panel.global::<Readouts>();
    readouts.set_battery("82%".into());
    readouts.set_processor("14%".into());
    readouts.set_memory("61%".into());

    fill_limits(panel);
    fill_pages(panel);
}

fn fill_limits(panel: &Panel) {
    const HOUR: i32 = 60;
    const DAY: i32 = 24 * HOUR;
    let window = |used, length, reset, runs_out| LimitWindow {
        used,
        length,
        reset,
        runs_out,
        even: 1.0 - reset as f32 / length as f32,
        current: true,
        ..LimitWindow::default()
    };
    let card = |kind, plan: &str, age, windows: &[LimitWindow]| ServiceCard {
        kind,
        plan: plan.into(),
        age,
        windows: ModelRc::from(windows),
        ..ServiceCard::default()
    };
    let limits = panel.global::<Limits>();
    limits.set_enabled(true);
    limits.set_cards(ModelRc::from([
        card(
            ServiceKind::Claude,
            "",
            2,
            &[
                window(0.38, 5 * HOUR, 2 * HOUR + 10, -1),
                window(0.71, 7 * DAY, 3 * DAY + 4 * HOUR, 37 * HOUR),
            ],
        ),
        card(
            ServiceKind::ChatGpt,
            "Plus",
            2,
            &[
                window(0.13, 5 * HOUR, HOUR + 25, -1),
                window(0.18, 7 * DAY, 2 * DAY + 20 * HOUR, -1),
            ],
        ),
        card(ServiceKind::Gemini, "", 2, &[window(0.06, 7 * DAY, 5 * DAY + 3 * HOUR, -1)]),
    ]));
    let brief = |kind, used, warning| ServiceBrief { kind, used, warning };
    limits.set_briefs(ModelRc::from([
        brief(ServiceKind::Claude, 0.71, true),
        brief(ServiceKind::ChatGpt, 0.18, false),
        brief(ServiceKind::Gemini, 0.06, false),
    ]));
}

fn fill_pages(panel: &Panel) {
    let entry = |kind, title: &str, source: &str, age_unit, age| Clip {
        kind,
        title: title.into(),
        source: source.into(),
        width: 1440,
        height: 900,
        age_unit,
        age,
        pinned: age == 25,
        ..Clip::default()
    };
    let clips = panel.global::<Clips>();
    clips.set_enabled(true);
    clips.set_items(ModelRc::from([
        entry(ItemKind::Text, "Meet at the north entrance at half past six", "Messages", 0, 0),
        entry(ItemKind::Link, "https://www.rust-lang.org/learn", "Safari", 1, 4),
        entry(ItemKind::Picture, "", "Preview", 1, 12),
        entry(ItemKind::Text, "cargo run --release", "Terminal", 1, 25),
        entry(ItemKind::File, "Budget.xlsx, Report.pdf", "Finder", 2, 3),
    ]));

    let item = |kind, title: &str| ShelfItem { kind, title: title.into(), ..ShelfItem::default() };
    let shelf = panel.global::<Shelf>();
    shelf.set_enabled(true);
    shelf.set_items(ModelRc::from([
        item(ItemKind::File, "Report.pdf"),
        item(ItemKind::Folder, "Holiday photos"),
        item(ItemKind::Link, "rust-lang.org/learn"),
        item(ItemKind::Text, "Meet at the north entrance"),
    ]));

    let notes = panel.global::<Notes>();
    notes.set_enabled(true);
    let names = ["Weekend trip", "Shopping", "Ideas"].map(SharedString::from);
    notes.set_names(ModelRc::from(names));
    notes.set_current(0);
    notes.set_name("Weekend trip".into());
    notes
        .set_text("Train leaves at 9:40, platform 3.\n\nPack the camera and a warm jacket.".into());
}
