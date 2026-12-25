//! Sample data for screenshots and layout checks.

use nimb_limits::{
    Service,
    usage::{Activity, Bar, Cell, Part, Period, Report, Start, WEEKS, Work},
};
use nimb_ui::{
    Clip, Clips, Controls, ItemKind, LimitWindow, Limits, Media, Notes, Panel, Readouts,
    ServiceBrief, ServiceCard, ServiceKind, Shelf, ShelfItem, Usage,
};
use slint::{ComponentHandle, ModelRc, SharedString};

use crate::usage;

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
    fill_usage(panel);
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
            "Max 5x",
            2,
            &[
                window(0.38, 5 * HOUR, 2 * HOUR + 10, -1),
                window(0.71, 7 * DAY, 3 * DAY + 4 * HOUR, 37 * HOUR),
                LimitWindow {
                    scope: "Fable".into(),
                    ..window(0.24, 7 * DAY, 3 * DAY + 4 * HOUR, -1)
                },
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

fn fill_usage(panel: &Panel) {
    let page = panel.global::<Usage>();
    page.set_enabled(true);
    let weak = panel.as_weak();
    page.on_pick_period(move |period| {
        if let Some(panel) = weak.upgrade() {
            panel.global::<Usage>().set_period(period);
            usage::show(&panel, &sample_usage());
        }
    });
    usage::show(panel, &sample_usage());
}

/// The same numbers every time, so pictures can be compared.
fn sample_usage() -> Report {
    // Dollars of every day until today, a Thursday in the thirteenth week.
    let ago = |day: usize| {
        let wave = [9.4, 14.2, 6.1, 18.8, 11.5, 0.0, 2.3, 21.7, 7.9, 12.6, 16.3];
        let quiet = day % 7 == 4 || (day > 40 && day % 5 == 0);
        if quiet { 0.0 } else { wave[day * 5 % 11] * (1.0 - day as f64 / 140.0) }
    };
    let split = |dollars: f64| [dollars * 0.78, dollars * 0.22];
    let days = |count: usize| {
        let bar = |index: usize| {
            let day = 31 + 31 + 24 - (count - 1 - index);
            let (month, day) = match day {
                0..=31 => (7, day),
                32..=62 => (8, day - 31),
                _ => (9, day - 62),
            };
            let start = Start::Day { month, day: day as u8 };
            Bar { start, dollars: split(ago(count - 1 - index)) }
        };
        (0..count).map(bar).collect::<Vec<_>>()
    };
    let hours = (0..24_u8).map(|hour| {
        let work = [0.6, 1.4, 2.1, 0.9, 0.0, 1.2, 1.8, 1.4];
        let dollars = hour.checked_sub(9).and_then(|at| work.get(usize::from(at)));
        Bar { start: Start::Hour(hour), dollars: split(dollars.copied().unwrap_or(0.0)) }
    });
    let period = |bars: Vec<Bar>, cached| {
        let dollars: f64 = bars.iter().map(|bar| bar.dollars[0] + bar.dollars[1]).sum();
        let part = |service, name: &str, share: f64| Part {
            service,
            name: name.into(),
            dollars: Some(dollars * share),
            tokens: (dollars * share * 1_020_000.0) as u64,
        };
        let (claude, chat_gpt) = (Some(Service::Claude), Some(Service::ChatGpt));
        Period {
            dollars,
            tokens: (dollars * 1_020_000.0) as u64,
            cached,
            services: vec![part(claude, "", 0.78), part(chat_gpt, "", 0.22)],
            bars,
            models: vec![
                part(claude, "Opus 5.6", 0.59),
                part(chat_gpt, "GPT-6.1 Sol", 0.22),
                part(claude, "Sonnet 5.6", 0.14),
                part(claude, "Haiku 5.5", 0.05),
            ],
            projects: vec![
                part(None, "garden-planner", 0.46),
                part(None, "recipe-box", 0.31),
                part(None, "weather-map", 0.15),
                part(None, "notes", 0.08),
            ],
        }
    };
    let now = std::time::SystemTime::now().duration_since(std::time::SystemTime::UNIX_EPOCH);
    let now = now.map_or(0, |now| now.as_secs().try_into().unwrap_or(u32::MAX));
    let work = |service, project: &str, model: &str, minutes: u32, output, dollars| Work {
        service,
        project: project.into(),
        model: model.into(),
        live: true,
        started: now.saturating_sub(minutes * 60 + 20),
        last: now,
        output,
        dollars,
    };
    // From Monday, 6 July to Sunday, 4 October.
    let cells = (0..WEEKS * 7).map(|index| {
        let (month, day) = match index {
            0..=25 => (7, index + 6),
            26..=56 => (8, index - 25),
            57..=86 => (9, index - 56),
            _ => (10, index - 86),
        };
        let dollars = 80_usize.checked_sub(index).map(ago);
        Cell {
            month,
            day: day as u8,
            dollars: dollars.unwrap_or(0.0),
            active: dollars.is_some_and(|dollars| dollars > 0.0),
            ahead: dollars.is_none(),
        }
    });
    let cells: Vec<_> = cells.collect();
    Report {
        counting: false,
        periods: [period(hours.collect(), 0.93), period(days(7), 0.91), period(days(30), 0.9)],
        works: vec![
            work(Service::Claude, "garden-planner", "Opus 5.6", 12, 3800, 0.69),
            work(Service::ChatGpt, "weather-map", "GPT-6.1 Sol", 4, 1200, 0.18),
        ],
        activity: Activity {
            dollars: cells.iter().map(|cell| cell.dollars).sum(),
            active_days: cells.iter().filter(|cell| cell.active).count() as u32,
            streak: (0..80).take_while(|day| ago(*day) > 0.0).count() as u32,
            days: cells,
        },
    }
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
