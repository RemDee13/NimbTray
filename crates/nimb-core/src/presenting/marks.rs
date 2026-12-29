//! What is drawn around the pointer at one moment.

use std::{collections::VecDeque, time::Duration};

use super::{Clicks, LaserKind, Presenting};
use crate::look::Colour;

const COMES: Duration = Duration::from_millis(140);
const GOES: Duration = Duration::from_millis(260);
/// A quick click is seen as well.
const SEEN: Duration = Duration::from_millis(180);
const WAVE: Duration = Duration::from_millis(560);
/// The second wave of the right button.
const SECOND: Duration = Duration::from_millis(130);
const LASER_COMES: Duration = Duration::from_millis(120);
const LASER_GOES: Duration = Duration::from_millis(160);
/// So long the trail stays behind the dot.
const TRAIL: Duration = Duration::from_millis(420);
/// More of them than a hand can make in that time.
const POINTS: usize = 128;

const LASER: f64 = 7.0;
const LASER_HALO: f64 = 15.0;
const SPOT: f64 = 120.0;
const SPOT_EDGE: f64 = 16.0;
const DARK: f64 = 0.7;

/// From the upper left corner of the display.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

impl Point {
    pub fn new(x: f64, y: f64) -> Self {
        Self { x, y }
    }

    fn between(self, other: Self, share: f64) -> Self {
        Self::new(self.x + (other.x - self.x) * share, self.y + (other.y - self.y) * share)
    }

    pub(super) fn distance(self, other: Self) -> f64 {
        (self.x - other.x).hypot(self.y - other.y)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Button {
    Left,
    Right,
    Other,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Shape {
    Disc {
        centre: Point,
        radius: f64,
    },
    /// The middle of its line is this far from the centre.
    Ring {
        centre: Point,
        radius: f64,
        width: f64,
    },
    /// Points with half of the width there.
    Trail(Vec<(Point, f64)>),
    /// Everything but this place.
    Around {
        centre: Point,
        radius: f64,
        /// So far it takes to be as dark as the rest.
        edge: f64,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct Mark {
    pub shape: Shape,
    pub colour: Colour,
    /// From 0 to 1.
    pub alpha: f64,
}

#[derive(Debug, Clone, Copy)]
struct Press {
    button: Button,
    at: Point,
    since: Duration,
    until: Option<Duration>,
}

impl Press {
    /// When it begins to fade.
    fn fades(&self) -> Option<Duration> {
        self.until.map(|until| until.max(self.since + SEEN))
    }

    fn is_over(&self, clicks: Clicks, now: Duration) -> bool {
        let wave = clicks != Clicks::Wave || now >= self.since + WAVE + SECOND;
        wave && self.fades().is_some_and(|fades| now >= fades + GOES)
    }
}

/// All times are measured from the same beginning.
#[derive(Debug, Default)]
pub struct Marks {
    at: Option<Point>,
    presses: Vec<Press>,
    trail: VecDeque<(Point, Duration)>,
    laser: Option<Duration>,
    /// It was turned off.
    laser_ends: Option<Duration>,
}

fn share(since: Duration, takes: Duration, now: Duration) -> f64 {
    (now.saturating_sub(since).as_secs_f64() / takes.as_secs_f64()).min(1.0)
}

/// Quick at first.
fn eased(share: f64) -> f64 {
    1.0 - (1.0 - share).powi(3)
}

impl Marks {
    pub fn press(&mut self, button: Button, at: Point, now: Duration) {
        self.at = Some(at);
        // Its end was missed.
        self.release(button, now);
        self.presses.push(Press { button, at, since: now, until: None });
    }

    pub fn release(&mut self, button: Button, now: Duration) {
        for press in &mut self.presses {
            if press.button == button && press.until.is_none() {
                press.until = Some(now);
            }
        }
    }

    pub fn is_pressed(&self) -> bool {
        self.presses.iter().any(|press| press.until.is_none())
    }

    pub fn move_to(&mut self, at: Point, now: Duration) {
        if self.at.replace(at) == Some(at) {
            return;
        }
        for press in &mut self.presses {
            if press.until.is_none() {
                press.at = at;
            }
        }
        if self.laser.is_some() {
            if self.trail.len() == POINTS {
                self.trail.pop_front();
            }
            self.trail.push_back((at, now));
        }
    }

    pub fn point(&mut self, on: bool, now: Duration) {
        if on && (self.laser.is_none() || self.laser_ends.is_some()) {
            self.laser = Some(now);
            self.laser_ends = None;
            self.trail.clear();
        } else if !on && self.laser.is_some() && self.laser_ends.is_none() {
            self.laser_ends = Some(now);
        }
    }

    pub fn is_pointing(&self) -> bool {
        self.laser.is_some() && self.laser_ends.is_none()
    }

    /// The pointer is on another display now.
    pub fn leave(&mut self) {
        self.at = None;
        self.presses.clear();
        self.trail.clear();
    }

    /// Forgets what is over.
    pub fn look(&mut self, rules: &Presenting, now: Duration) {
        self.presses.retain(|press| !press.is_over(rules.clicks, now));
        while self.trail.front().is_some_and(|(_, since)| now >= *since + TRAIL) {
            self.trail.pop_front();
        }
        if self.laser_ends.is_some_and(|ends| now >= ends + LASER_GOES) {
            self.laser = None;
            self.laser_ends = None;
            self.trail.clear();
        }
    }

    /// Whether the next picture is another one although nobody moves the pointer.
    pub fn changes(&self, now: Duration) -> bool {
        let comes = |press: &Press| press.until.is_some() || now < press.since + WAVE + SECOND;
        self.presses.iter().any(comes)
            || !self.trail.is_empty()
            || self.laser_ends.is_some()
            || self.laser.is_some_and(|since| now < since + LASER_COMES)
    }

    /// `still` leaves out everything that grows.
    pub fn draw(&self, rules: &Presenting, still: bool, now: Duration) -> Vec<Mark> {
        let mut marks = Vec::new();
        self.draw_laser(rules, now, &mut marks);
        let pointing = !marks.is_empty();
        if let Some(centre) = self.at.filter(|_| rules.halo && !pointing) {
            let radius = size(rules) * 0.62;
            marks.push(Mark {
                shape: Shape::Disc { centre, radius },
                colour: rules.click_colour,
                alpha: 0.26,
            });
        }
        for press in &self.presses {
            match rules.clicks {
                Clicks::Ring => draw_ring(press, rules, still, now, &mut marks),
                Clicks::Wave if !still => draw_wave(press, rules, now, &mut marks),
                Clicks::Wave => draw_ring(press, rules, still, now, &mut marks),
                Clicks::Dot => draw_dot(press, rules, still, now, &mut marks),
                Clicks::Nothing => {}
            }
        }
        marks
    }

    fn draw_laser(&self, rules: &Presenting, now: Duration, marks: &mut Vec<Mark>) {
        let (Some(since), Some(centre)) = (self.laser, self.at) else { return };
        let laser = &rules.laser;
        let goes = self.laser_ends.map_or(0.0, |ends| share(ends, LASER_GOES, now));
        let seen = share(since, LASER_COMES, now) * (1.0 - goes);
        if seen <= 0.0 {
            return;
        }
        let zoom = laser.zoom();
        let mut mark = |shape, colour, alpha: f64| {
            marks.push(Mark { shape, colour, alpha: alpha * seen });
        };
        match laser.kind {
            LaserKind::Nothing => {}
            LaserKind::Spotlight => {
                let (radius, edge) = (SPOT * zoom, SPOT_EDGE * zoom);
                mark(Shape::Around { centre, radius, edge }, Colour([0; 3]), DARK);
            }
            LaserKind::Dot => {
                let trail = self.trail(centre, LASER * zoom, now);
                if trail.len() > 1 {
                    mark(Shape::Trail(trail), laser.colour, 0.85);
                }
                let disc = |radius: f64| Shape::Disc { centre, radius: radius * zoom };
                mark(disc(LASER_HALO), laser.colour, 0.3);
                mark(disc(LASER), laser.colour, 1.0);
                // Seen on a ground of the same colour, too.
                let white = laser.colour == Presenting::COLOURS[0];
                let inside = Colour(if white { [0x17, 0x18, 0x1b] } else { [0xff; 3] });
                mark(disc(LASER * 0.36), inside, 1.0);
            }
        }
    }

    /// From its thin end to the dot, without corners.
    fn trail(&self, dot: Point, width: f64, now: Duration) -> Vec<(Point, f64)> {
        let left = |since: Duration| 1.0 - share(since, TRAIL, now);
        let mut points: Vec<(Point, f64)> = Vec::with_capacity(self.trail.len() * 4 + 1);
        for (at, since) in &self.trail {
            let far = points.last().is_none_or(|(last, _)| last.distance(*at) >= 1.0);
            if far {
                points.push((*at, left(*since) * width * 0.9));
            }
        }
        if points.last().is_some_and(|(last, _)| *last != dot) {
            points.push((dot, width * 0.9));
        }
        for _ in 0..2 {
            points = without_corners(&points);
        }
        points
    }
}

/// Cuts every corner off. The ends stay.
fn without_corners(points: &[(Point, f64)]) -> Vec<(Point, f64)> {
    let ([first, .., last], true) = (points, points.len() > 2) else { return points.to_vec() };
    let mut cut = Vec::with_capacity(points.len() * 2);
    cut.push(*first);
    for pair in points.windows(2) {
        let ((from, one), (to, other)) = (pair[0], pair[1]);
        for share in [0.25, 0.75] {
            cut.push((from.between(to, share), one + (other - one) * share));
        }
    }
    cut.push(*last);
    cut
}

/// Half of the width that was chosen.
fn size(rules: &Presenting) -> f64 {
    let size = rules.click_size.clamp(Presenting::SMALLEST_CLICK, Presenting::LARGEST_CLICK);
    f64::from(size) / 2.0
}

/// How much of it is there, and how large it is.
fn come_and_go(press: &Press, still: bool, now: Duration) -> (f64, f64) {
    let comes = eased(share(press.since, COMES, now));
    let goes = press.fades().map_or(0.0, |fades| share(fades, GOES, now));
    let grown = if still { 1.0 } else { 0.7 + 0.3 * comes + 0.08 * goes };
    (comes * (1.0 - goes), grown)
}

fn draw_ring(press: &Press, rules: &Presenting, still: bool, now: Duration, to: &mut Vec<Mark>) {
    let (seen, grown) = come_and_go(press, still, now);
    let (centre, colour) = (press.at, rules.click_colour);
    let width = (size(rules) * 0.11).max(2.0);
    // The whole of it is as large as it was chosen.
    let radius = size(rules) * grown - width / 2.0;
    to.push(Mark { shape: Shape::Disc { centre, radius }, colour, alpha: 0.16 * seen });
    to.push(Mark { shape: Shape::Ring { centre, radius, width }, colour, alpha: seen });
    if press.button == Button::Right {
        let inner = Shape::Ring { centre, radius: radius * 0.66, width };
        to.push(Mark { shape: inner, colour, alpha: seen });
    }
}

fn draw_dot(press: &Press, rules: &Presenting, still: bool, now: Duration, to: &mut Vec<Mark>) {
    let (seen, grown) = come_and_go(press, still, now);
    let (centre, colour, radius) = (press.at, rules.click_colour, size(rules) * grown);
    to.push(Mark { shape: Shape::Disc { centre, radius }, colour, alpha: 0.5 * seen });
    if press.button == Button::Right {
        let width = (size(rules) * 0.11).max(2.0);
        let ring = Shape::Ring { centre, radius: radius * 0.6, width };
        to.push(Mark { shape: ring, colour, alpha: seen });
    }
}

fn draw_wave(press: &Press, rules: &Presenting, now: Duration, to: &mut Vec<Mark>) {
    let (centre, colour) = (press.at, rules.click_colour);
    let waves = if press.button == Button::Right { 2 } else { 1 };
    for wave in 0..waves {
        let since = press.since + SECOND * wave;
        let gone = share(since, WAVE, now);
        if now >= since && gone < 1.0 {
            let far = eased(gone);
            let shape = Shape::Ring {
                centre,
                radius: size(rules) * (0.25 + 1.0 * far),
                width: size(rules) * 0.16 * (1.0 - 0.6 * far),
            };
            to.push(Mark { shape, colour, alpha: 1.0 - gone });
        }
    }
    // What is held has to be seen until it is let go.
    let (seen, _) = come_and_go(press, true, now);
    let radius = size(rules) * 0.3;
    to.push(Mark { shape: Shape::Disc { centre, radius }, colour, alpha: 0.55 * seen });
}

/// The trail as polygons that all turn the same way, so that together they are one shape.
pub fn outline(trail: &[(Point, f64)]) -> Vec<Vec<Point>> {
    const CORNERS: usize = 16;
    let round = |(at, width): &(Point, f64)| {
        let corner = |index: usize| {
            let turn = std::f64::consts::TAU * index as f64 / CORNERS as f64;
            Point::new(at.x + width * turn.cos(), at.y + width * turn.sin())
        };
        (0..CORNERS).map(corner).collect()
    };
    let between = |pair: &[(Point, f64)]| {
        let ((from, one), (to, other)) = (pair[0], pair[1]);
        let length = from.distance(to);
        if length < 0.01 {
            return Vec::new();
        }
        let across = Point::new((from.y - to.y) / length, (to.x - from.x) / length);
        let side =
            |at: Point, width: f64| Point::new(at.x + across.x * width, at.y + across.y * width);
        // Clockwise as the circles are, where y grows downwards.
        vec![side(from, -one), side(to, -other), side(to, other), side(from, one)]
    };
    let mut polygons: Vec<Vec<Point>> = trail.iter().map(round).collect();
    polygons.extend(trail.windows(2).map(between).filter(|polygon| !polygon.is_empty()));
    polygons
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(milliseconds: u64) -> Duration {
        Duration::from_millis(milliseconds)
    }

    fn rules(clicks: Clicks) -> Presenting {
        Presenting { clicks, ..Default::default() }
    }

    fn rings(marks: &[Mark]) -> usize {
        marks.iter().filter(|mark| matches!(mark.shape, Shape::Ring { .. })).count()
    }

    #[test]
    fn a_ring_stays_while_the_button_is_down_and_follows_it() {
        let (mut marks, rules) = (Marks::default(), rules(Clicks::Ring));
        marks.press(Button::Left, Point::new(10.0, 10.0), at(0));
        marks.move_to(Point::new(50.0, 20.0), at(3000));
        marks.look(&rules, at(3000));
        let drawn = marks.draw(&rules, false, at(3000));
        assert_eq!(rings(&drawn), 1);
        let Shape::Ring { centre, radius, width } = drawn[1].shape else { panic!("{drawn:?}") };
        assert_eq!(centre, Point::new(50.0, 20.0));
        assert!((radius + width / 2.0 - 27.0).abs() < 0.01, "{radius} {width}");
        assert!(!marks.changes(at(3000)), "nothing to draw anew");
        marks.release(Button::Left, at(3100));
        assert!(marks.changes(at(3100)));
        marks.look(&rules, at(3100) + GOES);
        assert!(marks.draw(&rules, false, at(3400)).is_empty() && !marks.changes(at(3400)));
    }

    #[test]
    fn the_right_button_has_two_rings() {
        let mut marks = Marks::default();
        marks.press(Button::Right, Point::default(), at(0));
        assert_eq!(rings(&marks.draw(&rules(Clicks::Ring), false, at(200))), 2);
        assert_eq!(rings(&marks.draw(&rules(Clicks::Wave), false, at(200))), 2);
        assert_eq!(rings(&marks.draw(&rules(Clicks::Dot), false, at(200))), 1);
        assert!(marks.draw(&rules(Clicks::Nothing), false, at(200)).is_empty());
    }

    #[test]
    fn a_quick_click_can_be_seen() {
        for clicks in [Clicks::Ring, Clicks::Wave, Clicks::Dot] {
            let (mut marks, rules) = (Marks::default(), rules(clicks));
            marks.press(Button::Left, Point::default(), at(0));
            marks.release(Button::Left, at(5));
            marks.look(&rules, at(170));
            let drawn = marks.draw(&rules, false, at(170));
            assert!(drawn.iter().any(|mark| mark.alpha > 0.4), "{clicks:?} {drawn:?}");
            marks.look(&rules, at(1000));
            assert!(marks.draw(&rules, false, at(1000)).is_empty());
        }
    }

    #[test]
    fn the_dot_pulls_a_trail_that_goes_away() {
        let (mut marks, rules) = (Marks::default(), rules(Clicks::Ring));
        marks.move_to(Point::new(0.0, 0.0), at(0));
        marks.point(true, at(0));
        for step in 1..20 {
            marks.move_to(Point::new(step as f64 * 10.0, 0.0), at(200 + step * 10));
        }
        marks.look(&rules, at(400));
        let drawn = marks.draw(&rules, false, at(400));
        let Shape::Trail(trail) = &drawn[0].shape else { panic!("{drawn:?}") };
        assert!(trail.windows(2).all(|pair| pair[0].1 <= pair[1].1 + 1e-9), "it gets thinner");
        assert_eq!(trail.last().map(|(at, _)| *at), Some(Point::new(190.0, 0.0)));
        marks.look(&rules, at(900));
        assert_eq!(marks.draw(&rules, false, at(900)).len(), 3, "only the dot is left");
        assert!(marks.is_pointing() && !marks.changes(at(900)));
        marks.point(false, at(1000));
        assert!(!marks.is_pointing() && marks.changes(at(1000)));
        marks.look(&rules, at(1200));
        assert!(marks.draw(&rules, false, at(1200)).is_empty());
    }

    #[test]
    fn something_round_is_behind_the_pointer_all_the_time() {
        let mut rules = rules(Clicks::Ring);
        rules.halo = true;
        let mut marks = Marks::default();
        assert!(marks.draw(&rules, false, at(0)).is_empty(), "nobody knows where it is");
        marks.move_to(Point::new(5.0, 5.0), at(0));
        assert_eq!(marks.draw(&rules, false, at(0)).len(), 1);
        marks.leave();
        assert!(marks.draw(&rules, false, at(0)).is_empty());
    }

    #[test]
    fn the_parts_of_a_trail_turn_the_same_way() {
        let trail = [
            (Point::new(0.0, 0.0), 1.0),
            (Point::new(30.0, 10.0), 3.0),
            (Point::new(20.0, 40.0), 5.0),
            (Point::new(-10.0, 20.0), 6.0),
            (Point::new(-10.0, 20.0), 7.0),
        ];
        let polygons = outline(&trail);
        assert_eq!(polygons.len(), 5 + 3, "two points in one place have nothing between them");
        for polygon in polygons {
            let next = polygon.iter().cycle().skip(1);
            let area: f64 = polygon.iter().zip(next).map(|(a, b)| a.x * b.y - b.x * a.y).sum();
            assert!(area > 0.0, "{polygon:?}");
        }
    }
}
