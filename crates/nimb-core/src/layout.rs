//! Panel placement for every shell style.
//!
//! All values are logical pixels, relative to the top-left corner of a display.

use std::str::FromStr;

use serde::{Deserialize, Serialize};

const SIDE_MARGIN: f64 = 16.0;
const MAX_HEIGHT_RATIO: f64 = 0.7;
const COMPACT_WIDTH: f64 = 400.0;
const WIDE_MAX_WIDTH: f64 = 1600.0;
/// Room above the open panel, so that its upper corners are seen as well as the lower ones.
const ROOM_ABOVE: f64 = 6.0;
/// How far the island grows under the pointer, on each side and downwards.
const GROWS_ASIDE: f64 = 7.0;
const GROWS_DOWN: f64 = 5.0;

/// Room for a small mark on each side of the camera.
const WING: f64 = 30.0;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ShellStyle {
    #[default]
    Island,
    Hidden,
    Wide,
}

impl ShellStyle {
    pub const ALL: [Self; 3] = [Self::Island, Self::Hidden, Self::Wide];
}

impl FromStr for ShellStyle {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "island" => Ok(Self::Island),
            "hidden" => Ok(Self::Hidden),
            "wide" => Ok(Self::Wide),
            other => Err(format!("unknown style `{other}`, expected island, hidden or wide")),
        }
    }
}

/// Camera housing at the top centre of some laptop displays.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Cutout {
    pub width: f64,
    pub height: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Display {
    pub width: f64,
    pub height: f64,
    pub cutout: Option<Cutout>,
    /// Height of the menu bar or the camera housing, whichever is taller.
    pub top_inset: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placement {
    pub closed: Rect,
    /// The island while the pointer is over it. The other styles do not grow.
    pub grown: Rect,
    pub open: Rect,
    /// Width of the panel at the moment it starts to open. It widens from there.
    pub mouth: f64,
    pub columns: u8,
    /// The open panel is too narrow for a full row of readings and controls.
    pub compact: bool,
}

impl Placement {
    /// The island reaches beyond the camera on both sides, because nobody sees what is under it.
    /// It covers a little of the menu bar there, so this is only for the time a mark is shown.
    pub fn with_wings(mut self) -> Self {
        for rect in [&mut self.closed, &mut self.grown] {
            rect.x -= WING;
            rect.width += 2.0 * WING;
        }
        self.mouth = self.grown.width.min(self.open.width);
        self
    }
}

/// Computes where the panel rests and where it opens.
///
/// The open panel floats below the menu bar and the resting capsule, so it never covers
/// either of them. `content_height` is what the page would like to have. The result is
/// capped, and the page scrolls when it does not fit.
pub fn place(style: ShellStyle, display: Display, content_height: f64) -> Placement {
    let available = (display.width - 2.0 * SIDE_MARGIN).max(0.0);
    let (island_width, island_columns) = match display.width {
        w if w < 1100.0 => (560.0, 1),
        w if w < 1800.0 => (640.0, 2),
        _ => (720.0, 2),
    };
    let (open_width, columns) = match style {
        ShellStyle::Island | ShellStyle::Hidden => (available.min(island_width), island_columns),
        ShellStyle::Wide => {
            let width = available.min(WIDE_MAX_WIDTH);
            (width, if width < 900.0 { island_columns } else { 3 })
        }
    };

    let (closed_width, closed_height) = match (style, display.cutout) {
        // The camera housing is dead space, so using exactly its area covers no menus.
        (_, Some(cutout)) => (cutout.width, cutout.height),
        (ShellStyle::Island, None) => {
            (200.0, if display.top_inset > 0.0 { display.top_inset } else { 28.0 })
        }
        // Kept narrow and thin so it does not get in the way of window controls.
        (ShellStyle::Hidden | ShellStyle::Wide, None) => (240.0, 3.0),
    };

    let top = match style {
        ShellStyle::Island => display.top_inset.max(closed_height),
        ShellStyle::Hidden | ShellStyle::Wide => display.top_inset,
    } + ROOM_ABOVE;
    let free_height = (display.height - top).max(0.0);
    let open_height = content_height.clamp(0.0, free_height * MAX_HEIGHT_RATIO);

    let closed = centred(display.width, 0.0, closed_width.min(available), closed_height);
    let island = style == ShellStyle::Island;
    let grown = if island {
        let width = (closed.width + 2.0 * GROWS_ASIDE).min(available);
        centred(display.width, 0.0, width, closed.height + GROWS_DOWN)
    } else {
        closed
    };

    Placement {
        closed,
        grown,
        mouth: if island { grown.width.min(open_width) } else { open_width },
        open: centred(display.width, top, open_width, open_height),
        columns,
        compact: open_width < COMPACT_WIDTH,
    }
}

fn centred(display_width: f64, y: f64, width: f64, height: f64) -> Rect {
    Rect { x: (display_width - width) / 2.0, y, width, height }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    const CUTOUT: Cutout = Cutout { width: 180.0, height: 32.0 };

    fn display(width: f64, height: f64) -> Display {
        Display { width, height, cutout: None, top_inset: 0.0 }
    }

    /// Sizes from the layout matrix in docs/ui-ux-flow.md, at several scales,
    /// with no menu bar, a menu bar, and a camera cutout.
    fn displays() -> Vec<Display> {
        let sizes = [
            (1024.0, 768.0),
            (1280.0, 720.0),
            (1470.0, 956.0),
            (1920.0, 1080.0),
            (2560.0, 1440.0),
            (3440.0, 1440.0),
            (1080.0, 1920.0),
        ];
        let mut all = Vec::new();
        for (width, height) in sizes {
            for scale in [1.0, 1.25, 1.5, 2.0, 3.0] {
                let plain = display(width / scale, height / scale);
                all.push(plain);
                all.push(Display { top_inset: 24.0, ..plain });
                all.push(Display { top_inset: 33.0, cutout: Some(CUTOUT), ..plain });
            }
        }
        all
    }

    fn placements() -> impl Iterator<Item = (ShellStyle, Display, Placement)> {
        displays().into_iter().flat_map(|display| {
            ShellStyle::ALL.into_iter().flat_map(move |style| {
                [0.0, 320.0, 5000.0].map(|content| (style, display, place(style, display, content)))
            })
        })
    }

    #[test]
    fn panel_stays_on_screen_and_centred() {
        for (style, display, p) in placements() {
            for r in [p.closed, p.grown, p.open] {
                assert!(r.x >= 0.0 && r.y >= 0.0, "{style:?} {display:?} {r:?}");
                assert!(r.x + r.width <= display.width, "{style:?} {display:?} {r:?}");
                assert!(r.y + r.height <= display.height, "{style:?} {display:?} {r:?}");
                assert!((r.x + r.width / 2.0 - display.width / 2.0).abs() < 0.001);
            }
        }
    }

    #[test]
    fn open_panel_covers_neither_menu_bar_nor_capsule() {
        for (style, display, p) in placements() {
            assert!(p.open.y > display.top_inset, "{style:?} {display:?}");
            // Not even while it is grown.
            assert!(p.open.y > p.grown.height, "{style:?} {display:?}");
        }
    }

    #[test]
    fn cutout_displays_cover_no_menus_at_rest() {
        for (_, display, p) in placements() {
            if let Some(cutout) = display.cutout {
                assert_eq!((p.closed.width, p.closed.height), (cutout.width, cutout.height));
            }
        }
    }

    #[test]
    fn only_the_island_grows_and_the_panel_starts_as_wide() {
        for (style, display, p) in placements() {
            if style == ShellStyle::Island {
                assert!(p.grown.height > p.closed.height, "{display:?}");
                assert!(p.grown.width >= p.closed.width, "{display:?}");
                assert!(p.mouth <= p.open.width && p.mouth <= p.grown.width, "{display:?}");
            } else {
                assert_eq!((p.grown, p.mouth), (p.closed, p.open.width), "{style:?} {display:?}");
            }
        }
    }

    #[test]
    fn wings_make_equal_room_beside_the_camera() {
        for (style, display, p) in placements() {
            let Some(cutout) = display.cutout.filter(|_| style == ShellStyle::Island) else {
                continue;
            };
            let winged = p.with_wings();
            let camera = (display.width - cutout.width) / 2.0;
            for r in [winged.closed, winged.grown] {
                assert!(r.x >= 0.0 && r.x + WING <= camera, "{display:?} {r:?}");
                assert!((r.x + r.width / 2.0 - display.width / 2.0).abs() < 0.001, "{r:?}");
            }
            assert_eq!(winged.closed.height, p.closed.height);
            assert!(winged.mouth <= winged.open.width, "{display:?}");
        }
    }

    #[test]
    fn tall_content_is_capped() {
        let height = place(ShellStyle::Hidden, display(1280.0, 720.0), 5000.0).open.height;
        assert!((height - (720.0 - ROOM_ABOVE) * MAX_HEIGHT_RATIO).abs() < 0.001);
    }

    #[test]
    fn wide_sheet_has_a_limit() {
        let open = place(ShellStyle::Wide, display(3440.0, 1440.0), 300.0).open;
        assert_eq!(open.width, WIDE_MAX_WIDTH);
    }
}
