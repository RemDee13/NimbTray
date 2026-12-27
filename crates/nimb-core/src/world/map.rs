//! The map of the world made of dots, and the zone of each dot.
//!
//! The zone of a dot is that of the nearest city or point of the list, so a border between zones is
//! right to about a dot, which covers more than two degrees.

use super::places::{Places, Point};

/// The coasts, made by `xtask/places/land.py` from Natural Earth. One outline a line: longitude and
/// latitude of its corners. An outline inside of another one is a lake.
const LAND: &str = include_str!("../../data/land.txt");

/// What the map shows of the world: without the Antarctic and the empty north.
pub const NORTH: f32 = 79.0;
pub const SOUTH: f32 = -56.0;

/// A dot is looked at in so many places on each side, and is land if enough of them are.
const LOOKS: usize = 4;
const ENOUGH: usize = 7;

type Corner = [f32; 2];

fn outlines() -> Vec<Vec<Corner>> {
    let corner = |text: &str| {
        let (longitude, latitude) = text.split_once(',')?;
        Some([longitude.parse().ok()?, latitude.parse().ok()?])
    };
    LAND.lines().map(|line| line.split(' ').filter_map(corner).collect()).collect()
}

/// Where a line from west to east crosses the coasts. It is over land after the first crossing,
/// over water after the second, and so on.
fn crossings(outlines: &[Vec<Corner>], latitude: f32) -> Vec<f32> {
    let mut crossings = Vec::new();
    for corners in outlines {
        let Some(mut last) = corners.last().copied() else { continue };
        for corner in corners {
            let ([x, y], [from_x, from_y]) = (*corner, last);
            if (y > latitude) != (from_y > latitude) {
                crossings.push((from_x - x) * (latitude - y) / (from_y - y) + x);
            }
            last = *corner;
        }
    }
    crossings.sort_by(f32::total_cmp);
    crossings
}

fn is_land(crossings: &[f32], longitude: f32) -> bool {
    crossings.partition_point(|crossing| *crossing <= longitude) % 2 == 1
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Dot {
    pub x: f32,
    pub y: f32,
    pub zone: &'static str,
}

/// The map in one size, in any unit of length.
#[derive(Debug, Clone, PartialEq)]
pub struct Map {
    pub width: f32,
    pub height: f32,
    /// From one dot to the next.
    pub step: f32,
    pub dots: Vec<Dot>,
}

impl Map {
    pub fn new(width: f32, height: f32, step: f32) -> Self {
        let columns = (width / step).round().max(1.0) as usize;
        let rows = (height / step).round().max(1.0) as usize;
        let mut map = Self { width, height, step, dots: Vec::new() };
        let places = Places::get();
        // A small island has no outline, but the city on it gets its dot.
        let cell = |point: &Point| {
            let (x, y) = map.at(point.longitude, point.latitude);
            let column = (x / width * columns as f32) as usize;
            let row = (y / height * rows as f32).max(0.0) as usize;
            (row.min(rows - 1), column.min(columns - 1))
        };
        let mut cells = vec![false; columns * rows];
        for city in places.cities.iter().filter(|city| city.main) {
            let (row, column) = cell(&city.point);
            cells[row * columns + column] = true;
        }
        let known = Known::new(places);
        let outlines = outlines();
        let part = |index: usize| (index as f32 + 0.5) / LOOKS as f32;
        let mut dots = Vec::new();
        for row in 0..rows {
            let looks: Vec<Vec<f32>> = (0..LOOKS)
                .map(|look| {
                    let y = (row as f32 + part(look)) * height / rows as f32;
                    crossings(&outlines, map.point(0.0, y).1)
                })
                .collect();
            for column in 0..columns {
                let land = || {
                    let x = |look| (column as f32 + part(look)) * width / columns as f32;
                    (0..LOOKS)
                        .map(|look| map.point(x(look), 0.0).0)
                        .flat_map(|longitude| {
                            looks.iter().map(move |look| is_land(look, longitude))
                        })
                        .filter(|land| *land)
                        .count()
                };
                if cells[row * columns + column] || land() >= ENOUGH {
                    let x = (column as f32 + 0.5) * width / columns as f32;
                    let y = (row as f32 + 0.5) * height / rows as f32;
                    let (longitude, latitude) = map.point(x, y);
                    dots.push(Dot { x, y, zone: known.zone(longitude, latitude) });
                }
            }
        }
        map.dots = dots;
        map
    }

    /// Where a place is on a map of any size, from 0 to 1.
    pub fn share(longitude: f32, latitude: f32) -> (f32, f32) {
        ((longitude + 180.0) / 360.0, (NORTH - latitude) / (NORTH - SOUTH))
    }

    /// Where a place is on this map.
    pub fn at(&self, longitude: f32, latitude: f32) -> (f32, f32) {
        let (x, y) = Self::share(longitude, latitude);
        (x * self.width, y * self.height)
    }

    /// Longitude and latitude of a point of the map.
    pub fn point(&self, x: f32, y: f32) -> (f32, f32) {
        let longitude = x / self.width * 360.0 - 180.0;
        let latitude = NORTH - y / self.height * (NORTH - SOUTH);
        (longitude, latitude)
    }

    /// The zone of the land at a point, or near it.
    pub fn zone(&self, x: f32, y: f32) -> Option<&'static str> {
        let far = |dot: &Dot| (dot.x - x).powi(2) + (dot.y - y).powi(2);
        let near = self.dots.iter().min_by(|a, b| far(a).total_cmp(&far(b)))?;
        (far(near) <= (self.step * 1.5).powi(2)).then_some(near.zone)
    }

    /// Draws the dots that are wanted as round spots: one byte for each point, 0 where nothing is.
    /// `scale` is how many points one unit of length has.
    pub fn draw(&self, scale: f32, radius: f32, wanted: &dyn Fn(&str) -> bool) -> Mask {
        let width = (self.width * scale).round().max(1.0) as usize;
        let height = (self.height * scale).round().max(1.0) as usize;
        let mut mask = Mask { width, height, points: vec![0; width * height] };
        let radius = radius * scale;
        let mut last = ("", false);
        for dot in &self.dots {
            // Neighbours mostly have the same zone.
            if last.0 != dot.zone {
                last = (dot.zone, wanted(dot.zone));
            }
            if last.1 {
                mask.spot(dot.x * scale, dot.y * scale, radius);
            }
        }
        mask
    }
}

/// All points with a known zone, from south to north, so that only a few have to be compared.
struct Known(Vec<Point>);

impl Known {
    fn new(places: &Places) -> Self {
        let cities = places.cities.iter().map(|city| city.point);
        let mut points: Vec<_> = cities.chain(places.others.iter().copied()).collect();
        points.sort_by(|a, b| a.latitude.total_cmp(&b.latitude));
        Self(points)
    }

    /// The zone of the nearest one.
    fn zone(&self, longitude: f32, latitude: f32) -> &'static str {
        let narrow = latitude.to_radians().cos();
        let (mut zone, mut best) = ("", f32::INFINITY);
        // Whether a point that is still farther away in latitude could be nearer than the best.
        let mut look = |point: &Point| {
            let along = (latitude - point.latitude).powi(2);
            let across = (longitude - point.longitude).abs();
            let far = (across.min(360.0 - across) * narrow).powi(2) + along;
            if far < best {
                (zone, best) = (point.zone, far);
            }
            along < best
        };
        let (south, north) =
            self.0.split_at(self.0.partition_point(|point| point.latitude < latitude));
        let _ = south.iter().rev().all(&mut look);
        let _ = north.iter().all(&mut look);
        zone
    }
}

/// How much of each point is covered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mask {
    pub width: usize,
    pub height: usize,
    pub points: Vec<u8>,
}

impl Mask {
    fn spot(&mut self, x: f32, y: f32, radius: f32) {
        let range = |middle: f32, end: usize| {
            let first = (middle - radius - 1.0).floor().max(0.0) as usize;
            let last = (middle + radius + 1.0).ceil().max(0.0) as usize;
            first..last.min(end)
        };
        for row in range(y, self.height) {
            for column in range(x, self.width) {
                let far = (column as f32 + 0.5 - x).hypot(row as f32 + 0.5 - y);
                let covered = (radius + 0.5 - far).clamp(0.0, 1.0);
                let point = &mut self.points[row * self.width + column];
                *point = (*point).max((covered * 255.0).round() as u8);
            }
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn map() -> Map {
        Map::new(608.0, 210.0, 4.05)
    }

    #[test]
    fn the_outlines_are_whole() {
        let outlines = outlines();
        assert!(outlines.len() > 80, "{}", outlines.len());
        for (line, corners) in LAND.lines().zip(&outlines) {
            assert_eq!(line.split(' ').count(), corners.len(), "{line}");
            assert!(corners.len() >= 3, "{line}");
            let real = |[x, y]: &Corner| x.abs() <= 180.0 && (-60.0..=85.0).contains(y);
            assert!(corners.iter().all(real), "{line}");
        }
    }

    #[test]
    fn land_is_land_and_water_is_water() {
        let outlines = outlines();
        let is_land = |longitude, latitude| is_land(&crossings(&outlines, latitude), longitude);
        for (name, longitude, latitude) in [
            ("Moscow", 37.6, 55.8),
            ("Paris", 2.4, 48.9),
            ("Kansas", -98.0, 38.0),
            ("Brasilia", -47.9, -15.8),
            ("the Congo", 22.0, 0.0),
            ("Delhi", 77.2, 28.6),
            ("Alice Springs", 133.9, -23.7),
            ("Greenland", -42.0, 72.0),
            ("Siberia", 100.0, 65.0),
            ("Iran", 54.0, 33.0),
            ("Honshu", 138.0, 36.0),
            ("Great Britain", -1.5, 52.5),
        ] {
            assert!(is_land(longitude, latitude), "{name}");
        }
        for (name, longitude, latitude) in [
            ("the Atlantic", -35.0, 30.0),
            ("the Pacific", -150.0, 0.0),
            ("the Indian Ocean", 80.0, -20.0),
            ("the Black Sea", 34.5, 43.3),
            ("the Caspian Sea", 51.0, 41.5),
            ("the Mediterranean", 18.0, 35.0),
            ("Hudson Bay", -86.0, 59.0),
            ("the Gulf of Mexico", -91.0, 25.0),
            ("the Bay of Bengal", 89.0, 15.0),
            ("the Sea of Japan", 135.0, 40.0),
            ("the Baltic Sea", 19.5, 57.0),
            ("the Red Sea", 38.0, 21.0),
        ] {
            assert!(!is_land(longitude, latitude), "{name}");
        }
    }

    #[test]
    fn a_dot_has_the_zone_of_the_land_around_it() {
        let map = map();
        for (longitude, latitude, zones) in [
            (37.6, 55.8, &["Europe/Moscow"][..]),
            (100.5, 13.7, &["Asia/Bangkok"]),
            (-9.0, 38.7, &["Europe/Lisbon"]),
            (129.7, 62.0, &["Asia/Yakutsk"]),
            (77.0, 20.0, &["Asia/Kolkata"]),
            (-100.0, 47.0, &["America/Chicago"]),
            (-157.9, 21.3, &["Pacific/Honolulu"]),
            (121.5, -27.0, &["Australia/Perth"]),
            (-42.0, 72.0, &["America/Nuuk"]),
        ] {
            let (x, y) = map.at(longitude, latitude);
            let zone = map.zone(x, y).unwrap_or("water");
            assert!(zones.contains(&zone), "{longitude} {latitude}: {zone}");
        }
        let (x, y) = map.at(-35.0, 30.0);
        assert_eq!(map.zone(x, y), None);
    }

    #[test]
    fn the_nearest_point_is_the_nearest_of_all() {
        let known = Known::new(Places::get());
        for (longitude, latitude) in
            [(-179.9, 65.0), (179.9, -17.0), (0.0, 0.0), (30.0, 81.0)].into_iter().chain(
                (0..400).map(|n| (n as f32 * 7.3 % 360.0 - 180.0, n as f32 * 3.7 % 135.0 - 55.0)),
            )
        {
            let far = |point: &Point| {
                let across = (longitude - point.longitude).abs();
                let across = across.min(360.0 - across) * latitude.to_radians().cos();
                across.powi(2) + (latitude - point.latitude).powi(2)
            };
            let best = known.0.iter().map(far).fold(f32::INFINITY, f32::min);
            let zone = known.zone(longitude, latitude);
            let same = |point: &&Point| point.zone == zone && far(point) <= best;
            assert!(known.0.iter().any(|point| same(&point)), "{longitude} {latitude}: {zone}");
        }
    }

    #[test]
    fn every_city_is_near_a_dot_of_its_own_time() {
        let map = map();
        for city in Places::get().cities.iter().filter(|city| city.main) {
            let point = city.point;
            let (x, y) = map.at(point.longitude, point.latitude);
            if (0.0..map.height).contains(&y) {
                assert!(map.zone(x, y).is_some(), "{city:?}");
            }
        }
    }

    #[test]
    fn the_picture_has_only_the_dots_that_are_wanted() {
        let map = map();
        let all = map.draw(2.0, 1.4, &|_| true);
        assert_eq!((all.width, all.height, all.points.len()), (1216, 420, 1216 * 420));
        assert!(all.points.contains(&255) && all.points.contains(&0));
        let some = map.draw(2.0, 1.4, &|zone| zone == "Europe/Lisbon");
        let count = |mask: &Mask| mask.points.iter().filter(|point| **point > 0).count();
        assert!(count(&some) > 0 && count(&some) * 50 < count(&all));
        assert_eq!(count(&map.draw(2.0, 1.4, &|_| false)), 0);
        let (x, y) = map.at(-8.0, 39.5);
        let (longitude, latitude) = map.point(x, y);
        assert!((longitude + 8.0).abs() < 0.01 && (latitude - 39.5).abs() < 0.01);
    }
}
