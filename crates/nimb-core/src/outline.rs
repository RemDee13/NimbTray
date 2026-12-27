//! Reads the outlines of our signs for a system that draws them itself.
//!
//! They are written as in SVG, with the commands M, L, H, V, A and Z and absolute coordinates.
//! Everything else in such a text is a mistake of ours, and the sign stays away.

use std::f64::consts::{FRAC_PI_2, PI, TAU};

type Point = (f64, f64);

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Step {
    Move(Point),
    Line(Point),
    /// Two points that pull at the line, and its end.
    Curve(Point, Point, Point),
    Close,
}

/// `None` if a part of the text cannot be read.
pub fn steps(outline: &str) -> Option<Vec<Step>> {
    let mut steps = Vec::new();
    let mut at = (0.0, 0.0);
    let mut start = at;
    let mut rest = outline.trim_start();
    while let Some(command) = rest.chars().next() {
        let after = &rest[command.len_utf8()..];
        let end = after.find(|c: char| c.is_ascii_alphabetic()).unwrap_or(after.len());
        let numbers = after[..end].split([' ', ',']).filter(|number| !number.is_empty());
        let numbers = numbers.map(|number| number.parse().ok());
        let numbers: Vec<f64> = numbers.collect::<Option<_>>()?;
        rest = &after[end..];
        match (command, &*numbers) {
            ('M', &[x, y]) => {
                (at, start) = ((x, y), (x, y));
                steps.push(Step::Move(at));
            }
            ('Z', []) => {
                at = start;
                steps.push(Step::Close);
            }
            ('A', &[width, height, turn, large, clockwise, x, y])
                if width == height && turn == 0.0 =>
            {
                arc(&mut steps, at, (x, y), width, large != 0.0, clockwise != 0.0);
                at = (x, y);
            }
            _ => {
                at = match (command, &*numbers) {
                    ('L', &[x, y]) => (x, y),
                    ('H', &[x]) => (x, at.1),
                    ('V', &[y]) => (at.0, y),
                    _ => return None,
                };
                steps.push(Step::Line(at));
            }
        }
    }
    Some(steps)
}

/// A part of a circle, in pieces of at most a quarter.
fn arc(steps: &mut Vec<Step>, from: Point, to: Point, radius: f64, large: bool, clockwise: bool) {
    let half = ((to.0 - from.0) / 2.0, (to.1 - from.1) / 2.0);
    let distance = half.0.hypot(half.1);
    if distance == 0.0 {
        return;
    }
    // A circle that is too small to reach both ends grows until it does.
    let radius = radius.max(distance);
    let height = (radius * radius - distance * distance).max(0.0).sqrt();
    let side = if large == clockwise { -1.0 } else { 1.0 };
    let centre = (
        from.0 + half.0 - side * height * half.1 / distance,
        from.1 + half.1 + side * height * half.0 / distance,
    );
    let angle = |point: Point| (point.1 - centre.1).atan2(point.0 - centre.0);
    let first = angle(from);
    // The vertical axis points down, so a growing angle turns with the clock.
    let mut turn = (angle(to) - first).rem_euclid(TAU);
    if !clockwise {
        turn -= TAU;
    }
    // Half a circle can end up on either side of a whole turn.
    if height == 0.0 {
        turn = if clockwise { PI } else { -PI };
    }
    let pieces = (turn.abs() / FRAC_PI_2 - 1e-9).ceil().max(1.0);
    let piece = turn / pieces;
    let pull = 4.0 / 3.0 * (piece / 4.0).tan() * radius;
    let on = |angle: f64| (centre.0 + radius * angle.cos(), centre.1 + radius * angle.sin());
    for index in 0..pieces as u32 {
        let begin = first + piece * f64::from(index);
        let end = begin + piece;
        let (start, stop) = (on(begin), on(end));
        let last = f64::from(index) + 1.0 >= pieces;
        steps.push(Step::Curve(
            (start.0 - pull * begin.sin(), start.1 + pull * begin.cos()),
            (stop.0 + pull * end.sin(), stop.1 - pull * end.cos()),
            if last { to } else { stop },
        ));
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn close(a: Point, b: Point) -> bool {
        (a.0 - b.0).hypot(a.1 - b.1) < 1e-6
    }

    /// The point in the middle of a curve.
    fn middle(from: Point, step: Step) -> Point {
        let Step::Curve(a, b, to) = step else { panic!("a curve") };
        let mix = |from: f64, a: f64, b: f64, to: f64| (from + 3.0 * a + 3.0 * b + to) / 8.0;
        (mix(from.0, a.0, b.0, to.0), mix(from.1, a.1, b.1, to.1))
    }

    #[test]
    fn lines_keep_the_other_coordinate() {
        let steps = steps("M7 7 H17 V17.5 L3,4 Z M1 2 V3").unwrap();
        assert_eq!(
            steps,
            [
                Step::Move((7.0, 7.0)),
                Step::Line((17.0, 7.0)),
                Step::Line((17.0, 17.5)),
                Step::Line((3.0, 4.0)),
                Step::Close,
                Step::Move((1.0, 2.0)),
                Step::Line((1.0, 3.0)),
            ]
        );
    }

    #[test]
    fn arcs_go_the_right_way_round() {
        // From the top of a circle around 10, 10 to its right side.
        let short = steps("M10 6 A4 4 0 0 1 14 10").unwrap();
        assert_eq!(short.len(), 2);
        let diagonal = 4.0 * std::f64::consts::FRAC_1_SQRT_2;
        let place = middle((10.0, 6.0), short[1]);
        assert!(
            (place.0 - 10.0 - diagonal).abs() < 2e-3 && (10.0 - place.1 - diagonal).abs() < 2e-3
        );
        // The same ends the other way round, over the bottom and the left.
        let long = steps("M10 6 A4 4 0 1 0 14 10").unwrap();
        assert_eq!(long.len(), 4);
        let Step::Curve(_, _, left) = long[1] else { panic!("a curve") };
        let Step::Curve(_, _, bottom) = long[2] else { panic!("a curve") };
        assert!(close(left, (6.0, 10.0)) && close(bottom, (10.0, 14.0)));
        // Two halves make a whole.
        let round = steps("M12 5 A7 7 0 1 0 12 19 A7 7 0 1 0 12 5 Z").unwrap();
        let ends = round.iter().filter_map(|step| match step {
            Step::Curve(_, _, end) => Some(*end),
            _ => None,
        });
        let ends: Vec<_> = ends.collect();
        let sides = [(5.0, 12.0), (12.0, 19.0), (19.0, 12.0), (12.0, 5.0)];
        assert!(ends.len() == 4 && ends.iter().zip(sides).all(|(end, side)| close(*end, side)));
    }

    #[test]
    fn what_nobody_can_read_is_refused() {
        for wrong in ["M1", "Q1 2 3 4", "M1 x", "A4 5 0 0 1 3 3", "m1 2", "5 5"] {
            assert_eq!(steps(wrong), None, "{wrong}");
        }
        assert_eq!(steps(" "), Some(Vec::new()));
    }
}
