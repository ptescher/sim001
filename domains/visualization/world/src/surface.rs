//! What an aircraft comes down on: the first surface it meets, as it is drawn.
//!
//! [`terrain::ground_height`] is the shape of the land, exact at every point. What is drawn is not
//! quite that: the land is a mesh of triangles, up to 6 m across on the far mountains, and other
//! things lie on it: the lake's water or its ice, and in winter the snow that has bridged the
//! stream, the snow over the railway's track and the plough's banks, and the clubhouse's floor. An aircraft must stop at what
//! the pilot sees, so the physics asks [`height`] here, and the renderer draws from the same
//! functions ([`Chunk::vertex`], `stream::covered`, `railway::laid`, `snowbanks::bank`).

use crate::terrain::{self, WATER_LEVEL, ground_height};
use glam::Vec3;
use std::cell::RefCell;

/// The terrain is this many chunks across: odd, so the field sits in the middle of the centre one.
pub const CHUNKS: i32 = 9;
/// A chunk's mesh cells along each side, per ring (Chebyshev distance from the centre chunk).
/// Each ring's count divides the next-inner ring's, so shared chunk edges line up vertex
/// for vertex and can be stitched watertight (no skirts, which the ray tracer would see).
pub const RING_CELLS: [usize; 5] = [384, 192, 192, 96, 96];

/// A chunk of the terrain's mesh: `cells` by `cells` squares of two triangles each, from (x0, z0).
#[derive(Clone, Copy, Debug)]
pub struct Chunk {
    pub x0: f32,
    pub z0: f32,
    pub size: f32,
    pub cells: usize,
    /// The cells of the chunks beside it, at its low z, high z, low x and high x edge (0: none).
    pub neighbours: [usize; 4],
    /// Which chunk it is, from the centre one.
    at: (i32, i32),
}

impl Chunk {
    /// The chunk `ci` chunks along x and `cj` along z from the centre one.
    pub fn at(ci: i32, cj: i32) -> Chunk {
        let size = 2.0 * terrain::half_size() / CHUNKS as f32;
        let half = CHUNKS / 2;
        let cells = |a: i32, b: i32| {
            if a.abs() > half || b.abs() > half { 0 } else { RING_CELLS[(a.abs().max(b.abs()) as usize).min(4)] }
        };
        Chunk {
            x0: (ci as f32 - 0.5) * size,
            z0: (cj as f32 - 0.5) * size,
            size,
            cells: cells(ci, cj),
            neighbours: [cells(ci, cj - 1), cells(ci, cj + 1), cells(ci - 1, cj), cells(ci + 1, cj)],
            at: (ci, cj),
        }
    }

    /// The height of the vertex `i` cells along x and `j` along z. On an edge beside a coarser
    /// chunk it lies on that chunk's edge.
    pub fn vertex(&self, i: usize, j: usize) -> f32 {
        let ground = |i: usize, j: usize| {
            let (u, v) = (i as f32 / self.cells as f32, j as f32 / self.cells as f32);
            ground_height(self.x0 + u * self.size, self.z0 + v * self.size)
        };
        let [z0, z1, x0, x1] = self.neighbours;
        let edges =
            [(j == 0, z0, true), (j == self.cells, z1, true), (i == 0, x0, false), (i == self.cells, x1, false)];
        for (on_it, neighbour, along_x) in edges {
            if !on_it || neighbour == 0 || neighbour >= self.cells {
                continue;
            }
            let r = self.cells / neighbour;
            let k = if along_x { i } else { j };
            let m = k % r;
            if m != 0 {
                let end = |k: usize| if along_x { ground(k, j) } else { ground(i, k) };
                let (a, b) = (end(k - m), end(k - m + r));
                return a + (b - a) * (m as f32 / r as f32);
            }
        }
        ground(i, j)
    }

    /// The height of the mesh at (x, z), which is in this chunk.
    fn height(&self, x: f32, z: f32) -> f32 {
        let n = self.cells;
        let along = |p: f32, p0: f32| {
            let k = ((p - p0) / self.size * n as f32).clamp(0.0, n as f32);
            let i = (k as usize).min(n - 1);
            (i, k - i as f32)
        };
        let ((i, u), (j, v)) = (along(x, self.x0), along(z, self.z0));
        let at = |i: usize, j: usize| self.remembered(i, j);
        // The square's two triangles meet along the diagonal from (i + 1, j) to (i, j + 1).
        let (b, c) = (at(i + 1, j), at(i, j + 1));
        if u + v <= 1.0 {
            let a = at(i, j);
            a + (b - a) * u + (c - a) * v
        } else {
            let d = at(i + 1, j + 1);
            d + (c - d) * (1.0 - u) + (b - d) * (1.0 - v)
        }
    }

    /// [`Chunk::vertex`], remembered: an aircraft asks for the same few vertices again and again.
    fn remembered(&self, i: usize, j: usize) -> f32 {
        const SLOTS: usize = 1024;
        thread_local!(static SEEN: RefCell<Vec<(u64, f32)>> = RefCell::new(vec![(u64::MAX, 0.0); SLOTS]));
        let chunk = (self.at.0 + 8) as u64 * 32 + (self.at.1 + 8) as u64;
        let key = (chunk << 32) | ((i as u64) << 16) | j as u64;
        let slot = (key.wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 54) as usize;
        SEEN.with(|s| {
            let (k, h) = s.borrow()[slot];
            if k == key {
                return h;
            }
            let h = self.vertex(i, j);
            s.borrow_mut()[slot] = (key, h);
            h
        })
    }
}

/// The height of the land at (x, z) as it is drawn: on the triangles of its mesh.
pub fn drawn(x: f32, z: f32) -> f32 {
    let size = 2.0 * terrain::half_size() / CHUNKS as f32;
    let (ci, cj) = ((x / size).round(), (z / size).round());
    let half = (CHUNKS / 2) as f32;
    if !(ci.abs() <= half && cj.abs() <= half) {
        return ground_height(x, z);
    }
    Chunk::at(ci as i32, cj as i32).height(x, z)
}

/// The height at `x` of a section given by its points (across, up), left to right: none past its ends.
pub(crate) fn along_section(points: impl Iterator<Item = (f32, f32)>, x: f32) -> Option<f32> {
    let mut last: Option<(f32, f32)> = None;
    for (b, up) in points {
        if let Some((a, from)) = last
            && (a..=b).contains(&x)
        {
            return Some(from + (up - from) * (x - a) / (b - a).max(1e-6));
        }
        last = Some((b, up));
    }
    None
}

/// Whether the lakes are frozen: they carry an aircraft.
fn frozen() -> bool {
    terrain::real().is_none() && crate::environment::winter()
}

/// The height of the first surface at (x, z) that an aircraft coming down meets (m).
pub fn height(x: f32, z: f32) -> f32 {
    let land = drawn(x, z);
    if terrain::real().is_some() {
        return land.max(terrain::water_level());
    }
    if in_lake(x, z, land) {
        return WATER_LEVEL;
    }
    if !terrain::alpine() {
        return land;
    }
    if let Some(floor) = crate::clubhouse::floor(x, z) {
        return floor;
    }
    let winter = crate::environment::winter();
    let snow = if winter { [crate::stream::covered(x, z), crate::snowbanks::bank(x, z)] } else { [None; 2] };
    snow.into_iter().chain([crate::railway::laid(x, z, winter)]).flatten().fold(land, f32::max)
}

fn in_lake(x: f32, z: f32, land: f32) -> bool {
    land < WATER_LEVEL && terrain::lake_factor(x, z) < 1.6
}

/// The way up from that surface: over half a metre each way, as wide as a small aircraft.
pub fn normal(x: f32, z: f32) -> Vec3 {
    if crate::clubhouse::floor(x, z).is_some() {
        return Vec3::Y;
    }
    let e = 0.5;
    Vec3::new(height(x - e, z) - height(x + e, z), 2.0 * e, height(x, z - e) - height(x, z + e)).normalize()
}

/// Whether that surface is open water: an aircraft that touches it is lost.
pub fn is_water(x: f32, z: f32) -> bool {
    if terrain::real().is_some() {
        return terrain::is_water(x, z) || drawn(x, z) < terrain::water_level();
    }
    !frozen() && in_lake(x, z, drawn(x, z))
}
