//! The mountainside: the slopes above the Alpine Valley as walkers know them. Hiking trails climb
//! from the farm tracks up the slopes, in switchbacks where the ground is steep, to an alpine hut
//! (a Berghütte) on the slopes behind the lift and on from it to a summit with its cross, and on
//! the far side of the valley to a viewpoint with its cross and a bench; red-white-red waymarks on
//! rocks and posts beside them and yellow signposts where they start, meet and end. A goods
//! cableway runs from the valley floor up to the hut on a few pylons; shepherds' huts stand on the
//! high pastures with dry-stone pens beside them, and cairns mark the high ground.
//!
//! Laid out once, the same every time, from the ground's heights alone. The hut is a chalet like
//! the town's (`terrain::buildings`), the shepherds' huts and the cableway's pylons are buildings
//! the drone can hit; the terrain keeps the forest off them and off the trails ([`clearing`]) and
//! paints the trails ([`path`]); the engine's mountainside module draws the rest.

use crate::farms::{Kind, Shed};
use crate::lakeside::Spot;
use crate::terrain::{self, Building, Look, Roof};
use crate::village::CarPark;
use glam::{Vec2, Vec3, Vec3Swizzles};
use std::sync::OnceLock;

/// Half a trail's trodden width (m).
pub const TRAIL_HALF_WIDTH: f32 = 0.75;
/// No stretch of a trail climbs or drops more steeply than this (rise over run, over 12 m).
pub const MAX_GRADE: f32 = 0.25;
/// ... but for short rocky steps (one 12 m stretch in forty at most), none steeper than this.
pub const ROCKY_STEP: f32 = 0.45;
/// The hut's size (m): along its ridge, high to the ridge, across.
pub const HUT_SIZE: Vec3 = Vec3::new(17.0, 11.5, 12.0);
/// The cableway's cable clears the ground by at least this much (m) between its stations.
pub const CABLE_CLEARANCE: f32 = 8.0;

/// A hiking trail: its line on the ground, from its foot to its head.
#[derive(Clone, Debug)]
pub struct Trail {
    pub name: &'static str,
    pub points: Vec<Vec2>,
}

/// A waymark, red-white-red, painted on a rock or on a post beside a trail, facing along it.
#[derive(Clone, Copy, Debug)]
pub struct Waymark {
    pub at: Vec2,
    pub yaw: f32,
    pub on_rock: bool,
}

/// A yellow signpost, an arm for each way a trail leaves it (the arm's yaw about +Y, its own +x
/// pointing that way).
#[derive(Clone, Debug)]
pub struct Signpost {
    pub at: Vec2,
    pub arms: Vec<f32>,
}

/// The goods cableway: its supports from the valley station to the hut, each a point on the
/// ground and the cable's height above the world's zero there.
#[derive(Clone, Debug)]
pub struct Cableway {
    pub supports: Vec<(Vec3, f32)>,
    /// The valley station's shed.
    pub station: Shed,
}

impl Cableway {
    /// How far the cable sags below the straight line between two supports, at the middle of a
    /// span `length` long (m).
    pub fn sag(length: f32) -> f32 {
        0.012 * length
    }

    /// The cable's height (m) at (x, z) a share `s` (0 to 1) of the way along span `i`.
    pub fn cable_at(&self, i: usize, s: f32) -> Vec3 {
        let ((a, ha), (b, hb)) = (self.supports[i], self.supports[i + 1]);
        let p = a.xz().lerp(b.xz(), s);
        let sag = Self::sag(a.xz().distance(b.xz())) * 4.0 * s * (1.0 - s);
        Vec3::new(p.x, ha + (hb - ha) * s - sag, p.y)
    }
}

/// The mountainside, laid out.
#[derive(Clone, Debug)]
pub struct Mountainside {
    pub trails: Vec<Trail>,
    /// The hut (a chalet, see [`buildings`]), its terrace on its downhill side, and its flagpole.
    pub hut: CarPark,
    pub terrace: CarPark,
    pub flag: Vec2,
    pub waymarks: Vec<Waymark>,
    pub signposts: Vec<Signpost>,
    /// Benches at the viewpoints, facing the view (their own +x).
    pub benches: Vec<Spot>,
    /// The crosses on the summit and the viewpoint, each on its outcrop of rock.
    pub crosses: Vec<Vec2>,
    pub cairns: Vec<Vec2>,
    /// The shepherds' huts on the high pastures, and the dry-stone walls of their pens.
    pub alps: Vec<Shed>,
    pub walls: Vec<Vec<Vec2>>,
    pub cableway: Cableway,
    grid: Grid,
}

/// Where the hut and the viewpoint are looked for: the slopes north-east of the town, behind the
/// lift, and the high pasture to the west. Each goes as high as a walker can reach from the valley
/// at the grade: the ridged crags above are too rough for a trail.
const HUT_NEAR: Vec2 = Vec2::new(1640.0, 1580.0);
const VIEWPOINT_NEAR: Vec2 = Vec2::new(-1390.0, 1340.0);
/// The trails leave the farm tracks at their ends nearest these.
const EAST_FOOT: Vec2 = Vec2::new(830.0, 330.0);
const WEST_FOOT: Vec2 = Vec2::new(-144.0, 819.0);
/// The way is found climbing at most this grade.
const PLAN_GRADE: f32 = 0.22;

fn rnd(i: u32, k: u32) -> f32 {
    terrain::hash_pub(i as i32 * 7919 + 101, k as i32 * 104_729 + 17)
}

fn h(p: Vec2) -> f32 {
    terrain::ground_height(p.x, p.y)
}

/// The yaw (about +Y) that turns a thing's own +x to point along `d` (x, z).
fn yaw_of(d: Vec2) -> f32 {
    (-d.y).atan2(d.x)
}

/// Which way is downhill at `p` (not normalised: its length is the slope).
fn downhill(p: Vec2) -> Vec2 {
    let e = 2.0;
    -Vec2::new(h(p + Vec2::X * e) - h(p - Vec2::X * e), h(p + Vec2::Y * e) - h(p - Vec2::Y * e)) / (2.0 * e)
}

fn seg_dist(p: Vec2, a: Vec2, b: Vec2) -> f32 {
    let ab = b - a;
    let t = ((p - a).dot(ab) / ab.length_squared().max(1e-6)).clamp(0.0, 1.0);
    p.distance(a + ab * t)
}

fn line_dist(points: &[Vec2], p: Vec2) -> f32 {
    points.windows(2).map(|w| seg_dist(p, w[0], w[1])).fold(f32::MAX, f32::min)
}

fn length(points: &[Vec2]) -> f32 {
    points.windows(2).map(|w| w[0].distance(w[1])).sum()
}

/// A shed (as the farms' are) standing at `at` across the slope, its foot at its lowest corner.
fn standing(kind: Kind, at: Vec2, size: Vec3, yaw: f32, pitch: f32, base: f32) -> Shed {
    let c = CarPark { centre: at, half: size.xz() / 2.0, yaw };
    let hs = c.corners().map(h);
    let low = hs.iter().copied().fold(f32::MAX, f32::min);
    let high = hs.iter().copied().fold(f32::MIN, f32::max);
    let foot = low - 0.3;
    Shed { kind, center: Vec3::new(at.x, foot + size.y / 2.0, at.y), size, yaw, pitch, plinth: high - foot + base }
}

/// How much the ground falls across a rectangle (m).
fn spread(c: &CarPark) -> f32 {
    spread_of(c.corners().into_iter().chain([c.centre]))
}

/// How much the ground falls between the highest and lowest of `points` (m).
fn spread_of(points: impl Iterator<Item = Vec2>) -> f32 {
    let hs: Vec<f32> = points.map(h).collect();
    hs.iter().copied().fold(f32::MIN, f32::max) - hs.iter().copied().fold(f32::MAX, f32::min)
}

/// Where a walker may not tread: the lake, the runway and its approaches, and anything built.
struct Obstacles(Vec<CarPark>);

impl Obstacles {
    fn blocked(&self, p: Vec2) -> bool {
        terrain::lake_factor(p.x, p.y) < 1.3
            || (p.x.abs() < 170.0 && p.y.abs() < 420.0)
            || self.0.iter().any(|c| c.contains(p, 3.0))
    }
}

/// Up from `p`, a few metres at a time, to the top of whatever it stands on.
fn top_from(mut p: Vec2) -> Vec2 {
    for _ in 0..400 {
        let best = (0..16)
            .map(|k| p + Vec2::from_angle(k as f32 * std::f32::consts::TAU / 16.0) * 3.0)
            .max_by(|a, b| h(*a).total_cmp(&h(*b)))
            .unwrap();
        if h(best) <= h(p) {
            break;
        }
        p = best;
    }
    p
}

/// The ways a walker steps from one cell of a [`Ground`] to another: sixteen headings.
const DIRS: [(i32, i32); 16] = [
    (1, 0),
    (2, 1),
    (1, 1),
    (1, 2),
    (0, 1),
    (-1, 2),
    (-1, 1),
    (-2, 1),
    (-1, 0),
    (-2, -1),
    (-1, -1),
    (-1, -2),
    (0, -1),
    (1, -2),
    (1, -1),
    (2, -1),
];

/// A stretch of the slopes on a grid: its heights, and where a walker may not tread (the lake,
/// the runway and its approaches, anything built).
struct Ground {
    lo: Vec2,
    nx: i32,
    nz: i32,
    heights: Vec<f32>,
    blocked: Vec<bool>,
    /// Heights halfway between the cells (see `half`).
    halves: std::cell::RefCell<Vec<f32>>,
}

impl Ground {
    const CELL: f32 = 5.0;

    fn new(lo: Vec2, hi: Vec2, solid: &[CarPark]) -> Ground {
        let nx = ((hi.x - lo.x) / Self::CELL) as i32 + 1;
        let nz = ((hi.y - lo.y) / Self::CELL) as i32 + 1;
        let halves = std::cell::RefCell::new(vec![f32::NAN; (4 * nx * nz) as usize]);
        let mut g = Ground { lo, nx, nz, heights: vec![], blocked: vec![], halves };
        let cells: Vec<Vec2> = (0..nz).flat_map(|j| (0..nx).map(move |i| (i, j))).map(|(i, j)| g.at(i, j)).collect();
        g.heights = cells.iter().map(|p| h(*p)).collect();
        g.blocked = cells
            .iter()
            .map(|p| terrain::lake_factor(p.x, p.y) < 1.3 || (p.x.abs() < 170.0 && p.y.abs() < 420.0))
            .collect();
        for c in solid {
            g.block(c);
        }
        g
    }

    fn at(&self, i: i32, j: i32) -> Vec2 {
        self.lo + Vec2::new(i as f32, j as f32) * Self::CELL
    }

    fn cell(&self, p: Vec2) -> (i32, i32) {
        let c = ((p - self.lo) / Self::CELL).round();
        ((c.x as i32).clamp(0, self.nx - 1), (c.y as i32).clamp(0, self.nz - 1))
    }

    fn idx(&self, (i, j): (i32, i32)) -> usize {
        (j * self.nx + i) as usize
    }

    /// Keeps walkers 3 m off `c`.
    fn block(&mut self, c: &CarPark) {
        let r = c.half.length() + 3.0;
        let (i0, j0) = self.cell(c.centre - Vec2::splat(r));
        let (i1, j1) = self.cell(c.centre + Vec2::splat(r));
        for j in j0..=j1 {
            for i in i0..=i1 {
                if c.contains(self.at(i, j), 3.0) {
                    let k = self.idx((i, j));
                    self.blocked[k] = true;
                }
            }
        }
    }

    /// The ground's height at (`i`, `j`) on the grid twice as fine, found as it is asked for.
    fn half(&self, i: i32, j: i32) -> f32 {
        let k = (j * 2 * self.nx + i) as usize;
        let known = self.halves.borrow()[k];
        if !known.is_nan() {
            return known;
        }
        let v = h(self.lo + Vec2::new(i as f32, j as f32) * Self::CELL / 2.0);
        self.halves.borrow_mut()[k] = v;
        v
    }

    /// The cells one step on from `c` that a walker can reach at the grade, the heading taken, and
    /// how far it is.
    fn steps(&self, (i, j): (i32, i32)) -> impl Iterator<Item = ((i32, i32), usize, f32)> + '_ {
        let here = self.heights[self.idx((i, j))];
        DIRS.iter().enumerate().filter_map(move |(k, &(di, dj))| {
            let n = (i + di, j + dj);
            if n.0 < 0 || n.1 < 0 || n.0 >= self.nx || n.1 >= self.nz {
                return None;
            }
            let c = self.idx(n);
            let run = Self::CELL * ((di * di + dj * dj) as f32).sqrt();
            if self.blocked[c] || (self.heights[c] - here).abs() > PLAN_GRADE * run {
                return None;
            }
            // Nor a scramble between the two: no more than a rocky step up to the middle and on.
            let mid = self.half(2 * i + di, 2 * j + dj);
            let step = ROCKY_STEP * 0.8 * run / 2.0;
            ((mid - here).abs() <= step && (self.heights[c] - mid).abs() <= step).then_some((n, k, run))
        })
    }

    /// Every cell a walker can reach from `from` at the grade.
    fn reach(&self, from: Vec2) -> Vec<bool> {
        let mut seen = vec![false; self.heights.len()];
        let s = self.cell(from);
        seen[self.idx(s)] = true;
        let mut todo = vec![s];
        while let Some(c) = todo.pop() {
            for (n, _, _) in self.steps(c) {
                let k = self.idx(n);
                if !seen[k] {
                    seen[k] = true;
                    todo.push(n);
                }
            }
        }
        seen
    }

    fn reached(&self, seen: &[bool], p: Vec2) -> bool {
        let (i, j) = self.cell(p);
        p.distance(self.at(i, j)) < Self::CELL && seen[self.idx((i, j))]
    }

    /// A way from `from` to `to` that a walker can climb: the shortest that nowhere climbs or
    /// drops more than the grade, where every turn costs a little and a hairpin a lot. So it runs
    /// straight where the ground allows and, where it is too steep, across the slope at the grade
    /// in long legs, turning back on itself in switchbacks.
    fn climb(&self, from: Vec2, to: Vec2) -> Vec<Vec2> {
        use std::cmp::Reverse;
        use std::collections::BinaryHeap;
        let angle = |k: usize| (DIRS[k].1 as f32).atan2(DIRS[k].0 as f32);
        let turn_cost = |a: usize, b: usize| {
            let mut t = (angle(a) - angle(b)).abs();
            if t > std::f32::consts::PI {
                t = std::f32::consts::TAU - t;
            }
            if t > 1.75 { 30.0 } else { 6.0 * t * t }
        };
        let (s, g) = (self.cell(from), self.cell(to));
        let (goal, goal_h) = (self.at(g.0, g.1), self.heights[self.idx(g)]);
        let guess = |c: (i32, i32)| {
            self.at(c.0, c.1).distance(goal).max((self.heights[self.idx(c)] - goal_h).abs() / PLAN_GRADE)
        };
        let n = self.heights.len() * 16;
        let mut best = vec![f32::MAX; n];
        let mut came = vec![u32::MAX; n];
        let mut open = BinaryHeap::new();
        for k in 0..16 {
            let st = self.idx(s) * 16 + k;
            best[st] = 0.0;
            open.push(Reverse((guess(s).to_bits(), st as u32)));
        }
        let mut end = None;
        while let Some(Reverse((_, st))) = open.pop() {
            let st = st as usize;
            let (c, k) = (st / 16, st % 16);
            let here = ((c as i32) % self.nx, (c as i32) / self.nx);
            if here == g {
                end = Some(st);
                break;
            }
            for (next, k2, run) in self.steps(here) {
                let st2 = self.idx(next) * 16 + k2;
                let cost = best[st] + run + turn_cost(k, k2);
                if cost < best[st2] {
                    best[st2] = cost;
                    came[st2] = st as u32;
                    open.push(Reverse(((cost + guess(next)).to_bits(), st2 as u32)));
                }
            }
        }
        let Some(mut st) = end else { panic!("no way from {from} to {to}") };
        let mut cells = vec![];
        loop {
            let c = (st / 16) as i32;
            cells.push(self.at(c % self.nx, c / self.nx));
            if came[st] == u32::MAX {
                break;
            }
            st = came[st] as usize;
        }
        cells.reverse();
        let mut out = vec![from];
        out.extend(cells.into_iter().skip(1));
        out.pop();
        out.push(to);
        chaikin(&chaikin(&out))
    }

    /// The highest top within `r` of `near` that a walker can reach (`seen`): the cross's place,
    /// and the reachable cell beside it where the trail ends.
    fn top(&self, seen: &[bool], near: Vec2, r: f32) -> (Vec2, Vec2) {
        let mut cells: Vec<(f32, Vec2)> = (0..self.heights.len())
            .filter(|&k| seen[k])
            .map(|k| (self.heights[k], self.at(k as i32 % self.nx, k as i32 / self.nx)))
            .filter(|(_, p)| p.distance(near) < r)
            .collect();
        cells.sort_by(|a, b| b.0.total_cmp(&a.0));
        cells
            .iter()
            .find_map(|&(_, p)| {
                let top = top_from(p);
                let ring = (0..16).flat_map(|k| {
                    [10.0, 25.0].map(|r| top + Vec2::from_angle(k as f32 * std::f32::consts::FRAC_PI_8) * r)
                });
                let crowning = ring.map(h).fold(f32::MIN, f32::max) < h(top) - 0.5;
                (crowning && top.distance(p) < 7.0 && top.distance(p) > 2.0).then_some((top, p))
            })
            .expect("a top to climb")
    }
}

/// The line with its corners cut (Chaikin's corner cutting).
fn chaikin(line: &[Vec2]) -> Vec<Vec2> {
    let mut out = vec![line[0]];
    for w in line.windows(2) {
        out.push(w[0].lerp(w[1], 0.25));
        out.push(w[0].lerp(w[1], 0.75));
    }
    out.push(*line.last().unwrap());
    out
}

/// The way up a trail, `d` metres along it: the point and its direction.
fn along(line: &[Vec2], d: f32) -> (Vec2, Vec2) {
    let mut run = 0.0;
    for w in line.windows(2) {
        let l = w[0].distance(w[1]);
        if run + l >= d && l > 0.0 {
            return (w[0].lerp(w[1], (d - run) / l), (w[1] - w[0]) / l);
        }
        run += l;
    }
    let n = line.len();
    (line[n - 1], (line[n - 1] - line[n - 2]).normalize())
}

/// The track's end nearest `near`.
fn track_end(near: Vec2) -> Vec2 {
    let o = crate::farms::outskirts().expect("the valley has its farms");
    o.tracks
        .iter()
        .flat_map(|t| [t[0], *t.last().unwrap()])
        .min_by(|a, b| a.distance(near).total_cmp(&b.distance(near)))
        .unwrap()
}

/// The hut's place: as high on the ridge as walkers can reach from the valley and from the lift
/// (`seen`), where the ground is gentle enough for it and its terrace. Its terrace (on its downhill
/// side), and the spot past the terrace's end where the trails arrive.
fn hut_site(ground: &Ground, seen: &[&[bool]]) -> (CarPark, CarPark, Vec2) {
    let mut best: Option<(f32, CarPark, CarPark, Vec2)> = None;
    for ix in -50..=50 {
        for iz in -50..=50 {
            let c = HUT_NEAR + Vec2::new(ix as f32, iz as f32) * 8.0;
            let down = downhill(c);
            let contour = if down.length() > 0.01 { down.perp().normalize() } else { Vec2::X };
            let across = contour.perp();
            let s = if across.dot(down) >= 0.0 { 1.0 } else { -1.0 };
            let yaw = yaw_of(contour);
            let hut = CarPark { centre: c, half: HUT_SIZE.xz() / 2.0, yaw };
            let terrace = CarPark { centre: c + across * s * (HUT_SIZE.z / 2.0 + 4.5), half: Vec2::new(7.5, 4.0), yaw };
            let door = terrace.to_world(Vec2::new(terrace.half.x + 3.0, 0.0));
            let lie = spread_of(hut.corners().into_iter().chain(terrace.corners()));
            let score = h(c) - 12.0 * lie;
            if lie < 3.4 && seen.iter().all(|s| ground.reached(s, door)) && best.as_ref().is_none_or(|b| score > b.0) {
                best = Some((score, hut, terrace, door));
            }
        }
    }
    let (_, hut, terrace, door) = best.expect("somewhere on the ridge for the hut");
    (hut, terrace, door)
}

/// The goods cableway from `station` (on the valley floor) up to `head` by the hut: pylons where
/// the cable would come too near the ground.
fn cableway(station: Shed, head: Vec2) -> Cableway {
    let foot = station.center.xz();
    let ground = |p: Vec2| Vec3::new(p.x, h(p), p.y);
    let mut c = Cableway { supports: vec![(ground(foot), h(foot) + 3.5), (ground(head), h(head) + 4.0)], station };
    for _ in 0..40 {
        let mut worst: Option<(f32, Vec2)> = None;
        for i in 0..c.supports.len() - 1 {
            for k in 1..200 {
                let p = c.cable_at(i, k as f32 / 200.0);
                let near = p.xz().distance(foot).min(p.xz().distance(head)) < 40.0;
                let need = if near { 2.5 } else { CABLE_CLEARANCE + 0.5 };
                let short = p.y - h(p.xz()) - need;
                if short < 0.0 && worst.is_none_or(|w| short < w.0) {
                    worst = Some((short, p.xz()));
                }
            }
        }
        let Some((_, at)) = worst else { break };
        // A pylon there, unless one stands close by already: then that one is raised.
        let i = c.supports.iter().position(|(s, _)| s.xz().distance(at) < 30.0);
        match i {
            Some(i) if i > 0 && i < c.supports.len() - 1 => c.supports[i].1 += 3.0,
            _ => {
                let t = at.distance(foot);
                let k = c.supports.partition_point(|(s, _)| s.xz().distance(foot) < t);
                c.supports.insert(k, (ground(at), h(at) + CABLE_CLEARANCE + 6.0));
            }
        }
    }
    c
}

fn lay_out() -> Mountainside {
    let v = crate::village::village().expect("the valley has its town");
    let mut solid: Vec<CarPark> = crate::village::buildings()
        .into_iter()
        .chain(crate::farms::buildings())
        .chain(crate::lakeside::buildings())
        .map(|b| CarPark { centre: b.center.xz(), half: b.size.xz() / 2.0, yaw: b.yaw })
        .collect();
    let east = track_end(EAST_FOOT);
    let west = track_end(WEST_FOOT);
    let mut ground = Ground::new(Vec2::new(700.0, 250.0), Vec2::new(2150.0, 2100.0), &solid);
    let from_valley = ground.reach(east);

    // The hut, its terrace downhill, its flag by one gable and the cableway's head by the other.
    let (hut, terrace, door) = hut_site(&ground, &[&from_valley]);
    let s = if (terrace.centre - hut.centre).dot(across_of(hut.yaw)) >= 0.0 { 1.0 } else { -1.0 };
    let flag = hut.to_world(Vec2::new(hut.half.x + 2.5, s * (hut.half.y - 2.0)));
    let head = hut.to_world(Vec2::new(-hut.half.x - 4.0, 0.0));

    // The cableway's valley station: on the valley floor as near the hut as it can be, on the hut's
    // side of the lift and well clear of it, the piste and the town's streets and paths.
    let (la, lb) = (v.lift.bottom.xz(), v.lift.top.xz());
    let side_of = |p: Vec2| (lb - la).perp_dot(p - la) > 0.0;
    let clear_of_lift = |p: Vec2| (0..=20).all(|k| seg_dist(p.lerp(head, k as f32 / 20.0), la, lb) > 45.0);
    let foot = (0..ground.heights.len())
        .filter(|&k| !ground.blocked[k] && ground.heights[k] < 30.0)
        .map(|k| ground.at(k as i32 % ground.nx, k as i32 / ground.nx))
        .filter(|p| {
            side_of(*p) == side_of(hut.centre)
                && crate::village::street(p.x, p.y) > 15.0
                && crate::village::path(p.x, p.y) == 0.0
                && crate::village::piste(p.x, p.y) == 0.0
                && crate::farms::track(p.x, p.y) == 0.0
                && clear_of_lift(*p)
        })
        .min_by(|a, b| a.distance(head).total_cmp(&b.distance(head)))
        .expect("a place for the cableway's valley station");
    let up = (head - foot).normalize();
    let station = standing(Kind::Hut, foot, Vec3::new(6.0, 4.6, 4.5), yaw_of(up), 28.0, 0.4);
    let cable = cableway(station, head);
    solid.push(hut);
    solid.push(CarPark { centre: station.center.xz(), half: station.size.xz() / 2.0, yaw: station.yaw });
    for (p, _) in &cable.supports[1..cable.supports.len() - 1] {
        solid.push(CarPark { centre: p.xz(), half: Vec2::splat(1.5), yaw: 0.0 });
    }
    for c in &solid[solid.len() - cable.supports.len()..] {
        ground.block(c);
    }
    let obstacles = Obstacles(solid);

    // The summit above the hut and the viewpoint over the valley to the west, on their tops: each
    // trail ends a few paces short of the cross, which stands on the rock.
    let (summit, summit_end) = ground.top(&ground.reach(door), hut.centre, 700.0);
    let west_ground = Ground::new(Vec2::new(-1900.0, 650.0), Vec2::new(-60.0, 1850.0), &obstacles.0);
    let (viewpoint, view_end) = west_ground.top(&west_ground.reach(west), VIEWPOINT_NEAR, 600.0);
    let trails = vec![
        Trail { name: "the hut path", points: ground.climb(east, door) },
        Trail { name: "the summit path", points: ground.climb(door, summit_end) },
        Trail { name: "the alp path", points: west_ground.climb(west, view_end) },
    ];
    let all: Vec<&[Vec2]> = trails.iter().map(|t| t.points.as_slice()).collect();
    let trail_dist = |p: Vec2| all.iter().map(|t| line_dist(t, p)).fold(f32::MAX, f32::min);

    // Waymarks every 70 m or so, either side, on a rock or a post.
    let mut waymarks = vec![];
    let mut n = 0u32;
    for t in &trails {
        let mut d = 25.0;
        while d < length(&t.points) - 10.0 {
            n += 1;
            let (p, dir) = along(&t.points, d);
            let side = if n.is_multiple_of(2) { 1.0 } else { -1.0 };
            let at = p + dir.perp() * side * 1.7;
            if trail_dist(at) > 1.3 {
                waymarks.push(Waymark { at, yaw: yaw_of(dir), on_rock: rnd(n, 5) < 0.55 });
            }
            d += 60.0 + 20.0 * rnd(n, 6);
        }
    }

    // Signposts where trails start and end, an arm for each way on from there.
    let mut ends: Vec<(Vec2, Vec2)> = vec![];
    for t in &trails {
        let p = &t.points;
        let (a, b) = (p[0], p[p.len() - 1]);
        ends.push((a, along(p, 8.0).0 - a));
        ends.push((b, along(p, length(p) - 8.0).0 - b));
    }
    // From a farm track, an arm back down to the valley too.
    ends.push((trails[0].points[0], trails[0].points[0] - along(&trails[0].points, 8.0).0));
    ends.push((trails[2].points[0], trails[2].points[0] - along(&trails[2].points, 8.0).0));
    let mut signposts: Vec<Signpost> = vec![];
    for (p, d) in ends {
        let yaw = yaw_of(d);
        match signposts.iter_mut().find(|s| s.at.distance(p) < 12.0) {
            Some(s) => {
                if s.arms.iter().all(|a| (Vec2::from_angle(*a).dot(Vec2::from_angle(yaw))) < 0.94) {
                    s.arms.push(yaw);
                }
            }
            None => {
                let side = d.normalize().perp();
                let at = [p + side * 2.2, p - side * 2.2]
                    .into_iter()
                    .find(|q| trail_dist(*q) > 1.2)
                    .unwrap_or(p + side * 2.2);
                signposts.push(Signpost { at, arms: vec![yaw] });
            }
        }
    }

    // A bench at the viewpoint and at the summit, beside the trail's end, facing out over the
    // valley; the crosses on the tops, cairns beside them and on the ridge.
    let valley = crate::village::CENTRE;
    let bench_by = |t: &Trail| {
        let (p, dir) = along(&t.points, length(&t.points) - 5.0);
        let at = [p + dir.perp() * 2.6, p - dir.perp() * 2.6]
            .into_iter()
            .max_by(|a, b| trail_dist(*a).total_cmp(&trail_dist(*b)))
            .unwrap();
        Spot { at, yaw: yaw_of(valley - at) }
    };
    let benches = vec![bench_by(&trails[1]), bench_by(&trails[2])];
    let crosses = vec![summit, viewpoint];
    let mut cairns = vec![summit + (valley - summit).normalize().perp() * 4.0];
    for (i, t) in trails.iter().enumerate().skip(1) {
        let mut d = 120.0;
        while d < length(&t.points) - 40.0 {
            let (p, dir) = along(&t.points, d);
            let at = p + dir.perp() * 2.5;
            if h(p) > 230.0 && trail_dist(at) > 1.5 {
                cairns.push(at);
            }
            d += 220.0 + 40.0 * i as f32;
        }
    }

    // The shepherds' huts: on gentle open ground a little off the hut path and the alp path, high
    // up and apart, each with a dry-stone pen on its downhill side.
    let mut alps: Vec<Shed> = vec![];
    let mut walls = vec![];
    for t in [&trails[2], &trails[0]] {
        let mut taken = 0;
        let mut d = 40.0;
        while d < length(&t.points) && taken < 2 {
            d += 15.0;
            let (p, dir) = along(&t.points, d);
            for side in [18.0, -18.0, 28.0, -28.0] {
                let q = p + dir.perp() * side;
                let down = downhill(q);
                let contour = if down.length() > 0.01 { down.perp().normalize() } else { Vec2::X };
                let downward = if contour.perp().dot(down) >= 0.0 { contour.perp() } else { -contour.perp() };
                let yaw = yaw_of(contour);
                let shed = standing(Kind::Hut, q, Vec3::new(7.0, 5.2, 5.5), yaw, 30.0, 0.9);
                let pen = CarPark { centre: q + downward * (2.75 + 1.5 + 5.0), half: Vec2::new(7.0, 5.0), yaw };
                let ok = (60.0..300.0).contains(&h(q))
                    && shed.plinth < 2.6
                    && spread(&pen) < 4.0
                    && trail_dist(q) > 10.0
                    && pen.corners().iter().all(|c| trail_dist(*c) > 3.0 && !obstacles.blocked(*c))
                    && !obstacles.blocked(q)
                    && q.distance(hut.centre) > 250.0
                    && alps.iter().all(|a| a.center.xz().distance(q) > 250.0)
                    && seg_dist(q, cable.supports[0].0.xz(), head) > 30.0;
                if ok {
                    // The pen's wall, round from one side of its gate (towards the hut) to the other.
                    let local = |x: f32, y: f32| pen.to_world(Vec2::new(x, y));
                    let (hx, hy) = (pen.half.x, pen.half.y);
                    let g = if downward.dot(across_of(yaw)) > 0.0 { -1.0 } else { 1.0 };
                    walls.push(vec![
                        local(-1.5, g * hy),
                        local(-hx, g * hy),
                        local(-hx, -g * hy),
                        local(hx, -g * hy),
                        local(hx, g * hy),
                        local(1.5, g * hy),
                    ]);
                    alps.push(shed);
                    taken += 1;
                    d += 200.0;
                    break;
                }
            }
        }
    }

    let grid = Grid::new(&trails, &cable);
    Mountainside {
        trails,
        hut,
        terrace,
        flag,
        waymarks,
        signposts,
        benches,
        crosses,
        cairns,
        alps,
        walls,
        cableway: cable,
        grid,
    }
}

/// A rectangle's own +y (across it) for `yaw`, in (x, z).
fn across_of(yaw: f32) -> Vec2 {
    Vec2::new(yaw.sin(), yaw.cos())
}

static MOUNTAINSIDE: OnceLock<Mountainside> = OnceLock::new();

/// The mountainside, if the place has it: the Alpine Valley does, in every season.
pub fn mountainside() -> Option<&'static Mountainside> {
    terrain::alpine().then(|| MOUNTAINSIDE.get_or_init(|| terrain::laying_out(lay_out)))
}

// ---- finding the way ----

/// Segments of the trails and the cable bucketed in a grid over the slopes, to find quickly how
/// far a point is from them.
#[derive(Clone, Debug, Default)]
struct Grid {
    lo: Vec2,
    nx: usize,
    nz: usize,
    trails: Vec<Vec<(Vec2, Vec2)>>,
    cable: Vec<Vec<(Vec2, Vec2)>>,
}

impl Grid {
    const CELL: f32 = 24.0;
    /// Segments are filed in every cell within this of them (m): as far as anything here reaches.
    const REACH: f32 = 10.0;

    fn new(trails: &[Trail], cable: &Cableway) -> Grid {
        let mut segs: Vec<(Vec2, Vec2)> =
            trails.iter().flat_map(|t| t.points.windows(2).map(|w| (w[0], w[1]))).collect();
        // The cable's line, in pieces no longer than a cell, filed with the trails' (marked by
        // being long: see `cable`).
        let (a, b) = (cable.supports[0].0.xz(), cable.supports.last().unwrap().0.xz());
        let pieces = (a.distance(b) / Self::CELL).ceil() as usize;
        let cable_segs: Vec<(Vec2, Vec2)> = (0..pieces)
            .map(|k| (a.lerp(b, k as f32 / pieces as f32), a.lerp(b, (k + 1) as f32 / pieces as f32)))
            .collect();
        let all: Vec<Vec2> = segs.iter().chain(&cable_segs).flat_map(|s| [s.0, s.1]).collect();
        let lo = all.iter().fold(Vec2::MAX, |l, p| l.min(*p)) - Vec2::splat(Self::REACH + 1.0);
        let hi = all.iter().fold(Vec2::MIN, |l, p| l.max(*p)) + Vec2::splat(Self::REACH + 1.0);
        let nx = ((hi.x - lo.x) / Self::CELL).ceil() as usize;
        let nz = ((hi.y - lo.y) / Self::CELL).ceil() as usize;
        let mut g = Grid { lo, nx, nz, trails: vec![vec![]; nx * nz], cable: vec![vec![]; nx * nz] };
        let n_trail = segs.len();
        segs.extend(cable_segs);
        for (i, (a, b)) in segs.into_iter().enumerate() {
            let (l, u) = (a.min(b) - Vec2::splat(Self::REACH), a.max(b) + Vec2::splat(Self::REACH));
            let (i0, j0) = g.cell(l);
            let (i1, j1) = g.cell(u);
            for ix in i0..=i1 {
                for iz in j0..=j1 {
                    let k = iz * nx + ix;
                    if i < n_trail { g.trails[k].push((a, b)) } else { g.cable[k].push((a, b)) }
                }
            }
        }
        g
    }

    fn cell(&self, p: Vec2) -> (usize, usize) {
        let c = ((p - self.lo) / Self::CELL).floor();
        ((c.x.max(0.0) as usize).min(self.nx - 1), (c.y.max(0.0) as usize).min(self.nz - 1))
    }

    /// The segments filed near `p`, if it is anywhere near the slopes' trails.
    fn near(&self, p: Vec2) -> Option<usize> {
        let c = (p - self.lo) / Self::CELL;
        if c.x < 0.0 || c.y < 0.0 || c.x >= self.nx as f32 || c.y >= self.nz as f32 {
            return None;
        }
        Some(c.y as usize * self.nx + c.x as usize)
    }

    /// How far `p` is from the nearest trail (m), up to `cap`.
    fn trail(&self, p: Vec2, cap: f32) -> f32 {
        self.near(p).map_or(cap, |k| self.trails[k].iter().map(|&(a, b)| seg_dist(p, a, b)).fold(cap, f32::min))
    }

    /// How far `p` is from under the cable (m), up to `cap`.
    fn cable(&self, p: Vec2, cap: f32) -> f32 {
        self.near(p).map_or(cap, |k| self.cable[k].iter().map(|&(a, b)| seg_dist(p, a, b)).fold(cap, f32::min))
    }
}

/// How much of (x, z) is trodden trail, 0 to 1: a narrow worn path in summer; in winter a fainter
/// snowshoe track.
pub fn path(x: f32, z: f32) -> f32 {
    let Some(m) = mountainside() else { return 0.0 };
    let p = Vec2::new(x, z);
    let d = m.grid.trail(p, 2.0);
    if d >= 2.0 {
        return 0.0;
    }
    // A ragged edge, and stones and roots showing in the middle.
    let wobble = 0.25 * terrain::gradient_noise(x * 0.7, z * 0.7);
    let worn = 1.0 - terrain::smoothstep(TRAIL_HALF_WIDTH - 0.3, TRAIL_HALF_WIDTH + 0.3, d + wobble);
    if crate::environment::winter() { worn * 0.45 } else { worn }
}

/// How much the mountainside keeps the forest from (x, z), 0 to 1: the hut, the shepherds' huts
/// and the cableway's line, and a narrow way along each trail.
pub fn clearing(x: f32, z: f32) -> f32 {
    let Some(m) = mountainside() else { return 0.0 };
    let p = Vec2::new(x, z);
    let mut c = 1.0 - terrain::smoothstep(2.5, 4.5, m.grid.trail(p, 5.0));
    c = c.max(1.0 - terrain::smoothstep(5.0, 7.5, m.grid.cable(p, 8.0)));
    if p.distance(m.hut.centre) < 40.0 && (m.hut.contains(p, 8.0) || m.terrace.contains(p, 6.0)) {
        return 1.0;
    }
    for a in m.alps.iter().map(|a| a.center.xz()).chain(m.crosses.iter().copied()) {
        if p.distance(a) < 14.0 {
            c = c.max(1.0 - terrain::smoothstep(9.0, 14.0, p.distance(a)));
        }
    }
    let s = m.cableway.station.center.xz();
    if p.distance(s) < 16.0 {
        c = c.max(1.0 - terrain::smoothstep(10.0, 16.0, p.distance(s)));
    }
    c
}

/// What the drone can hit up here: the hut, the shepherds' huts, the cableway's pylons and its
/// valley station.
pub fn buildings() -> Vec<Building> {
    let Some(m) = mountainside() else { return vec![] };
    let foot = m.hut.corners().iter().map(|c| h(*c)).fold(f32::MAX, f32::min);
    let mut out = vec![Building {
        center: Vec3::new(m.hut.centre.x, foot + HUT_SIZE.y / 2.0, m.hut.centre.y),
        size: HUT_SIZE,
        yaw: m.hut.yaw,
        roof: Roof::Gable(30.0),
        look: Look::Chalet,
    }];
    let shed = |s: &Shed| Building { center: s.center, size: s.size, yaw: s.yaw, roof: Roof::Other, look: Look::Plain };
    out.extend(m.alps.iter().map(shed));
    out.push(shed(&m.cableway.station));
    let c = &m.cableway.supports;
    for (p, top) in &c[1..c.len() - 1] {
        let tall = top - p.y + 0.5;
        out.push(Building {
            center: *p + Vec3::Y * tall / 2.0,
            size: Vec3::new(1.4, tall, 1.4),
            yaw: 0.0,
            roof: Roof::Other,
            look: Look::Plain,
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terrain::{ground_height, is_water};

    fn m() -> &'static Mountainside {
        mountainside().expect("the Alpine Valley has its mountainside")
    }

    fn h(p: Vec2) -> f32 {
        ground_height(p.x, p.y)
    }

    fn seg_dist(p: Vec2, a: Vec2, b: Vec2) -> f32 {
        let ab = b - a;
        let t = ((p - a).dot(ab) / ab.length_squared().max(1e-6)).clamp(0.0, 1.0);
        p.distance(a + ab * t)
    }

    fn line_dist(line: &[Vec2], p: Vec2) -> f32 {
        line.windows(2).map(|w| seg_dist(p, w[0], w[1])).fold(f32::MAX, f32::min)
    }

    fn on_approach(p: Vec2) -> bool {
        p.x.abs() < 150.0 && p.y.abs() < 400.0
    }

    #[test]
    fn there_are_trails_that_climb_high_above_the_valley() {
        let m = m();
        assert!((3..=6).contains(&m.trails.len()), "{} trails", m.trails.len());
        let top = m.trails.iter().flat_map(|t| &t.points).map(|p| h(*p)).fold(f32::MIN, f32::max);
        assert!(top > 220.0, "the trails top out at {top} m");
        for t in &m.trails {
            let (lo, hi) = t.points.iter().fold((f32::MAX, f32::MIN), |(lo, hi), p| (lo.min(h(*p)), hi.max(h(*p))));
            assert!(hi - lo > 80.0, "{} climbs only {} m", t.name, hi - lo);
        }
    }

    #[test]
    fn no_stretch_of_a_trail_is_steeper_than_a_walker_climbs() {
        for t in &m().trails {
            let p = &t.points;
            for w in p.windows(2) {
                assert!(w[0].distance(w[1]) < 8.0, "{} jumps from {} to {}", t.name, w[0], w[1]);
            }
            // Over every 12 m or so of the way: at the grade but for a few short rocky steps.
            let (mut steep, mut windows) = (0, 0);
            for i in 0..p.len() {
                let mut run = 0.0;
                let mut j = i;
                while j + 1 < p.len() && run < 12.0 {
                    run += p[j].distance(p[j + 1]);
                    j += 1;
                }
                if run < 12.0 {
                    break;
                }
                let grade = (h(p[j]) - h(p[i])).abs() / run;
                assert!(grade <= ROCKY_STEP, "{} at {} is {grade:.2} steep", t.name, p[i]);
                windows += 1;
                steep += (grade > MAX_GRADE) as usize;
            }
            assert!(steep * 40 <= windows, "{} is too steep in {steep} of {windows} places", t.name);
        }
    }

    #[test]
    fn steep_trails_zig_zag_up_the_slope() {
        // The trail to the hut turns back on itself on the steep ground: switchbacks.
        let mut hairpins = 0;
        for t in &m().trails {
            let p = &t.points;
            let step = 8;
            for i in (step..p.len() - step).step_by(step) {
                let (a, b) = ((p[i] - p[i - step]).normalize(), (p[i + step] - p[i]).normalize());
                if a.dot(b) < -0.3 {
                    hairpins += 1;
                }
            }
        }
        assert!(hairpins >= 6, "{hairpins} hairpins");
    }

    #[test]
    fn the_trails_start_from_the_valleys_tracks_or_the_lift_and_meet_each_other() {
        let m = m();
        let o = crate::farms::outskirts().unwrap();
        let v = crate::village::village().unwrap();
        for (i, t) in m.trails.iter().enumerate() {
            let foot = t.points[0];
            let on_track = o.tracks.iter().any(|k| line_dist(k, foot) < 4.0);
            let at_lift = foot.distance(v.lift.top.xz()) < 70.0;
            let on_trail = m.trails.iter().enumerate().any(|(j, u)| j != i && line_dist(&u.points, foot) < 4.0);
            assert!(on_track || at_lift || on_trail, "{} starts nowhere, at {foot}", t.name);
        }
        assert!(
            m.trails.iter().filter(|t| o.tracks.iter().any(|k| line_dist(k, t.points[0]) < 4.0)).count() >= 2,
            "two trails at least start from the farm tracks"
        );
    }

    #[test]
    fn the_trails_keep_to_dry_land_off_the_runway_and_out_of_the_buildings() {
        let m = m();
        let solid: Vec<Building> = crate::village::buildings()
            .into_iter()
            .chain(crate::farms::buildings())
            .chain(crate::lakeside::buildings())
            .chain(buildings())
            .collect();
        for t in &m.trails {
            for p in &t.points {
                assert!(!is_water(p.x, p.y) && terrain::lake_factor(p.x, p.y) > 1.2, "{} in the lake at {p}", t.name);
                assert!(!on_approach(*p) && !terrain::is_runway(p.x, p.y), "{} on the approach at {p}", t.name);
                for b in &solid {
                    let c = CarPark { centre: b.center.xz(), half: b.size.xz() / 2.0, yaw: b.yaw };
                    assert!(!c.contains(*p, 0.5), "{} through a building at {p}", t.name);
                }
            }
        }
    }

    #[test]
    fn the_hut_stands_high_on_gentle_ground_and_is_solid() {
        let m = m();
        let corners = m.hut.corners();
        let hs: Vec<f32> = corners.iter().chain(m.terrace.corners().iter()).map(|c| h(*c)).collect();
        let (lo, hi) = hs.iter().fold((f32::MAX, f32::MIN), |(lo, hi), x| (lo.min(*x), hi.max(*x)));
        assert!(hi - lo < 3.5, "the hut and terrace span {} m of slope", hi - lo);
        assert!(lo > 120.0, "the hut is only {lo} m up");
        let b = buildings();
        let hut = b.iter().find(|b| b.look == Look::Chalet).expect("the hut is a building");
        assert!(hut.center.xz().distance(m.hut.centre) < 0.1);
        assert!(hut.center.y - hut.size.y / 2.0 <= lo + 0.01, "the hut floats");
        assert!(terrain::buildings().iter().any(|b| b.center.xz().distance(m.hut.centre) < 0.1), "not solid");
        // A trail reaches it, and the terrace is clear of it.
        assert!(m.trails.iter().filter(|t| t.points.iter().any(|p| m.terrace.contains(*p, 12.0))).count() >= 2);
        assert!(!m.hut.contains(m.terrace.centre, 0.0));
        assert!(m.hut.contains(m.flag, 8.0) && !m.hut.contains(m.flag, 0.5));
    }

    #[test]
    fn no_trees_in_the_hut_and_only_a_narrow_way_through_the_woods() {
        let m = m();
        let trees = terrain::trees();
        for t in &trees {
            let p = t.pos.xz();
            assert!(!m.hut.contains(p, 4.0) && !m.terrace.contains(p, 3.0), "a tree in the hut at {p}");
            for a in &m.alps {
                assert!(!a.contains(p, 2.5), "a tree in a shepherd's hut at {p}");
            }
            for tr in &m.trails {
                assert!(line_dist(&tr.points, p) > 1.8, "a tree on {} at {p}", tr.name);
            }
        }
        // The way through the woods is narrow: trees still stand a few metres off the trails.
        let near = trees.iter().filter(|t| m.trails.iter().any(|tr| line_dist(&tr.points, t.pos.xz()) < 9.0)).count();
        assert!(near > 20, "the forest is cut wide along the trails ({near} trees by them)");
    }

    #[test]
    fn the_trails_are_waymarked_and_signposted() {
        let m = m();
        for t in &m.trails {
            let marks = m.waymarks.iter().filter(|w| line_dist(&t.points, w.at) < 3.0).count();
            let length: f32 = t.points.windows(2).map(|w| w[0].distance(w[1])).sum();
            assert!(marks as f32 >= length / 120.0, "{} has {marks} waymarks over {length} m", t.name);
            for end in [t.points[0], *t.points.last().unwrap()] {
                assert!(m.signposts.iter().any(|s| s.at.distance(end) < 12.0), "no signpost at {end} on {}", t.name);
            }
        }
        for w in &m.waymarks {
            let d = m.trails.iter().map(|t| line_dist(&t.points, w.at)).fold(f32::MAX, f32::min);
            assert!((TRAIL_HALF_WIDTH..3.0).contains(&d), "a waymark {d} m off a trail");
        }
        assert!(m.waymarks.iter().any(|w| w.on_rock) && m.waymarks.iter().any(|w| !w.on_rock));
        assert!(m.signposts.iter().any(|s| s.arms.len() >= 2), "no junction");
    }

    #[test]
    fn the_summit_has_its_cross_and_the_viewpoint_its_bench() {
        let m = m();
        assert!(!m.crosses.is_empty() && !m.benches.is_empty() && !m.cairns.is_empty());
        for c in &m.crosses {
            let around = (0..8).map(|k| *c + Vec2::from_angle(k as f32 * 0.785) * 25.0).map(h).fold(f32::MIN, f32::max);
            assert!(h(*c) > around - 1.0, "a cross not on a top at {c}");
            assert!(m.trails.iter().any(|t| t.points.last().unwrap().distance(*c) < 15.0), "no trail to the cross");
        }
        for b in &m.benches {
            assert!(m.trails.iter().any(|t| line_dist(&t.points, b.at) < 6.0), "a bench off the trail");
            assert!(m.trails.iter().all(|t| line_dist(&t.points, b.at) > 1.0), "a bench on the trail");
            assert!(m.signposts.iter().all(|s| s.at.distance(b.at) > 2.5), "a signpost in the bench at {}", b.at);
        }
    }

    #[test]
    fn shepherds_huts_stand_on_the_high_pastures_with_their_pens() {
        let m = m();
        assert!((2..=6).contains(&m.alps.len()), "{} shepherds' huts", m.alps.len());
        assert!(m.walls.len() >= m.alps.len());
        for a in &m.alps {
            assert_eq!(a.kind, Kind::Hut);
            assert!(a.foot() > 60.0, "a shepherd's hut down in the valley at {}", a.center);
            assert!(a.plinth < 3.0, "a shepherd's hut on a steep slope at {}", a.center);
            assert!(m.hut.centre.distance(a.center.xz()) > 150.0);
            assert!(terrain::buildings().iter().any(|b| b.center.xz().distance(a.center.xz()) < 0.1));
            for t in &m.trails {
                assert!(t.points.iter().all(|p| !a.contains(*p, 2.0)), "a hut on the trail");
            }
        }
        for w in &m.walls {
            for p in w {
                assert!(m.alps.iter().all(|a| !a.contains(*p, 0.5)), "a wall through a hut");
            }
        }
    }

    #[test]
    fn the_cableway_runs_from_the_valley_up_to_the_hut_clear_of_the_ground() {
        let c = &m().cableway;
        let (foot, head) = (c.supports[0].0, c.supports.last().unwrap().0);
        assert!(foot.y < 60.0 && head.y > 120.0, "from {foot} to {head}");
        assert!(head.xz().distance(m().hut.centre) < 25.0);
        assert!(c.supports.len() >= 3, "no pylons");
        let v = crate::village::village().unwrap();
        for i in 0..c.supports.len() - 1 {
            for k in 0..=100 {
                let s = k as f32 / 100.0;
                let p = c.cable_at(i, s);
                let ground = ground_height(p.x, p.z);
                let near_station = p.xz().distance(foot.xz()).min(p.xz().distance(head.xz())) < 40.0;
                let need = if near_station { 2.0 } else { CABLE_CLEARANCE };
                assert!(p.y - ground >= need, "the cable is {} m off the ground at {}", p.y - ground, p.xz());
                assert!(seg_dist(p.xz(), v.lift.bottom.xz(), v.lift.top.xz()) > 30.0, "it crosses the lift");
            }
        }
        // No tree grows up into it.
        for t in terrain::trees() {
            let d =
                c.supports.windows(2).map(|w| seg_dist(t.pos.xz(), w[0].0.xz(), w[1].0.xz())).fold(f32::MAX, f32::min);
            assert!(d > 3.0, "a tree under the cable at {}", t.pos);
        }
        // The pylons are solid.
        let b = terrain::buildings();
        for (p, _) in &c.supports[1..c.supports.len() - 1] {
            assert!(b.iter().any(|b| b.center.xz().distance(p.xz()) < 0.1), "a pylon not solid at {p}");
        }
    }

    #[test]
    fn the_trails_are_painted_on_the_ground_narrow() {
        let m = m();
        let t = &m.trails[0];
        let p = t.points[t.points.len() / 2];
        assert!(path(p.x, p.y) > 0.8, "the trail is not painted");
        let side = (t.points[t.points.len() / 2 + 1] - p).perp().normalize();
        let off = p + side * 3.0;
        if line_dist(&t.points, off) > 2.5 {
            assert_eq!(path(off.x, off.y), 0.0, "the trail is wide");
        }
        assert_eq!(path(0.0, 0.0), 0.0);
        assert!(clearing(p.x, p.y) > 0.99);
        assert_eq!(clearing(0.0, 0.0), 0.0);
    }
}
