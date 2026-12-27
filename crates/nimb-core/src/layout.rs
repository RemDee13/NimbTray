//! Panel placement for every shell style.
//!
//! All values are logical pixels, relative to the top-left corner of a display.

use std::str::FromStr;

use serde::{Deserialize, Serialize};

use crate::settings::Spot;

const SIDE_MARGIN: f64 = 16.0;
const MAX_HEIGHT_RATIO: f64 = 0.7;
const COMPACT_WIDTH: f64 = 400.0;
const WIDE_MAX_WIDTH: f64 = 1600.0;
/// Room above the open panel, so that its upper corners are seen as well as the lower ones.
const ROOM_ABOVE: f64 = 6.0;
/// What is left of an island that hides: a line at the edge that still feels the pointer.
const HIDDEN_HEIGHT: f64 = 3.0;
/// How far the island grows under the pointer, on each side and downwards.
const GROWS_ASIDE: f64 = 7.0;
const GROWS_DOWN: f64 = 5.0;
/// Enough for the name of a service, a scale, the percentage and the time until the reset.
const DETAILS_WIDTH: f64 = 380.0;
/// The same with notifications, which are longer than names and numbers.
const LIST_WIDTH: f64 = 420.0;
/// A dragged island jumps to the middle and to the upper edge from this far.
const MAGNET: f64 = 14.0;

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
    /// The island with details below. Its height is the height of the closed one until
    /// [`Placement::with_details`] adds them.
    pub detailed: Rect,
    /// In real pixels, whatever the size of the interface in it.
    pub open: Rect,
    /// Width of the panel at the moment it starts to open. It widens from there.
    pub mouth: f64,
    pub columns: u8,
    /// The open panel is too narrow for a full row of readings and controls.
    pub compact: bool,
}

impl Placement {
    /// Makes the island at least `width` wide, so that there is room beside the camera, because
    /// nobody sees what is under it. It covers a little of the menu bar there.
    pub fn with_room(mut self, width: f64, display: Display) -> Self {
        let available = (display.width - 2.0 * SIDE_MARGIN).max(0.0);
        let added = (width.min(available) - self.closed.width).max(0.0);
        for rect in [&mut self.closed, &mut self.grown] {
            let width = (rect.width + added).min(available).max(rect.width);
            *rect = centred(display.width, rect.y, width, rect.height);
        }
        let details = self.detailed.width.max(self.grown.width);
        self.detailed = centred(display.width, 0.0, details, self.detailed.height);
        self.mouth = self.grown.width.min(self.open.width);
        self
    }

    /// Makes the details wide enough for a list of notifications.
    pub fn with_list(mut self, display: Display) -> Self {
        let available = (display.width - 2.0 * SIDE_MARGIN).max(0.0);
        let width = LIST_WIDTH.min(available).max(self.detailed.width);
        self.detailed = centred(display.width, 0.0, width, self.detailed.height);
        self
    }

    /// Lets the island reach down by `height`.
    pub fn with_details(mut self, height: f64) -> Self {
        self.detailed.height += height;
        self
    }

    /// The island goes out of sight, and only its edge stays. Comes after [`Placement::at`]. With a
    /// camera there is nothing to hide, because the island is not larger than it then.
    pub fn hidden(mut self, display: Display) -> Self {
        if display.cutout.is_none() {
            self.closed.height = HIDDEN_HEIGHT;
        }
        self
    }

    /// Moves the island and its panel to the place that the user has chosen. A camera holds the
    /// island where it is. Comes last, because it needs the final sizes.
    pub fn at(mut self, spot: Spot, display: Display) -> Self {
        let edge = SIDE_MARGIN + self.closed.width / 2.0;
        let part = |part: u16| f64::from(part) / f64::from(Spot::WHOLE);
        let (middle, top) = match spot {
            _ if display.cutout.is_some() => return self,
            Spot::Centre => return self,
            Spot::Left => (edge, 0.0),
            Spot::Right => (display.width - edge, 0.0),
            Spot::Free { x, y } => {
                (part(x) * display.width, part(y) * (display.height - self.closed.height))
            }
        };
        for rect in [&mut self.closed, &mut self.grown, &mut self.detailed] {
            *rect = inside(Rect { x: middle - rect.width / 2.0, y: top, ..*rect }, display, 0.0);
        }
        self.open.x = middle - self.open.width / 2.0;
        self.open = inside(self.open, display, SIDE_MARGIN);
        if self.closed.y > 0.0 {
            let below = self.grown.y + self.grown.height + ROOM_ABOVE;
            let above = self.closed.y - ROOM_ABOVE;
            let room = display.height - SIDE_MARGIN - below;
            // Below unless only the other side has room for it.
            if self.open.height <= room || room >= above {
                self.open.height = self.open.height.min(room.max(0.0));
                self.open.y = below;
            } else {
                self.open.height = self.open.height.min(above);
                self.open.y = above - self.open.height;
            }
        }
        self
    }
}

/// Where an island is shown while it is dragged, and the place it gets when it is let go.
pub fn drag(island: Rect, display: Display) -> (Rect, Spot) {
    let mut island = inside(island, display, 0.0);
    let centre = (display.width - island.width) / 2.0;
    if (island.x - centre).abs() < MAGNET {
        island.x = centre;
    }
    if island.y < MAGNET {
        island.y = 0.0;
    }
    if island.x == centre && island.y == 0.0 {
        return (island, Spot::Centre);
    }
    let part = |length: f64, whole: f64| {
        (length / whole.max(1.0) * f64::from(Spot::WHOLE))
            .round()
            .clamp(0.0, f64::from(Spot::WHOLE)) as u16
    };
    let x = part(island.x + island.width / 2.0, display.width);
    (island, Spot::Free { x, y: part(island.y, display.height - island.height) })
}

fn inside(rect: Rect, display: Display, margin: f64) -> Rect {
    Rect {
        x: rect.x.min(display.width - margin - rect.width).max(margin.min(display.width)),
        y: rect.y.min(display.height - rect.height).max(0.0),
        ..rect
    }
}

/// Computes where the panel rests and where it opens.
///
/// The open panel floats below the menu bar and the resting capsule, so it never covers
/// either of them. `content_height` is what the page would like to have. The result is
/// capped, and the page scrolls when it does not fit.
pub fn place(style: ShellStyle, display: Display, content_height: f64) -> Placement {
    place_zoomed(style, display, content_height, 1.0)
}

/// The same for a panel whose interface is drawn `zoom` times as large. `content_height` is in the
/// units of that interface. The island keeps its size, because the camera does as well.
pub fn place_zoomed(
    style: ShellStyle,
    display: Display,
    content_height: f64,
    zoom: f64,
) -> Placement {
    let available = (display.width - 2.0 * SIDE_MARGIN).max(0.0);
    let (island_width, island_columns) = match display.width {
        w if w < 1100.0 => (560.0, 1),
        w if w < 1800.0 => (640.0, 2),
        _ => (720.0, 2),
    };
    let (open_width, columns) = match style {
        ShellStyle::Island | ShellStyle::Hidden => {
            (available.min(island_width * zoom), island_columns)
        }
        ShellStyle::Wide => {
            let width = available.min(WIDE_MAX_WIDTH);
            (width, if width / zoom < 900.0 { island_columns } else { 3 })
        }
    };
    // What was measured for a small display may not fit into a larger interface either.
    let columns = if open_width / zoom < 600.0 { columns.min(1) } else { columns };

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
    let open_height = (content_height * zoom).clamp(0.0, free_height * MAX_HEIGHT_RATIO);

    let closed = centred(display.width, 0.0, closed_width.min(available), closed_height);
    let island = style == ShellStyle::Island;
    let grown = if island {
        let width = (closed.width + 2.0 * GROWS_ASIDE).min(available);
        centred(display.width, 0.0, width, closed.height + GROWS_DOWN)
    } else {
        closed
    };

    let details = if island { grown.width.max(DETAILS_WIDTH.min(available)) } else { closed.width };
    Placement {
        closed,
        grown,
        detailed: centred(display.width, 0.0, details, closed.height),
        mouth: if island { grown.width.min(open_width) } else { open_width },
        open: centred(display.width, top, open_width, open_height),
        columns,
        compact: open_width / zoom < COMPACT_WIDTH,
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
            for r in [p.closed, p.grown, p.detailed, p.open] {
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
    fn room_is_equal_on_both_sides_of_the_camera() {
        for (style, display, p) in placements() {
            if style != ShellStyle::Island {
                continue;
            }
            let wide = p.with_room(p.closed.width + 140.0, display);
            for r in [wide.closed, wide.grown, wide.detailed] {
                assert!(r.x >= 0.0 && r.x + r.width <= display.width, "{display:?} {r:?}");
                assert!((r.x + r.width / 2.0 - display.width / 2.0).abs() < 0.001, "{r:?}");
            }
            // A third of a small screen cannot give that much.
            let added = wide.closed.width - p.closed.width;
            assert!((added - 140.0).abs() < 0.001 || display.width < 420.0, "{display:?} {added}");
            assert!(wide.closed.width <= wide.grown.width);
            assert!(wide.grown.width <= wide.detailed.width);
            assert_eq!(wide.closed.height, p.closed.height);
            assert!(wide.mouth <= wide.open.width, "{display:?}");
            assert_eq!(p.with_room(10.0, display), p, "there was enough room already");
        }
    }

    #[test]
    fn details_hang_below_the_island() {
        let p = place(ShellStyle::Island, displays()[2], 0.0);
        let detailed = p.with_details(60.0).detailed;
        assert_eq!((detailed.y, detailed.height), (0.0, p.closed.height + 60.0));
        assert!(detailed.width >= p.grown.width);
        let list = p.with_list(displays()[2]).with_details(60.0).detailed;
        assert!(list.width > detailed.width && list.height == detailed.height);
        assert!((list.x + list.width / 2.0 - displays()[2].width / 2.0).abs() < 0.001);
    }

    #[test]
    fn a_moved_island_stays_on_screen_with_its_panel() {
        let whole = Spot::WHOLE;
        let places = [0, 1_700, whole / 2, 8_800, whole];
        let free = places.iter().flat_map(|x| places.map(|y| Spot::Free { x: *x, y }));
        let spots: Vec<_> = free.chain([Spot::Left, Spot::Right]).collect();
        for display in displays() {
            for content in [0.0, 320.0, 5000.0] {
                let p = place(ShellStyle::Island, display, content)
                    .with_room(300.0, display)
                    .with_details(120.0);
                assert_eq!(p.at(Spot::Centre, display), p);
                for spot in &spots {
                    let moved = p.at(*spot, display);
                    if display.cutout.is_some() {
                        assert_eq!(moved, p, "the camera holds it");
                        continue;
                    }
                    for r in [moved.closed, moved.grown, moved.detailed, moved.open] {
                        let fits = r.x >= 0.0
                            && r.y >= 0.0
                            && r.x + r.width <= display.width + 0.001
                            && r.y + r.height <= display.height + 0.001;
                        assert!(fits, "{spot:?} {display:?} {r:?}");
                    }
                    let (island, open) = (moved.grown, moved.open);
                    let apart = open.y >= island.y + island.height
                        || open.y + open.height <= moved.closed.y;
                    assert!(apart || open.height == 0.0, "{spot:?} {display:?} {open:?}");
                }
            }
        }
    }

    #[test]
    fn a_dragged_island_stays_where_it_was_left() {
        let display = Display { top_inset: 24.0, ..display(1920.0, 1080.0) };
        let p = place(ShellStyle::Island, display, 0.0);
        let at = |x, y| drag(Rect { x, y, ..p.closed }, display);
        assert_eq!(at(866.0, 9.0), (p.closed, Spot::Centre), "both edges attract it");
        let (shown, spot) = at(1300.0, 400.0);
        let kept = p.at(spot, display).closed;
        assert!((kept.x - shown.x).abs() < 0.2 && (kept.y - shown.y).abs() < 0.2, "{kept:?}");
        let (shown, _) = at(5000.0, -80.0);
        assert_eq!((shown.x, shown.y), (display.width - p.closed.width, 0.0));
    }

    #[test]
    fn a_larger_panel_stays_on_screen_and_clear_of_the_island() {
        for display in displays() {
            for style in ShellStyle::ALL {
                for zoom in [0.7, 0.9, 1.15, 1.5] {
                    let p = place_zoomed(style, display, 320.0, zoom);
                    let usual = place(style, display, 320.0);
                    assert_eq!((p.closed, p.grown), (usual.closed, usual.grown));
                    assert!(p.open.x >= 0.0 && p.open.x + p.open.width <= display.width);
                    assert!(p.open.y > p.grown.height && p.open.y > display.top_inset);
                    assert!(p.open.y + p.open.height <= display.height, "{display:?} {p:?}");
                    assert!(p.mouth <= p.open.width, "{display:?} {p:?}");
                    if p.columns > 1 {
                        assert!(p.open.width / zoom >= 600.0, "{style:?} {display:?} {zoom}");
                    }
                }
            }
        }
        let display = display(1470.0, 956.0);
        let open = place_zoomed(ShellStyle::Island, display, 300.0, 1.15).open;
        assert_eq!((open.width.round(), open.height.round()), (736.0, 345.0));
    }

    #[test]
    fn a_hidden_island_leaves_an_edge_that_can_be_found() {
        for display in displays() {
            for spot in [Spot::Centre, Spot::Left, Spot::Free { x: 4_000, y: 3_000 }] {
                let p = place(ShellStyle::Island, display, 320.0).at(spot, display);
                let hidden = p.hidden(display);
                if display.cutout.is_some() {
                    assert_eq!(hidden, p);
                    continue;
                }
                assert_eq!(hidden.closed, Rect { height: 3.0, ..p.closed });
                assert_eq!((hidden.grown, hidden.open), (p.grown, p.open));
            }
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
