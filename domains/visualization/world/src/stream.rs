//! The mountain stream: it rises in a gully high on the south-western mountains, comes down the
//! slope in small cascades, wanders across the valley floor (east of the west farm, across its
//! track, then north past the airfield's approaches) and runs into the lake at the west end of
//! the lakeside, under the path along the shore.
//!
//! Its course is found on the land as it lies (`terrain::natural_height`): the cheapest way down
//! from the spring to the lake, where climbing costs dear and the runway's approaches, the town,
//! the farms and the lakeside's lawn are out of bounds. It is smoothed, set to meander where the
//! floor is flat, and its water's surface is made to fall all the way (it never runs uphill),
//! in steps where the slope is steep. The channel is cut into the ground ([`carved`], which
//! `terrain::ground_height` applies to the natural ground: the physics and everything set on the
//! ground see it). Where a street, a farm track, a footpath or the railway crosses it, a bridge
//! carries it over ([`bridges`]); the road, track and railway bridges are solid ([`buildings`]). Willows and alders
//! grow along its banks ([`shrubs`]) and the forest keeps out of its channel ([`clearing`]).
//!
//! Laid out once, the same every time. The engine's `stream` module draws the water and the
//! bridges.

use crate::terrain::{self, Building, LAKE_CENTER, Look, Plant, PlantKind, Roof, WATER_LEVEL};
use glam::{Vec2, Vec3};
use std::sync::OnceLock;

/// The spring is the cheapest high point (`SPRING_HEIGHT`) on the mountain in this box (x, z).
const SPRING_BOX: (Vec2, Vec2) = (Vec2::new(-1000.0, 1650.0), Vec2::new(-400.0, 2100.0));
const SPRING_HEIGHT: (f32, f32) = (180.0, 240.0);
/// It runs into the lake at this angle about the lake's centre (degrees, from +x toward +z), at
/// the west end of the lakeside's shore path, between two of its benches.
const MOUTH_DEG: f32 = 143.0;
/// Out of bounds: the runway's approaches (|x| < 150 for |z| < 400) with room to spare.
const APPROACH: Vec2 = Vec2::new(172.0, 440.0);

/// Where the floor dips, the stream keeps its level by up to this much over the land, between
/// banks it has built up (m).
const FILL: f32 = 1.0;
/// The water's surface this far below the banks on the valley floor (m).
const FREEBOARD: f32 = 0.35;
/// The bank rises from the water's edge to its top over this much ground (m).
const BANK: f32 = 2.0;
/// The ground the channel's side cuts through rises at most this steeply (rise per metre).
const CUT_SLOPE: f32 = 0.9;
/// Nothing is carved further than this from the middle of the stream (m).
const REACH: f32 = 13.0;
/// The course's nodes are this far apart (m).
const STEP: f32 = 3.0;

/// A point of the stream's course, from the spring (first) to the lake (last).
#[derive(Clone, Copy, Debug)]
pub struct Node {
    pub at: Vec2,
    /// How far down the course from the spring (m).
    pub along: f32,
    /// Which way the water flows (unit, x and z).
    pub dir: Vec2,
    /// Half the width of the water (m).
    pub half_width: f32,
    /// The water's surface (m).
    pub surface: f32,
    /// The bed of the channel, under the middle of the stream (m).
    pub bed: f32,
    /// The top of the banks: the lower of the natural ground either side (m).
    pub bank: f32,
    /// How fast the surface falls here (m per m): above 0.1 or so it is white water.
    pub fall: f32,
}

pub struct Stream {
    pub nodes: Vec<Node>,
    /// The segments (index of their first node) by cell of `CELL` metres, over `lo`..
    cells: Vec<Vec<u32>>,
    lo: Vec2,
    columns: usize,
    rows: usize,
}

/// The cell size of the stream's lookup grid (m): wider than `REACH`, so a point's segments are in
/// its own cell or the next.
const CELL: f32 = 16.0;

impl Stream {
    fn new(nodes: Vec<Node>) -> Stream {
        let lo = nodes.iter().fold(Vec2::MAX, |a, n| a.min(n.at)) - Vec2::splat(CELL * 2.0);
        let hi = nodes.iter().fold(Vec2::MIN, |a, n| a.max(n.at)) + Vec2::splat(CELL * 2.0);
        let columns = ((hi.x - lo.x) / CELL).ceil() as usize;
        let rows = ((hi.y - lo.y) / CELL).ceil() as usize;
        let mut s = Stream { nodes, cells: vec![vec![]; columns * rows], lo, columns, rows };
        for i in 0..s.nodes.len() - 1 {
            let (a, b) = (s.nodes[i].at, s.nodes[i + 1].at);
            let mut seen = vec![];
            for p in [a, b, (a + b) / 2.0] {
                if let Some(c) = s.cell(p)
                    && !seen.contains(&c)
                {
                    seen.push(c);
                    s.cells[c].push(i as u32);
                }
            }
        }
        s
    }

    fn cell(&self, p: Vec2) -> Option<usize> {
        let (i, j) = (((p.x - self.lo.x) / CELL).floor(), ((p.y - self.lo.y) / CELL).floor());
        (i >= 0.0 && j >= 0.0 && (i as usize) < self.columns && (j as usize) < self.rows)
            .then(|| j as usize * self.columns + i as usize)
    }

    /// The segments near `p` (within a cell), each once.
    fn near(&self, p: Vec2) -> impl Iterator<Item = usize> + '_ {
        let (i, j) = (((p.x - self.lo.x) / CELL).floor() as i64, ((p.y - self.lo.y) / CELL).floor() as i64);
        (-1..=1).flat_map(move |dj| {
            (-1..=1).flat_map(move |di| {
                let (ci, cj) = (i + di, j + dj);
                let ok = ci >= 0 && cj >= 0 && (ci as usize) < self.columns && (cj as usize) < self.rows;
                let cell: &[u32] = if ok { &self.cells[cj as usize * self.columns + ci as usize] } else { &[] };
                cell.iter().map(|&k| k as usize)
            })
        })
    }

    /// The nearest point of the course to `p`: how far it is, and the stream there (its values
    /// interpolated between the nodes), if it is within `REACH`.
    pub fn nearest(&self, p: Vec2) -> Option<(f32, Node)> {
        let mut best: Option<(f32, usize, f32)> = None;
        for i in self.near(p) {
            let (a, b) = (self.nodes[i].at, self.nodes[i + 1].at);
            let ab = b - a;
            let t = ((p - a).dot(ab) / ab.length_squared().max(1e-6)).clamp(0.0, 1.0);
            let d = p.distance(a + ab * t);
            if best.is_none_or(|(bd, _, _)| d < bd) {
                best = Some((d, i, t));
            }
        }
        best.map(|(d, i, t)| (d, lerp_node(&self.nodes[i], &self.nodes[i + 1], t)))
    }
}

fn lerp_node(a: &Node, b: &Node, t: f32) -> Node {
    let l = |x: f32, y: f32| x + (y - x) * t;
    Node {
        at: a.at.lerp(b.at, t),
        along: l(a.along, b.along),
        dir: a.dir.lerp(b.dir, t).normalize_or(a.dir),
        half_width: l(a.half_width, b.half_width),
        surface: l(a.surface, b.surface),
        bed: l(a.bed, b.bed),
        bank: l(a.bank, b.bank),
        fall: l(a.fall, b.fall),
    }
}

static STREAM: OnceLock<Stream> = OnceLock::new();

/// The stream, if the place has it: the Alpine Valley does, in every season.
pub fn stream() -> Option<&'static Stream> {
    terrain::alpine().then(|| STREAM.get_or_init(|| terrain::laying_out(|| Stream::new(lay_out()))))
}

/// The channel's cross-section at `d` metres from the middle of the stream `n`: the height the
/// ground is shaped to. Flat bed in the middle, up to the water's edge at
/// `half_width`, the bank up to its top over `BANK`, then a cut side up to the ground.
fn section(n: &Node, d: f32) -> f32 {
    let w = n.half_width;
    let top = n.surface + FREEBOARD + 0.25;
    if d < w {
        n.bed + (n.surface - n.bed) * terrain::smoothstep(0.4 * w, w, d)
    } else if d < w + BANK {
        n.surface + (top - n.surface) * terrain::smoothstep(w, w + BANK, d)
    } else {
        top + (d - w - BANK) * CUT_SLOPE + (d - REACH + 1.0).max(0.0) * 100.0
    }
}

/// The ground at (x, z), `natural` as the land lies, with the stream's channel cut into it.
pub fn carved(x: f32, z: f32, natural: f32) -> f32 {
    let Some(s) = stream() else { return natural };
    let p = Vec2::new(x, z);
    let mut h = natural;
    let last = s.nodes.len() - 2;
    for i in s.near(p) {
        let (a, b) = (&s.nodes[i], &s.nodes[i + 1]);
        let ab = b.at - a.at;
        let t = (p - a.at).dot(ab) / ab.length_squared().max(1e-6);
        // Only the segments beside the point (a little past their ends, for the outside of a
        // bend): a segment further down a cascade would cut the bank beside the pool above it.
        if (t < -0.4 && i > 0) || (t > 1.4 && i < last) {
            continue;
        }
        let t = t.clamp(0.0, 1.0);
        let d = p.distance(a.at + ab * t);
        if d < REACH {
            h = h.min(section(&lerp_node(a, b, t), d));
        }
    }
    // Where the floor dips below the water, low banks are built up beside it (a levee, falling
    // away gently), as a stream builds them with what it drops in a flood.
    let ashore = terrain::lake_factor(x, z) > 1.3;
    if let Some((d, n)) = s.nearest(p).filter(|(d, _)| *d < REACH && ashore) {
        let w = n.half_width;
        let top = n.surface + FREEBOARD + 0.25;
        let floor = if d < w + BANK { section(&n, d) } else { top - (d - w - BANK) * LEVEE_SLOPE };
        h = h.max(floor);
    }
    h
}

/// A built-up bank falls away this gently (rise per metre).
const LEVEE_SLOPE: f32 = 0.35;

/// How far (x, z) is from the middle of the stream (m); far if there is none near.
pub fn distance(x: f32, z: f32) -> f32 {
    stream().and_then(|s| s.nearest(Vec2::new(x, z))).map_or(f32::MAX, |(d, _)| d)
}

/// Vertices across the water.
pub const ACROSS: usize = 6;
/// The water's surface is drawn this far over the world's (m), clear of the bed.
pub const LIFT: f32 = 0.02;
/// Where the water falls faster than this (m per m) it is white.
pub const WHITE_WATER: f32 = 0.08;
/// In winter the snow lies this far over the water's level, where it has bridged it (m).
const SNOW_BRIDGE: f32 = 0.22;

/// The nodes to draw water at: from the spring to just past the shore, where the lake's own
/// surface takes over.
pub fn wet_nodes(nodes: &[Node]) -> &[Node] {
    let shore = nodes.iter().position(|k| terrain::lake_factor(k.at.x, k.at.y) < 0.98).unwrap_or(nodes.len() - 1);
    &nodes[..(shore + 2).min(nodes.len())]
}

/// What covers the stream in winter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cover {
    /// Open water: it runs too fast to freeze.
    Open,
    /// Shelf ice grown out from the banks: grey, the snow blown off it.
    Ice,
    /// Snow lying on ice that has bridged the stream.
    Snow,
}

impl Cover {
    /// Its colour (linear).
    pub fn colour(self) -> [f32; 4] {
        match self {
            Cover::Open => [0.012, 0.016, 0.018, 1.0],
            Cover::Ice => [0.30, 0.36, 0.42, 1.0],
            Cover::Snow => [0.74, 0.78, 0.84, 1.0],
        }
    }

    /// How far over the water's level its top is (m).
    pub fn lift(self) -> f32 {
        match self {
            Cover::Open => LIFT,
            Cover::Ice => LIFT + 0.04,
            Cover::Snow => SNOW_BRIDGE,
        }
    }
}

/// What covers the stream in winter at node `k` (`a` across it, -1 to 1): open water down its
/// middle, shelf ice at its edges (wider where it runs slow), and a snow bridge right across it in
/// a few slow stretches.
pub fn cover_in_winter(k: &Node, a: f32) -> Cover {
    let fast = (k.fall / WHITE_WATER).min(1.0);
    let calm = terrain::fbm(k.along / 22.0 + 3.0, 7.5, 2) - 0.3 * fast;
    if calm > 0.66 {
        return Cover::Snow;
    }
    // The shelf ice reaches in from the banks by a share of the width that wanders along it.
    let shelf = 0.55 + 0.4 * terrain::fbm(k.along / 9.0 - 4.0, 2.5, 2) - 0.35 * fast + 0.2 * calm;
    if a.abs() > 1.0 - shelf.clamp(0.1, 0.75) { Cover::Ice } else { Cover::Open }
}

/// The top of the ice or snow over the stream at (x, z) in winter, as it is drawn (a ribbon of
/// [`ACROSS`] points across the water at each node): none beside the stream or over open water.
pub fn covered(x: f32, z: f32) -> Option<f32> {
    static WET: OnceLock<usize> = OnceLock::new();
    let s = stream()?;
    let wet = *WET.get_or_init(|| wet_nodes(&s.nodes).len());
    let p = Vec2::new(x, z);
    let (i, t, _) = s
        .near(p)
        .filter(|&i| i + 1 < wet)
        .map(|i| {
            let (a, b) = (s.nodes[i].at, s.nodes[i + 1].at);
            let t = ((p - a).dot(b - a) / (b - a).length_squared().max(1e-6)).clamp(0.0, 1.0);
            (i, t, p.distance(a.lerp(b, t)))
        })
        .min_by(|a, b| a.2.total_cmp(&b.2))?;
    let n = lerp_node(&s.nodes[i], &s.nodes[i + 1], t);
    let across = (p - n.at).dot(n.dir.perp()) / (n.half_width + 0.3);
    if across.abs() > 1.0 {
        return None;
    }
    let j = (across + 1.0) / 2.0 * (ACROSS - 1) as f32;
    let j0 = (j as usize).min(ACROSS - 2);
    let mut solid = false;
    let mut row = |k: &Node| {
        let mut at = |j: usize| {
            let c = cover_in_winter(k, 2.0 * j as f32 / (ACROSS - 1) as f32 - 1.0);
            solid |= c != Cover::Open;
            k.surface + c.lift()
        };
        let (a, b) = (at(j0), at(j0 + 1));
        a + (b - a) * (j - j0 as f32)
    };
    let (a, b) = (row(&s.nodes[i]), row(&s.nodes[i + 1]));
    solid.then_some(a + (b - a) * t)
}

/// How much the stream keeps the forest away from (x, z), 0 to 1: its water and banks.
pub fn clearing(x: f32, z: f32) -> f32 {
    let Some((d, n)) = stream().and_then(|s| s.nearest(Vec2::new(x, z))) else { return 0.0 };
    1.0 - terrain::smoothstep(n.half_width + BANK + 1.5, n.half_width + BANK + 6.0, d)
}

// --- The course -------------------------------------------------------------------------------

/// The routing grid: 10 m cells over the south-west of the valley.
const GRID_LO: Vec2 = Vec2::new(-1300.0, -520.0);
const GRID_CELL: f32 = 10.0;
const GRID_W: usize = 170;
const GRID_H: usize = 268;

fn grid_at(i: usize) -> Vec2 {
    GRID_LO + Vec2::new((i % GRID_W) as f32, (i / GRID_W) as f32) * GRID_CELL
}

/// The lakeside's lawn and beach: the shore from the lakeside's first jetty round to past its
/// shore path, all but the gap where the stream comes in.
fn lakeside(p: Vec2) -> bool {
    let d = p - LAKE_CENTER;
    let deg = d.y.atan2(d.x).to_degrees();
    terrain::lake_factor(p.x, p.y) < 1.5 && (60.0..170.0).contains(&deg) && (deg - MOUTH_DEG).abs() > 2.5
}

/// Where the stream may not go.
fn out_of_bounds(p: Vec2) -> bool {
    let town = crate::village::CENTRE;
    (p.x.abs() < APPROACH.x && p.y.abs() < APPROACH.y)
        || p.distance(town) < crate::village::RADIUS + 150.0
        || [crate::farms::WEST, crate::farms::SOUTH, crate::farms::EAST].iter().any(|f| p.distance(f.0) < 75.0)
        || lakeside(p)
        // The hollows of the floor lower than the lake: the stream could not get out of them.
        || (terrain::lake_factor(p.x, p.y) > 1.2 && natural(p) < WATER_LEVEL + 0.55)
}

/// The cheapest way down to `target` from every cell: the next cell toward it (`u32::MAX` at the
/// target or where there is none) and the cost. Climbing costs dear, a very steep drop a little.
fn routes(h: &[f32], target: impl Fn(Vec2) -> bool) -> (Vec<u32>, Vec<f32>) {
    use std::cmp::Reverse;
    use std::collections::BinaryHeap;
    let n = GRID_W * GRID_H;
    let mut cost = vec![f32::MAX; n];
    let mut next = vec![u32::MAX; n];
    let mut heap = BinaryHeap::new();
    let open: Vec<bool> = (0..n).map(|i| !out_of_bounds(grid_at(i))).collect();
    // How much lower each cell is than the ground 30 m round it.
    let at =
        |x: i64, z: i64| h[(z.clamp(0, GRID_H as i64 - 1) * GRID_W as i64 + x.clamp(0, GRID_W as i64 - 1)) as usize];
    let hollow: Vec<f32> = (0..n)
        .map(|i| {
            let (x, z) = ((i % GRID_W) as i64, (i / GRID_W) as i64);
            let ring = [(3, 0), (-3, 0), (0, 3), (0, -3), (2, 2), (-2, 2), (2, -2), (-2, -2)];
            ring.iter().map(|&(dx, dz)| at(x + dx, z + dz)).sum::<f32>() / 8.0 - h[i]
        })
        .collect();
    for i in 0..n {
        if open[i] && target(grid_at(i)) {
            cost[i] = 0.0;
            heap.push(Reverse((0u32, i)));
        }
    }
    while let Some(Reverse((c, v))) = heap.pop() {
        let c = f32::from_bits(c);
        if c > cost[v] {
            continue;
        }
        let (vx, vz) = ((v % GRID_W) as i64, (v / GRID_W) as i64);
        for (dx, dz) in [(-1, -1), (0, -1), (1, -1), (-1, 0), (1, 0), (-1, 1), (0, 1), (1, 1)] {
            let (ux, uz) = (vx + dx, vz + dz);
            if ux < 0 || uz < 0 || ux >= GRID_W as i64 || uz >= GRID_H as i64 {
                continue;
            }
            let u = uz as usize * GRID_W + ux as usize;
            if !open[u] {
                continue;
            }
            // The water goes from u down to v.
            let l = GRID_CELL * ((dx * dx + dz * dz) as f32).sqrt();
            let rise = h[v] - h[u];
            let steep = (-rise / l - 0.4).max(0.0);
            // Down a gully rather than a spur: the ground round a spur is lower than it.
            let spur = (-hollow[u]).max(0.0);
            let step = c + l * (1.0 + 2.0 * steep + 0.3 * spur) + 200.0 * rise.max(0.0);
            if step < cost[u] {
                cost[u] = step;
                next[u] = v as u32;
                heap.push(Reverse((step.to_bits(), u)));
            }
        }
    }
    (next, cost)
}

fn trace(next: &[u32], mut i: usize) -> Vec<usize> {
    let mut out = vec![i];
    while next[i] != u32::MAX {
        i = next[i] as usize;
        out.push(i);
    }
    out
}

/// Points `step` apart along `line`.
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
    if out.last().unwrap().distance(*line.last().unwrap()) > step * 0.3 {
        out.push(*line.last().unwrap());
    }
    out
}

fn natural(p: Vec2) -> f32 {
    terrain::natural_height(p.x, p.y)
}

/// How steep the land is at `p` (rise per metre), over 10 m.
fn steepness(p: Vec2) -> f32 {
    let d = 5.0;
    let gx = natural(p + Vec2::X * d) - natural(p - Vec2::X * d);
    let gz = natural(p + Vec2::Y * d) - natural(p - Vec2::Y * d);
    Vec2::new(gx, gz).length() / (2.0 * d)
}

/// The course from the spring to the lake, as points `STEP` apart.
fn course() -> Vec<Vec2> {
    let h: Vec<f32> = (0..GRID_W * GRID_H).map(|i| natural(grid_at(i))).collect();
    let (to_lake, cost) = routes(&h, |p| {
        let d = p - LAKE_CENTER;
        terrain::lake_factor(p.x, p.y) < 0.85 && (d.y.atan2(d.x).to_degrees() - MOUTH_DEG).abs() < 2.5
    });
    // The spring: in a hollow of the slope (the ground round it higher), not on a cliff.
    let hollow = |p: Vec2| {
        let ring: f32 = (0..8)
            .map(|k| {
                let a = k as f32 * std::f32::consts::TAU / 8.0;
                natural(p + Vec2::new(a.cos(), a.sin()) * 40.0)
            })
            .sum();
        ring / 8.0 - natural(p)
    };
    let spring = (0..h.len())
        .filter(|&i| {
            let p = grid_at(i);
            p.cmpge(SPRING_BOX.0).all() && p.cmple(SPRING_BOX.1).all()
        })
        .filter(|&i| (SPRING_HEIGHT.0..SPRING_HEIGHT.1).contains(&h[i]) && cost[i] < f32::MAX)
        .filter(|&i| steepness(grid_at(i)) < 0.5 && hollow(grid_at(i)) > 3.0)
        .min_by(|&a, &b| cost[a].total_cmp(&cost[b]))
        .expect("a spring on the mountain");
    let cells = trace(&to_lake, spring);
    let mut line: Vec<Vec2> = cells.iter().map(|&i| grid_at(i)).collect();
    // Smooth the grid's zigzag, the ends held.
    for _ in 0..6 {
        let prev = line.clone();
        for i in 1..line.len() - 1 {
            line[i] = (prev[i - 1] + prev[i] * 2.0 + prev[i + 1]) / 4.0;
        }
    }
    let line = resample(&line, STEP);
    // Meanders where the floor is flat (less than 2% over 60 m), none near the lake.
    let n = line.len();
    let total = (n - 1) as f32 * STEP;
    let dir = |i: usize| (line[(i + 1).min(n - 1)] - line[i.saturating_sub(1)]).normalize_or(Vec2::X);
    let mut offset: Vec<f32> = (0..n)
        .map(|i| {
            let s = i as f32 * STEP;
            let (a, b) = (line[i.saturating_sub(10)], line[(i + 10).min(n - 1)]);
            let slope = (natural(a) - natural(b)).abs() / a.distance(b).max(1.0);
            let flat = 1.0 - terrain::smoothstep(0.02, 0.05, slope);
            let ends = terrain::smoothstep(0.0, 60.0, total - s - 30.0);
            let wave = (std::f32::consts::TAU * s / 95.0 + 0.9 * (std::f32::consts::TAU * s / 260.0).sin()).sin();
            let o = 9.0 * flat * ends * wave;
            if out_of_bounds(line[i] + dir(i).perp() * o) { 0.0 } else { o }
        })
        .collect();
    for _ in 0..8 {
        let prev = offset.clone();
        for i in 1..n - 1 {
            offset[i] = (prev[i - 1] + prev[i] * 2.0 + prev[i + 1]) / 4.0;
        }
    }
    let wandering: Vec<Vec2> = (0..n).map(|i| line[i] + dir(i).perp() * offset[i]).collect();
    let mut out = resample(&wandering, STEP);
    // On into the lake, a little past the shore.
    let last = *out.last().unwrap();
    let on = (last - out[out.len() - 4]).normalize();
    for k in 1..=6 {
        out.push(last + on * STEP * k as f32);
    }
    out
}

/// The stream along its course: its width, its water's surface falling all the way (in steps on
/// the steep ground: small cascades) and its bed.
fn lay_out() -> Vec<Node> {
    let line = course();
    let n = line.len();
    let dir = |i: usize| (line[(i + 1).min(n - 1)] - line[i.saturating_sub(1)]).normalize_or(Vec2::X);
    // How steep the land is along the course, over 30 m.
    let slope: Vec<f32> = (0..n)
        .map(|i| {
            let (a, b) = (line[i.saturating_sub(5)], line[(i + 5).min(n - 1)]);
            ((natural(a) - natural(b)) / a.distance(b).max(1.0)).max(0.0)
        })
        .collect();
    let mut walked = vec![0.0f32; n];
    for i in 1..n {
        walked[i] = walked[i - 1] + line[i].distance(line[i - 1]);
    }
    let total = walked[n - 1];
    let mut nodes: Vec<Node> = (0..n)
        .map(|i| {
            let along = walked[i];
            let grown = (along / total).powf(0.8);
            let steep = terrain::smoothstep(0.04, 0.2, slope[i]);
            let spring = terrain::smoothstep(0.0, 40.0, along);
            let half_width = ((1.3 + 1.6 * grown) * (1.0 - 0.15 * steep) * (0.85 + 0.15 * spring)).max(1.0);
            let side = dir(i).perp() * (half_width + BANK);
            let bank = natural(line[i]).min(natural(line[i] + side)).min(natural(line[i] - side));
            Node {
                at: line[i],
                along,
                dir: dir(i),
                half_width,
                surface: bank - FREEBOARD * (1.0 - 0.3 * steep) * (0.3 + 0.7 * spring),
                bed: 0.0,
                bank,
                fall: 0.0,
            }
        })
        .collect();
    // The water never runs uphill, and comes down to the lake's level. Where the land rises in
    // its way it cuts down through the rise; where it dips (by up to `FILL`) the stream keeps its
    // level and builds up its banks: the surface lies between the lowest it would fall to from
    // above (less the fill) and the highest it must keep to reach the water below.
    let want: Vec<f32> = nodes.iter().map(|k| k.surface.max(WATER_LEVEL)).collect();
    let mut from_above = want.clone();
    for i in 1..n {
        from_above[i] = (want[i] + FILL).min(from_above[i - 1]);
    }
    let mut from_below = want.clone();
    for i in (0..n - 1).rev() {
        from_below[i] = from_below[i].max(from_below[i + 1]);
    }
    for i in 0..n {
        nodes[i].surface = from_above[i].min(from_below[i]).min(want[i] + FILL).max(WATER_LEVEL);
    }
    for i in 1..n {
        nodes[i].surface = nodes[i].surface.min(nodes[i - 1].surface);
    }
    nodes[n - 1].surface = WATER_LEVEL;
    for i in (0..n - 1).rev() {
        nodes[i].surface = nodes[i].surface.max(nodes[i + 1].surface);
    }
    // Where it is steep, it comes down in steps: a pool, then a drop at its lower end.
    let mut i = 0;
    while i < n - 1 {
        if slope[i] < 0.06 {
            i += 1;
            continue;
        }
        let pool = ((1.0 / slope[i]).clamp(2.0, 6.0)) as usize;
        let end = (i + pool).min(n - 1);
        let level = nodes[end].surface;
        for k in nodes[i..end].iter_mut() {
            k.surface = level;
        }
        i = end + 1;
    }
    for i in 0..n {
        let (a, b) = (nodes[i.saturating_sub(1)].surface, nodes[(i + 1).min(n - 1)].surface);
        let fall = (a - b) / (STEP * 2.0);
        let deep = 0.3 + 0.35 * (nodes[i].along / total);
        let k = &mut nodes[i];
        k.fall = fall;
        k.bed = k.surface - deep * (1.0 - 0.3 * terrain::smoothstep(0.04, 0.2, slope[i]));
    }
    nodes
}

// --- Bridges -----------------------------------------------------------------------------------

/// What a bridge carries over the stream.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Carries {
    /// A street or road: a stone bridge with parapets.
    Road,
    /// A farm track: a timber bridge with kerbs for the wheels.
    Track,
    /// A footpath: a timber footbridge with handrails.
    Path,
    /// The railway: steel girders on stone abutments, the ballast on its deck.
    Rail,
}

/// A bridge over the stream.
#[derive(Clone, Copy, Debug)]
pub struct Bridge {
    /// The middle of its deck (x, z).
    pub at: Vec2,
    /// Which way it crosses (unit, x and z): along the road.
    pub along: Vec2,
    /// End to end (m), and across its deck (m).
    pub span: f32,
    pub width: f32,
    /// The top of its deck (m): the road's level at its ends.
    pub deck: f32,
    pub carries: Carries,
}

static BRIDGES: OnceLock<Vec<Bridge>> = OnceLock::new();

fn segment_cross(a: Vec2, b: Vec2, c: Vec2, d: Vec2) -> Option<Vec2> {
    let (r, s) = (b - a, d - c);
    let den = r.perp_dot(s);
    if den.abs() < 1e-6 {
        return None;
    }
    let t = (c - a).perp_dot(s) / den;
    let u = (c - a).perp_dot(r) / den;
    ((0.0..=1.0).contains(&t) && (0.0..=1.0).contains(&u)).then(|| a + r * t)
}

/// The bridges: one wherever a street, a farm track, a path or the railway crosses the stream.
pub fn bridges() -> &'static [Bridge] {
    let Some(s) = stream() else { return &[] };
    BRIDGES.get_or_init(|| {
        terrain::laying_out(|| {
            let mut lines: Vec<(Vec<Vec2>, Carries, f32)> = vec![];
            if let Some(v) = crate::village::village() {
                let road = 2.0 * crate::village::STREET_HALF_WIDTH + 1.0;
                lines.extend(v.streets.iter().map(|&(a, b)| (vec![a, b], Carries::Road, road)));
                let path = 2.0 * crate::village::PATH_HALF_WIDTH + 0.4;
                lines.extend(v.paths.iter().map(|p| (p.points.clone(), Carries::Path, path)));
            }
            if let Some(o) = crate::farms::outskirts() {
                let track = 2.0 * crate::farms::TRACK_HALF_WIDTH + 0.6;
                lines.extend(o.tracks.iter().map(|t| (t.clone(), Carries::Track, track)));
            }
            if let Some(l) = crate::lakeside::lakeside() {
                lines.push((l.path.clone(), Carries::Path, 2.2));
            }
            if let Some(m) = crate::trails::mountainside() {
                let trail = 2.0 * crate::trails::TRAIL_HALF_WIDTH + 0.6;
                lines.extend(m.trails.iter().map(|t| (t.points.clone(), Carries::Path, trail)));
            }
            let mut out = bridges_over(s, lines);
            // The railway's bridge is laid out with the line (its deck is the line's level, and the
            // line is graded up to it), on the same rule for its length.
            if let Some(r) = crate::railway::railway() {
                let b = r.bridge;
                out.push(Bridge {
                    at: r.at(b.along),
                    along: r.dir(b.along),
                    span: b.span,
                    width: RAIL_DECK_WIDTH,
                    deck: r.level_at(b.along),
                    carries: Carries::Rail,
                });
            }
            out
        })
    })
}

/// The width of the railway bridge's deck (m): the ballast and a walkway either side.
pub const RAIL_DECK_WIDTH: f32 = 4.6;

/// How long a bridge must be to cross the stream `n` running `along` (unit, x and z): long enough
/// that its ends stand on the banks, past the channel's cut.
pub fn span_over(n: &Node, along: Vec2) -> f32 {
    let sin = along.perp_dot(n.dir).abs().max(0.35);
    (2.0 * (n.half_width + BANK + 1.0) / sin).min(24.0)
}

/// A bridge wherever one of `lines` (each a polyline, what it carries and how wide) crosses the
/// stream `s`: long enough that its ends stand on the banks past the channel's cut, its deck at
/// the higher end's ground (and well clear of the water).
fn bridges_over(s: &Stream, lines: Vec<(Vec<Vec2>, Carries, f32)>) -> Vec<Bridge> {
    {
        let mut out: Vec<Bridge> = vec![];
        for (line, carries, width) in lines {
            for w in line.windows(2) {
                for k in s.nodes.windows(2) {
                    let Some(at) = segment_cross(w[0], w[1], k[0].at, k[1].at) else { continue };
                    if out.iter().any(|b| b.at.distance(at) < 8.0) {
                        continue;
                    }
                    let along = (w[1] - w[0]).normalize();
                    let (_, n) = s.nearest(at).unwrap();
                    let span = span_over(&n, along);
                    let deck = [at + along * span / 2.0, at - along * span / 2.0]
                        .iter()
                        .map(|e| terrain::ground_height(e.x, e.y))
                        .fold(f32::MIN, f32::max);
                    out.push(Bridge { at, along, span, width, deck: deck.max(n.surface + 0.6), carries });
                }
            }
        }
        out
    }
}

/// Whether (x, z) is on the deck of a bridge, with `margin` to spare, and its top if so.
pub fn deck(x: f32, z: f32, margin: f32) -> Option<f32> {
    let p = Vec2::new(x, z);
    bridges().iter().find_map(|b| {
        let d = p - b.at;
        let (u, v) = (d.dot(b.along), d.dot(b.along.perp()));
        (u.abs() < b.span / 2.0 + margin && v.abs() < b.width / 2.0 + margin).then_some(b.deck)
    })
}

/// How thick a road or track bridge's deck is, for the physics (m).
const DECK_THICKNESS: f32 = 0.6;

/// The road and track bridges as buildings: what the drone can hit (the footbridges are too
/// slight). The engine's `stream` module draws them.
pub fn buildings() -> Vec<Building> {
    bridges().iter().filter_map(solid).collect()
}

/// A road or track bridge as a building (none for a footbridge).
fn solid(b: &Bridge) -> Option<Building> {
    (b.carries != Carries::Path).then(|| Building {
        center: Vec3::new(b.at.x, b.deck - DECK_THICKNESS / 2.0, b.at.y),
        size: Vec3::new(b.span, DECK_THICKNESS, b.width),
        yaw: (-b.along.y).atan2(b.along.x),
        roof: Roof::Other,
        look: Look::Plain,
    })
}

/// Willows and alders along the banks, in clumps, off the bridges and the tracks.
pub fn shrubs() -> Vec<Plant> {
    let Some(s) = stream() else { return vec![] };
    let mut out = vec![];
    let hash = |i: usize, k: i32| terrain::hash_pub(i as i32 * 37 + k, k * 101 - i as i32);
    for (i, k) in s.nodes.iter().enumerate().step_by(2) {
        if terrain::lake_factor(k.at.x, k.at.y) < 1.4 || k.along < 60.0 {
            continue;
        }
        // In clumps along the stream.
        if terrain::fbm(k.along / 40.0, 3.0, 2) < 0.48 {
            continue;
        }
        for side in [-1.0f32, 1.0] {
            if hash(i, (side + 2.0) as i32) > 0.55 {
                continue;
            }
            let out_by = k.half_width + BANK + 0.3 + 4.0 * hash(i, 7 + side as i32);
            let p = k.at + k.dir.perp() * side * out_by + k.dir * (hash(i, 11) - 0.5) * STEP;
            let on_way = crate::farms::track(p.x, p.y) > 0.0
                || crate::village::street(p.x, p.y) < crate::village::STREET_HALF_WIDTH + 2.0
                || crate::village::path(p.x, p.y) > 0.0
                || crate::lakeside::clearing(p.x, p.y) > 0.5;
            if on_way || bridges().iter().any(|b| b.at.distance(p) < b.span / 2.0 + 3.0) {
                continue;
            }
            let h = terrain::ground_height(p.x, p.y);
            if h < k.surface + 0.2 || terrain::ground_normal(p.x, p.y).y < 0.8 {
                continue;
            }
            out.push(Plant {
                pos: Vec3::new(p.x, h, p.y),
                height: 1.0 + 1.4 * hash(i, 13 + side as i32),
                kind: PlantKind::Shrub,
                shade: (hash(i, 17) * 4.0) as u8,
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terrain::{WATER_LEVEL, ground_height, natural_height};
    use glam::Vec3Swizzles;

    fn s() -> &'static Stream {
        stream().expect("the Alpine Valley has its stream")
    }

    fn seg_dist(p: Vec2, a: Vec2, b: Vec2) -> f32 {
        let ab = b - a;
        let t = ((p - a).dot(ab) / ab.length_squared().max(1e-6)).clamp(0.0, 1.0);
        p.distance(a + ab * t)
    }

    fn line_dist(points: &[Vec2], p: Vec2) -> f32 {
        points.windows(2).map(|w| seg_dist(p, w[0], w[1])).fold(f32::MAX, f32::min)
    }

    fn course() -> Vec<Vec2> {
        s().nodes.iter().map(|n| n.at).collect()
    }

    /// The nodes on the valley floor: past the foot of the mountain, before the lake.
    fn floor() -> Vec<Node> {
        s().nodes
            .iter()
            .copied()
            .filter(|n| n.fall < 0.01 && n.surface < 15.0 && terrain::lake_factor(n.at.x, n.at.y) > 1.6)
            .collect()
    }

    /// It rises high on a mountainside, in a gully (lower than the slope either side of it), and
    /// comes down to the valley floor.
    #[test]
    fn it_rises_in_a_gully_high_on_the_mountainside() {
        let n = &s().nodes;
        let top = n[0];
        assert!(natural_height(top.at.x, top.at.y) > 150.0, "the spring is at {}", natural_height(top.at.x, top.at.y));
        // Over its first 400 m it runs in a hollow: the ground 30 m either side is higher.
        let upper: Vec<&Node> = n.iter().filter(|k| k.along < 400.0).collect();
        let hollow = upper
            .iter()
            .map(|k| {
                let side = k.dir.perp() * 30.0;
                let h = |p: Vec2| natural_height(p.x, p.y);
                (h(k.at + side) + h(k.at - side)) / 2.0 - h(k.at)
            })
            .sum::<f32>()
            / upper.len() as f32;
        assert!(hollow > 1.0, "the upper course is {hollow} m below its sides on average");
        let length = n.last().unwrap().along;
        assert!((1500.0..5000.0).contains(&length), "a stream {length} m long");
    }

    /// The water never runs uphill: its surface falls or stays level all the way down, and its
    /// bed is under it. On the mountain it comes down in steps: small cascades.
    #[test]
    fn it_never_runs_uphill() {
        let n = &s().nodes;
        for w in n.windows(2) {
            assert!(w[1].surface <= w[0].surface + 1e-4, "uphill at {}: {} to {}", w[1].at, w[0].surface, w[1].surface);
            assert!((w[1].at.distance(w[0].at) - (w[1].along - w[0].along)).abs() < 0.01);
        }
        for k in n {
            assert!(k.bed < k.surface - 0.1, "no water at {}", k.at);
        }
        let cascades = n.windows(2).filter(|w| w[0].surface - w[1].surface > 0.4).count();
        assert!(cascades >= 3, "{cascades} cascades");
    }

    /// It ends in the lake, its water at the lake's level, and the mouth is open water.
    #[test]
    fn it_reaches_the_lake_at_its_level() {
        let last = s().nodes.last().unwrap();
        assert!(terrain::lake_factor(last.at.x, last.at.y) < 1.0, "it ends at {}", last.at);
        assert!((last.surface - WATER_LEVEL).abs() < 1e-4);
        let mouth = s().nodes.iter().find(|k| terrain::lake_factor(k.at.x, k.at.y) < 1.15).unwrap();
        assert!(terrain::is_water(mouth.at.x, mouth.at.y), "the mouth at {} is dry", mouth.at);
    }

    /// It keeps clear of the runway and its approaches and climb-outs.
    #[test]
    fn it_keeps_off_the_runway_and_its_approaches() {
        for k in &s().nodes {
            let p = k.at;
            let reach = k.half_width + 3.0;
            assert!(p.x.abs() > 150.0 + reach || p.y.abs() > 400.0 + reach, "in the runway's approach at {p}");
            assert!(!terrain::is_runway(p.x, p.y));
        }
    }

    /// It goes round the houses, the farms' buildings and the lakeside's restaurant: none stands
    /// in or at the edge of its channel.
    #[test]
    fn it_goes_round_the_buildings() {
        let c = course();
        let bridges = buildings();
        for b in terrain::buildings() {
            if bridges.iter().any(|q| q.center == b.center) {
                continue;
            }
            let reach = 0.5 * b.size.x.hypot(b.size.z);
            let d = line_dist(&c, b.center.xz());
            assert!(d > reach + 8.0, "a building {d} m from the stream at {}", b.center);
        }
        if let Some(o) = crate::farms::outskirts() {
            for p in o.fences.iter().flatten() {
                assert!(line_dist(&c, *p) > 4.0, "a fence post in the stream at {p}");
            }
        }
    }

    /// Its channel is cut into the ground: 2 to 6 m of water across, wider near the lake, and on the
    /// valley floor its bed 0.5 to 1.5 m under the banks.
    #[test]
    fn the_channel_is_carved_into_the_ground() {
        let n = &s().nodes;
        for k in n {
            assert!((1.0..=3.0).contains(&k.half_width), "{} m wide at {}", 2.0 * k.half_width, k.at);
        }
        let fifth = n.len() / 5;
        let width = |v: &[Node]| v.iter().map(|k| k.half_width).sum::<f32>() / v.len() as f32;
        assert!(width(&n[n.len() - fifth..]) > 1.4 * width(&n[..fifth]), "no wider near the lake");
        let floor = floor();
        assert!(floor.len() > 200, "{} nodes on the floor", floor.len());
        let mut good = 0;
        for k in &floor {
            let g = ground_height(k.at.x, k.at.y);
            let depth = natural_height(k.at.x, k.at.y) - g;
            assert!((g - k.bed).abs() < 0.05, "the bed at {} is at {g}, not {}", k.at, k.bed);
            if (0.5..=1.5).contains(&depth) {
                good += 1;
            }
        }
        let share = good as f32 / floor.len() as f32;
        assert!(share > 0.85, "only {:.0}% of the floor's channel is 0.5 to 1.5 m deep", share * 100.0);
    }

    /// The water lies below its banks: the ground either side of it is above the surface.
    #[test]
    fn the_water_lies_below_its_banks() {
        let n: Vec<&Node> =
            s().nodes.iter().filter(|k| terrain::lake_factor(k.at.x, k.at.y) > 1.5 && k.along > 30.0).collect();
        let mut wet = 0;
        for k in &n {
            for side in [1.0, -1.0] {
                let p = k.at + k.dir.perp() * side * (k.half_width + 2.2);
                if ground_height(p.x, p.y) < k.surface + 0.1 {
                    wet += 1;
                }
            }
            let edge = k.at + k.dir.perp() * k.half_width * 0.8;
            let g = ground_height(edge.x, edge.y);
            let near = s().nearest(edge).unwrap();
            assert!(
                g < k.surface,
                "dry inside the water's edge at {}: ground {g}, water {}, nearest {:?} {}, along {}",
                k.at,
                k.surface,
                near.1.surface,
                near.0,
                k.along
            );
        }
        assert!(wet * 100 < n.len(), "{wet} of {} banks are under the water", 2 * n.len());
    }

    /// Away from the stream the ground is as it was (but where the railway and the ski runs shape
    /// it).
    #[test]
    fn the_ground_is_unchanged_away_from_the_stream() {
        let c = course();
        let mut near = 0;
        for i in -60..=60 {
            for j in -60..=60 {
                let (x, z) = (i as f32 * 41.3 - 300.0, j as f32 * 37.7 + 600.0);
                let d = line_dist(&c, Vec2::new(x, z));
                let was = crate::runs::graded(
                    x,
                    z,
                    crate::village::benched(x, z, crate::railway::graded(x, z, natural_height(x, z))),
                );
                if d > 16.0 {
                    let now = crate::terrain::ground_untouched(x, z);
                    assert_eq!(now, was, "the ground changed at ({x}, {z}), {d} m off");
                } else {
                    near += 1;
                }
            }
        }
        assert!(near > 10);
        assert!(distance(0.0, 0.0) > 100.0 && distance(c[400].x, c[400].y) < 0.01);
    }

    /// Where a street, a farm track or a footpath crosses it, a bridge carries it over: a road
    /// bridge for a street, a timber bridge for a track, a footbridge for a path. The deck is
    /// level with the road at either end and clear of the water; the road and track bridges are
    /// solid.
    #[test]
    fn bridges_carry_the_roads_and_paths_over_it() {
        let c = course();
        let mut lines: Vec<(Vec<Vec2>, Carries)> = vec![];
        if let Some(v) = crate::village::village() {
            lines.extend(v.streets.iter().map(|&(a, b)| (vec![a, b], Carries::Road)));
            lines.extend(v.paths.iter().map(|p| (p.points.clone(), Carries::Path)));
        }
        if let Some(o) = crate::farms::outskirts() {
            lines.extend(o.tracks.iter().map(|t| (t.clone(), Carries::Track)));
        }
        if let Some(l) = crate::lakeside::lakeside() {
            lines.push((l.path.clone(), Carries::Path));
        }
        let mut crossings = 0;
        for (line, carries) in &lines {
            for p in crate::village::points_along(line, 1.0) {
                if line_dist(&c, p) < 0.8 {
                    crossings += 1;
                    let b = bridges()
                        .iter()
                        .find(|b| b.at.distance(p) < 4.0)
                        .unwrap_or_else(|| panic!("no bridge where a {carries:?} crosses at {p}"));
                    assert_eq!(b.carries, *carries);
                }
            }
        }
        assert!(crossings >= 1, "{crossings} crossings");
        let solid = buildings();
        let all = terrain::buildings();
        for b in bridges() {
            if b.carries != Carries::Path {
                let box_ = solid.iter().find(|q| q.center.xz().distance(b.at) < 0.01).expect("a solid bridge");
                assert!(all.iter().any(|q| q.center == box_.center), "the bridge is among the buildings");
            }
        }
        check_bridges(bridges());
    }

    /// A road across the stream gets a solid stone bridge, a track a solid timber one, a path a
    /// footbridge; each deck is the road's level at its ends.
    #[test]
    fn a_road_or_track_across_the_stream_gets_a_solid_bridge() {
        let across = |along: f32| {
            let k = s().nodes.iter().find(|k| k.along > along).unwrap();
            vec![k.at - k.dir.perp() * 30.0, k.at + k.dir.perp() * 30.0]
        };
        let made = bridges_over(
            s(),
            vec![
                (across(1700.0), Carries::Road, 9.0),
                (across(1760.0), Carries::Track, 4.2),
                (across(1820.0), Carries::Path, 2.0),
            ],
        );
        assert_eq!(made.iter().map(|b| b.carries).collect::<Vec<_>>(), [Carries::Road, Carries::Track, Carries::Path]);
        assert!(solid(&made[0]).is_some() && solid(&made[1]).is_some() && solid(&made[2]).is_none());
        for b in &made[..2] {
            let q = solid(b).unwrap();
            assert!((q.center.y + q.size.y / 2.0 - b.deck).abs() < 0.01, "the solid deck is the deck");
            assert!(q.size.x >= b.span && q.size.z >= b.width - 0.01);
        }
        check_bridges(&made);
    }

    fn check_bridges(bridges: &[Bridge]) {
        let c = course();
        for b in bridges {
            let k = s().nodes.iter().min_by(|a, q| a.at.distance(b.at).total_cmp(&q.at.distance(b.at))).unwrap();
            assert!(b.deck > k.surface + 0.5, "the deck at {} is {} m over the water", b.at, b.deck - k.surface);
            let ends = [b.at + b.along * b.span / 2.0, b.at - b.along * b.span / 2.0];
            let g = ends.map(|e| ground_height(e.x, e.y));
            let (lo, hi) = (g[0].min(g[1]), g[0].max(g[1]));
            assert!((b.deck - hi).abs() < 0.3, "the deck at {} is {} m off the road", b.at, b.deck - hi);
            assert!(b.deck - lo < 1.5, "the deck at {} is {} m over its lower end", b.at, b.deck - lo);
            for end in ends {
                assert!(line_dist(&c, end) > k.half_width + 1.5, "the bridge at {} ends in the water", b.at);
            }
        }
    }

    /// Willows and alders line its banks, out of the water and off the bridges, and the forest
    /// leaves its channel open.
    #[test]
    fn shrubs_line_the_banks_and_no_tree_stands_in_it() {
        let c = course();
        let shrubs = shrubs();
        assert!(shrubs.len() > 60, "{} shrubs", shrubs.len());
        for p in &shrubs {
            let d = line_dist(&c, p.pos.xz());
            assert!((1.5..12.0).contains(&d), "a shrub {d} m from the stream at {}", p.pos);
            assert!(bridges().iter().all(|b| b.at.distance(p.pos.xz()) > b.span / 2.0 + 2.0));
            assert!((p.pos.y - ground_height(p.pos.x, p.pos.z)).abs() < 0.01);
            assert!(p.pos.y > WATER_LEVEL + 0.2);
        }
        for t in terrain::trees() {
            assert!(line_dist(&c, t.pos.xz()) > 4.0, "a tree in the stream at {}", t.pos);
        }
        assert!(clearing(c[300].x, c[300].y) > 0.99);
        assert_eq!(clearing(0.0, 0.0), 0.0);
    }
}
