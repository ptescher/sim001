//! Recreation on the valley floor between the town, the west farm and the woods: a long loop over
//! the meadows north-west of the town and a sledging hill on the slope north of it. Laid out once, the same
//! every time, and the same in both seasons; only what is on them differs.
//!
//! In winter the loop is a groomed cross-country ski trail: a corduroy lane for skating down the
//! middle and a classic track set (two grooves) either side, one for each way round. In summer it
//! is a mown footpath, worn bare down its middle. The sledging hill is a trodden run down a
//! moderate slope with a path back up beside it; in summer it is meadow, with people picnicking.
//!
//! The loop keeps off the houses, the streets, the footpaths, the farm tracks and the stream; the
//! forest keeps off it ([`clearing`]). The terrain paints it ([`track`], [`across`]) and the run
//! ([`run`]); the engine's `recreation` module draws the grooves and the people.

use crate::terrain;
use glam::Vec2;
use std::sync::OnceLock;

/// Half the width of the groomed trail (and of the mown path in summer) (m).
pub const TRACK_HALF_WIDTH: f32 = 2.6;
/// A classic track set runs this far either side of the trail's middle (m), its two grooves this
/// far either side of the set's middle, each groove this wide (m).
pub const SET_OFFSET: f32 = 1.6;
pub const GROOVE_OFFSET: f32 = 0.11;
pub const GROOVE_WIDTH: f32 = 0.07;
/// Half the width of the sledging run (m), and of the trodden path back up beside it.
pub const RUN_HALF_WIDTH: f32 = 7.0;
pub const WALK_HALF_WIDTH: f32 = 0.9;
/// The path back up keeps this far from the run's middle (m), on its `side`.
pub const WALK_OFFSET: f32 = RUN_HALF_WIDTH + 2.5;
/// The loop's points are this far apart (m).
const STEP: f32 = 4.0;

/// The loop's course: the points a smooth curve is drawn through (about 1.6 km round): along the
/// south edge of the meadows above the west farm's track, up the east side short of the town's
/// houses, between the woods to the north, and back down the west side. The points were nudged
/// until the curve kept to open ground on the gentlest grades it could (see the tests).
const COURSE: [Vec2; 26] = [
    Vec2::new(140.9, 832.5),
    Vec2::new(131.0, 767.1),
    Vec2::new(150.0, 730.2),
    Vec2::new(208.6, 697.8),
    Vec2::new(257.2, 686.3),
    Vec2::new(298.2, 678.2),
    Vec2::new(399.6, 721.1),
    Vec2::new(444.3, 743.3),
    Vec2::new(455.6, 774.1),
    Vec2::new(446.2, 809.4),
    Vec2::new(411.4, 893.3),
    Vec2::new(362.4, 913.8),
    Vec2::new(285.9, 979.5),
    Vec2::new(248.3, 1056.3),
    Vec2::new(269.6, 1113.8),
    Vec2::new(266.8, 1145.8),
    Vec2::new(192.3, 1202.4),
    Vec2::new(137.7, 1256.1),
    Vec2::new(80.8, 1246.4),
    Vec2::new(64.7, 1226.3),
    Vec2::new(64.3, 1175.7),
    Vec2::new(72.1, 1153.2),
    Vec2::new(89.6, 1029.5),
    Vec2::new(117.1, 1001.1),
    Vec2::new(148.7, 925.3),
    Vec2::new(136.3, 882.5),
];

/// The sledging hill: from the top of the run down to its foot, on the slope north of the town,
/// and on past the foot over the flat ground where the sledges run out.
const SLEDGE_TOP: Vec2 = Vec2::new(530.0, 1260.0);
const SLEDGE_FOOT: Vec2 = Vec2::new(492.0, 1178.0);
const RUNOUT: f32 = 30.0;
/// How many blankets are spread on the slope in summer.
const PICNICS: usize = 4;

/// The sledging hill: the run from `top` down to `foot`, on for `runout` metres past it; the path
/// back up on its `side` (unit, x and z, across the run).
#[derive(Clone, Copy, Debug)]
pub struct Sledging {
    pub top: Vec2,
    pub foot: Vec2,
    pub runout: f32,
    pub side: Vec2,
}

impl Sledging {
    /// Down the run (unit, x and z).
    pub fn down(&self) -> Vec2 {
        (self.foot - self.top).normalize()
    }

    /// From the top to the foot (m).
    pub fn length(&self) -> f32 {
        self.top.distance(self.foot)
    }

    /// Where the sledges stop: past the foot, at the end of the runout.
    pub fn end(&self) -> Vec2 {
        self.foot + self.down() * self.runout
    }

    /// A point `along` metres down from the top and `across` toward `side` (x, z).
    pub fn at(&self, along: f32, across: f32) -> Vec2 {
        self.top + self.down() * along + self.side * across
    }

    /// The path back up: from the end of the runout up beside the run to its top (x, z).
    pub fn walk_up(&self) -> Vec<Vec2> {
        let total = self.length() + self.runout;
        let n = (total / STEP).ceil() as usize;
        (0..=n).map(|k| self.at(total * (1.0 - k as f32 / n as f32), WALK_OFFSET)).collect()
    }
}

/// A blanket on the meadow: where its middle is, and which way it faces (yaw about +Y, its own +x
/// pointing down the slope, where the people on it look).
#[derive(Clone, Copy, Debug)]
pub struct Picnic {
    pub at: Vec2,
    pub yaw: f32,
}

#[derive(Clone, Debug)]
pub struct Recreation {
    /// The loop: points `STEP` metres apart (x, z), the last the same as the first.
    pub ski_loop: Vec<Vec2>,
    pub sledging: Sledging,
    /// Summer: the blankets on the sledging slope.
    pub picnics: Vec<Picnic>,
    grid: Grid,
}

static RECREATION: OnceLock<Recreation> = OnceLock::new();

/// The loop and the sledging hill, if this scene has the town.
pub fn recreation() -> Option<&'static Recreation> {
    crate::environment::has_village().then(|| RECREATION.get_or_init(|| terrain::laying_out(lay_out)))
}

/// A closed centripetal Catmull-Rom curve through `points`, resampled every `step` metres; the
/// last point the same as the first.
fn closed_curve(points: &[Vec2], step: f32) -> Vec<Vec2> {
    let n = points.len();
    let mut fine = vec![];
    for i in 0..n {
        let p = |k: usize| points[(i + k + n - 1) % n];
        let (p0, p1, p2, p3) = (p(0), p(1), p(2), p(3));
        let t = |a: Vec2, b: Vec2| a.distance(b).sqrt().max(1e-3);
        let (t01, t12, t23) = (t(p0, p1), t(p1, p2), t(p2, p3));
        // Tangents at p1 and p2 (Barry–Goldman, as a Hermite segment over [0, 1]).
        let m1 = (p1 - p0) / t01 - (p2 - p0) / (t01 + t12) + (p2 - p1) / t12;
        let m2 = (p2 - p1) / t12 - (p3 - p1) / (t12 + t23) + (p3 - p2) / t23;
        let (m1, m2) = (m1 * t12, m2 * t12);
        for k in 0..32 {
            let s = k as f32 / 32.0;
            let (s2, s3) = (s * s, s * s * s);
            let h = p1 * (2.0 * s3 - 3.0 * s2 + 1.0)
                + m1 * (s3 - 2.0 * s2 + s)
                + p2 * (-2.0 * s3 + 3.0 * s2)
                + m2 * (s3 - s2);
            fine.push(h);
        }
    }
    fine.push(fine[0]);
    resample(&fine, step)
}

/// Points evenly along a polyline, as near `step` metres apart as divides it, its ends included.
fn resample(line: &[Vec2], step: f32) -> Vec<Vec2> {
    let total: f32 = line.windows(2).map(|w| w[0].distance(w[1])).sum();
    let n = (total / step).round().max(1.0) as usize;
    let step = total / n as f32;
    let mut out = Vec::with_capacity(n + 1);
    let (mut seg, mut from) = (0, 0.0);
    for k in 0..n {
        let s = k as f32 * step;
        while seg + 2 < line.len() && from + line[seg].distance(line[seg + 1]) < s {
            from += line[seg].distance(line[seg + 1]);
            seg += 1;
        }
        let (a, b) = (line[seg], line[seg + 1]);
        out.push(a.lerp(b, ((s - from) / a.distance(b).max(1e-6)).clamp(0.0, 1.0)));
    }
    out.push(*line.last().unwrap());
    out
}

fn lay_out() -> Recreation {
    let ski_loop = closed_curve(&COURSE, STEP);
    let down = (SLEDGE_FOOT - SLEDGE_TOP).normalize();
    let sledging = Sledging { top: SLEDGE_TOP, foot: SLEDGE_FOOT, runout: RUNOUT, side: down.perp() };
    // The blankets on the lower half of the slope, off the path up, facing down it.
    let picnics = (0..PICNICS)
        .map(|k| {
            let along = sledging.length() * (0.45 + 0.13 * k as f32);
            let across = if k % 2 == 0 { -3.5 } else { 3.0 } - 2.0 * hash(k as i32, 1);
            let yaw = (-down.y).atan2(down.x) + 0.5 * (hash(k as i32, 2) - 0.5);
            Picnic { at: sledging.at(along, across), yaw }
        })
        .collect();
    let grid = Grid::new(&ski_loop, &sledging);
    Recreation { ski_loop, sledging, picnics, grid }
}

fn hash(i: i32, k: i32) -> f32 {
    terrain::hash_pub(i * 4241 + 7, k * 71_237 - 3)
}

fn seg_dist(p: Vec2, a: Vec2, b: Vec2) -> f32 {
    let ab = b - a;
    let t = ((p - a).dot(ab) / ab.length_squared().max(1e-6)).clamp(0.0, 1.0);
    p.distance(a + ab * t)
}

/// How far from the loop's middle the grid tells the distance (m).
const REACH: f32 = 12.0;
const CELL: f32 = 16.0;

/// The loop's segments by where they are on the ground: for each cell, those within `REACH`.
#[derive(Clone, Debug)]
struct Grid {
    lo: Vec2,
    nx: i32,
    nz: i32,
    segs: Vec<(Vec2, Vec2, f32)>,
    cells: Vec<Vec<u32>>,
    /// The box round the sledging run, path and runout, with room to spare.
    run_box: (Vec2, Vec2),
}

impl Grid {
    fn new(line: &[Vec2], s: &Sledging) -> Grid {
        let mut along = 0.0;
        let segs: Vec<(Vec2, Vec2, f32)> = line
            .windows(2)
            .map(|w| {
                let seg = (w[0], w[1], along);
                along += w[0].distance(w[1]);
                seg
            })
            .collect();
        let (mut lo, mut hi) = (Vec2::MAX, Vec2::MIN);
        for &p in line {
            (lo, hi) = (lo.min(p), hi.max(p));
        }
        let lo = lo - Vec2::splat(REACH + CELL);
        let hi = hi + Vec2::splat(REACH + CELL);
        let (nx, nz) = (((hi.x - lo.x) / CELL).ceil() as i32, ((hi.y - lo.y) / CELL).ceil() as i32);
        let mut cells = vec![vec![]; (nx * nz) as usize];
        let half = CELL * std::f32::consts::FRAC_1_SQRT_2;
        for (k, &(a, b, _)) in segs.iter().enumerate() {
            let (l, h) = (a.min(b) - Vec2::splat(REACH + CELL), a.max(b) + Vec2::splat(REACH + CELL));
            let (i0, j0) = (((l.x - lo.x) / CELL).floor() as i32, ((l.y - lo.y) / CELL).floor() as i32);
            let (i1, j1) = (((h.x - lo.x) / CELL).floor() as i32, ((h.y - lo.y) / CELL).floor() as i32);
            for j in j0.max(0)..=j1.min(nz - 1) {
                for i in i0.max(0)..=i1.min(nx - 1) {
                    let mid = lo + (Vec2::new(i as f32, j as f32) + 0.5) * CELL;
                    if seg_dist(mid, a, b) <= REACH + half {
                        cells[(j * nx + i) as usize].push(k as u32);
                    }
                }
            }
        }
        let corners = [s.at(0.0, -RUN_HALF_WIDTH), s.end() - s.side * RUN_HALF_WIDTH, s.top + s.side * WALK_OFFSET];
        let corners = [corners[0], corners[1], corners[2], s.end() + s.side * WALK_OFFSET];
        let room = Vec2::splat(REACH);
        let run_box = (
            corners.iter().fold(Vec2::MAX, |a, &c| a.min(c)) - room,
            corners.iter().fold(Vec2::MIN, |a, &c| a.max(c)) + room,
        );
        Grid { lo, nx, nz, segs, cells, run_box }
    }

    /// The nearest point of the loop to `p`, if within `REACH`: how far across it `p` is (to the
    /// left of the way round, positive) and how far round the loop (m).
    fn across(&self, p: Vec2) -> Option<(f32, f32)> {
        let (i, j) = (((p.x - self.lo.x) / CELL).floor() as i32, ((p.y - self.lo.y) / CELL).floor() as i32);
        if i < 0 || j < 0 || i >= self.nx || j >= self.nz {
            return None;
        }
        let mut best: Option<(f32, f32, f32)> = None;
        for &k in &self.cells[(j * self.nx + i) as usize] {
            let (a, b, from) = self.segs[k as usize];
            let ab = b - a;
            let t = ((p - a).dot(ab) / ab.length_squared().max(1e-6)).clamp(0.0, 1.0);
            let d = p.distance(a + ab * t);
            if d < REACH && best.is_none_or(|(bd, _, _)| d < bd) {
                let side = ab.perp_dot(p - a).signum();
                best = Some((d, d * side, from + t * ab.length()));
            }
        }
        best.map(|(_, across, along)| (across, along))
    }
}

/// How far across the loop (x, z) is from its middle (m, positive to the left of the way round)
/// and how far round it (m), if it is within a dozen metres of it.
pub fn across(x: f32, z: f32) -> Option<(f32, f32)> {
    recreation()?.grid.across(Vec2::new(x, z))
}

/// How much of (x, z) is the loop's trail, 0 to 1 (with a soft edge).
pub fn track(x: f32, z: f32) -> f32 {
    across(x, z)
        .map_or(0.0, |(d, _)| 1.0 - terrain::smoothstep(TRACK_HALF_WIDTH - 0.3, TRACK_HALF_WIDTH + 0.3, d.abs()))
}

/// How much of (x, z) is the sledging run and its runout, 0 to 1 (`run.0`), and how much the
/// path back up beside it (`run.1`), with soft edges.
pub fn run(x: f32, z: f32) -> (f32, f32) {
    let Some(r) = recreation() else { return (0.0, 0.0) };
    let p = Vec2::new(x, z);
    let (lo, hi) = r.grid.run_box;
    if p.x < lo.x || p.y < lo.y || p.x > hi.x || p.y > hi.y {
        return (0.0, 0.0);
    }
    let s = &r.sledging;
    let d = p - s.top;
    let (along, across) = (d.dot(s.down()), d.dot(s.side));
    let total = s.length() + s.runout;
    // Rounded at the top and at the end of the runout.
    let off_end = (-along).max(along - total).max(0.0);
    let lane = across.hypot(off_end);
    let on_run = 1.0 - terrain::smoothstep(RUN_HALF_WIDTH - 1.5, RUN_HALF_WIDTH + 0.5, lane);
    let walk_lane = (across - WALK_OFFSET).abs().hypot(off_end);
    let walk = 1.0 - terrain::smoothstep(WALK_HALF_WIDTH - 0.3, WALK_HALF_WIDTH + 0.3, walk_lane);
    (on_run, walk)
}

/// How much the loop and the sledging hill keep the forest away from (x, z), 0 to 1.
pub fn clearing(x: f32, z: f32) -> f32 {
    let Some(r) = recreation() else { return 0.0 };
    let p = Vec2::new(x, z);
    let trail = r
        .grid
        .across(p)
        .map_or(0.0, |(d, _)| 1.0 - terrain::smoothstep(TRACK_HALF_WIDTH + 2.0, TRACK_HALF_WIDTH + 8.0, d.abs()));
    let (lo, hi) = r.grid.run_box;
    let hill = if p.x > lo.x && p.y > lo.y && p.x < hi.x && p.y < hi.y {
        let s = &r.sledging;
        let d = p - s.top;
        let (along, across) = (d.dot(s.down()), d.dot(s.side));
        let total = s.length() + s.runout;
        let off_end = (-along).max(along - total).max(0.0);
        let lane = (across - WALK_OFFSET / 2.0).abs() - WALK_OFFSET / 2.0 - RUN_HALF_WIDTH;
        1.0 - terrain::smoothstep(2.0, 8.0, lane.max(0.0).hypot(off_end))
    } else {
        0.0
    };
    trail.max(hill)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terrain::{ground_height, wild_forest};
    use crate::{farms, stream, village};
    use glam::Vec3Swizzles;

    fn r() -> &'static Recreation {
        recreation().expect("the Alpine Valley has its loop and its sledging hill")
    }

    fn length(line: &[Vec2]) -> f32 {
        line.windows(2).map(|w| w[0].distance(w[1])).sum()
    }

    fn line_dist(line: &[Vec2], p: Vec2) -> f32 {
        line.windows(2).map(|w| seg_dist(p, w[0], w[1])).fold(f32::MAX, f32::min)
    }

    /// Whether `p` is open ground: off the houses, the streets, the footpaths, the farms and their
    /// tracks, the piste, the lift, the water and the stream (but on a footbridge), and out of
    /// the woods.
    fn open(p: Vec2, why: &str) {
        let v = village::village().unwrap();
        let o = farms::outskirts().unwrap();
        assert!(!village::indoors(p.x, p.y), "{why} in a house at {p}");
        assert!(!farms::indoors(p.x, p.y), "{why} in a farm building at {p}");
        assert!(o.sheds.iter().all(|s| !s.contains(p, 8.0)), "{why} against a farm building at {p}");
        assert!(
            v.structures.iter().all(|s| s.center.xz().distance(p) > 0.5 * s.size.x.max(s.size.z) + 8.0),
            "{why} by a house at {p}"
        );
        assert!(village::street(p.x, p.y) > village::STREET_HALF_WIDTH + 8.0, "{why} by a street at {p}");
        assert!(village::path(p.x, p.y) == 0.0, "{why} on a town path at {p}");
        assert!(
            o.tracks.iter().all(|t| line_dist(t, p) > farms::TRACK_HALF_WIDTH + 6.0),
            "{why} by a farm track at {p}"
        );
        assert!(farms::clearing(p.x, p.y) < 0.5, "{why} in a farmyard or pasture at {p}");
        assert!(village::piste(p.x, p.y) == 0.0, "{why} on the piste at {p}");
        assert!(!terrain::is_water(p.x, p.y), "{why} in the water at {p}");
        let on_footbridge = stream::bridges()
            .iter()
            .any(|b| b.carries == stream::Carries::Path && b.at.distance(p) < b.span / 2.0 + 2.0);
        assert!(stream::distance(p.x, p.y) > 20.0 || on_footbridge, "{why} by the stream at {p}");
        assert!(wild_forest(p.x, p.y) < 0.3, "{why} through the woods at {p}");
    }

    /// The loop goes all the way round, a kilometre and a half or more, without a sharp corner and
    /// without coming back near itself.
    #[test]
    fn the_loop_is_a_long_smooth_round() {
        let l = &r().ski_loop;
        assert!(l.first().unwrap().distance(*l.last().unwrap()) < 0.01, "the loop is closed");
        let total = length(l);
        assert!((1500.0..4000.0).contains(&total), "{total:.0} m round");
        for w in l.windows(2) {
            assert!(w[0].distance(w[1]) < STEP + 0.5, "a gap in the loop at {}", w[0]);
        }
        for i in 1..l.len() - 1 {
            let (a, b) = (l[i] - l[i - 1], l[i + 1] - l[i]);
            let turn = a.angle_to(b).abs();
            let radius = 0.5 * (a.length() + b.length()) / turn.max(1e-6);
            assert!(radius > 20.0, "a {radius:.0} m bend at {}", l[i]);
        }
        let n = l.len() - 1;
        for i in 0..n {
            for j in i + 1..n {
                let apart = (j - i).min(n - (j - i)) as f32 * STEP;
                if apart > 80.0 {
                    assert!(l[i].distance(l[j]) > 30.0, "the loop comes back by itself at {} and {}", l[i], l[j]);
                }
            }
        }
    }

    /// Every point of the loop, and its edges, is open ground.
    #[test]
    fn the_loop_keeps_to_open_ground() {
        let l = &r().ski_loop;
        for (i, &p) in l.iter().enumerate() {
            let d = (l[(i + 1).min(l.len() - 1)] - l[i.saturating_sub(1)]).normalize();
            for off in [-TRACK_HALF_WIDTH - 1.0, 0.0, TRACK_HALF_WIDTH + 1.0] {
                open(p + d.perp() * off, "the loop");
            }
        }
    }

    /// The loop is gentle: mostly all but level, its short climbs never steeper than a skier goes
    /// up in a diagonal stride without herringboning, and never tilted much across.
    #[test]
    fn the_loop_is_gentle() {
        let l = village::points_along(&r().ski_loop, 2.0);
        let mut sum = 0.0;
        for i in 0..l.len() - 5 {
            let (a, b) = (l[i], l[i + 5]);
            let grade = (ground_height(b.x, b.y) - ground_height(a.x, a.y)) / a.distance(b);
            sum += grade.abs();
            assert!(grade.abs() < 0.11, "{:.0} % along the loop at {a}", grade * 100.0);
            let side = (b - a).normalize().perp() * TRACK_HALF_WIDTH;
            let (l_, r_) = (a + side, a - side);
            let tilt = (ground_height(l_.x, l_.y) - ground_height(r_.x, r_.y)) / (2.0 * TRACK_HALF_WIDTH);
            assert!(tilt.abs() < 0.12, "{:.0} % across the loop at {a}", tilt * 100.0);
        }
        let mean = sum / (l.len() - 5) as f32;
        assert!(mean < 0.045, "{:.1} % on average", mean * 100.0);
    }

    /// The terrain paints the trail where the loop is, and nowhere a little way off it; the forest
    /// keeps off it.
    #[test]
    fn the_trail_is_painted_along_the_loop() {
        let l = &r().ski_loop;
        for (i, &p) in l.iter().enumerate().step_by(7) {
            let d = (l[(i + 1).min(l.len() - 1)] - l[i.saturating_sub(1)]).normalize();
            assert!(track(p.x, p.y) > 0.99, "no trail at {p}");
            let (across_, _) = across(p.x, p.y).unwrap();
            assert!(across_.abs() < 0.01);
            let left = p + d.perp() * SET_OFFSET;
            let (a, _) = across(left.x, left.y).unwrap();
            assert!((a - SET_OFFSET).abs() < 0.05, "left of the way round is positive: {a}");
            let off = p + d.perp() * (TRACK_HALF_WIDTH + 2.0);
            assert!(track(off.x, off.y) == 0.0, "trail painted off the loop at {off}");
            assert!(clearing(p.x, p.y) == 1.0);
        }
        assert_eq!(track(-2000.0, 2000.0), 0.0);
    }

    /// The sledging hill is a run of a hundred metres or so down a moderate slope that falls all
    /// the way, with flatter ground at its foot to stop on, within reach of the town; it, its
    /// runout and the path back up are open ground.
    #[test]
    fn the_sledging_hill_is_a_moderate_slope_near_town() {
        let s = r().sledging;
        let h = |p: Vec2| ground_height(p.x, p.y);
        assert!((80.0..200.0).contains(&s.length()), "a {:.0} m run", s.length());
        let grade = (h(s.top) - h(s.foot)) / s.length();
        assert!((0.12..0.3).contains(&grade), "{:.0} % down the run", grade * 100.0);
        assert!(s.top.distance(village::CENTRE) < 700.0, "far from town");
        let mut along = 0.0;
        while along + 5.0 <= s.length() {
            for across_ in [-RUN_HALF_WIDTH, 0.0, RUN_HALF_WIDTH] {
                let (a, b) = (s.at(along, across_), s.at(along + 5.0, across_));
                let g = (h(a) - h(b)) / 5.0;
                assert!((0.02..0.4).contains(&g), "{:.0} % at {a}", g * 100.0);
            }
            // Down the fall line, not across the slope: a sledge would run off sideways.
            let (l, r) = (s.at(along, -RUN_HALF_WIDTH), s.at(along, RUN_HALF_WIDTH));
            let tilt = (h(l) - h(r)) / (2.0 * RUN_HALF_WIDTH);
            assert!(tilt.abs() < 0.08, "the run tilts {:.0} % across at {l}", tilt * 100.0);
            along += 5.0;
        }
        let out = (h(s.foot) - h(s.end())) / s.runout;
        assert!(out.abs() < grade * 0.6, "the runout falls {:.0} %", out * 100.0);
        let mut along = 0.0;
        while along <= s.length() + s.runout {
            for across_ in [-RUN_HALF_WIDTH, 0.0, RUN_HALF_WIDTH, WALK_OFFSET] {
                open(s.at(along, across_), "the sledging hill");
            }
            along += 5.0;
        }
        for p in s.walk_up() {
            assert!(run(p.x, p.y).1 > 0.99, "no path up at {p}");
        }
        let mid = s.at(s.length() / 2.0, 0.0);
        assert!(run(mid.x, mid.y).0 > 0.99 && clearing(mid.x, mid.y) == 1.0);
        let off = s.at(s.length() / 2.0, -RUN_HALF_WIDTH - 3.0);
        assert!(run(off.x, off.y) == (0.0, 0.0));
        // Well away from the loop.
        assert!(line_dist(&r().ski_loop, s.top) > 100.0);
    }

    /// In summer the blankets lie on the meadow of the slope, apart, off the path up.
    #[test]
    fn the_picnics_are_on_the_slope() {
        let r = r();
        let s = r.sledging;
        assert!((3..=6).contains(&r.picnics.len()));
        for (i, p) in r.picnics.iter().enumerate() {
            let d = p.at - s.top;
            let (along, across_) = (d.dot(s.down()), d.dot(s.side));
            assert!((0.0..s.length()).contains(&along) && across_.abs() < RUN_HALF_WIDTH, "a blanket off the slope");
            assert!(run(p.at.x, p.at.y).1 == 0.0, "a blanket on the path up");
            let facing = Vec2::new(p.yaw.cos(), -p.yaw.sin());
            assert!(facing.dot(s.down()) > 0.8, "a picnic facing up the hill");
            for q in &r.picnics[i + 1..] {
                assert!(q.at.distance(p.at) > 6.0, "blankets on top of each other");
            }
        }
    }

    /// No tree, and no young tree or bush, stands on the trail or the sledging run.
    #[test]
    fn the_forest_keeps_off_the_trail_and_the_run() {
        let on = |x: f32, z: f32| {
            let pad = [(0.0, 0.0), (1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)];
            pad.iter().any(|&(dx, dz)| track(x + dx, z + dz) > 0.0 || run(x + dx, z + dz).0 > 0.0)
        };
        for t in terrain::trees() {
            assert!(!on(t.pos.x, t.pos.z), "a tree on the trail or the run at {}", t.pos);
        }
        for p in terrain::undergrowth() {
            assert!(!on(p.pos.x, p.pos.z), "a {:?} on the trail or the run at {}", p.kind, p.pos);
        }
    }
}
