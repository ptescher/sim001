//! The banks of snow that the plough leaves along both edges of every street in winter: where they
//! run and how they are shaped, for the renderer that draws them and the physics that stops at them.

use crate::terrain::ground_height;
use crate::village::{self, STREET_HALF_WIDTH};
use glam::{Vec2, Vec3, Vec3Swizzles};
use std::collections::HashMap;
use std::sync::OnceLock;

/// How far out from the middle of a street the crest of its snow bank runs, and how high and wide
/// the bank is (m).
const BANK_OUT: f32 = STREET_HALF_WIDTH + 1.4;
pub const BANK_HIGH: f32 = 0.6;
pub const BANK_HALF_WIDTH: f32 = 0.9;
/// The banks are drawn from points this far apart along the street (m).
const BANK_STEP: f32 = 2.0;
/// A bank's feet stand this far under the ground (m).
pub const BANK_SINK: f32 = 0.05;
/// A bank's section, out from its crest: (across, up), as shares of its half width and its height.
pub const BANK_SECTION: [(f32, f32); 9] = [
    (-1.0, 0.0),
    (-0.8, 0.4),
    (-0.55, 0.75),
    (-0.28, 0.94),
    (0.0, 1.0),
    (0.28, 0.94),
    (0.55, 0.75),
    (0.8, 0.4),
    (1.0, 0.0),
];

/// The lines along which the snow banks run: along each edge of every street, broken where the
/// edge crosses paving (a junction, the square, the car park), a footpath, a farm track or a
/// house.
pub fn bank_lines() -> Vec<Vec<Vec3>> {
    let Some(v) = village::village() else { return vec![] };
    let mut lines = vec![];
    for street in polylines(&v.streets) {
        // Points every BANK_STEP along the street, and the way out from it at each.
        let mut along: Vec<(Vec2, Vec2)> = vec![];
        for w in street.windows(2) {
            let (a, b) = (w[0], w[1]);
            let n = (a.distance(b) / BANK_STEP).ceil().max(1.0) as usize;
            for k in 0..n {
                along.push((a.lerp(b, k as f32 / n as f32), Vec2::ZERO));
            }
        }
        along.push((*street.last().unwrap(), Vec2::ZERO));
        for i in 0..along.len() {
            let ahead = along[(i + 1).min(along.len() - 1)].0 - along[i.saturating_sub(1)].0;
            let d = ahead.normalize_or_zero();
            along[i].1 = Vec2::new(-d.y, d.x);
        }
        for side in [-1.0f32, 1.0] {
            let mut line: Vec<Vec3> = vec![];
            for &(m, out) in &along {
                let p = m + out * side * BANK_OUT;
                let clear = [-BANK_HALF_WIDTH, 0.0, BANK_HALF_WIDTH].iter().all(|&d| {
                    let q = p + out * side * d;
                    village::paved(q.x, q.y) < 0.2
                        && village::path(q.x, q.y) < 0.2
                        && crate::farms::track(q.x, q.y) < 0.2
                        && !village::indoors(q.x, q.y)
                        // Not over the railway where the road crosses it.
                        && crate::railway::across(q.x, q.y).is_none_or(|(v, _)| v.abs() > 5.0)
                });
                if clear {
                    line.push(Vec3::new(p.x, crate::terrain::ground_height(p.x, p.y), p.y));
                } else if line.len() > 1 {
                    lines.push(std::mem::take(&mut line));
                } else {
                    line.clear();
                }
            }
            if line.len() > 1 {
                lines.push(line);
            }
        }
    }
    lines
}

/// The street segments joined end to end into polylines (a curved road is many short segments).
fn polylines(segments: &[(Vec2, Vec2)]) -> Vec<Vec<Vec2>> {
    let mut out: Vec<Vec<Vec2>> = vec![];
    for &(a, b) in segments {
        match out.last_mut() {
            Some(line) if line.last().is_some_and(|&end| end.distance(a) < 0.01) => line.push(b),
            _ => out.push(vec![a, b]),
        }
    }
    out
}

/// The banks are built of rings this far apart along their lines (m): close enough for the
/// plough's chunks to show.
const BANK_RING: f32 = 0.35;

/// The chunks of snow the plough throws up, at (x, z) on a bank: how far (m) the bank's surface
/// stands out from its smooth ridge there. Clods of a hand's breadth to half a metre, sharp-edged
/// where they broke, on lumps of a metre or so.
pub fn bank_lumps(x: f32, z: f32) -> f32 {
    use crate::terrain::gradient_noise;
    let clods = 0.2 * (0.35 - gradient_noise(x / 0.4 + 2.3, z / 0.4 - 7.1).abs() * 2.0);
    let chips = 0.06 * (0.35 - gradient_noise(x / 0.15 - 4.4, z / 0.15 + 1.9).abs() * 2.0);
    let swell = 0.07 * gradient_noise(x / 1.3 + 9.0, z / 1.3 + 4.0);
    clods + chips + swell
}

/// The points along a line every [`BANK_RING`] metres or so.
pub fn resample(line: &[Vec3]) -> Vec<Vec3> {
    let mut out = vec![line[0]];
    for w in line.windows(2) {
        let n = (w[0].distance(w[1]) / BANK_RING).ceil().max(1.0) as usize;
        out.extend((1..=n).map(|k| w[0].lerp(w[1], k as f32 / n as f32)));
    }
    out
}

/// The cell size of the banks' lookup grid (m).
const CELL: f32 = 4.0;

type Grid = HashMap<(i32, i32), Vec<(Vec2, Vec2)>>;

fn cell(p: Vec2) -> (i32, i32) {
    ((p.x / CELL).floor() as i32, (p.y / CELL).floor() as i32)
}

/// The banks' segments by the cells they reach.
fn grid() -> &'static Grid {
    static GRID: OnceLock<Grid> = OnceLock::new();
    GRID.get_or_init(|| {
        let mut g = Grid::new();
        for line in bank_lines() {
            for w in line.windows(2) {
                let (a, b) = (w[0].xz(), w[1].xz());
                let reach = Vec2::splat(BANK_HALF_WIDTH);
                let (lo, hi) = (cell(a.min(b) - reach), cell(a.max(b) + reach));
                for i in lo.0..=hi.0 {
                    for j in lo.1..=hi.1 {
                        g.entry((i, j)).or_default().push((a, b));
                    }
                }
            }
        }
        g
    })
}

/// The height of the section (0 to 1) `x` half widths out from the crest.
fn up(x: f32) -> f32 {
    crate::surface::along_section(BANK_SECTION.iter().copied(), x).unwrap_or(0.0)
}

/// The top of the snow bank at (x, z), if one lies there.
pub fn bank(x: f32, z: f32) -> Option<f32> {
    let p = Vec2::new(x, z);
    let d = grid()
        .get(&cell(p))?
        .iter()
        .map(|&(a, b)| {
            let t = ((p - a).dot(b - a) / (b - a).length_squared().max(1e-6)).clamp(0.0, 1.0);
            p.distance(a.lerp(b, t))
        })
        .min_by(f32::total_cmp)
        .filter(|d| *d < BANK_HALF_WIDTH)?;
    let y = up(d / BANK_HALF_WIDTH);
    Some(ground_height(x, z) - BANK_SINK + y * BANK_HIGH + bank_lumps(x, z) * y.powf(0.7))
}
