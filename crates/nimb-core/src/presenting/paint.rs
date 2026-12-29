//! Draws the marks into pixels, for systems where nobody else does.

use super::{Mark, Point, Shape};

/// Pixels of a display, from its upper left corner.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Area {
    pub left: usize,
    pub top: usize,
    pub right: usize,
    pub bottom: usize,
}

impl Area {
    pub fn is_empty(&self) -> bool {
        self.left >= self.right || self.top >= self.bottom
    }

    pub fn with(self, other: Self) -> Self {
        if self.is_empty() {
            return other;
        }
        if other.is_empty() {
            return self;
        }
        Self {
            left: self.left.min(other.left),
            top: self.top.min(other.top),
            right: self.right.max(other.right),
            bottom: self.bottom.max(other.bottom),
        }
    }
}

/// What a mark covers on a display of `size` pixels.
pub fn bounds(marks: &[Mark], scale: f64, size: (usize, usize)) -> Area {
    let around = |at: Point, reach: f64| {
        let clamp = |value: f64, most: usize| (value.max(0.0) as usize).min(most);
        let (x, y, reach) = (at.x * scale, at.y * scale, reach * scale + 1.0);
        Area {
            left: clamp((x - reach).floor(), size.0),
            top: clamp((y - reach).floor(), size.1),
            right: clamp((x + reach).ceil(), size.0),
            bottom: clamp((y + reach).ceil(), size.1),
        }
    };
    marks.iter().fold(Area::default(), |all, mark| {
        all.with(match &mark.shape {
            Shape::Disc { centre, radius } => around(*centre, *radius),
            Shape::Ring { centre, radius, width } => around(*centre, radius + width / 2.0),
            Shape::Trail(points) => points
                .iter()
                .fold(Area::default(), |all, (at, width)| all.with(around(*at, *width))),
            Shape::Around { .. } => Area { left: 0, top: 0, right: size.0, bottom: size.1 },
        })
    })
}

/// How much of the pixel around `at` is inside of an edge that is `outside` away from it.
fn covered(outside: f64) -> f64 {
    (0.5 - outside).clamp(0.0, 1.0)
}

/// From `at` to the nearest place in the trail, less its width there.
fn outside_of(trail: &[(Point, f64)], at: Point, scale: f64) -> f64 {
    let one = |pair: &[(Point, f64)]| {
        let ((from, first), (to, last)) = (pair[0], pair[1]);
        let (x, y) = (to.x - from.x, to.y - from.y);
        let length = x * x + y * y;
        let along = if length > 0.0 {
            (((at.x - from.x) * x + (at.y - from.y) * y) / length).clamp(0.0, 1.0)
        } else {
            1.0
        };
        let nearest = Point::new(from.x + x * along, from.y + y * along);
        (nearest.distance(at) - (first + (last - first) * along)) * scale
    };
    trail.windows(2).map(one).fold(f64::INFINITY, f64::min)
}

fn alpha_at(shape: &Shape, at: Point, scale: f64) -> f64 {
    match shape {
        Shape::Disc { centre, radius } => covered((centre.distance(at) - radius) * scale),
        Shape::Ring { centre, radius, width } => {
            covered(((centre.distance(at) - radius).abs() - width / 2.0) * scale)
        }
        Shape::Trail(points) => covered(outside_of(points, at, scale)),
        Shape::Around { centre, radius, edge } => {
            let share = ((centre.distance(at) - radius) / edge.max(0.01)).clamp(0.0, 1.0);
            share * share * (3.0 - 2.0 * share)
        }
    }
}

/// What is another one now. A spotlight fills the display, but only its hole moves.
pub fn changed(before: &[Mark], after: &[Mark], scale: f64, size: (usize, usize)) -> Area {
    let is_around = |mark: &&Mark| matches!(mark.shape, Shape::Around { .. });
    let dark = |marks: &[Mark]| marks.iter().find(is_around).map(|mark| (mark.alpha, mark.colour));
    let hole = |marks: &[Mark]| -> Vec<Mark> {
        let part = |mark: &Mark| match mark.shape {
            Shape::Around { centre, radius, edge } => {
                Mark { shape: Shape::Disc { centre, radius: radius + edge }, ..*mark }
            }
            _ => mark.clone(),
        };
        marks.iter().map(part).collect()
    };
    if dark(before) != dark(after) {
        return bounds(before, scale, size).with(bounds(after, scale, size));
    }
    bounds(&hole(before), scale, size).with(bounds(&hole(after), scale, size))
}

/// Four premultiplied bytes for each pixel: blue, green, red and alpha.
#[derive(Debug)]
pub struct Canvas<'a> {
    pub pixels: &'a mut [u8],
    /// Pixels in a row.
    pub width: usize,
    /// Where its first pixel is on the display.
    pub left: usize,
    pub top: usize,
}

/// Draws an area of the display. Whatever was there is gone.
pub fn paint(marks: &[Mark], scale: f64, area: Area, canvas: &mut Canvas<'_>) {
    if area.is_empty() || area.left < canvas.left || area.top < canvas.top {
        return;
    }
    let parts: Vec<_> = marks.iter().map(|mark| (mark, own_area(mark, scale, area))).collect();
    for row in area.top..area.bottom {
        let start = ((row - canvas.top) * canvas.width + area.left - canvas.left) * 4;
        let end = start + (area.right - area.left) * 4;
        let Some(line) = canvas.pixels.get_mut(start..end) else { return };
        line.fill(0);
        for (index, (mark, own)) in parts.iter().enumerate() {
            if !(own.top..own.bottom).contains(&row) {
                continue;
            }
            let colour = mark.colour.0.map(f64::from);
            let alpha = mark.alpha.clamp(0.0, 1.0);
            // Most of the dark is the same everywhere.
            let near = match &mark.shape {
                Shape::Around { centre, radius, edge } => {
                    let around = Shape::Disc { centre: *centre, radius: radius + edge };
                    let hole = own_area(&Mark { shape: around, ..**mark }, scale, *own);
                    let near = if (hole.top..hole.bottom).contains(&row) {
                        hole.left..hole.right.max(hole.left)
                    } else {
                        own.left..own.left
                    };
                    for far in [own.left..near.start, near.end..own.right] {
                        let far = &mut line[(far.start - area.left) * 4..(far.end - area.left) * 4];
                        if index == 0 {
                            let mut pixel = [0; 4];
                            blend(&mut pixel, colour, alpha);
                            far.as_chunks_mut::<4>().0.fill(pixel);
                        } else {
                            for pixel in far.as_chunks_mut::<4>().0 {
                                blend(pixel, colour, alpha);
                            }
                        }
                    }
                    near
                }
                _ => own.left..own.right,
            };
            for column in near {
                let at = Point::new((column as f64 + 0.5) / scale, (row as f64 + 0.5) / scale);
                let alpha = alpha_at(&mark.shape, at, scale) * alpha;
                if alpha > 0.0 {
                    let place = (column - area.left) * 4;
                    blend(&mut line[place..place + 4], colour, alpha);
                }
            }
        }
    }
}

fn blend(pixel: &mut [u8], [red, green, blue]: [f64; 3], alpha: f64) {
    for (below, above) in pixel.iter_mut().zip([blue, green, red, 255.0]) {
        *below = (f64::from(*below) * (1.0 - alpha) + above * alpha).round() as u8;
    }
}

fn own_area(mark: &Mark, scale: f64, within: Area) -> Area {
    let own = bounds(std::slice::from_ref(mark), scale, (within.right, within.bottom));
    Area { left: own.left.max(within.left), top: own.top.max(within.top), ..own }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::look::Colour;

    const SIDE: usize = 40;
    const ALL: Area = Area { left: 0, top: 0, right: SIDE, bottom: SIDE };

    fn canvas(pixels: &mut [u8]) -> Canvas<'_> {
        Canvas { pixels, width: SIDE, left: 0, top: 0 }
    }

    fn picture(shape: Shape, alpha: f64, scale: f64) -> Vec<u8> {
        let mut pixels = vec![9; SIDE * SIDE * 4];
        let mark = Mark { shape, colour: Colour([255, 128, 0]), alpha };
        paint(&[mark], scale, ALL, &mut canvas(&mut pixels));
        pixels
    }

    fn pixel(pixels: &[u8], x: usize, y: usize) -> [u8; 4] {
        let start = (y * SIDE + x) * 4;
        [pixels[start], pixels[start + 1], pixels[start + 2], pixels[start + 3]]
    }

    #[test]
    fn a_ring_is_empty_inside() {
        let centre = Point::new(10.0, 10.0);
        let ring = picture(Shape::Ring { centre, radius: 6.0, width: 2.0 }, 1.0, 2.0);
        assert_eq!(pixel(&ring, 20, 20), [0; 4]);
        assert_eq!(pixel(&ring, 0, 0), [0; 4]);
        assert_eq!(pixel(&ring, 32, 20), [0, 128, 255, 255], "blue comes first");
        let disc = picture(Shape::Disc { centre, radius: 6.0 }, 0.5, 2.0);
        assert_eq!(pixel(&disc, 20, 20), [0, 64, 128, 128], "premultiplied");
    }

    #[test]
    fn a_spotlight_leaves_its_middle() {
        let centre = Point::new(10.0, 10.0);
        let dark = picture(Shape::Around { centre, radius: 5.0, edge: 2.0 }, 0.7, 2.0);
        assert_eq!(pixel(&dark, 20, 20), [0; 4]);
        assert_eq!(pixel(&dark, 0, 0)[3], 179);
        assert_eq!(pixel(&dark, SIDE - 1, SIDE - 1)[3], 179);
    }

    #[test]
    fn a_trail_is_as_wide_as_it_says() {
        let trail = vec![(Point::new(2.0, 10.0), 0.0), (Point::new(18.0, 10.0), 4.0)];
        let drawn = picture(Shape::Trail(trail.clone()), 1.0, 2.0);
        assert_eq!(pixel(&drawn, 34, 20)[3], 255);
        assert_eq!(pixel(&drawn, 34, 14)[3], 255);
        assert_eq!(pixel(&drawn, 8, 14)[3], 0, "thin at its beginning");
        let marks = [Mark { shape: Shape::Trail(trail), colour: Colour([0; 3]), alpha: 1.0 }];
        let area = bounds(&marks, 2.0, (SIDE, SIDE));
        for (index, pixel) in drawn.chunks(4).enumerate().filter(|(_, pixel)| pixel[3] > 0) {
            let (x, y) = (index % SIDE, index / SIDE);
            assert!((area.left..area.right).contains(&x), "{area:?} {x} {pixel:?}");
            assert!((area.top..area.bottom).contains(&y), "{area:?} {y} {pixel:?}");
        }
    }

    #[test]
    fn only_the_area_is_touched() {
        let mut pixels = vec![9; SIDE * SIDE * 4];
        let area = Area { left: 10, top: 12, right: 20, bottom: 15 };
        paint(&[], 1.0, area, &mut canvas(&mut pixels));
        assert_eq!(pixel(&pixels, 10, 12), [0; 4]);
        assert_eq!(pixel(&pixels, 19, 14), [0; 4]);
        for (x, y) in [(9, 12), (20, 12), (10, 11), (10, 15)] {
            assert_eq!(pixel(&pixels, x, y), [9; 4]);
        }
        assert!(bounds(&[], 1.0, (SIDE, SIDE)).is_empty());
        let one = Area { left: 1, top: 1, right: 2, bottom: 2 };
        assert_eq!(Area::default().with(one), one);
        assert_eq!(one.with(area), Area { left: 1, top: 1, right: 20, bottom: 15 });
    }

    #[test]
    fn a_moved_spotlight_changes_two_places() {
        let spot = |x: f64, alpha: f64| Mark {
            shape: Shape::Around { centre: Point::new(x, 20.0), radius: 4.0, edge: 2.0 },
            colour: Colour([0; 3]),
            alpha,
        };
        let size = (SIDE, SIDE);
        let area = changed(&[spot(10.0, 0.7)], &[spot(14.0, 0.7)], 1.0, size);
        assert_eq!(area, Area { left: 3, top: 13, right: 21, bottom: 27 });
        assert_eq!(changed(&[spot(10.0, 0.6)], &[spot(14.0, 0.7)], 1.0, size), ALL);
        assert_eq!(changed(&[], &[spot(14.0, 0.7)], 1.0, size), ALL);
        // Only that part is drawn, and the picture is the same as a new one.
        let mut moved = vec![0; SIDE * SIDE * 4];
        paint(&[spot(10.0, 0.7)], 1.0, ALL, &mut canvas(&mut moved));
        paint(&[spot(14.0, 0.7)], 1.0, area, &mut canvas(&mut moved));
        let mut new = vec![0; SIDE * SIDE * 4];
        paint(&[spot(14.0, 0.7)], 1.0, ALL, &mut canvas(&mut new));
        assert_eq!(moved, new);
    }

    #[test]
    fn a_small_picture_knows_where_it_is() {
        let disc = Shape::Disc { centre: Point::new(20.0, 20.0), radius: 4.0 };
        let mark = [Mark { shape: disc.clone(), colour: Colour([255, 128, 0]), alpha: 1.0 }];
        let area = bounds(&mark, 1.0, (SIDE, SIDE));
        let width = area.right - area.left;
        let mut pixels = vec![0; width * (area.bottom - area.top) * 4];
        let mut small = Canvas { pixels: &mut pixels, width, left: area.left, top: area.top };
        paint(&mark, 1.0, area, &mut small);
        let whole = picture(disc, 1.0, 1.0);
        let middle = ((20 - area.top) * width + 20 - area.left) * 4;
        assert_eq!(pixels[middle..middle + 4], pixel(&whole, 20, 20));
    }
}
