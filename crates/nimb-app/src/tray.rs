//! The icon in the menu bar of macOS, in the notification area of Windows or in the bar of a Linux
//! desktop: a halo.

use nimb_core::look::{Colour, Look};
use slint::{Rgba8Pixel, SharedPixelBuffer};

/// Whether there is a place for it. GNOME has one only with an extension.
pub fn is_available() -> bool {
    nimb_shell::shows_icons()
}

/// Points of the icon, and pixels for each of them.
const SIZE: f32 = 18.0;
const SCALE: f32 = 2.0;
/// As strong as the icons of the system beside it, which are not fully opaque either.
const STRENGTH: f32 = 230.0;

/// How far the halo is tilted, as sine and cosine of 30 degrees.
const TILT: (f32, f32) = (0.5, 0.866);
/// Half of its width and of its height, outside and inside. The hole is higher than the middle,
/// so the front looks nearer than the back.
const OUTER: (f32, f32) = (8.4, 5.3);
const HOLE: (f32, f32) = (6.3, 3.4);
const HOLE_UP: f32 = 0.35;

/// A new version is a dot in the halo, at its upper right end. The halo ends before it on both
/// sides, so the two can be told apart at this size and without the colour.
const DOT: (f32, f32) = (15.3, 5.4);
const DOT_RADIUS: f32 = 2.3;
const DOT_ROOM: f32 = 3.9;

/// How far a point is from the edge of the halo, below zero inside.
fn halo(x: f32, y: f32) -> f32 {
    let (x, y) = (x - SIZE / 2.0, y - SIZE / 2.0);
    let (x, y) = (x * TILT.1 - y * TILT.0, x * TILT.0 + y * TILT.1);
    ellipse(x, y, OUTER).max(-ellipse(x, y + HOLE_UP, HOLE))
}

/// The distance from an ellipse around the origin. It is exact only at the edge, which is enough
/// for smooth edges.
fn ellipse(x: f32, y: f32, (width, height): (f32, f32)) -> f32 {
    let (x, y) = (x / width, y / height);
    let share = x.hypot(y);
    share * (share - 1.0) / (x / width).hypot(y / height).max(f32::EPSILON)
}

/// For a dark bar and for a light one. With `news` there is a dot of the accent in the halo.
pub fn icons(look: &Look, news: bool) -> [SharedPixelBuffer<Rgba8Pixel>; 2] {
    let (on_dark, on_light) = look.accents();
    [icon(true, news.then_some(on_dark)), icon(false, news.then_some(on_light))]
}

/// White for a dark bar, black for a light one. The colours are multiplied by their strength.
fn icon(white: bool, dot: Option<Colour>) -> SharedPixelBuffer<Rgba8Pixel> {
    let side = (SIZE * SCALE) as u32;
    let mut buffer = SharedPixelBuffer::<Rgba8Pixel>::new(side, side);
    let cover = |distance: f32| (0.5 - distance * SCALE).clamp(0.0, 1.0);
    for (index, pixel) in buffer.make_mut_slice().iter_mut().enumerate() {
        let index = index as u32;
        let (x, y) = (index % side, index / side);
        let (x, y) = ((x as f32 + 0.5) / SCALE, (y as f32 + 0.5) / SCALE);
        let from_dot = (x - DOT.0).hypot(y - DOT.1);
        let ring = match dot {
            Some(_) => halo(x, y).max(DOT_ROOM - from_dot),
            None => halo(x, y),
        };
        let strength = (cover(ring) * STRENGTH).round() as u8;
        let tone = if white { strength } else { 0 };
        *pixel = Rgba8Pixel::new(tone, tone, tone, strength);
        let covered = cover(from_dot - DOT_RADIUS);
        if let Some(Colour(colour)) = dot.filter(|_| covered > 0.0) {
            // Nothing else is there.
            let [red, green, blue] = colour.map(|part| (f32::from(part) * covered).round() as u8);
            *pixel = Rgba8Pixel::new(red, green, blue, (covered * 255.0).round() as u8);
        }
    }
    buffer
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_halo_is_whole_and_empty_inside() {
        let icon = icon(true, None);
        assert_eq!((icon.width(), icon.height()), (36, 36));
        if let Some(path) = std::env::var_os("NIMB_ICON") {
            let alpha: Vec<_> = icon.as_slice().iter().map(|pixel| pixel.a).collect();
            std::fs::write(path, [b"P5 36 36 255\n", &*alpha].concat()).expect("a picture");
        }
        let covered = |x: usize, y: usize| icon.as_slice()[y * 36 + x].a;
        let full = STRENGTH as u8;
        assert_eq!(covered(18, 18), 0, "its hole");
        assert_eq!(covered(22, 26), full, "the front");
        assert_eq!(covered(13, 9), full, "the back");
        // From the lower left to the upper right.
        assert!(covered(4, 25) == full && covered(31, 10) == full);
        assert!(covered(4, 10) == 0 && covered(31, 25) == 0);
        for edge in 0..36 {
            for (x, y) in [(edge, 0), (edge, 35), (0, edge), (35, edge)] {
                assert_eq!(covered(x, y), 0, "nothing is cut off: {x} {y}");
            }
        }
    }

    #[test]
    fn a_new_version_is_a_dot_in_the_halo() {
        let look = Look::default();
        let [plain, _] = icons(&look, false);
        let [dark, light] = icons(&look, true);
        if let Some(folder) = std::env::var_os("NIMB_ICONS") {
            for (name, icon) in [("plain", &plain), ("dark", &dark), ("light", &light)] {
                let path = std::path::Path::new(&folder).join(format!("{name}.rgba"));
                std::fs::write(path, icon.as_bytes()).expect("a picture");
            }
        }
        let at = |icon: &SharedPixelBuffer<Rgba8Pixel>, x: usize, y: usize| {
            let pixel = icon.as_slice()[y * 36 + x];
            [pixel.r, pixel.g, pixel.b, pixel.a]
        };
        let (on_dark, on_light) = look.accents();
        let whole = |Colour([red, green, blue])| [red, green, blue, 255];
        assert_eq!(at(&dark, 30, 10), whole(on_dark));
        assert_eq!(at(&light, 30, 10), whole(on_light));
        // Around the dot the halo is gone, on both sides of it.
        for (x, y) in [(24, 7), (29, 17)] {
            assert_eq!(at(&dark, x, y)[3], 0, "no gap at {x}, {y}");
            assert!(at(&plain, x, y)[3] > 200, "the halo was never at {x}, {y}");
        }
        // The rest of it is the same.
        for (x, y) in [(22, 26), (13, 9), (4, 25)] {
            assert_eq!(at(&dark, x, y), at(&plain, x, y));
        }
        for edge in 0..36 {
            for (x, y) in [(edge, 0), (edge, 35), (0, edge), (35, edge)] {
                assert!(at(&dark, x, y)[3] < 128, "cut off at {x}, {y}");
            }
        }
    }
}
