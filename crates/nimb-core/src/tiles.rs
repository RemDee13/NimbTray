//! Where the tiles of a long list are, so that only those in sight have to exist.

use std::ops::Range;

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Tile {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

#[derive(Debug, Default)]
pub struct Tiles {
    pub places: Vec<Tile>,
    /// Where each section begins.
    pub sections: Vec<f32>,
    pub height: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    Left,
    Right,
    Up,
    Down,
}

impl Tiles {
    /// Rows of equal tiles, `heading` points of room before each section that has any.
    pub fn grid(sections: &[usize], columns: usize, tile: (f32, f32), heading: f32) -> Self {
        let mut this = Self::default();
        for count in sections {
            this.sections.push(this.height);
            if *count == 0 {
                continue;
            }
            let top = this.height + heading;
            this.places.extend((0..*count).map(|at| Tile {
                x: (at % columns) as f32 * tile.0,
                y: top + (at / columns) as f32 * tile.1,
                width: tile.0,
                height: tile.1,
            }));
            this.height = top + count.div_ceil(columns) as f32 * tile.1;
        }
        this
    }

    /// Columns of pictures with these sizes. Each picture goes to the shortest column and keeps
    /// its shape, as far as that makes sense.
    pub fn columns(sizes: &[(u32, u32)], columns: usize, width: f32, gap: f32) -> Self {
        let own = (width - gap * (columns as f32 - 1.0)) / columns as f32;
        let mut ends = vec![0.0_f32; columns];
        let mut places = Vec::with_capacity(sizes.len());
        for (wide, high) in sizes {
            let shape = (*high as f32 / (*wide).max(1) as f32).clamp(0.4, 1.8);
            let height = (own * shape).round();
            let shortest = |best: usize, at: usize| if ends[at] < ends[best] { at } else { best };
            let column = (0..columns).fold(0, shortest);
            let y = ends[column];
            places.push(Tile { x: column as f32 * (own + gap), y, width: own, height });
            ends[column] = y + height + gap;
        }
        let height = (ends.into_iter().fold(0.0, f32::max) - gap).max(0.0);
        Self { places, sections: Vec::new(), height }
    }

    /// Every tile in sight, and possibly some others between them.
    pub fn visible(&self, from: f32, to: f32) -> Range<usize> {
        let sees = |tile: &Tile| tile.y < to && tile.y + tile.height > from;
        let first = self.places.iter().position(sees).unwrap_or(0);
        let end = self.places.iter().rposition(sees).map_or(first, |last| last + 1);
        first..end
    }

    /// The section that the upper edge is in.
    pub fn section(&self, y: f32) -> usize {
        self.sections.partition_point(|start| *start <= y).saturating_sub(1)
    }

    /// The next tile in a direction, for the arrows on the keyboard.
    pub fn step(&self, from: usize, step: Step) -> usize {
        let Some(tile) = self.places.get(from) else { return 0 };
        let last = self.places.len() - 1;
        let below = |other: &Tile| match step {
            Step::Down => other.y - (tile.y + tile.height),
            _ => tile.y - (other.y + other.height),
        };
        match step {
            Step::Left => return from.saturating_sub(1),
            Step::Right => return (from + 1).min(last),
            Step::Up | Step::Down => {}
        }
        let away = |other: &Tile| below(other) * 4.0 + (other.x - tile.x).abs();
        let others = self.places.iter().enumerate().filter(|(_, other)| below(other) > -1.0);
        others.min_by(|(_, a), (_, b)| away(a).total_cmp(&away(b))).map_or(from, |(at, _)| at)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_grid_has_sections() {
        let tiles = Tiles::grid(&[3, 0, 9], 8, (40.0, 40.0), 20.0);
        assert_eq!(tiles.places.len(), 12);
        assert_eq!(tiles.places[2], Tile { x: 80.0, y: 20.0, width: 40.0, height: 40.0 });
        assert_eq!(tiles.places[3], Tile { x: 0.0, y: 80.0, width: 40.0, height: 40.0 });
        assert_eq!(tiles.sections, [0.0, 60.0, 60.0]);
        assert_eq!(tiles.height, 160.0);
        assert_eq!((tiles.section(0.0), tiles.section(59.0), tiles.section(61.0)), (0, 0, 2));
        assert_eq!(tiles.visible(0.0, 50.0), 0..3);
        assert_eq!(tiles.visible(70.0, 100.0), 3..11);
        assert_eq!(tiles.visible(900.0, 950.0), 0..0);
        assert_eq!(Tiles::default().visible(0.0, 100.0), 0..0);
    }

    #[test]
    fn columns_stay_even() {
        let sizes = [(100, 50), (100, 100), (100, 100), (0, 0), (10, 900)];
        let tiles = Tiles::columns(&sizes, 2, 208.0, 8.0);
        assert_eq!(tiles.places[0], Tile { x: 0.0, y: 0.0, width: 100.0, height: 50.0 });
        assert_eq!(tiles.places[1].x, 108.0);
        assert_eq!((tiles.places[2].x, tiles.places[2].y), (0.0, 58.0));
        assert_eq!(tiles.places[4].height, 180.0, "a very long one is cut");
        assert_eq!(tiles.visible(0.0, 40.0), 0..2);
        let low = tiles.places.iter().map(|tile| tile.y + tile.height).fold(0.0, f32::max);
        assert_eq!(tiles.height, low);
        assert_eq!(Tiles::columns(&[], 2, 208.0, 8.0).height, 0.0);
    }

    #[test]
    fn the_arrows_find_their_way() {
        let tiles = Tiles::grid(&[3, 9], 8, (40.0, 40.0), 20.0);
        assert_eq!(tiles.step(0, Step::Left), 0);
        assert_eq!(tiles.step(2, Step::Right), 3);
        assert_eq!(tiles.step(1, Step::Down), 4);
        assert_eq!(tiles.step(4, Step::Down), 11);
        assert_eq!(tiles.step(11, Step::Down), 11);
        assert_eq!(tiles.step(8, Step::Up), 2);
        assert_eq!(tiles.step(1, Step::Up), 1);
        assert_eq!(Tiles::default().step(0, Step::Down), 0);
    }
}
