//! What Claude Code and Codex used, under the cards with limits.
//!
//! The logs are read only while the page is in front. After that nothing is left in memory but
//! the last numbers.

use std::{
    cell::{Cell, RefCell},
    path::PathBuf,
    rc::Rc,
    sync::{Arc, Mutex, PoisonError},
    time::{Duration, SystemTime},
};

use nimb_core::settings::Limits as Choices;
use nimb_limits::{
    Service,
    usage::{self, Bar, Options, Part, Report, Start, Usage as Reader, Work},
};
use nimb_ui::{Panel, Usage as Page, UsageBar, UsageDay, UsagePart, UsageWork};
use slint::{ComponentHandle, ModelRc, SharedString, Timer, TimerMode};

use crate::{limits::kind, modules::report};

/// The pointer often crosses the top edge by accident, and that must not start any work.
const FIRST_LOOK: Duration = Duration::from_millis(300);

pub struct Usage {
    panel: slint::Weak<Panel>,
    folder: Option<PathBuf>,
    options: RefCell<Option<Options>>,
    reader: RefCell<Option<Reader>>,
    latest: Arc<Mutex<Report>>,
    shown: Cell<bool>,
    start: Timer,
}

impl Usage {
    /// `folder` is where the counts are kept.
    pub fn new(panel: &Panel, folder: Option<PathBuf>) -> Rc<Self> {
        let this = Rc::new(Self {
            panel: panel.as_weak(),
            folder,
            options: RefCell::default(),
            reader: RefCell::default(),
            latest: Arc::default(),
            shown: Cell::new(false),
            start: Timer::default(),
        });
        let weak = Rc::downgrade(&this);
        panel.global::<Page>().on_pick_period(move |period| {
            if let Some(this) = weak.upgrade()
                && let Some(panel) = this.panel.upgrade()
            {
                panel.global::<Page>().set_period(period);
                show(&panel, &this.latest.lock().unwrap_or_else(PoisonError::into_inner));
            }
        });
        this
    }

    pub fn apply(self: &Rc<Self>, enabled: bool, choices: &Choices) {
        let Some(panel) = self.panel.upgrade() else { return };
        let enabled = enabled && choices.usage;
        let options = std::env::home_dir().filter(|_| enabled).map(|home| {
            let services = [(Service::Claude, choices.claude), (Service::ChatGpt, choices.chatgpt)];
            let services = services.into_iter().filter(|(_, on)| *on).map(|(service, _)| service);
            Options { services: services.collect(), home, folder: self.folder.clone() }
        });
        if !enabled && let Some(folder) = &self.folder {
            self.reader.take();
            report("forget the AI usage", usage::erase(folder));
        }
        if *self.options.borrow() != options {
            self.reader.take();
            self.options.replace(options);
            *self.latest.lock().unwrap_or_else(PoisonError::into_inner) = Report::default();
            self.follow(&panel);
        }
    }

    /// The page is in front of the user, or it is not.
    pub fn set_shown(self: &Rc<Self>, shown: bool) {
        if self.shown.replace(shown) != shown
            && let Some(panel) = self.panel.upgrade()
        {
            self.follow(&panel);
        }
    }

    fn follow(self: &Rc<Self>, panel: &Panel) {
        let options = self.options.borrow().clone();
        let options = options.filter(|options| usage::exists(&options.services, &options.home));
        panel.global::<Page>().set_enabled(options.is_some());
        let Some(options) = options.filter(|_| self.shown.get()) else {
            self.start.stop();
            self.reader.take();
            return;
        };
        let weak = Rc::downgrade(self);
        self.start.start(TimerMode::SingleShot, FIRST_LOOK, move || {
            if let Some(this) = weak.upgrade() {
                let reader = start(this.panel.clone(), this.latest.clone(), options.clone());
                this.reader.replace(report("count the AI usage", reader));
            }
        });
    }
}

fn start(
    panel: slint::Weak<Panel>,
    latest: Arc<Mutex<Report>>,
    options: Options,
) -> std::io::Result<Reader> {
    Reader::start(options, move |report| {
        *latest.lock().unwrap_or_else(PoisonError::into_inner) = report;
        let latest = latest.clone();
        // Fails only when the event loop has ended.
        let _ = panel.upgrade_in_event_loop(move |panel| {
            show(&panel, &latest.lock().unwrap_or_else(PoisonError::into_inner));
        });
    })
}

pub fn show(panel: &Panel, report: &Report) {
    let page = panel.global::<Page>();
    let period = usize::try_from(page.get_period()).ok();
    let Some(period) = period.and_then(|period| report.periods.get(period)) else { return };
    page.set_counting(report.counting);
    page.set_amount(money(period.dollars));
    page.set_tokens(period.tokens as f32);
    page.set_cached(period.cached as f32);
    let priced = |part: &&Part| part.dollars.is_some_and(|dollars| dollars > 0.0);
    // Claude is always on the left.
    let mut services: Vec<_> = period.services.iter().filter(priced).cloned().collect();
    services.sort_by_key(|part| part.service != Some(Service::Claude));
    page.set_services(parts(&services, period.dollars));
    let largest = |parts: &[Part]| parts.iter().filter_map(|part| part.dollars).fold(0.0, f64::max);
    page.set_models(parts(&period.models, largest(&period.models)));
    page.set_projects(parts(&period.projects, largest(&period.projects)));
    let highest = period.bars.iter().map(|bar| bar.dollars[0] + bar.dollars[1]);
    let highest = highest.fold(0.0, f64::max);
    let bars: Vec<_> = period.bars.iter().map(|part| bar(part, highest)).collect();
    page.set_bars(ModelRc::from(&*bars));

    let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default();
    let now = now.as_secs().try_into().unwrap_or(u32::MAX);
    let works: Vec<_> = report.works.iter().map(|part| work(part, now)).collect();
    page.set_works(ModelRc::from(&*works));

    let activity = &report.activity;
    let busiest = activity.days.iter().map(|day| day.dollars).fold(0.0, f64::max);
    let days = activity.days.iter().map(|day| UsageDay {
        month: day.month.into(),
        day: day.day.into(),
        amount: money(day.dollars),
        // The root keeps ordinary days visible next to one very busy day.
        level: if day.active { share(day.dollars, busiest).sqrt().max(0.05) } else { 0.0 },
        ahead: day.ahead,
    });
    page.set_days(ModelRc::from(&*days.collect::<Vec<_>>()));
    page.set_days_amount(money(activity.dollars));
    page.set_busiest_amount(money(busiest));
    page.set_active_days(activity.active_days.try_into().unwrap_or(i32::MAX));
    page.set_streak(activity.streak.try_into().unwrap_or(i32::MAX));
}

fn parts(parts: &[Part], whole: f64) -> ModelRc<UsagePart> {
    let parts: Vec<_> = parts
        .iter()
        .map(|part| UsagePart {
            kind: kind(part.service.unwrap_or(Service::Claude)),
            name: part.name.as_str().into(),
            amount: part.dollars.map_or_else(SharedString::default, money),
            share: share(part.dollars.unwrap_or(0.0), whole),
        })
        .collect();
    ModelRc::from(&*parts)
}

fn bar(bar: &Bar, highest: f64) -> UsageBar {
    let [claude, chat_gpt] = bar.dollars;
    let (hour, month, day) = match bar.start {
        Start::Hour(hour) => (hour.into(), 0, 0),
        Start::Day { month, day } => (-1, month.into(), day.into()),
    };
    UsageBar {
        claude: share(claude, highest),
        chat_gpt: share(chat_gpt, highest),
        hour,
        month,
        day,
        amount: money(claude + chat_gpt),
    }
}

fn work(work: &Work, now: u32) -> UsageWork {
    let since = if work.live { work.started } else { work.last };
    UsageWork {
        kind: kind(work.service),
        project: work.project.as_str().into(),
        model: work.model.as_str().into(),
        live: work.live,
        minutes: (now.saturating_sub(since) / 60).try_into().unwrap_or(i32::MAX),
        written: work.output as f32,
        amount: if work.dollars > 0.0 { money(work.dollars) } else { SharedString::default() },
    }
}

fn share(part: f64, whole: f64) -> f32 {
    if whole > 0.0 { (part / whole) as f32 } else { 0.0 }
}

/// `$0`, `<$0.01`, `$18.42` or `$1,395`.
fn money(dollars: f64) -> SharedString {
    if dollars <= 0.0 {
        return "$0".into();
    }
    if dollars < 0.01 {
        return "<$0.01".into();
    }
    if dollars < 999.995 {
        return slint::format!("${dollars:.2}");
    }
    let digits = format!("{dollars:.0}");
    let mut text = String::from("$");
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            text.push(',');
        }
        text.push(digit);
    }
    text.into()
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use slint::Model;

    use super::*;

    #[test]
    fn money_is_short() {
        let expected = [
            (0.0, "$0"),
            (0.004, "<$0.01"),
            (18.416, "$18.42"),
            (999.99, "$999.99"),
            (999.999, "$1,000"),
            (13_812.4, "$13,812"),
            (1_234_567.0, "$1,234,567"),
        ];
        for (dollars, text) in expected {
            assert_eq!(money(dollars), text);
        }
    }

    #[test]
    fn a_part_without_a_price_has_no_amount() {
        let part = |dollars| Part { dollars, tokens: 5, ..Part::default() };
        let rows = parts(&[part(Some(4.0)), part(Some(1.0)), part(None)], 4.0);
        let rows: Vec<_> = rows.iter().map(|row| (row.amount.to_string(), row.share)).collect();
        assert_eq!(rows, [("$4.00".into(), 1.0), ("$1.00".into(), 0.25), (String::new(), 0.0)]);
    }

    #[test]
    fn current_work_shows_its_length_and_finished_work_its_age() {
        let mut row = Work {
            service: Service::ChatGpt,
            project: "Garden".into(),
            model: "GPT-6 Luna".into(),
            live: true,
            started: 1000,
            last: 1540,
            output: 300,
            dollars: 0.0,
        };
        assert_eq!((work(&row, 1600).minutes, work(&row, 1600).amount.as_str()), (10, ""));
        row.live = false;
        assert_eq!(work(&row, 1600).minutes, 1);
    }
}
