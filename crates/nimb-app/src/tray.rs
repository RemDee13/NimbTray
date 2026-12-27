//! The icon in the menu bar of macOS or in the notification area of Windows: a halo.

use slint::{Rgba8Pixel, SharedPixelBuffer};

/// Linux has one as well, but it needs a library of its own.
pub const AVAILABLE: bool = cfg!(any(target_os = "macos", windows));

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

/// White for a dark bar, black for a light one. The colours are multiplied by their strength.
pub fn icon(white: bool) -> SharedPixelBuffer<Rgba8Pixel> {
    let side = (SIZE * SCALE) as u32;
    let mut buffer = SharedPixelBuffer::<Rgba8Pixel>::new(side, side);
    for (index, pixel) in buffer.make_mut_slice().iter_mut().enumerate() {
        let index = index as u32;
        let (x, y) = (index % side, index / side);
        let (x, y) = ((x as f32 + 0.5) / SCALE, (y as f32 + 0.5) / SCALE);
        let distance = halo(x, y);
        let cover = (0.5 - distance * SCALE).clamp(0.0, 1.0);
        let strength = (cover * STRENGTH).round() as u8;
        let tone = if white { strength } else { 0 };
        *pixel = Rgba8Pixel::new(tone, tone, tone, strength);
    }
    buffer
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_halo_is_whole_and_empty_inside() {
        let icon = icon(true);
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
}
