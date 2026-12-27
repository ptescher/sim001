//! The valley's railway: a single-track, metre-gauge regional line with overhead wires. It comes
//! out of a tunnel in the mountains at the west end of the valley, runs east along the valley
//! floor past the airfield, crosses the stream on a girder bridge and the road to the field at a
//! level crossing, stops at a small station on the north edge of the town, crosses the farm track
//! to the south farm and goes back into the mountains in a tunnel at the east end. Laid out once,
//! the same every time, and the same in both seasons.
//!
//! The line is a smooth curve through a few points ([`COURSE`]), set on a formation of its own: a
//! level bed at [`Railway::level`] that climbs and falls no steeper than [`DESIGN_GRADE`], on low
//! banks where the floor dips and in cuttings where it rises. The ground is shaped to it
//! ([`graded`], which `terrain::ground_height` applies: the physics and everything set on the
//! ground see it), except under the bridge, where the stream keeps its channel, and past the
//! tunnels' portals, where the mountain closes over the line. The forest keeps off it
//! ([`clearing`]); the level crossings are wherever a street or a farm track meets it
//! ([`crossings`]). The engine's `railway` module draws the ballast, the sleepers and the rails,
//! the masts and the wire, the crossings, the station and the train.

use crate::terrain::{self, Building, Look, Roof};
use glam::{Vec2, Vec3};
use std::sync::OnceLock;

/// Between the rails (m): metre gauge, as on the Alps' regional lines.
pub const GAUGE: f32 = 1.0;
/// Over the formation: the ballast under the sleepers, the sleepers, the rails (m).
pub const BALLAST_DEPTH: f32 = 0.3;
pub const SLEEPER_DEPTH: f32 = 0.16;
pub const RAIL_HEIGHT: f32 = 0.13;
/// The top of the rails over the formation (m).
pub const RAIL_TOP: f32 = BALLAST_DEPTH + SLEEPER_DEPTH + RAIL_HEIGHT;
/// Half the width of the ballast's top (the sleepers' length and a shoulder), and of its foot on
/// the formation (m).
pub const BALLAST_TOP_HALF: f32 = 1.45;
pub const BALLAST_FOOT_HALF: f32 = 2.0;
/// Half the width of the level formation the track is laid on (m): the ballast and a cess path
/// either side, a little wider near the tunnels.
pub const FORMATION_HALF: f32 = 3.2;
/// The steepest the line may climb over any 50 m (rise per metre), and what it is laid out to.
pub const MAX_GRADE: f32 = 0.03;
pub const DESIGN_GRADE: f32 = 0.024;
/// The tightest curve (m): a metre-gauge line takes 120 m curves at its line speed.
pub const MIN_RADIUS: f32 = 120.0;
/// The side slopes of the banks (earth) and the cuttings (rock and stony ground): rise per metre.
const FILL_SLOPE: f32 = 0.6;
const CUT_SLOPE: f32 = 1.1;
/// The line's points are this far apart (m).
pub const STEP: f32 = 2.0;
/// The line goes into a tunnel where its cutting would be this deep (m); a portal of masonry this
/// long (m) stands over the tunnel's mouth.
pub const PORTAL_DEPTH: f32 = 7.0;
pub const PORTAL_LENGTH: f32 = 10.0;
/// The clear height of a tunnel's mouth over the rails (m) and its width (m).
pub const TUNNEL_HEIGHT: f32 = 5.8;
pub const TUNNEL_WIDTH: f32 = 5.0;
/// The bridge's deck must be this far over the water (m): its girders are under it.
const OVER_WATER: f32 = 2.6;

/// The line's course: the points a smooth curve is drawn through, from inside the western
/// mountain to inside the eastern one. They were nudged until the curve kept to open ground on
/// gentle grades (see the tests).
const COURSE: [Vec2; 18] = [
    Vec2::new(-1760.0, 250.0),
    Vec2::new(-1460.0, 272.0),
    Vec2::new(-1000.0, 340.0),
    Vec2::new(-550.0, 447.0),
    Vec2::new(-200.0, 434.0),
    Vec2::new(100.0, 472.0),
    Vec2::new(300.0, 402.0),
    // Straight through the station: these five in a line.
    Vec2::new(450.0, 359.6),
    Vec2::new(505.0, 350.8),
    Vec2::new(560.0, 342.0),
    Vec2::new(615.0, 333.2),
    Vec2::new(660.0, 326.0),
    Vec2::new(790.0, 272.0),
    Vec2::new(920.0, 214.0),
    Vec2::new(1060.0, 232.0),
    Vec2::new(1300.0, 368.0),
    Vec2::new(1550.0, 445.0),
    Vec2::new(1840.0, 482.0),
];

/// Where a road crosses the line (near here), the line comes down to the ground's level, so that
/// the road runs over it without a bank: the road to the field and the south farm's track. The
/// road rises over the track to the rails' top, from this far either side of the crossing along
/// the line, and across it from this far out from the middle of the track over a ramp this long
/// (m).
const AT_GROUND: [Vec2; 2] = [Vec2::new(231.0, 429.0), Vec2::new(705.0, 304.0)];
const HUMP_ALONG: f32 = 5.5;
const HUMP_ACROSS: f32 = 2.4;
const HUMP_RAMP: f32 = 5.0;

/// The station's middle is the point of the line nearest this.
const STATION_NEAR: Vec2 = Vec2::new(560.0, 342.0);
/// The station's platform: this long, its edge this far from the middle of the track, this wide
/// (m), its top this far over the rails (m).
pub const PLATFORM_LENGTH: f32 = 70.0;
pub const PLATFORM_EDGE: f32 = 1.55;
pub const PLATFORM_WIDTH: f32 = 3.6;
pub const PLATFORM_HEIGHT: f32 = 0.3;
/// The line is level for this far either side of the station's middle (m), and its formation
/// reaches this far on the station's side there (m): the platform, the building and its yard.
const STATION_LEVEL: f32 = 70.0;
const STATION_SIDE: f32 = 22.0;
/// The station building: its size (along the line, up, across) and where its middle is (along the
/// line from the station's middle, and out from the track on the station's side) (m).
pub const BUILDING_SIZE: Vec3 = Vec3::new(14.0, 8.0, 8.5);
pub const BUILDING_AT: Vec2 = Vec2::new(-12.0, 11.6);
/// The shelter on the platform: its middle (along the line from the station's middle) and size
/// (along, up, across) (m).
pub const SHELTER_ALONG: f32 = 18.0;
pub const SHELTER_SIZE: Vec3 = Vec3::new(5.0, 2.6, 2.0);
/// The footpath from the station's yard down to the town: through here, between two chalets, to
/// the lane.
const PATH_VIA: Vec2 = Vec2::new(562.5, 400.0);
const PATH_TO: Vec2 = Vec2::new(563.0, 478.0);
/// Half the width of that path (m).
pub const PATH_HALF_WIDTH: f32 = 1.2;

/// The station: where its middle is along the line, which side of the track the platform is on
/// (+1 to the right of the way the line runs, east, that is south of it; -1 to the left), and the
/// path to the town.
#[derive(Clone, Debug)]
pub struct Station {
    pub along: f32,
    pub side: f32,
    /// From the station's yard to a lane of the town (x, z).
    pub path: Vec<Vec2>,
}

/// Where the line crosses the stream: along the line (m), and the bridge's length (m).
#[derive(Clone, Copy, Debug)]
pub struct RailBridge {
    pub along: f32,
    pub span: f32,
}

#[derive(Clone, Debug)]
pub struct Railway {
    /// The middle of the track, `STEP` metres apart (x, z), from inside the west mountain to
    /// inside the east one.
    pub line: Vec<Vec2>,
    /// The formation's level at each point of `line` (m): the rails are `RAIL_TOP` over it.
    pub level: Vec<f32>,
    /// Where the tunnels' mouths are, along the line (m): the line is in the open between them.
    pub portals: [f32; 2],
    pub station: Station,
    /// The bridge over the stream.
    pub bridge: RailBridge,
    /// Where the roads cross, along the line (m): the line is at the ground's level there.
    pub at_ground: Vec<f32>,
    grid: Grid,
}

impl Railway {
    /// From one end of `line` to the other (m).
    pub fn length(&self) -> f32 {
        STEP * (self.line.len() - 1) as f32
    }

    fn index(&self, along: f32) -> (usize, f32) {
        let u = (along / STEP).clamp(0.0, (self.line.len() - 1) as f32 - 1e-4);
        (u as usize, u.fract())
    }

    /// The middle of the track `along` metres from the line's west end (x, z).
    pub fn at(&self, along: f32) -> Vec2 {
        let (i, f) = self.index(along);
        self.line[i].lerp(self.line[i + 1], f)
    }

    /// Which way the line runs there (unit, x and z): east, from the line's start.
    pub fn dir(&self, along: f32) -> Vec2 {
        let (i, _) = self.index(along);
        let (a, b) = (self.line[i.saturating_sub(1)], self.line[(i + 2).min(self.line.len() - 1)]);
        (b - a).normalize_or(Vec2::X)
    }

    /// A point `along` the line and `across` it (to the right of the way it runs, positive: south,
    /// going east).
    pub fn point(&self, along: f32, across: f32) -> Vec2 {
        self.at(along) + self.dir(along).perp() * across
    }

    /// The formation's level there (m).
    pub fn level_at(&self, along: f32) -> f32 {
        let (i, f) = self.index(along);
        self.level[i] + (self.level[i + 1] - self.level[i]) * f
    }

    /// The top of the rails there (m).
    pub fn rail_top(&self, along: f32) -> f32 {
        self.level_at(along) + RAIL_TOP
    }

    /// Whether `along` is in the open, between the tunnels' mouths.
    pub fn open(&self, along: f32) -> bool {
        (self.portals[0]..=self.portals[1]).contains(&along)
    }

    /// Half the width of the level formation `along` the line, on the side `side` (+1 right, -1
    /// left): wider at the station on its side, and near the tunnels' mouths.
    pub fn formation_half(&self, along: f32, side: f32) -> f32 {
        let portal = (along - self.portals[0]).min(self.portals[1] - along);
        let mut w = FORMATION_HALF + 1.5 * (1.0 - terrain::smoothstep(20.0, 70.0, portal));
        if side * self.station.side > 0.0 {
            let d = (along - self.station.along).abs();
            let yard = 1.0 - terrain::smoothstep(PLATFORM_LENGTH / 2.0 + 5.0, PLATFORM_LENGTH / 2.0 + 25.0, d);
            w = w.max(FORMATION_HALF + (STATION_SIDE - FORMATION_HALF) * yard);
        }
        w
    }

    /// How much the ground is raised to the rails' top at a level crossing, 0 to 1: over the track
    /// at the crossing (`u` along the line, `v` across it), running down either side.
    pub fn hump(&self, u: f32, v: f32) -> f32 {
        self.at_ground
            .iter()
            .map(|&a| {
                let along = 1.0 - terrain::smoothstep(HUMP_ALONG, HUMP_ALONG + 2.0, (u - a).abs());
                let across = 1.0 - terrain::smoothstep(HUMP_ACROSS, HUMP_ACROSS + HUMP_RAMP, v.abs());
                along * across
            })
            .fold(0.0, f32::max)
    }

    /// The station's own frame: a point `along` the line from the station's middle and `out` from
    /// the track on the platform's side (x, z).
    pub fn at_station(&self, along: f32, out: f32) -> Vec2 {
        self.point(self.station.along + along, out * self.station.side)
    }

    /// The station building, standing on the station's yard.
    pub fn station_building(&self) -> Building {
        let at = self.at_station(BUILDING_AT.x, BUILDING_AT.y);
        let dir = self.dir(self.station.along);
        let foot = self.level_at(self.station.along) - 0.2;
        Building {
            center: Vec3::new(at.x, foot + BUILDING_SIZE.y / 2.0, at.y),
            size: BUILDING_SIZE,
            yaw: (-dir.y).atan2(dir.x),
            roof: Roof::Gable(32.0),
            look: Look::Chalet,
        }
    }
}

static RAILWAY: OnceLock<Railway> = OnceLock::new();

/// The railway, if this scene has the town.
pub fn railway() -> Option<&'static Railway> {
    crate::environment::has_village().then(|| RAILWAY.get_or_init(|| terrain::laying_out(lay_out)))
}

/// An open centripetal Catmull-Rom curve through `points`, resampled every `step` metres.
fn open_curve(points: &[Vec2], step: f32) -> Vec<Vec2> {
    let n = points.len();
    let mut fine = vec![];
    for i in 0..n - 1 {
        let p = |k: isize| {
            let j = (i as isize + k).clamp(0, n as isize - 1) as usize;
            // Past the ends, the curve carries straight on.
            if i as isize + k < 0 {
                points[0] * 2.0 - points[1]
            } else if i as isize + k >= n as isize {
                points[n - 1] * 2.0 - points[n - 2]
            } else {
                points[j]
            }
        };
        let (p0, p1, p2, p3) = (p(-1), p(0), p(1), p(2));
        let t = |a: Vec2, b: Vec2| a.distance(b).sqrt().max(1e-3);
        let (t01, t12, t23) = (t(p0, p1), t(p1, p2), t(p2, p3));
        let m1 = (p1 - p0) / t01 - (p2 - p0) / (t01 + t12) + (p2 - p1) / t12;
        let m2 = (p2 - p1) / t12 - (p3 - p1) / (t12 + t23) + (p3 - p2) / t23;
        let (m1, m2) = (m1 * t12, m2 * t12);
        for k in 0..64 {
            let s = k as f32 / 64.0;
            let (s2, s3) = (s * s, s * s * s);
            fine.push(
                p1 * (2.0 * s3 - 3.0 * s2 + 1.0)
                    + m1 * (s3 - 2.0 * s2 + s)
                    + p2 * (-2.0 * s3 + 3.0 * s2)
                    + m2 * (s3 - s2),
            );
        }
    }
    fine.push(points[n - 1]);
    resample(&fine, step)
}

/// Points along a polyline exactly `step` metres apart along it (the last may fall short of its
/// end).
fn resample(line: &[Vec2], step: f32) -> Vec<Vec2> {
    let mut out = vec![line[0]];
    let mut carry = 0.0;
    for w in line.windows(2) {
        let (a, b) = (w[0], w[1]);
        let len = a.distance(b);
        let mut t = step - carry;
        while t <= len {
            out.push(a.lerp(b, t / len));
            t += step;
        }
        carry = len - (t - step);
    }
    out
}

fn seg_dist(p: Vec2, a: Vec2, b: Vec2) -> f32 {
    let ab = b - a;
    let t = ((p - a).dot(ab) / ab.length_squared().max(1e-6)).clamp(0.0, 1.0);
    p.distance(a + ab * t)
}

fn segment_cross(a: Vec2, b: Vec2, c: Vec2, d: Vec2) -> Option<(f32, Vec2)> {
    let (r, s) = (b - a, d - c);
    let den = r.perp_dot(s);
    if den.abs() < 1e-6 {
        return None;
    }
    let t = (c - a).perp_dot(s) / den;
    let u = (c - a).perp_dot(r) / den;
    ((0.0..=1.0).contains(&t) && (0.0..=1.0).contains(&u)).then(|| (t, a + r * t))
}

/// The ground as it lies under the line, before the line is built: the land with the stream's
/// channel in it.
fn unbuilt(p: Vec2) -> f32 {
    crate::stream::carved(p.x, p.y, terrain::natural_height(p.x, p.y))
}

/// Each `out[i]` is the highest of `h[j] - slope·|i - j|·STEP` (a profile no steeper than
/// `slope` that is nowhere under `h`, the lowest such).
fn envelope_over(h: &[f32], slope: f32) -> Vec<f32> {
    let d = slope * STEP;
    let mut out = h.to_vec();
    for i in 1..out.len() {
        out[i] = out[i].max(out[i - 1] - d);
    }
    for i in (0..out.len() - 1).rev() {
        out[i] = out[i].max(out[i + 1] - d);
    }
    out
}

/// The same from under: no steeper than `slope`, nowhere over `h`, the highest such.
fn envelope_under(h: &[f32], slope: f32) -> Vec<f32> {
    let neg: Vec<f32> = h.iter().map(|v| -v).collect();
    envelope_over(&neg, slope).into_iter().map(|v| -v).collect()
}

/// `h` averaged over `radius` points either side, `passes` times over.
fn smooth(h: &[f32], radius: usize, passes: usize) -> Vec<f32> {
    let n = h.len();
    let mut cur = h.to_vec();
    for _ in 0..passes {
        let mut sum = vec![0.0f64; n + 1];
        for i in 0..n {
            sum[i + 1] = sum[i] + cur[i] as f64;
        }
        cur = (0..n)
            .map(|i| {
                let (a, b) = (i.saturating_sub(radius), (i + radius + 1).min(n));
                ((sum[b] - sum[a]) / (b - a) as f64) as f32
            })
            .collect();
    }
    cur
}

fn lay_out() -> Railway {
    let line = open_curve(&COURSE, STEP);
    let n = line.len();
    let along = |i: usize| i as f32 * STEP;
    let ground: Vec<f32> = line.iter().map(|&p| unbuilt(p)).collect();

    // The stream: where the line crosses it, and how long the bridge must be to stand on its banks.
    let s = crate::stream::stream().expect("the valley has its stream");
    let mut bridge = None;
    for i in 0..n - 1 {
        for k in s.nodes.windows(2) {
            if let Some((t, at)) = segment_cross(line[i], line[i + 1], k[0].at, k[1].at) {
                let dir = (line[i + 1] - line[i]).normalize();
                let (_, node) = s.nearest(at).unwrap();
                let span = crate::stream::span_over(&node, dir) + 6.0;
                bridge = Some((RailBridge { along: along(i) + t * STEP, span }, node));
            }
        }
    }
    let (bridge, water) = bridge.expect("the line crosses the stream");

    // The formation: the ground under the line smoothed (over the stream, the banks' level), then
    // the highest profile under it no steeper than the design grade, raised over the stream to
    // carry the bridge, and level through the station.
    let mut target = ground.clone();
    for (i, t) in target.iter_mut().enumerate() {
        if (along(i) - bridge.along).abs() < bridge.span / 2.0 + 8.0 {
            *t = t.max(water.bank);
        }
    }
    let smoothed = smooth(&target, 25, 3);
    let mut level = envelope_under(&smoothed, DESIGN_GRADE);
    let need = water.surface + OVER_WATER;
    for (i, l) in level.iter_mut().enumerate() {
        if (along(i) - bridge.along).abs() < bridge.span / 2.0 + 4.0 {
            *l = l.max(need);
        }
    }
    let level = envelope_over(&level, DESIGN_GRADE);

    let station_at = (0..n).min_by(|&a, &b| line[a].distance(STATION_NEAR).total_cmp(&line[b].distance(STATION_NEAR)));
    let station_along = along(station_at.unwrap());
    let flat: Vec<usize> = (0..n).filter(|&i| (along(i) - station_along).abs() <= STATION_LEVEL).collect();
    let mean = flat.iter().map(|&i| level[i]).sum::<f32>() / flat.len() as f32;
    let level: Vec<f32> = (0..n)
        .map(|i| {
            let off = ((along(i) - station_along).abs() - STATION_LEVEL).max(0.0);
            level[i].clamp(mean - DESIGN_GRADE * off, mean + DESIGN_GRADE * off)
        })
        .collect();

    // Down to the ground where the roads cross it, as steeply as it may come.
    let mut level = level;
    let mut at_ground = vec![];
    for pin in AT_GROUND {
        let k = (0..n).min_by(|&a, &b| line[a].distance(pin).total_cmp(&line[b].distance(pin))).unwrap();
        at_ground.push(along(k));
        for (i, l) in level.iter_mut().enumerate() {
            let off = (i as f32 - k as f32).abs() * STEP;
            *l = l.clamp(ground[k] - DESIGN_GRADE * off, ground[k] + DESIGN_GRADE * off);
        }
    }

    // The tunnels' mouths: coming in from each end, where the cutting would first be shallower
    // than `PORTAL_DEPTH`.
    let depth = |i: usize| ground[i] - level[i];
    let west = (0..n).find(|&i| depth(i) < PORTAL_DEPTH).unwrap_or(0);
    let east = (0..n).rev().find(|&i| depth(i) < PORTAL_DEPTH).unwrap_or(n - 1);
    let portals = [along(west), along(east)];

    // The station's side: the town's (south of the line).
    let dir = (line[station_at.unwrap() + 1] - line[station_at.unwrap() - 1]).normalize();
    let side = if dir.perp().dot(crate::village::CENTRE - line[station_at.unwrap()]) > 0.0 { 1.0 } else { -1.0 };
    let mut r = Railway {
        line,
        level,
        portals,
        station: Station { along: station_along, side, path: vec![] },
        bridge,
        at_ground,
        grid: Grid::default(),
    };
    // The path from the station's yard, past the building's end, down to the lane.
    let start = r.at_station(BUILDING_AT.x + BUILDING_SIZE.x / 2.0 + 3.0, BUILDING_AT.y);
    let yard = r.at_station(BUILDING_AT.x + BUILDING_SIZE.x / 2.0 + 3.0, STATION_SIDE - 2.0);
    r.station.path = crate::village::points_along(&[start, yard, PATH_VIA, PATH_TO], 2.0);
    r.grid = Grid::new(&r.line);
    r
}

/// How far from the line's middle the grid tells the distance (m).
const REACH: f32 = 40.0;
const CELL: f32 = 16.0;

/// The line's segments by where they are on the ground: for each cell, those within `REACH`.
#[derive(Clone, Debug, Default)]
struct Grid {
    lo: Vec2,
    nx: i32,
    nz: i32,
    cells: Vec<Vec<u32>>,
}

impl Grid {
    fn new(line: &[Vec2]) -> Grid {
        let (mut lo, mut hi) = (Vec2::MAX, Vec2::MIN);
        for &p in line {
            (lo, hi) = (lo.min(p), hi.max(p));
        }
        let lo = lo - Vec2::splat(REACH + CELL);
        let hi = hi + Vec2::splat(REACH + CELL);
        let (nx, nz) = (((hi.x - lo.x) / CELL).ceil() as i32, ((hi.y - lo.y) / CELL).ceil() as i32);
        let mut cells = vec![vec![]; (nx * nz) as usize];
        let half = CELL * std::f32::consts::FRAC_1_SQRT_2;
        for (k, w) in line.windows(2).enumerate() {
            let (a, b) = (w[0], w[1]);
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
        Grid { lo, nx, nz, cells }
    }

    /// The nearest point of the line to `p`, if within `REACH`: how far across it `p` is (to the
    /// right of the way it runs, positive) and how far along it (m).
    fn across(&self, line: &[Vec2], p: Vec2) -> Option<(f32, f32)> {
        let (i, j) = (((p.x - self.lo.x) / CELL).floor() as i32, ((p.y - self.lo.y) / CELL).floor() as i32);
        if i < 0 || j < 0 || i >= self.nx || j >= self.nz {
            return None;
        }
        let mut best: Option<(f32, f32, f32)> = None;
        for &k in &self.cells[(j * self.nx + i) as usize] {
            let (a, b) = (line[k as usize], line[k as usize + 1]);
            let ab = b - a;
            let t = ((p - a).dot(ab) / ab.length_squared().max(1e-6)).clamp(0.0, 1.0);
            let d = p.distance(a + ab * t);
            if d < REACH && best.is_none_or(|(bd, _, _)| d < bd) {
                let side = ab.perp_dot(p - a).signum();
                best = Some((d, d * side, (k as f32 + t) * STEP));
            }
        }
        best.map(|(_, across, along)| (across, along))
    }
}

/// How far across the line (x, z) is from the middle of the track (m, positive to the right of the
/// way it runs east, that is south) and how far along it (m), if it is within a few dozen metres
/// of it.
pub fn across(x: f32, z: f32) -> Option<(f32, f32)> {
    let r = railway()?;
    r.grid.across(&r.line, Vec2::new(x, z))
}

/// The ground at (x, z), `h` as it would lie without the railway, shaped to the line's formation:
/// level across it, with banks and cuttings sloping down or up to the ground either side. Not
/// under the bridge (the stream keeps its channel), nor past the tunnels' portals.
pub fn graded(x: f32, z: f32, h: f32) -> f32 {
    let Some(r) = railway() else { return h };
    let Some((v, u)) = r.grid.across(&r.line, Vec2::new(x, z)) else { return h };
    // Under the portals' masonry too, so that the ground does not show in their mouths.
    if u < r.portals[0] - PORTAL_LENGTH || u > r.portals[1] + PORTAL_LENGTH {
        return h;
    }
    let level = r.level_at(u);
    let half = r.formation_half(u, v.signum());
    let mut e = (v.abs() - half).max(0.0);
    let b = r.bridge;
    e += 2.0 * (b.span / 2.0 - (u - b.along).abs()).max(0.0);
    let h = h.clamp(level - e * FILL_SLOPE, level + e * CUT_SLOPE);
    // Where a road crosses, it rises to the rails' top over the track and runs down either side.
    let hump = r.hump(u, v);
    if hump > 0.0 { h.max(level + RAIL_TOP * hump) } else { h }
}

/// How much of (x, z) is the track's bed, 0 to 1: the ballast and the cess beside it, in the open.
pub fn bed(x: f32, z: f32) -> f32 {
    let Some(r) = railway() else { return 0.0 };
    let Some((v, u)) = r.grid.across(&r.line, Vec2::new(x, z)) else { return 0.0 };
    if !r.open(u) {
        return 0.0;
    }
    1.0 - terrain::smoothstep(BALLAST_FOOT_HALF + 0.3, BALLAST_FOOT_HALF + 0.9, v.abs())
}

/// How much of (x, z) is the path from the station to the town, 0 to 1 (with a soft edge).
pub fn path(x: f32, z: f32) -> f32 {
    let Some(r) = railway() else { return 0.0 };
    let p = Vec2::new(x, z);
    let path = &r.station.path;
    if p.distance(r.at(r.station.along)) > 200.0 {
        return 0.0;
    }
    let d = path.windows(2).map(|w| seg_dist(p, w[0], w[1])).fold(f32::MAX, f32::min);
    1.0 - terrain::smoothstep(PATH_HALF_WIDTH - 0.3, PATH_HALF_WIDTH + 0.3, d)
}

/// How much of (x, z) is the station's gravelled yard, 0 to 1: round the building and behind the
/// platform, on the station's side of the track.
pub fn yard(x: f32, z: f32) -> f32 {
    let Some(r) = railway() else { return 0.0 };
    let Some((v, u)) = r.grid.across(&r.line, Vec2::new(x, z)) else { return 0.0 };
    let along = (u - r.station.along).abs();
    let out = v * r.station.side;
    let ends = 1.0 - terrain::smoothstep(PLATFORM_LENGTH / 2.0 + 4.0, PLATFORM_LENGTH / 2.0 + 8.0, along);
    let width = terrain::smoothstep(PLATFORM_EDGE, PLATFORM_EDGE + 0.5, out)
        * (1.0 - terrain::smoothstep(STATION_SIDE - 5.0, STATION_SIDE - 2.0, out));
    ends * width
}

/// How much the railway keeps the forest away from (x, z), 0 to 1: its formation, banks and
/// cuttings and a strip either side for the wire, and the station's yard.
pub fn clearing(x: f32, z: f32) -> f32 {
    let Some(r) = railway() else { return 0.0 };
    let Some((v, u)) = r.grid.across(&r.line, Vec2::new(x, z)) else { return 0.0 };
    if u < r.portals[0] - PORTAL_LENGTH || u > r.portals[1] + PORTAL_LENGTH {
        return 0.0;
    }
    let half = r.formation_half(u, v.signum());
    1.0 - terrain::smoothstep(half + 6.0, half + 14.0, v.abs())
}

/// What a level crossing carries over the line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Carries {
    /// A street or road.
    Road,
    /// A farm track.
    Track,
}

/// A level crossing: where the road meets the line, how far along the line it is (m), which way
/// the road runs (unit, x and z) and how wide it is (m).
#[derive(Clone, Copy, Debug)]
pub struct LevelCrossing {
    pub at: Vec2,
    pub along: f32,
    pub road: Vec2,
    pub width: f32,
    pub carries: Carries,
}

static CROSSINGS: OnceLock<Vec<LevelCrossing>> = OnceLock::new();

/// The level crossings: wherever a street or a farm track meets the line.
pub fn crossings() -> &'static [LevelCrossing] {
    let Some(r) = railway() else { return &[] };
    CROSSINGS.get_or_init(|| {
        terrain::laying_out(|| {
            let mut roads: Vec<(Vec<Vec2>, Carries, f32)> = vec![];
            if let Some(v) = crate::village::village() {
                roads.extend(
                    v.streets
                        .iter()
                        .map(|&(a, b)| (vec![a, b], Carries::Road, 2.0 * crate::village::STREET_HALF_WIDTH)),
                );
            }
            if let Some(o) = crate::farms::outskirts() {
                roads
                    .extend(o.tracks.iter().map(|t| (t.clone(), Carries::Track, 2.0 * crate::farms::TRACK_HALF_WIDTH)));
            }
            let mut out: Vec<LevelCrossing> = vec![];
            for (road, carries, width) in roads {
                for w in road.windows(2) {
                    for i in 0..r.line.len() - 1 {
                        let Some((t, at)) = segment_cross(r.line[i], r.line[i + 1], w[0], w[1]) else { continue };
                        if out.iter().any(|c| c.at.distance(at) < 6.0) {
                            continue;
                        }
                        let along = (i as f32 + t) * STEP;
                        out.push(LevelCrossing { at, along, road: (w[1] - w[0]).normalize(), width, carries });
                    }
                }
            }
            out.sort_by(|a, b| a.along.total_cmp(&b.along));
            out
        })
    })
}

/// The railway's buildings: the station building (drawn as a chalet) and the tunnels' portals
/// (drawn by the engine's own module).
pub fn buildings() -> Vec<Building> {
    let Some(r) = railway() else { return vec![] };
    let mut out = vec![r.station_building()];
    for (k, &p) in r.portals.iter().enumerate() {
        let into = if k == 0 { -1.0 } else { 1.0 };
        let along = p + into * PORTAL_LENGTH / 2.0;
        let at = r.at(along);
        let dir = r.dir(along);
        let base = r.level_at(p);
        let top = unbuilt(r.at(p + into * PORTAL_LENGTH)).max(base + TUNNEL_HEIGHT + RAIL_TOP + 1.5);
        let width = portal_width(r, p);
        out.push(Building {
            center: Vec3::new(at.x, (base + top) / 2.0, at.y),
            size: Vec3::new(PORTAL_LENGTH, top - base, width),
            yaw: (-dir.y).atan2(dir.x),
            roof: Roof::Other,
            look: Look::Plain,
        });
    }
    out
}

/// How wide a portal's face is (m): across the cutting at the height of the ground over it.
pub fn portal_width(r: &Railway, along: f32) -> f32 {
    let depth = (unbuilt(r.at(along)) - r.level_at(along)).max(PORTAL_DEPTH);
    2.0 * (r.formation_half(along, 1.0) + depth / CUT_SLOPE) + 2.0
}

/// The ballast lies this high over the formation between the sleepers (m), a little under their
/// tops.
pub const BALLAST_TOP: f32 = BALLAST_DEPTH + SLEEPER_DEPTH - 0.06;
/// A rail's head: its width (m), and its middle this far from the middle of the track.
pub const HEAD: f32 = 0.065;
pub const RAIL_AT: f32 = GAUGE / 2.0 + HEAD / 2.0;
/// The plough's banks either side of the track in winter: from the ballast's foot, their crest
/// this far out and this high over the formation (m).
const BANK_CREST: f32 = 2.7;
pub const BANK_HIGH: f32 = 0.55;
/// The ballast stops this far either side of a level crossing's middle, under the road (m).
pub const UNDER_ROAD: f32 = 4.5;

/// The ballast's cross-section in summer (across, up, texture u): its skirt under the formation
/// (to hide where the ground's mesh is coarse), its sides, and its top with the sleepers in it.
pub fn ballast_section() -> Vec<(f32, f32, f32)> {
    let u = |v: f32| (v + BALLAST_TOP_HALF) / (2.0 * BALLAST_TOP_HALF);
    let side = BALLAST_TOP_HALF - 0.2;
    vec![
        (-BALLAST_FOOT_HALF - 0.35, -0.5, 0.0),
        (-BALLAST_FOOT_HALF, 0.03, 0.02),
        (-BALLAST_TOP_HALF, BALLAST_DEPTH, 0.04),
        (-side, BALLAST_TOP, u(-side)),
        (side, BALLAST_TOP, u(side)),
        (BALLAST_TOP_HALF, BALLAST_DEPTH, 0.96),
        (BALLAST_FOOT_HALF, 0.03, 0.98),
        (BALLAST_FOOT_HALF + 0.35, -0.5, 1.0),
    ]
}

/// The snow over the track in winter (across, up, texture u): up to just under the rails' heads
/// between them, a little lower outside them, and down the ballast's sides.
pub fn snow_section() -> Vec<(f32, f32, f32)> {
    let between = RAIL_AT - HEAD / 2.0 - 0.01;
    let outside = RAIL_AT + HEAD / 2.0 + 0.01;
    vec![
        (-BALLAST_FOOT_HALF - 0.35, -0.5, 0.0),
        (-BALLAST_FOOT_HALF - 0.05, 0.06, 0.1),
        (-BALLAST_TOP_HALF - 0.05, BALLAST_DEPTH + 0.1, 0.2),
        (-outside, RAIL_TOP - 0.09, 0.3),
        (-between, RAIL_TOP - 0.035, 0.4),
        (between, RAIL_TOP - 0.035, 0.6),
        (outside, RAIL_TOP - 0.09, 0.7),
        (BALLAST_TOP_HALF + 0.05, BALLAST_DEPTH + 0.1, 0.8),
        (BALLAST_FOOT_HALF + 0.05, 0.06, 0.9),
        (BALLAST_FOOT_HALF + 0.35, -0.5, 1.0),
    ]
}

/// A plough's bank's section (metres out from the middle of the track, up over the formation,
/// texture u) where its crest is `high` over the formation.
pub fn bank_section(high: f32) -> [(f32, f32, f32); 4] {
    [
        (BALLAST_FOOT_HALF + 0.1, -0.1, 0.0),
        (BANK_CREST - 0.3, high, 0.3),
        (BANK_CREST + 0.4, high * 0.85, 0.6),
        (BANK_CREST + 1.6, -0.2, 1.0),
    ]
}

/// How high the bank on the side `side` is `along` the line, at the point `k` of a run of `n`:
/// tapered at the ends of a run, and lumpy along it.
pub fn bank_high(along: f32, side: f32, k: usize, n: usize) -> f32 {
    use terrain::{fbm, smoothstep};
    let taper = smoothstep(0.0, 4.0, k as f32).min(smoothstep(0.0, 4.0, (n - 1 - k) as f32));
    BANK_HIGH * taper * (0.75 + 0.5 * fbm(along / 9.0, side * 3.0, 2))
}

/// The points along a run of the banks are this far apart (m).
const BANK_STEP: f32 = 3.0;

impl Railway {
    /// The runs of the plough's banks in winter: their side (+1 right, -1 left) and the points along
    /// the line, [`BANK_STEP`] apart. Broken where the roads cross, on the bridge and along the platform.
    pub fn bank_runs(&self) -> Vec<(f32, Vec<f32>)> {
        let (a, b) = (self.portals[0] + 15.0, self.portals[1] - 15.0);
        let clear = |u: f32, side: f32| {
            let road = self.hump(u, 0.0) > 0.0 || self.at_ground.iter().any(|&c| (c - u).abs() < 9.0);
            let bridge = (u - self.bridge.along).abs() < self.bridge.span / 2.0 + 2.0;
            let platform =
                side * self.station.side > 0.0 && (u - self.station.along).abs() < PLATFORM_LENGTH / 2.0 + 3.0;
            !(road || bridge || platform)
        };
        let mut out = vec![];
        for side in [-1.0f32, 1.0] {
            let mut run: Vec<f32> = vec![];
            let mut u = a;
            while u <= b {
                if clear(u, side) {
                    run.push(u);
                } else {
                    out.push((side, std::mem::take(&mut run)));
                }
                u += BANK_STEP;
            }
            out.push((side, run));
        }
        out.retain(|(_, run)| run.len() >= 3);
        out
    }
}

/// The top of what is laid on the formation at (x, z), as it is drawn: the ballast, and in winter
/// the snow over it and the plough's banks beside it. None off the line, on its bridge, in its
/// tunnels and under the roads that cross it.
pub fn laid(x: f32, z: f32, winter: bool) -> Option<f32> {
    static RUNS: OnceLock<Vec<(f32, Vec<f32>)>> = OnceLock::new();
    let (v, u) = across(x, z)?;
    let r = railway()?;
    let bridge = (u - r.bridge.along).abs() < r.bridge.span / 2.0;
    if v.abs() > BANK_CREST + 1.6 || !r.open(u) || bridge {
        return None;
    }
    let up = |section: &[(f32, f32, f32)], v: f32| {
        crate::surface::along_section(section.iter().map(|&(v, up, _)| (v, up)), v)
    };
    let road = r.at_ground.iter().any(|&c| (c - u).abs() < UNDER_ROAD);
    let track = if road { None } else { up(&if winter { snow_section() } else { ballast_section() }, v) };
    let bank = winter.then(|| {
        let side = v.signum();
        let runs = RUNS.get_or_init(|| r.bank_runs());
        let (_, run) = runs.iter().find(|(s, run)| *s == side && (run[0]..=run[run.len() - 1]).contains(&u))?;
        let k = (((u - run[0]) / BANK_STEP) as usize).min(run.len() - 2);
        let t = (u - run[k]) / BANK_STEP;
        let (a, b) = (bank_high(run[k], side, k, run.len()), bank_high(run[k + 1], side, k + 1, run.len()));
        up(&bank_section(a + (b - a) * t), v.abs())
    });
    let top = track.into_iter().chain(bank.flatten()).max_by(f32::total_cmp)?;
    Some(r.level_at(u) + top)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terrain::{ground_height, natural_height};
    use crate::{farms, lakeside, recreation, stream, trails, village};
    use glam::Vec3Swizzles;

    fn r() -> &'static Railway {
        railway().expect("the Alpine Valley has its railway")
    }

    /// Every point of the line in the open, `every` metres apart (along, x and z).
    fn open_points(every: f32) -> Vec<(f32, Vec2)> {
        let r = r();
        let mut out = vec![];
        let mut u = r.portals[0];
        while u <= r.portals[1] {
            out.push((u, r.at(u)));
            u += every;
        }
        out
    }

    fn line_dist(line: &[Vec2], p: Vec2) -> f32 {
        line.windows(2).map(|w| seg_dist(p, w[0], w[1])).fold(f32::MAX, f32::min)
    }

    /// The line runs the length of the valley floor, from a tunnel at its west end to a tunnel at
    /// its east end, in smooth curves no tighter than a metre-gauge line takes at speed.
    #[test]
    fn the_line_runs_the_valley_from_tunnel_to_tunnel() {
        let r = r();
        let [w, e] = r.portals;
        assert!(r.at(w).x < -1200.0 && r.at(e).x > 1200.0, "portals at {} and {}", r.at(w), r.at(e));
        assert!(e - w > 2500.0, "{:.0} m in the open", e - w);
        // Into the mountains at both ends: the ground is well over the line past the portals.
        for (u, into) in [(w, -1.0), (e, 1.0)] {
            let past = u + into * 40.0;
            let depth = natural_height(r.at(past).x, r.at(past).y) - r.level_at(past);
            assert!(depth > PORTAL_DEPTH + 3.0, "only {depth:.1} m of hill over the tunnel at {}", r.at(past));
        }
        for wv in r.line.windows(2) {
            assert!((wv[0].distance(wv[1]) - STEP).abs() < 0.05, "a gap in the line at {}", wv[0]);
        }
        let l = &r.line;
        for i in 5..l.len() - 5 {
            let (a, b) = (l[i] - l[i - 5], l[i + 5] - l[i]);
            let radius = 0.5 * (a.length() + b.length()) / a.angle_to(b).abs().max(1e-6);
            assert!(radius > MIN_RADIUS, "a {radius:.0} m curve at {}", l[i]);
        }
    }

    /// Nowhere in the open does the line climb or fall more than 3 % over 50 m; through the
    /// station it is level.
    #[test]
    fn the_grades_are_gentle() {
        let r = r();
        let mut u = r.portals[0] - 200.0;
        while u + 50.0 <= r.portals[1] + 200.0 {
            let grade = (r.level_at(u + 50.0) - r.level_at(u)) / 50.0;
            assert!(grade.abs() < MAX_GRADE, "{:.1} % at {}", grade * 100.0, r.at(u));
            u += 2.0;
        }
        let s = r.station.along;
        // Straight along the platform, so that its edge keeps the same distance from the track.
        let (p, q) = (r.at(s - PLATFORM_LENGTH / 2.0 - 5.0), r.at(s + PLATFORM_LENGTH / 2.0 + 5.0));
        let mut u = s - PLATFORM_LENGTH / 2.0 - 5.0;
        while u < s + PLATFORM_LENGTH / 2.0 + 5.0 {
            assert!(seg_dist(r.at(u), p, q) < 0.05, "the line curves through the station at {}", r.at(u));
            u += 2.0;
        }
        let (a, b) = (r.level_at(s - PLATFORM_LENGTH / 2.0), r.level_at(s + PLATFORM_LENGTH / 2.0));
        assert!((a - b).abs() < 0.05, "the station is not level: {a:.2} to {b:.2}");
    }

    /// The ground is shaped to the line: level across the formation, on banks and in cuttings of
    /// a few metres at most; under the bridge the stream keeps its channel.
    #[test]
    fn the_ground_is_graded_to_the_formation() {
        let r = r();
        let b = r.bridge;
        let (mut most_fill, mut most_cut) = (0.0f32, 0.0f32);
        for (u, p) in open_points(3.0) {
            let level = r.level_at(u);
            let natural = unbuilt(p);
            most_fill = most_fill.max(level - natural);
            most_cut = most_cut.max(natural - level);
            if (u - b.along).abs() < b.span / 2.0 + 1.0 {
                continue;
            }
            if r.at_ground.iter().any(|&a| (a - u).abs() < 10.0) {
                continue;
            }
            for across_ in [-FORMATION_HALF + 0.2, 0.0, FORMATION_HALF - 0.2] {
                let q = r.point(u, across_);
                assert!((ground_height(q.x, q.y) - level).abs() < 0.05, "the formation is not level at {q}");
            }
        }
        assert!(most_fill < 7.0, "a bank {most_fill:.1} m high");
        assert!(most_cut < PORTAL_DEPTH + 0.5, "a cutting {most_cut:.1} m deep");
        // The stream keeps its channel under the bridge and past the banks beside it.
        for n in &stream::stream().unwrap().nodes {
            if across(n.at.x, n.at.y).is_some() {
                assert!(ground_height(n.at.x, n.at.y) < n.surface, "the stream is filled in at {}", n.at);
            }
        }
    }

    /// The bridge over the stream: one crossing, carried on a bridge whose ends stand on the banks
    /// and whose deck is the line's level, well over the water.
    #[test]
    fn a_bridge_carries_the_line_over_the_stream() {
        let r = r();
        let s = stream::stream().unwrap();
        let course: Vec<Vec2> = s.nodes.iter().map(|n| n.at).collect();
        let mut crossings = 0;
        let open: Vec<Vec2> = open_points(STEP).into_iter().map(|(_, p)| p).collect();
        for w in open.windows(2) {
            for k in course.windows(2) {
                if segment_cross(w[0], w[1], k[0], k[1]).is_some() {
                    crossings += 1;
                }
            }
        }
        assert_eq!(crossings, 1, "the line crosses the stream {crossings} times");
        let rail: Vec<_> = stream::bridges().iter().filter(|b| b.carries == stream::Carries::Rail).collect();
        assert_eq!(rail.len(), 1, "{} railway bridges", rail.len());
        let b = rail[0];
        assert!(b.at.distance(r.at(r.bridge.along)) < 1.0);
        assert!((b.span - r.bridge.span).abs() < 0.01);
        assert!((b.deck - r.level_at(r.bridge.along)).abs() < 0.05, "the deck is not at the line's level");
        let (_, n) = s.nearest(b.at).unwrap();
        assert!(b.deck > n.surface + 2.0, "the deck {:.1} m over the water", b.deck - n.surface);
        for end in [-1.0, 1.0] {
            let e = b.at + b.along * end * b.span / 2.0;
            assert!(stream::distance(e.x, e.y) > n.half_width + 2.0, "the bridge's end in the stream at {e}");
        }
    }

    /// The line keeps clear of the town's houses and the farms' buildings, the cross-country loop
    /// and the sledging hill, the piste, the lake and the lakeside, the farmyards and the pasture,
    /// the streets and tracks (but where it crosses them), the trails and the stream (but on its
    /// bridge), with its banks and cuttings.
    #[test]
    fn the_line_keeps_clear() {
        let r = r();
        let v = village::village().unwrap();
        let o = farms::outskirts().unwrap();
        let xings = crossings();
        let rec = recreation::recreation().unwrap();
        for (u, c) in open_points(4.0) {
            let near_crossing = xings.iter().any(|x| (x.along - u).abs() < 30.0);
            // The stream meanders by the bridge: it may come nearer there.
            let by_bridge = (u - r.bridge.along).abs() < r.bridge.span / 2.0 + 50.0;
            let at_station = (u - r.station.along).abs() < 60.0;
            for off in [-FORMATION_HALF - 3.0, 0.0, FORMATION_HALF + 3.0] {
                let p = r.point(u, off);
                assert!(!village::indoors(p.x, p.y) && !farms::indoors(p.x, p.y), "the line through a house at {p}");
                assert!(
                    v.structures.iter().all(|s| s.center.xz().distance(p) > 0.5 * s.size.x.max(s.size.z) + 12.0),
                    "the line by a house at {p}"
                );
                assert!(o.sheds.iter().all(|s| !s.contains(p, 10.0)), "the line by a farm building at {p}");
                assert!(recreation::track(p.x, p.y) == 0.0 && recreation::run(p.x, p.y) == (0.0, 0.0));
                assert!(line_dist(&rec.ski_loop, p) > 40.0, "the line by the loop at {p}");
                assert!(village::piste(p.x, p.y) == 0.0, "the line on the piste at {p}");
                assert!(!terrain::is_water(p.x, p.y), "the line in the water at {p}");
                assert!(lakeside::clearing(p.x, p.y) == 0.0, "the line on the lakeside at {p}");
                assert!(trails::path(p.x, p.y) == 0.0, "the line on a trail at {p}");
                if !at_station {
                    assert!(village::path(p.x, p.y) == 0.0, "the line on a town path at {p}");
                }
                if !near_crossing {
                    assert!(village::street(p.x, p.y) > village::STREET_HALF_WIDTH + 6.0, "by a street at {p}");
                    assert!(farms::clearing(p.x, p.y) < 0.5, "in a farmyard or by a track at {p}");
                }
                let room = if by_bridge { 6.0 } else { 25.0 };
                if (u - r.bridge.along).abs() > r.bridge.span / 2.0 {
                    assert!(stream::distance(p.x, p.y) > room, "the line by the stream at {p}");
                }
            }
            // Clear of the runway and its approaches.
            assert!(c.x.abs() > 150.0 || c.y.abs() > 420.0, "the line in the runway's approach at {c}");
        }
    }

    /// Every street and farm track that meets the line does so at a level crossing, nearly square
    /// to it, where the line is at the ground's level (no hump for the road).
    #[test]
    fn a_level_crossing_wherever_a_road_meets_the_line() {
        let r = r();
        let v = village::village().unwrap();
        let o = farms::outskirts().unwrap();
        let open: Vec<Vec2> = open_points(STEP).into_iter().map(|(_, p)| p).collect();
        let mut roads: Vec<Vec<Vec2>> = v.streets.iter().map(|&(a, b)| vec![a, b]).collect();
        roads.extend(o.tracks.iter().cloned());
        let mut met = vec![];
        for road in &roads {
            for w in road.windows(2) {
                for l in open.windows(2) {
                    if let Some((_, at)) = segment_cross(l[0], l[1], w[0], w[1]) {
                        met.push(at);
                    }
                }
            }
        }
        let xings = crossings();
        assert!(met.len() >= 2, "the line meets {} roads", met.len());
        assert!(xings.iter().any(|c| c.carries == Carries::Road), "no level crossing with a street");
        for at in &met {
            assert!(
                xings.iter().any(|c| c.at.distance(*at) < 3.0),
                "no level crossing where a road meets the line at {at}"
            );
        }
        for c in xings {
            assert!(r.open(c.along));
            // The road runs over the rails at their top.
            assert!(r.at_ground.iter().any(|&a| (a - c.along).abs() < 2.5), "no hump for the road at {}", c.at);
            let top = ground_height(c.at.x, c.at.y);
            assert!(
                (top - r.rail_top(c.along)).abs() < 0.02,
                "the road {:.2} m off the rails' top",
                top - r.rail_top(c.along)
            );
            let square = c.road.dot(r.dir(c.along)).abs();
            assert!(square < 0.7, "a road crosses at a slant ({square:.2}) at {}", c.at);
            let hump = r.level_at(c.along) - unbuilt(c.at);
            assert!(hump.abs() < 0.8, "the line {hump:.1} m over the ground at the crossing at {}", c.at);
        }
    }

    /// The station is on the edge of the town: a level platform beside the track on the town's
    /// side, a building and a shelter, and a path down to a lane of the town that keeps off the
    /// houses.
    #[test]
    fn the_station_is_on_the_edge_of_the_town() {
        let r = r();
        let v = village::village().unwrap();
        let mid = r.at(r.station.along);
        let nearest = v.structures.iter().map(|s| s.center.xz().distance(mid)).fold(f32::MAX, f32::min);
        assert!(nearest < 150.0, "the nearest house is {nearest:.0} m from the station");
        assert!(mid.distance(village::CENTRE) < village::RADIUS + 200.0, "the station far from the town");
        // On the town's side.
        assert!(r.dir(r.station.along).perp().dot(village::CENTRE - mid) * r.station.side > 0.0);
        let b = r.station_building();
        let foot = b.center.y - b.size.y / 2.0;
        for (along, out) in
            [(-PLATFORM_LENGTH / 2.0, PLATFORM_EDGE), (PLATFORM_LENGTH / 2.0, 5.5), (BUILDING_AT.x, BUILDING_AT.y)]
        {
            let p = r.at_station(along, out);
            assert!(
                (ground_height(p.x, p.y) - r.level_at(r.station.along)).abs() < 0.05,
                "the yard is not level at {p}"
            );
        }
        assert!(
            (foot - ground_height(b.center.x, b.center.z)).abs() < 0.4,
            "the building does not stand on the ground"
        );
        assert!(terrain::buildings().iter().any(|o| o.center.distance(b.center) < 0.01), "the station is not solid");
        let path = &r.station.path;
        let end = *path.last().unwrap();
        assert!(
            village::street(end.x, end.y) < village::STREET_HALF_WIDTH + 1.0,
            "the path ends off the lane at {end}"
        );
        for &p in path {
            assert!(!village::indoors(p.x, p.y), "the path through a house at {p}");
            assert!(
                v.structures.iter().all(|s| s.center.xz().distance(p) > 0.5 * s.size.x.min(s.size.z) + 1.5),
                "by a house at {p}"
            );
            assert!(path_dist(p) < 0.01);
        }
        let yard_at = r.at_station(BUILDING_AT.x + BUILDING_SIZE.x / 2.0 + 4.0, STATION_SIDE - 6.0);
        assert!(yard(yard_at.x, yard_at.y) > 0.99, "no yard by the building at {yard_at}");
        let track = r.at_station(0.0, 0.0);
        assert!(yard(track.x, track.y) == 0.0, "the yard on the track");
        let first = path[0];
        assert!(super::path(first.x, first.y) > 0.99);
    }

    fn path_dist(p: Vec2) -> f32 {
        line_dist(&r().station.path, p)
    }

    /// No tree, young tree or bush stands on the line's formation or its yard.
    #[test]
    fn the_forest_keeps_off_the_line() {
        let r = r();
        let on = |x: f32, z: f32| {
            across(x, z).is_some_and(|(v, u)| r.open(u) && v.abs() < r.formation_half(u, v.signum()) + 3.0)
        };
        for t in terrain::trees() {
            assert!(!on(t.pos.x, t.pos.z), "a tree on the line at {}", t.pos);
        }
        for p in terrain::undergrowth() {
            assert!(!on(p.pos.x, p.pos.z), "a {:?} on the line at {}", p.kind, p.pos);
        }
        let mid = r.at(1000.0);
        assert!(clearing(mid.x, mid.y) == 1.0 && bed(mid.x, mid.y) > 0.99);
        assert_eq!(clearing(-2000.0, 2000.0), 0.0);
    }

    /// The portals are solid, over the tunnels' mouths, as tall as the hill over them.
    #[test]
    fn the_tunnels_have_portals() {
        let r = r();
        let all = buildings();
        assert_eq!(all.len(), 3);
        for (k, &p) in r.portals.iter().enumerate() {
            let b = &all[k + 1];
            assert!(b.center.xz().distance(r.at(p)) < PORTAL_LENGTH, "no portal at {}", r.at(p));
            let top = b.center.y + b.size.y / 2.0;
            assert!(top - r.rail_top(p) > TUNNEL_HEIGHT + 1.0);
            assert!(b.size.z > TUNNEL_WIDTH + 4.0);
        }
    }
}
