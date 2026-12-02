//! The window's blocks: rectangles that tile a 12×6 grid with no gap and no overlap, or none at all
//! (the docs' Empty layout). A split halves the focused block (a module's gets its size, at most
//! half), the first block takes the whole grid; a removed block's place goes to neighbours on one of
//! its sides, so the tiling holds.

use std::collections::HashMap;
use std::hash::Hash;

use serde::{Deserialize, Serialize};

pub const COLS: u8 = 12;
pub const ROWS: u8 = 6;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rect {
    pub x: u8,
    pub y: u8,
    pub w: u8,
    pub h: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dir {
    Left,
    Right,
    Up,
    Down,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Grid<T> {
    pub blocks: Vec<(T, Rect)>,
    /// An index into `blocks` (0 when there are none): set it with `focus_at`.
    pub focus: usize,
    /// The focused block fills the grid's area; the layout under it is kept.
    pub full: bool,
    /// How far the view zooms towards the focused block (blockodile.dev's tiling page): 0 shows the
    /// whole grid, 1 the half the block sits in, 2 the block.
    #[serde(default)]
    pub zoom: u8,
}

const ALL: Rect = Rect {
    x: 0,
    y: 0,
    w: COLS,
    h: ROWS,
};

impl<T> Grid<T> {
    #[cfg(test)]
    pub fn new(block: T) -> Self {
        Grid {
            blocks: vec![(block, ALL)],
            focus: 0,
            full: false,
            zoom: 0,
        }
    }

    pub fn can_split(&self) -> bool {
        (self.blocks.get(self.focus)).is_none_or(|(_, r)| r.w >= 2 || r.h >= 2)
    }

    /// Splits the focused block in two, side by side when it is at least as many cells wide as tall,
    /// else one above the other; the old half keeps the odd cell. The new half is focused,
    /// fullscreen ends and a zoom steps out until both halves show. A 1×1 block can't be split. In
    /// an empty grid the block takes all of it.
    pub fn split(&mut self, block: T) -> bool {
        self.split_sized(block, None)
    }

    /// `split`, the new part `want`'s width side by side or its height stacked (a module's `w` and
    /// `h`: the docs' manifest sets them "so the block looks right on first add"), never more than
    /// half, so the old part keeps at least what a plain split leaves it.
    pub fn split_sized(&mut self, block: T, want: Option<(u8, u8)>) -> bool {
        let Some(r) = self.blocks.get(self.focus).map(|b| b.1) else {
            *self = Grid {
                blocks: vec![(block, ALL)],
                focus: 0,
                full: false,
                zoom: 0,
            };
            return true;
        };
        let part = |of: u8, want: Option<u8>| of - (of / 2).min(want.unwrap_or(u8::MAX)).max(1);
        let (old, new) = if r.w >= r.h && r.w >= 2 {
            let w = part(r.w, want.map(|s| s.0));
            (
                Rect { w, ..r },
                Rect {
                    x: r.x + w,
                    w: r.w - w,
                    ..r
                },
            )
        } else if r.h >= 2 {
            let h = part(r.h, want.map(|s| s.1));
            (
                Rect { h, ..r },
                Rect {
                    y: r.y + h,
                    h: r.h - h,
                    ..r
                },
            )
        } else {
            return false;
        };
        self.blocks[self.focus].1 = old;
        self.blocks.push((block, new));
        self.focus = self.blocks.len() - 1;
        self.full = false;
        // A zoom steps out as far as it takes for the view to hold both halves.
        let holds = |v: Rect| {
            v.x <= old.x && old.x + old.w <= v.x + v.w && v.y <= old.y && old.y + old.h <= v.y + v.h
        };
        while self.zoom > 0 && !holds(self.view_at(self.zoom)) {
            self.zoom -= 1;
        }
        true
    }

    /// The blocks touching block `i`'s edge on side `dir`, each with how much of that edge it shares.
    fn touching(&self, i: usize, dir: Dir) -> Vec<(usize, u8)> {
        let r = self.blocks[i].1;
        let shared = |a: u8, al: u8, b: u8, bl: u8| (a + al).min(b + bl).saturating_sub(a.max(b));
        self.blocks
            .iter()
            .enumerate()
            .filter_map(|(j, (_, b))| {
                let (edge, overlap) = match dir {
                    Dir::Left => (b.x + b.w == r.x, shared(r.y, r.h, b.y, b.h)),
                    Dir::Right => (r.x + r.w == b.x, shared(r.y, r.h, b.y, b.h)),
                    Dir::Up => (b.y + b.h == r.y, shared(r.x, r.w, b.x, b.w)),
                    Dir::Down => (r.y + r.h == b.y, shared(r.x, r.w, b.x, b.w)),
                };
                (j != i && edge && overlap > 0).then_some((j, overlap))
            })
            .collect()
    }

    /// Where a rect starts and how long it is along an edge on side `dir`.
    fn along(r: Rect, dir: Dir) -> (u8, u8) {
        match dir {
            Dir::Left | Dir::Right => (r.y, r.h),
            Dir::Up | Dir::Down => (r.x, r.w),
        }
    }

    /// The neighbour on side `dir` that shares the most of the focused block's edge; on a tie, the top
    /// or left one.
    pub fn neighbour(&self, dir: Dir) -> Option<usize> {
        self.blocks.get(self.focus)?;
        let mut t = self.touching(self.focus, dir);
        t.sort_by_key(|&(j, overlap)| {
            (
                std::cmp::Reverse(overlap),
                Self::along(self.blocks[j].1, dir).0,
            )
        });
        t.first().map(|&(j, _)| j)
    }

    pub fn focus(&mut self, dir: Dir) -> bool {
        self.neighbour(dir).map(|j| self.focus = j).is_some()
    }

    /// Focuses block `i`, if there is one: a click may name a block that went since it was drawn.
    pub fn focus_at(&mut self, i: usize) -> bool {
        (i < self.blocks.len()).then(|| self.focus = i).is_some()
    }

    /// Blocks `a` and `b` trade what they show; each keeps its place.
    fn trade(&mut self, a: usize, b: usize) {
        let (ra, rb) = (self.blocks[a].1, self.blocks[b].1);
        self.blocks.swap(a, b);
        (self.blocks[a].1, self.blocks[b].1) = (ra, rb);
    }

    /// Swaps the focused block with its neighbour, each taking the other's place and size; focus follows.
    pub fn swap(&mut self, dir: Dir) -> bool {
        let Some(j) = self.neighbour(dir) else {
            return false;
        };
        self.trade(self.focus, j);
        self.focus = j;
        true
    }

    /// Pulls block `i`'s corner (`h` its left or right side, `v` its top or bottom) towards grid point
    /// `to` (a column line, a row line), a cell at a time on each axis, as far as the blocks let it
    /// (blockodile.dev's corner grip): a blocked axis keeps its last good size. True when it changed.
    pub fn drag_corner(&mut self, i: usize, (h, v): (Dir, Dir), to: (u8, u8)) -> bool {
        let mut moved = false;
        for (dir, want) in [(h, to.0), (v, to.1)] {
            loop {
                let r = self.blocks[i].1;
                let at = match dir {
                    Dir::Left => r.x,
                    Dir::Right => r.x + r.w,
                    Dir::Up => r.y,
                    Dir::Down => r.y + r.h,
                };
                let grow = (want > at) == matches!(dir, Dir::Right | Dir::Down);
                if at == want || !self.nudge(i, dir, grow) {
                    break;
                }
                moved = true;
            }
        }
        moved
    }

    /// Moves block `i`'s edge on side `dir` a cell out (`grow`) or in. The neighbours on that side
    /// give or take that cell's slice, which must come clean off their edge: each lies within block
    /// `i`'s edge, and none gets thinner than a cell. Otherwise (a neighbour would be cut through
    /// the middle, or the edge is the grid's) nothing changes.
    fn nudge(&mut self, i: usize, dir: Dir, grow: bool) -> bool {
        let r = self.blocks[i].1;
        let side = self.touching(i, dir);
        let (lo, len) = Self::along(r, dir);
        let thick = |b: Rect| match dir {
            Dir::Left | Dir::Right => b.w,
            Dir::Up | Dir::Down => b.h,
        };
        let clean = side.iter().all(|&(j, _)| {
            let (b, (blo, blen)) = (self.blocks[j].1, Self::along(self.blocks[j].1, dir));
            blo >= lo && blo + blen <= lo + len && (!grow || thick(b) > 1)
        });
        if side.is_empty() || !clean || (!grow && thick(r) == 1) {
            return false;
        }
        let by = if grow { 1 } else { -1 };
        self.blocks[i].1 = stretch(r, dir, by);
        for (j, _) in side {
            self.blocks[j].1 = stretch(self.blocks[j].1, opposite(dir), -by);
        }
        true
    }

    pub fn remove(&mut self) -> Option<T> {
        self.remove_at(self.focus)
    }

    /// The first side of block `i` (left, up, right, down) whose neighbours lie within its edge and
    /// cover it whole: they can grow into its place. Left and up first, so closing a split's new half
    /// gives its place back to the old one.
    fn fitting_side(&self, i: usize) -> Option<(Dir, Vec<(usize, u8)>)> {
        [Dir::Left, Dir::Up, Dir::Right, Dir::Down]
            .into_iter()
            .map(|d| (d, self.touching(i, d)))
            .find(|(d, t)| {
                let (lo, len) = Self::along(self.blocks[i].1, *d);
                let inside = t.iter().all(|&(j, _)| {
                    let (blo, blen) = Self::along(self.blocks[j].1, *d);
                    blo >= lo && blo + blen <= lo + len
                });
                inside && t.iter().map(|&(_, o)| o).sum::<u8>() == len
            })
    }

    /// Removes block `i`, its place going to the neighbours on its first fitting side. Focus stays on
    /// the block it was on, or goes to a neighbour that grew. The last block leaves the grid empty.
    ///
    /// In a pinwheel no side fits. The top-left block always has one: the cell at its bottom-right
    /// corner can't belong both to a right neighbour reaching below it and to a lower one reaching past
    /// it. So it takes block `i`'s place, and its own place goes instead.
    pub fn remove_at(&mut self, i: usize) -> Option<T> {
        if i >= self.blocks.len() {
            return None;
        }
        if self.blocks.len() == 1 {
            (self.focus, self.full, self.zoom) = (0, false, 0);
            return self.blocks.pop().map(|(b, _)| b);
        }
        let Some((dir, side)) = self.fitting_side(i) else {
            let k = (self.blocks.iter()).position(|(_, r)| (r.x, r.y) == (0, 0))?;
            self.trade(i, k);
            self.focus = match self.focus {
                f if f == i => k,
                f if f == k => i,
                f => f,
            };
            return self.remove_at(k);
        };
        let r = self.blocks[i].1;
        for (j, _) in &side {
            let b = &mut self.blocks[*j].1;
            match dir {
                Dir::Left => b.w += r.w,
                Dir::Right => (b.x, b.w) = (r.x, b.w + r.w),
                Dir::Up => b.h += r.h,
                Dir::Down => (b.y, b.h) = (r.y, b.h + r.h),
            }
        }
        let shift = |j: usize| if j > i { j - 1 } else { j };
        let lost_focus = self.focus == i;
        self.focus = shift(if lost_focus { side[0].0 } else { self.focus });
        self.full &= !lost_focus;
        let (removed, _) = self.blocks.remove(i);
        Some(removed)
    }

    /// The block that takes block `i`'s room when `i` shrinks to its header: `i` on the grid's bottom
    /// edge, and the one block right above it on the same columns.
    pub fn above(&self, i: usize) -> Option<usize> {
        let r = self.blocks.get(i)?.1;
        (r.y + r.h == ROWS).then_some(())?;
        (self.blocks.iter()).position(|(_, a)| a.x == r.x && a.w == r.w && a.y + a.h == r.y)
    }

    pub fn toggle_full(&mut self) {
        self.full = !self.full && !self.blocks.is_empty();
    }

    /// The part of the grid on screen at zoom level `z`: all of it, the half (left or right, the
    /// grid's long axis) holding the focused block's centre, widened to hold the whole block, or the
    /// block.
    fn view_at(&self, z: u8) -> Rect {
        let Some(b) = self.blocks.get(self.focus).map(|b| b.1) else {
            return ALL;
        };
        let half = match z {
            0 => return ALL,
            1 if 2 * b.x + b.w <= COLS => 0,
            1 => COLS / 2,
            _ => return b,
        };
        let (x, end) = (half.min(b.x), (half + COLS / 2).max(b.x + b.w));
        Rect {
            x,
            y: 0,
            w: end - x,
            h: ROWS,
        }
    }

    /// The block a move of block `i` to `to` trades rects with (blockodile.dev's move: "if
    /// something is there already, the two swap rects"). Only a block filling `to` exactly can: any
    /// other trade would leave a gap or an overlap in the grid.
    pub fn move_partner(&self, i: usize, to: Rect) -> Result<usize, &'static str> {
        let fits = to.w > 0 && to.h > 0 && to.x + to.w <= COLS && to.y + to.h <= ROWS;
        if !fits {
            return Err("doesn't fit the 12×6 grid");
        }
        if self.blocks[i].1 == to {
            return Err("already there");
        }
        (self.blocks.iter().position(|(_, r)| *r == to))
            .ok_or("no block exactly there to swap with")
    }

    /// Moves block `i` to `to`, the block there taking its place; focus stays on the block it was on.
    pub fn move_to(&mut self, i: usize, to: Rect) -> Result<(), &'static str> {
        let j = self.move_partner(i, to)?;
        (self.blocks[i].1, self.blocks[j].1) = (to, self.blocks[i].1);
        Ok(())
    }

    /// The level one step in or out that changes what shows: a level showing the same cells as this
    /// one (the half of a block as wide as the grid) is skipped, and out lands on the lowest level
    /// showing the next view, so the overview is always 0. None at the end of the way.
    pub fn next_zoom(&self, inwards: bool) -> Option<u8> {
        let now = self.view_at(self.zoom);
        if inwards {
            return (self.zoom.saturating_add(1)..=2).find(|&z| self.view_at(z) != now);
        }
        let out = (0..self.zoom)
            .rev()
            .map(|z| self.view_at(z))
            .find(|v| *v != now);
        (0..self.zoom).find(|&z| self.view_at(z) == out.unwrap_or(ALL))
    }

    /// Zooms one level in or out; fullscreen ends. The level stays as focus moves: the view slides to
    /// the block focused.
    pub fn zoom_step(&mut self, inwards: bool) -> bool {
        let Some(z) = self.next_zoom(inwards) else {
            return false;
        };
        (self.zoom, self.full) = (z, false);
        true
    }

    /// The view shows less than the whole grid (a level whose half is the whole grid doesn't).
    pub fn zoomed(&self) -> bool {
        self.view_at(self.zoom) != ALL
    }

    /// Whether block `i` shows: the fullscreen block alone, else each block the view reaches.
    pub fn in_view(&self, i: usize) -> bool {
        if self.full {
            return i == self.focus;
        }
        let (r, v) = (self.blocks[i].1, self.view_at(self.zoom));
        r.x < v.x + v.w && v.x < r.x + r.w && r.y < v.y + v.h && v.y < r.y + r.h
    }

    /// Where each block is drawn, as parts of the grid's area (`frac`), in drawing order: on its
    /// cells as the zoom shows them (outside the area when the view doesn't reach them), except the
    /// fullscreen block, which covers the whole area and comes last, over the others (leaving
    /// fullscreen uncovers them as it shrinks back).
    pub fn placed(&self) -> Vec<(usize, [f32; 4])> {
        let [vx, vy, vw, vh] = frac(self.view_at(self.zoom));
        let seen = |r: Rect| {
            let [x, y, w, h] = frac(r);
            [(x - vx) / vw, (y - vy) / vh, w / vw, h / vh]
        };
        let mut placed: Vec<_> = (self.blocks.iter().enumerate())
            .filter(|&(i, _)| !self.full || i != self.focus)
            .map(|(i, (_, r))| (i, seen(*r)))
            .collect();
        if self.full && self.focus < self.blocks.len() {
            placed.push((self.focus, [0., 0., 1., 1.]));
        }
        placed
    }

    /// No block at all (the docs' Empty layout), or every cell of the 12×6 grid belongs to exactly
    /// one block, and no block is empty or sticks out (a saved layout read back is checked with it).
    pub fn tiles(&self) -> bool {
        let inside =
            |at: u8, len: u8, max: u8| len > 0 && at.checked_add(len).is_some_and(|e| e <= max);
        if !(self.blocks.iter()).all(|(_, r)| inside(r.x, r.w, COLS) && inside(r.y, r.h, ROWS)) {
            return false;
        }
        let mut cells = [[0u8; COLS as usize]; ROWS as usize];
        for (_, r) in &self.blocks {
            for y in r.y..r.y + r.h {
                for x in r.x..r.x + r.w {
                    cells[y as usize][x as usize] = cells[y as usize][x as usize].saturating_add(1);
                }
            }
        }
        self.blocks.is_empty() || cells.iter().flatten().all(|&n| n == 1)
    }
}

/// `r` grown by `by` cells on side `dir` (shrunk when negative).
fn stretch(r: Rect, dir: Dir, by: i8) -> Rect {
    let add = |v: u8, by: i8| v.wrapping_add_signed(by);
    match dir {
        Dir::Left => Rect {
            x: add(r.x, -by),
            w: add(r.w, by),
            ..r
        },
        Dir::Right => Rect {
            w: add(r.w, by),
            ..r
        },
        Dir::Up => Rect {
            y: add(r.y, -by),
            h: add(r.h, by),
            ..r
        },
        Dir::Down => Rect {
            h: add(r.h, by),
            ..r
        },
    }
}

fn opposite(d: Dir) -> Dir {
    match d {
        Dir::Left => Dir::Right,
        Dir::Right => Dir::Left,
        Dir::Up => Dir::Down,
        Dir::Down => Dir::Up,
    }
}

/// The nine places `move` puts a block (blockodile.dev's tiling page): name, column and row of three.
pub const ZONES: [(&str, u8, u8); 9] = [
    ("top left", 0, 0),
    ("top", 1, 0),
    ("top right", 2, 0),
    ("left", 0, 1),
    ("center", 1, 1),
    ("right", 2, 1),
    ("bottom left", 0, 2),
    ("bottom", 1, 2),
    ("bottom right", 2, 2),
];

/// A `w`×`h` rect in zone (`col`, `row`): against the grid's edge on that side, else centred
/// (rounded down). It may not fit: `move_partner` says so.
pub fn zone_rect(col: u8, row: u8, w: u8, h: u8) -> Rect {
    let at = |i: u8, len: u8, max: u8| {
        [0, max.saturating_sub(len) / 2, max.saturating_sub(len)][usize::from(i)]
    };
    Rect {
        x: at(col, w, COLS),
        y: at(row, h, ROWS),
        w,
        h,
    }
}

/// A rect as fractions of the grid: x, y, width, height.
pub fn frac(r: Rect) -> [f32; 4] {
    let (c, w) = (f32::from(COLS), f32::from(ROWS));
    [
        f32::from(r.x) / c,
        f32::from(r.y) / w,
        f32::from(r.w) / c,
        f32::from(r.h) / w,
    ]
}

/// The place `t` of the way from `a` to `b` (0 to 1).
pub fn between(a: [f32; 4], b: [f32; 4], t: f32) -> [f32; 4] {
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t)
}

/// Where each block is placed (by what it shows, so a swap is a move) and where the running glide
/// started. A change of layout starts a new glide from where the blocks are drawn at that moment, so
/// a second change mid-glide doesn't make them jump.
pub struct Glide<T> {
    pub at: HashMap<T, [f32; 4]>,
    pub from: HashMap<T, [f32; 4]>,
}

impl<T> Default for Glide<T> {
    fn default() -> Self {
        Glide {
            at: HashMap::new(),
            from: HashMap::new(),
        }
    }
}

impl<T: Clone + Eq + Hash> Glide<T> {
    /// Takes this frame's places, `t` being how far the running glide has got (eased, 1 when done):
    /// true when the layout changed, which starts a new glide.
    pub fn track(&mut self, g: &Grid<T>, t: f32) -> bool {
        let at: HashMap<T, [f32; 4]> = (g.placed().into_iter())
            .map(|(i, r)| (g.blocks[i].0.clone(), r))
            .collect();
        if at == self.at {
            return false;
        }
        self.from = (self.at.keys())
            .filter_map(|b| Some((b.clone(), self.drawn(b, t)?)))
            .collect();
        self.at = at;
        true
    }

    /// Where block `b` is drawn `t` of the way through the glide; one with no old place sits at its
    /// new one (it fades in instead). None when it isn't placed.
    pub fn drawn(&self, b: &T, t: f32) -> Option<[f32; 4]> {
        let to = *self.at.get(b)?;
        Some(self.from.get(b).map_or(to, |f| between(*f, to, t)))
    }

    pub fn fading(&self, b: &T) -> bool {
        !self.from.contains_key(b)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(x: u8, y: u8, w: u8, h: u8) -> Rect {
        Rect { x, y, w, h }
    }

    fn grid<T>(blocks: Vec<(T, Rect)>, focus: usize) -> Grid<T> {
        Grid {
            blocks,
            focus,
            full: false,
            zoom: 0,
        }
    }

    /// a on the left half; b over c on the right.
    fn a_b_over_c() -> Grid<char> {
        grid(
            vec![
                ('a', rect(0, 0, 6, 6)),
                ('b', rect(6, 0, 6, 3)),
                ('c', rect(6, 3, 6, 3)),
            ],
            0,
        )
    }

    #[test]
    fn a_block_can_give_its_room_only_to_the_one_right_above_it() {
        let g = a_b_over_c();
        assert_eq!(g.above(2), Some(1), "c sits under b, on the same columns");
        assert_eq!(g.above(1), None, "b isn't on the bottom edge");
        assert_eq!(g.above(0), None, "a has nothing above it");
        assert_eq!(g.above(9), None, "no such block");
        let wide = grid(
            vec![
                ('a', rect(0, 0, 6, 3)),
                ('b', rect(6, 0, 6, 3)),
                ('c', rect(0, 3, 12, 3)),
            ],
            0,
        );
        assert_eq!(
            wide.above(2),
            None,
            "two blocks over it: neither fills its room"
        );
    }

    #[test]
    fn a_split_halves_the_focused_block_and_focuses_the_new_half() {
        let mut g = Grid::new('a');
        assert!(g.split('b'));
        assert_eq!(g.blocks, [('a', rect(0, 0, 6, 6)), ('b', rect(6, 0, 6, 6))]);
        assert_eq!(g.focus, 1);
        assert!(g.split('c')); // 6×6 is as wide as tall: side by side
        assert_eq!(
            g.blocks[1..],
            [('b', rect(6, 0, 3, 6)), ('c', rect(9, 0, 3, 6))]
        );
        assert!(g.split('d')); // 3×6 is taller than wide: one above the other
        assert_eq!(
            g.blocks[2..],
            [('c', rect(9, 0, 3, 3)), ('d', rect(9, 3, 3, 3))]
        );
        assert!(g.tiles());
    }

    #[test]
    fn a_module_takes_its_size_along_the_split_at_most_half() {
        let mut g = Grid::new('t');
        assert!(g.split_sized('m', Some((4, 3))));
        assert_eq!(
            g.blocks,
            [('t', rect(0, 0, 8, 6)), ('m', rect(8, 0, 4, 6))],
            "wide: its w"
        );
        g.focus_at(1);
        assert!(
            g.split_sized('n', Some((4, 2))),
            "4×6 is tall: stacked, its h"
        );
        assert_eq!(
            g.blocks[1..],
            [('m', rect(8, 0, 4, 4)), ('n', rect(8, 4, 4, 2))]
        );
        let mut g = Grid::new('t');
        assert!(g.split_sized('m', Some((10, 6))));
        assert_eq!(
            g.blocks[1].1,
            rect(6, 0, 6, 6),
            "never more than half: the old keeps its share"
        );
        let mut g = Grid::new('t');
        assert!(g.split_sized('m', None));
        assert_eq!(g.blocks[1].1, rect(6, 0, 6, 6), "no size: halves");
    }

    #[test]
    fn the_old_half_keeps_the_odd_cell_and_one_cell_is_not_split() {
        let mut g = Grid::new(0);
        let mut n = 1;
        while g.split(n) {
            n += 1;
        }
        let rects: Vec<_> = g.blocks.iter().map(|b| b.1).collect();
        assert_eq!(
            rects,
            [
                rect(0, 0, 6, 6),
                rect(6, 0, 3, 6),
                rect(9, 0, 3, 3),
                rect(9, 3, 2, 3),
                rect(11, 3, 1, 2),
                rect(11, 5, 1, 1)
            ]
        );
    }

    #[test]
    fn can_split_says_what_split_does() {
        for w in 1..=COLS {
            for h in 1..=ROWS {
                let mut g = Grid::new('a');
                g.blocks[0].1 = rect(0, 0, w, h);
                assert_eq!(g.can_split(), g.clone().split('b'), "{w}×{h}");
            }
        }
    }

    #[test]
    fn focus_moves_to_the_neighbour_sharing_most_of_the_edge() {
        let mut g = a_b_over_c();
        assert!(
            g.focus(Dir::Right),
            "b and c share 3 rows each with a: the top one wins"
        );
        assert_eq!(g.blocks[g.focus].0, 'b');
        assert!(g.focus(Dir::Down));
        assert_eq!(g.blocks[g.focus].0, 'c');
        assert!(g.focus(Dir::Left));
        assert_eq!(g.blocks[g.focus].0, 'a');
        assert!(!g.focus(Dir::Left), "nothing left of the left edge");
        let g = grid(
            vec![
                ('a', rect(0, 0, 6, 6)),
                ('b', rect(6, 0, 6, 2)),
                ('c', rect(6, 2, 6, 4)),
            ],
            0,
        );
        assert_eq!(
            g.neighbour(Dir::Right),
            Some(2),
            "c shares 4 rows, b only 2"
        );
        let g = grid(
            vec![
                ('a', rect(0, 0, 6, 6)),
                ('b', rect(6, 0, 6, 3)),
                ('c', rect(9, 3, 3, 3)),
                ('d', rect(6, 3, 3, 3)),
            ],
            1,
        );
        assert_eq!(
            g.neighbour(Dir::Down),
            Some(3),
            "a tie goes to the left one, wherever it is listed"
        );
    }

    #[test]
    fn a_click_can_t_focus_a_block_that_went() {
        let mut g = a_b_over_c();
        assert!(!g.focus_at(3));
        assert_eq!(g.focus, 0);
        assert!(g.focus_at(2));
    }

    #[test]
    fn a_swap_trades_places_and_sizes_and_focus_follows() {
        let mut g = a_b_over_c();
        assert!(g.swap(Dir::Right));
        let at = |c: char| g.blocks.iter().find(|(b, _)| *b == c).unwrap().1;
        assert_eq!((at('a'), at('b')), (rect(6, 0, 6, 3), rect(0, 0, 6, 6)));
        assert_eq!(g.blocks[g.focus].0, 'a');
        assert!(g.tiles());
    }

    #[test]
    fn a_removed_block_s_neighbours_grow_into_its_place() {
        let mut g = a_b_over_c();
        g.focus = 2;
        assert_eq!(g.remove(), Some('c')); // a reaches above c: b grows down instead
        assert_eq!(g.blocks, [('a', rect(0, 0, 6, 6)), ('b', rect(6, 0, 6, 6))]);
        assert_eq!(g.blocks[g.focus].0, 'b');
        g.focus = 0;
        assert_eq!(g.remove(), Some('a')); // b grows left over a's place
        assert_eq!(g.blocks, [('b', rect(0, 0, 12, 6))]);
        assert_eq!(g.remove(), Some('b'), "the last block goes too");
        assert!(g.blocks.is_empty() && g.tiles());
        assert_eq!(g.remove(), None);
    }

    #[test]
    fn an_empty_grid_s_first_block_takes_all_of_it() {
        let mut g = Grid::new('a');
        g.toggle_full();
        g.remove();
        assert_eq!((g.focus, g.full, g.zoom), (0, false, 0));
        g.toggle_full();
        assert!(!g.full, "nothing to show alone");
        assert!(g.placed().is_empty() && g.neighbour(Dir::Left).is_none());
        assert!(!g.zoom_step(true) && !g.zoomed());
        assert!(g.can_split());
        assert!(
            g.split_sized('b', Some((4, 3))),
            "a module's size can't apply: there's no half"
        );
        assert_eq!(g.blocks, [('b', ALL)]);
        assert_eq!(g.focus, 0);
    }

    #[test]
    fn left_and_up_grow_first() {
        let mut g = grid(
            vec![
                ('a', rect(0, 0, 4, 6)),
                ('b', rect(4, 0, 4, 6)),
                ('c', rect(8, 0, 4, 6)),
            ],
            1,
        );
        g.remove();
        assert_eq!(g.blocks, [('a', rect(0, 0, 8, 6)), ('c', rect(8, 0, 4, 6))]);
        let mut g = grid(
            vec![
                ('a', rect(0, 0, 6, 3)),
                ('b', rect(6, 0, 6, 3)),
                ('c', rect(0, 3, 6, 3)),
                ('d', rect(6, 3, 6, 3)),
            ],
            3,
        );
        g.remove();
        assert_eq!(
            g.blocks[2],
            ('c', rect(0, 3, 12, 3)),
            "c, left of d, grows over it"
        );
    }

    #[test]
    fn closing_a_block_just_split_off_gives_its_place_back() {
        // The terminal, then two blocks one over the other beside it.
        let mut g = grid(
            vec![
                ('s', rect(0, 0, 7, 6)),
                ('n', rect(7, 0, 5, 3)),
                ('q', rect(7, 3, 5, 3)),
            ],
            0,
        );
        let before = g.clone();
        g.split('x');
        g.remove();
        assert_eq!(g, before);
    }

    #[test]
    fn a_pinwheel_s_middle_block_can_still_be_closed() {
        // Every neighbour of 6 reaches past one of its edges: the top-left block takes its place instead.
        let mut g = grid(
            vec![
                (0, rect(0, 0, 6, 6)),
                (1, rect(6, 0, 3, 3)),
                (2, rect(6, 3, 2, 3)),
                (3, rect(8, 5, 4, 1)),
                (4, rect(9, 0, 2, 3)),
                (5, rect(11, 0, 1, 5)),
                (6, rect(8, 3, 3, 2)),
            ],
            6,
        );
        assert!(g.tiles());
        assert_eq!(g.remove(), Some(6));
        assert!(g.tiles());
        assert!(
            g.blocks
                .iter()
                .any(|&(b, r)| b == 0 && r == rect(8, 3, 3, 2)),
            "0 took 6's place"
        );
        let mut g = grid(
            vec![
                ('a', rect(0, 0, 7, 6)),
                ('b', rect(7, 0, 3, 3)),
                ('c', rect(10, 0, 2, 5)),
                ('d', rect(9, 5, 3, 1)),
                ('e', rect(7, 3, 2, 3)),
                ('f', rect(9, 3, 1, 2)),
            ],
            5,
        );
        assert_eq!(g.remove(), Some('f'));
        assert!(g.tiles());
    }

    #[test]
    fn removing_another_block_keeps_focus_where_it_was() {
        let mut g = a_b_over_c();
        g.toggle_full();
        assert_eq!(g.remove_at(2), Some('c'));
        assert_eq!(g.blocks[g.focus].0, 'a');
        assert!(g.full, "a's fullscreen goes on");
        assert_eq!(g.remove_at(0), Some('a'));
        assert_eq!(g.blocks[g.focus].0, 'b');
        assert!(!g.full, "the fullscreen block is gone");
        let mut g = a_b_over_c();
        g.focus = 2;
        assert_eq!(g.remove_at(0), Some('a'));
        assert_eq!(
            g.blocks[g.focus].0, 'c',
            "an earlier block going doesn't move focus off c"
        );
    }

    #[test]
    fn any_mix_of_steps_keeps_the_grid_tiled_and_every_block_closable() {
        let dirs = [Dir::Left, Dir::Right, Dir::Up, Dir::Down];
        for start in 0..300u32 {
            let mut g = Grid::new(0u32);
            let mut seed = start;
            for n in 1..400 {
                seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
                let dir = dirs[(seed >> 8) as usize % 4];
                let len = g.blocks.len();
                match (seed >> 16) % 8 {
                    0 | 1 => {
                        g.split(n);
                    }
                    2 => {
                        g.focus(dir);
                    }
                    3 => {
                        g.swap(dir);
                    }
                    4 => assert_eq!(g.remove().is_some(), len > 0, "seed {start} step {n}"),
                    5 if len > 0 => {
                        let (i, focused) = ((seed >> 4) as usize % len, g.blocks[g.focus].0);
                        let removed = g.remove_at(i);
                        assert!(removed.is_some(), "seed {start} step {n}");
                        if removed.is_some_and(|b| b != focused) {
                            assert_eq!(g.blocks[g.focus].0, focused, "seed {start} step {n}");
                        }
                    }
                    6 if len > 0 => {
                        let i = (seed >> 4) as usize % len;
                        let h = [Dir::Left, Dir::Right][(seed & 1) as usize];
                        let v = [Dir::Up, Dir::Down][(seed >> 1 & 1) as usize];
                        let to = (
                            (seed >> 9) as u8 % (COLS + 1),
                            (seed >> 13) as u8 % (ROWS + 1),
                        );
                        g.drag_corner(i, (h, v), to);
                    }
                    _ => g.toggle_full(),
                }
                assert!(g.tiles(), "seed {start} step {n}: {:?}", g.blocks);
                assert!(g.focus < g.blocks.len().max(1) && !(g.full && g.blocks.is_empty()));
            }
        }
    }

    fn places<T>(g: &Grid<T>) -> Vec<Rect> {
        g.blocks.iter().map(|(_, r)| *r).collect()
    }

    #[test]
    fn a_corner_pulled_out_takes_clean_slices_off_the_neighbours() {
        let mut g = a_b_over_c();
        assert!(
            g.drag_corner(0, (Dir::Right, Dir::Down), (8, 6)),
            "a's bottom-right corner"
        );
        assert_eq!(
            places(&g),
            [rect(0, 0, 8, 6), rect(8, 0, 4, 3), rect(8, 3, 4, 3)],
            "b and c each lose two columns; the bottom is the grid's edge"
        );
        assert!(
            !g.drag_corner(0, (Dir::Right, Dir::Down), (8, 6)),
            "already there"
        );
        // b's bottom-left: its left edge would cut a through the middle, its bottom gives c a row.
        assert!(g.drag_corner(1, (Dir::Left, Dir::Down), (10, 2)));
        assert_eq!(places(&g)[1..], [rect(8, 0, 4, 2), rect(8, 2, 4, 4)]);
        assert_eq!(g.focus, 0, "a drag moves no focus");
        let mut g = grid(vec![(0, rect(0, 0, 6, 6)), (1, rect(6, 0, 6, 6))], 0);
        assert!(
            g.drag_corner(1, (Dir::Left, Dir::Up), (2, 0)),
            "a top-left corner"
        );
        assert_eq!(places(&g), [rect(0, 0, 2, 6), rect(2, 0, 10, 6)]);
        assert!(g.tiles());
    }

    #[test]
    fn a_neighbour_that_would_be_cut_through_the_middle_blocks_the_resize() {
        // a over c on the left, b the whole right half: a growing right would cut b in two.
        let mut g = grid(
            vec![
                ('a', rect(0, 0, 6, 3)),
                ('c', rect(0, 3, 6, 3)),
                ('b', rect(6, 0, 6, 6)),
            ],
            0,
        );
        let before = places(&g);
        assert!(!g.drag_corner(0, (Dir::Right, Dir::Down), (8, 3)));
        assert_eq!(
            places(&g),
            before,
            "a keeps its last good size, c is untouched"
        );
        // b shrinking from the left gives a and c a column each: both lie within its edge.
        assert!(g.drag_corner(2, (Dir::Left, Dir::Up), (7, 0)));
        assert_eq!(
            places(&g),
            [rect(0, 0, 7, 3), rect(0, 3, 7, 3), rect(7, 0, 5, 6)]
        );
    }

    #[test]
    fn a_block_is_never_pulled_below_one_cell_or_past_the_grid() {
        let mut g = Grid::new(0);
        assert!(
            !g.drag_corner(0, (Dir::Right, Dir::Down), (6, 3)),
            "every edge is the grid's"
        );
        g.split(1);
        assert!(g.drag_corner(0, (Dir::Right, Dir::Down), (12, 6)));
        assert_eq!(g.blocks[1].1.w, 1, "as far as it goes");
        assert!(g.drag_corner(0, (Dir::Right, Dir::Down), (0, 6)));
        assert_eq!(g.blocks[0].1.w, 1, "and back to one cell");
        assert!(g.tiles());
    }

    #[test]
    fn the_fullscreen_block_is_drawn_last_over_the_whole_grid() {
        let mut g = a_b_over_c();
        assert_eq!(
            g.placed(),
            [
                (0, frac(rect(0, 0, 6, 6))),
                (1, frac(rect(6, 0, 6, 3))),
                (2, frac(rect(6, 3, 6, 3)))
            ]
        );
        g.focus = 1;
        g.toggle_full();
        assert_eq!(
            g.placed(),
            [
                (0, frac(rect(0, 0, 6, 6))),
                (2, frac(rect(6, 3, 6, 3))),
                (1, [0., 0., 1., 1.])
            ]
        );
    }

    #[test]
    fn a_move_changes_every_side_by_its_own_measure() {
        // The terminal's odd 7 columns gliding to the Queue's place: x, y, w and h all change.
        let (a, b) = (frac(rect(0, 0, 7, 6)), frac(rect(7, 3, 5, 3)));
        assert_eq!(between(a, b, 0.), [0., 0., 7. / 12., 1.]);
        assert_eq!(between(a, b, 1.), [7. / 12., 0.5, 5. / 12., 0.5]);
        let [x, y, w, h] = between(a, b, 0.5);
        let near = |p: f32, q: f32| (p - q).abs() < 1e-6;
        assert!(
            near(x, 3.5 / 12.) && near(y, 0.25) && near(w, 0.5) && near(h, 0.75),
            "{x} {y} {w} {h}"
        );
    }

    #[test]
    fn a_frame_with_the_same_layout_starts_no_glide() {
        let (g, mut m) = (a_b_over_c(), Glide::default());
        assert!(m.track(&g, 1.));
        assert!(m.fading(&'a'), "the first frame fades every block in");
        assert!(!m.track(&g, 1.), "a redraw doesn't restart it");
        assert!(m.fading(&'a'));
    }

    #[test]
    fn a_swap_glides_each_block_from_its_old_place() {
        let (mut g, mut m) = (a_b_over_c(), Glide::default());
        m.track(&g, 1.);
        g.swap(Dir::Right);
        assert!(m.track(&g, 1.));
        assert_eq!(
            (m.from[&'a'], m.at[&'a']),
            (frac(rect(0, 0, 6, 6)), frac(rect(6, 0, 6, 3)))
        );
        assert_eq!(
            (m.from[&'b'], m.at[&'b']),
            (frac(rect(6, 0, 6, 3)), frac(rect(0, 0, 6, 6)))
        );
        assert_eq!(m.from[&'c'], m.at[&'c'], "c stays put");
        assert_eq!(m.drawn(&'a', 0.), Some(frac(rect(0, 0, 6, 6))));
        assert_eq!(m.drawn(&'a', 1.), Some(frac(rect(6, 0, 6, 3))));
    }

    #[test]
    fn a_second_change_mid_glide_starts_where_the_blocks_are() {
        let (mut g, mut m) = (a_b_over_c(), Glide::default());
        m.track(&g, 1.);
        g.swap(Dir::Right);
        m.track(&g, 1.);
        g.swap(Dir::Left); // back, halfway through the first glide
        m.track(&g, 0.5);
        assert_eq!(
            m.from[&'a'],
            between(frac(rect(0, 0, 6, 6)), frac(rect(6, 0, 6, 3)), 0.5)
        );
    }

    #[test]
    fn a_split_s_new_half_fades_in_and_fullscreen_grows_from_its_cells() {
        let (mut g, mut m) = (a_b_over_c(), Glide::default());
        m.track(&g, 1.);
        g.split('d');
        m.track(&g, 1.);
        assert!(m.fading(&'d'));
        assert_eq!(
            (m.from[&'a'], m.at[&'a']),
            (frac(rect(0, 0, 6, 6)), frac(rect(0, 0, 3, 6)))
        );
        g.toggle_full();
        m.track(&g, 1.);
        assert_eq!(
            (m.from[&'d'], m.at[&'d']),
            (frac(rect(3, 0, 3, 6)), [0., 0., 1., 1.])
        );
        assert_eq!(m.from[&'a'], m.at[&'a'], "the blocks beneath stay put");
    }

    #[test]
    fn fullscreen_keeps_the_layout_and_a_split_ends_it() {
        let mut g = Grid::new('a');
        g.split('b');
        let before = g.blocks.clone();
        g.toggle_full();
        assert!(g.full);
        assert_eq!(g.blocks, before);
        g.split('c');
        assert!(!g.full);
    }

    #[test]
    fn zoom_goes_to_the_focused_block_s_half_then_to_the_block_and_back_out() {
        let mut g = a_b_over_c();
        g.focus = 2;
        assert_eq!(g.view_at(g.zoom), rect(0, 0, 12, 6));
        assert!(g.zoom_step(true));
        assert_eq!(g.view_at(g.zoom), rect(6, 0, 6, 6), "the right half");
        assert!(g.zoom_step(true));
        assert_eq!(g.view_at(g.zoom), rect(6, 3, 6, 3), "c itself");
        assert!(!g.zoom_step(true), "no further in");
        assert!(g.zoom_step(false));
        assert!(g.zoom_step(false));
        assert_eq!(g.zoom, 0);
        assert!(!g.zoom_step(false), "the overview is as far out as it goes");
    }

    #[test]
    fn a_level_that_shows_the_same_cells_is_skipped() {
        // a is the whole left half: its half and itself look the same.
        let mut g = a_b_over_c();
        assert!(g.zoom_step(true));
        assert_eq!(g.zoom, 1);
        assert!(!g.zoom_step(true), "a already fills the view");
        // A block as wide as the grid: its half is the whole grid, so zoom in goes to the block.
        let mut g = grid(vec![('a', rect(0, 0, 12, 3)), ('b', rect(0, 3, 12, 3))], 0);
        assert!(g.zoom_step(true));
        assert_eq!((g.zoom, g.view_at(g.zoom)), (2, rect(0, 0, 12, 3)));
        assert!(g.zoom_step(false));
        assert_eq!(g.zoom, 0, "and zoom out comes straight back");
    }

    #[test]
    fn a_block_straddling_the_middle_takes_the_half_its_centre_is_in_widened_to_hold_it() {
        let g = grid(
            vec![
                ('a', rect(0, 0, 4, 6)),
                ('b', rect(4, 0, 5, 6)),
                ('c', rect(9, 0, 3, 6)),
            ],
            1,
        );
        assert_eq!(
            g.view_at(1),
            rect(4, 0, 8, 6),
            "centre 6.5: the right half, from x 4"
        );
    }

    #[test]
    fn zoomed_blocks_are_drawn_on_the_view_and_focus_slides_it_at_the_same_level() {
        let mut g = a_b_over_c();
        g.focus = 1;
        g.zoom_step(true);
        g.zoom_step(true);
        assert_eq!(g.zoom, 2);
        let at = |g: &Grid<char>, i: usize| g.placed().into_iter().find(|p| p.0 == i).unwrap().1;
        assert_eq!(at(&g, 1), [0., 0., 1., 1.], "b fills the area");
        assert_eq!(at(&g, 2), [0., 1., 1., 1.], "c just below it, out of view");
        assert_eq!(at(&g, 0), [-1., 0., 1., 2.]);
        assert!(g.in_view(1) && !g.in_view(0) && !g.in_view(2));
        assert!(g.focus(Dir::Down));
        assert_eq!((g.zoom, at(&g, 2)), (2, [0., 0., 1., 1.]), "c is shown now");
        assert!(g.in_view(2) && !g.in_view(1));
    }

    #[test]
    fn a_split_while_zoomed_keeps_both_halves_in_view() {
        let mut g = a_b_over_c();
        g.focus = 1;
        g.zoom_step(true);
        g.zoom_step(true);
        assert!(g.split('d'));
        assert_eq!(g.zoom, 1, "out to b's half, which holds both");
        assert!(g.in_view(1) && g.in_view(3));
        // b straddles the middle; d's half doesn't hold b, so only the overview does.
        let mut g = grid(
            vec![
                ('a', rect(0, 0, 3, 6)),
                ('b', rect(3, 0, 6, 6)),
                ('c', rect(9, 0, 3, 6)),
            ],
            1,
        );
        g.zoom_step(true);
        assert!(g.split('d'));
        assert_eq!(g.zoom, 0);
    }

    #[test]
    fn a_level_showing_the_whole_grid_isn_t_zoomed() {
        let mut g = grid(
            vec![
                ('a', rect(0, 0, 6, 3)),
                ('b', rect(6, 0, 6, 3)),
                ('c', rect(0, 3, 12, 3)),
            ],
            0,
        );
        g.zoom_step(true);
        assert!(g.zoomed());
        g.focus(Dir::Down);
        assert_eq!(g.zoom, 1);
        assert!(!g.zoomed(), "c's half is the whole grid");
    }

    #[test]
    fn a_planted_zoom_level_is_harmless() {
        let mut g = a_b_over_c();
        g.zoom = u8::MAX;
        assert_eq!(g.next_zoom(true), None);
        assert!(g.zoom_step(false));
        assert!(g.in_view(0));
    }

    #[test]
    fn the_zones_sit_against_their_edges_or_centred() {
        let at = |zone: &str, w, h| {
            let (_, col, row) = ZONES.into_iter().find(|z| z.0 == zone).unwrap();
            zone_rect(col, row, w, h)
        };
        assert_eq!(
            at("top right", 4, 3),
            rect(8, 0, 4, 3),
            "the docs' 4×3 at 9,1"
        );
        assert_eq!(at("center", 5, 3), rect(3, 1, 5, 3), "odd room rounds down");
        assert_eq!(at("bottom left", 6, 2), rect(0, 4, 6, 2));
        assert_eq!(
            at("left", 20, 9),
            rect(0, 0, 20, 9),
            "too big: the move refuses it"
        );
    }

    #[test]
    fn a_move_swaps_rects_with_the_block_exactly_there() {
        let mut g = a_b_over_c();
        // c (bottom right, 6×3) to the top right: b is exactly there.
        assert_eq!(g.move_partner(2, rect(6, 0, 6, 3)), Ok(1));
        assert!(g.move_to(2, rect(6, 0, 6, 3)).is_ok());
        assert_eq!(
            (g.blocks[1].1, g.blocks[2].1),
            (rect(6, 3, 6, 3), rect(6, 0, 6, 3))
        );
        assert_eq!(g.focus, 0, "focus stays");
        // With a size: b becomes the whole left half, a takes b's place.
        assert!(g.move_to(1, rect(0, 0, 6, 6)).is_ok());
        assert_eq!(
            (g.blocks[0].1, g.blocks[1].1),
            (rect(6, 3, 6, 3), rect(0, 0, 6, 6))
        );
        assert!(g.tiles());
    }

    #[test]
    fn a_move_that_would_leave_a_gap_doesn_t_land() {
        let mut g = a_b_over_c();
        let before = g.clone();
        assert_eq!(
            g.move_to(1, rect(0, 0, 6, 3)),
            Err("no block exactly there to swap with")
        );
        assert_eq!(g.move_to(1, rect(6, 0, 6, 3)), Err("already there"));
        assert_eq!(
            g.move_to(1, rect(8, 0, 6, 3)),
            Err("doesn't fit the 12×6 grid")
        );
        assert_eq!(
            g.move_to(1, rect(0, 0, 0, 3)),
            Err("doesn't fit the 12×6 grid")
        );
        assert_eq!(g, before);
    }

    #[test]
    fn zoom_ends_fullscreen() {
        let mut g = a_b_over_c();
        g.focus = 1;
        g.toggle_full();
        assert!(g.zoom_step(true));
        assert!(!g.full);
    }

    #[test]
    fn a_grid_saved_before_zoom_reads_back_unzoomed() {
        let g: Grid<char> = serde_json::from_str(
            r#"{"blocks": [["a", {"x": 0, "y": 0, "w": 12, "h": 6}]], "focus": 0, "full": false}"#,
        )
        .unwrap();
        assert_eq!(g.zoom, 0);
    }
}
