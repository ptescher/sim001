//! What stands in a plane's way, in a grid over the ground: the physics looks at the few obstacles
//! beside the plane, not at the forest of 40 000 trees.

use crate::Obstacle;
use glam::Vec3;

/// The side of a cell (m): a few trees wide.
const CELL: f32 = 16.0;
/// Each obstacle is in the cells that it, and this much round it (m), touches: more than the reach of
/// any airframe, so that a plane has all it can touch in its own cell.
const MARGIN: f32 = 2.0;

/// The obstacles of a world. They do not move.
#[derive(Clone, Debug, Default)]
pub struct Obstacles {
    all: Vec<Obstacle>,
    /// The cells, row by row: `nx` along x and `nz` along z, from the cell `(x0, z0)`.
    x0: i32,
    z0: i32,
    nx: usize,
    nz: usize,
    /// Where each cell's part of `ids` starts, and the end of the last one's.
    starts: Vec<u32>,
    /// What each cell holds, as places in `all`, going up.
    ids: Vec<u32>,
}

fn cell(x: f32) -> i32 {
    (x / CELL).floor() as i32
}

impl Obstacles {
    /// An open field.
    pub const NONE: Obstacles = Obstacles { all: vec![], x0: 0, z0: 0, nx: 0, nz: 0, starts: vec![], ids: vec![] };

    pub fn new(all: Vec<Obstacle>) -> Self {
        if all.is_empty() {
            return Self::NONE;
        }
        let (mut lo, mut hi) = ((i32::MAX, i32::MAX), (i32::MIN, i32::MIN));
        for o in &all {
            let far = o.radius + MARGIN;
            lo = (lo.0.min(cell(o.pos.x - far)), lo.1.min(cell(o.pos.z - far)));
            hi = (hi.0.max(cell(o.pos.x + far)), hi.1.max(cell(o.pos.z + far)));
        }
        let ((x0, z0), nx, nz) = (lo, (hi.0 - lo.0 + 1) as usize, (hi.1 - lo.1 + 1) as usize);
        let mut cells: Vec<Vec<u32>> = vec![vec![]; nx * nz];
        for (id, o) in all.iter().enumerate() {
            let far = o.radius + MARGIN;
            for z in cell(o.pos.z - far)..=cell(o.pos.z + far) {
                for x in cell(o.pos.x - far)..=cell(o.pos.x + far) {
                    // (The corners of the square round a big building are not beside it.)
                    let (left, near) = (x as f32 * CELL, z as f32 * CELL);
                    let dx = o.pos.x - o.pos.x.clamp(left, left + CELL);
                    let dz = o.pos.z - o.pos.z.clamp(near, near + CELL);
                    if dx * dx + dz * dz <= far * far {
                        cells[(z - z0) as usize * nx + (x - x0) as usize].push(id as u32);
                    }
                }
            }
        }
        let mut starts = Vec::with_capacity(cells.len() + 1);
        let mut ids = vec![];
        for c in &cells {
            starts.push(ids.len() as u32);
            ids.extend_from_slice(c);
        }
        starts.push(ids.len() as u32);
        Self { all, x0, z0, nx, nz, starts, ids }
    }

    /// All of them, in the order they were given in.
    pub fn all(&self) -> &[Obstacle] {
        &self.all
    }

    /// Those that an aircraft at `pos` that reaches `reach` m round it can touch, seen from above,
    /// and a few beside them. They come in the order they were given in, so that the pushes of two trees
    /// always add up the same way, to the bit.
    pub fn near(&self, pos: Vec3, reach: f32) -> impl Iterator<Item = &Obstacle> {
        // An aircraft that reaches over the margin looks at them all.
        let (ids, rest) = if reach <= MARGIN { (self.cell_at(pos), &[][..]) } else { (&[][..], &self.all[..]) };
        ids.iter().map(|&i| &self.all[i as usize]).chain(rest)
    }

    /// What the cell under `pos` holds: nothing outside the grid.
    fn cell_at(&self, pos: Vec3) -> &[u32] {
        let (x, z) = (cell(pos.x) as i64 - self.x0 as i64, cell(pos.z) as i64 - self.z0 as i64);
        if !(0..self.nx as i64).contains(&x) || !(0..self.nz as i64).contains(&z) {
            return &[];
        }
        let i = z as usize * self.nx + x as usize;
        &self.ids[self.starts[i] as usize..self.starts[i + 1] as usize]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Shape;

    /// A number from 0 to 1, always the same ones.
    fn dice(seed: &mut u32) -> f32 {
        *seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (*seed >> 8) as f32 / (1 << 24) as f32
    }

    /// A kilometre of trees and big buildings, on both sides of the origin.
    fn town(seed: &mut u32) -> Vec<Obstacle> {
        (0..4000)
            .map(|i| {
                let pos = Vec3::new(dice(seed) * 1000.0 - 600.0, 0.0, dice(seed) * 1000.0 - 300.0);
                let (radius, shape) =
                    if i % 20 == 0 { (dice(seed) * 40.0, Shape::Solid) } else { (dice(seed) * 5.0, Shape::Conifer) };
                Obstacle { pos, radius, top: 10.0, bottom: -1.0, shape }
            })
            .collect()
    }

    /// The obstacles whose circle, `reach` wider, has `pos` in it.
    fn touching<'a>(all: impl Iterator<Item = &'a Obstacle>, pos: Vec3, reach: f32) -> Vec<Obstacle> {
        all.filter(|o| (pos - o.pos).with_y(0.0).length() < o.radius + reach).copied().collect()
    }

    /// Whatever a plane can touch is there, in the order of the list, also at the edge of the town, outside
    /// it, and for an aircraft that reaches further than the grid allows for.
    #[test]
    fn nothing_in_reach_is_left_out() {
        let mut seed = 7;
        let all = town(&mut seed);
        let grid = Obstacles::new(all.clone());
        let mut touched = 0;
        for i in 0..4000 {
            let pos = Vec3::new(dice(&mut seed) * 1200.0 - 700.0, 5.0, dice(&mut seed) * 1200.0 - 400.0);
            let reach = [0.0, 0.3, MARGIN, 9.0][i % 4];
            let want = touching(all.iter(), pos, reach);
            assert_eq!(touching(grid.near(pos, reach), pos, reach), want, "at {pos}, reaching {reach} m");
            touched += want.len();
        }
        assert!(touched > 1000, "the points are among the obstacles: {touched}");
    }

    /// The point of the grid: a plane looks at what is beside it, not at the whole town.
    #[test]
    fn a_plane_looks_only_at_what_is_beside_it() {
        let mut seed = 7;
        let grid = Obstacles::new(town(&mut seed));
        for _ in 0..1000 {
            let pos = Vec3::new(dice(&mut seed) * 1000.0 - 600.0, 5.0, dice(&mut seed) * 1000.0 - 300.0);
            for o in grid.near(pos, 0.3) {
                let away = (pos - o.pos).with_y(0.0).length() - o.radius;
                assert!(away < 2.0 * CELL, "an obstacle {away:.0} m away from {pos}");
            }
        }
    }

    #[test]
    fn an_open_field_has_none() {
        for field in [Obstacles::NONE, Obstacles::new(vec![])] {
            assert_eq!(field.near(Vec3::new(3.0, 1.0, -4.0), 0.3).count(), 0);
            assert_eq!(field.near(Vec3::NAN, 9.0).count(), 0);
        }
    }
}
