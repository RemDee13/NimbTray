//! The icon in the menu bar of macOS or in the notification area of Windows: the island with a halo.

use slint::{Image, Rgba8Pixel, SharedPixelBuffer};

/// Linux has one as well, but it needs a library of its own.
pub const AVAILABLE: bool = cfg!(any(target_os = "macos", windows));

/// Points of the icon, and pixels for each of them.
const SIZE: f32 = 18.0;
const SCALE: f32 = 2.0;
/// As strong as the icons of the system beside it, which are not fully opaque either.
const STRENGTH: f32 = 230.0;

/// The middle of the island, half of its width and of its height. Its ends are round.
const ISLAND: (f32, f32) = (9.0, 12.6);
const ISLAND_SIZE: (f32, f32) = (7.3, 2.45);
/// The middle of the halo and how far it is tilted, as sine and cosine of 12 degrees.
const HALO: (f32, f32) = (9.0, 5.0);
const TILT: (f32, f32) = (0.207_9, 0.978_1);
/// Half of its width and of its height, outside and inside. The hole is higher than the middle,
/// so the front looks nearer than the back.
const OUTER: (f32, f32) = (6.3, 2.75);
const HOLE: (f32, f32) = (4.7, 1.3);
const HOLE_UP: f32 = 0.25;

/// How far a point is from the edge of the island, below zero inside.
fn island(x: f32, y: f32) -> f32 {
    let (width, height) = ISLAND_SIZE;
    let beyond = ((x - ISLAND.0).abs() - (width - height)).max(0.0);
    beyond.hypot(y - ISLAND.1) - height
}

fn halo(x: f32, y: f32) -> f32 {
    let (x, y) = (x - HALO.0, y - HALO.1);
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

/// White for a dark bar, black for a light one.
pub fn icon(white: bool) -> Image {
    let side = (SIZE * SCALE) as u32;
    let mut buffer = SharedPixelBuffer::<Rgba8Pixel>::new(side, side);
    let tone = if white { 255 } else { 0 };
    for (index, pixel) in buffer.make_mut_slice().iter_mut().enumerate() {
        let index = index as u32;
        let (x, y) = (index % side, index / side);
        let (x, y) = ((x as f32 + 0.5) / SCALE, (y as f32 + 0.5) / SCALE);
        let distance = island(x, y).min(halo(x, y));
        let cover = (0.5 - distance * SCALE).clamp(0.0, 1.0);
        *pixel = Rgba8Pixel::new(tone, tone, tone, (cover * STRENGTH).round() as u8);
    }
    Image::from_rgba8(buffer)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_halo_floats_above_the_island() {
        let icon = icon(true).to_rgba8().expect("the icon is made of pixels");
        assert_eq!((icon.width(), icon.height()), (36, 36));
        if let Some(path) = std::env::var_os("NIMB_ICON") {
            let alpha: Vec<_> = icon.as_slice().iter().map(|pixel| pixel.a).collect();
            std::fs::write(path, [b"P5 36 36 255\n", &*alpha].concat()).expect("a picture");
        }
        let covered = |x: usize, y: usize| icon.as_slice()[y * 36 + x].a;
        let full = STRENGTH as u8;
        assert_eq!(covered(18, 25), full, "the island");
        assert_eq!(covered(18, 14), full, "the front of the halo");
        assert_eq!(covered(18, 9), 0, "its hole");
        assert_eq!(covered(18, 18), 0, "the space between them");
        for edge in 0..36 {
            for (x, y) in [(edge, 0), (edge, 35), (0, edge), (35, edge)] {
                assert_eq!(covered(x, y), 0, "nothing is cut off: {x} {y}");
            }
        }
    }
}
