//! The ski area's runs: wide trails cut through the forest from the top station of the chairlift
//! down the mountain, beside the town's first piste (`village::piste`), to its lower half, which
//! runs on to the bottom station. They sweep down the slope in long curves, across it where the
//! fall line is too steep to ski straight, one leaving another partway down and two joining it
//! again lower down, as the runs of a real ski area braid down a mountainside. Each is between
//! twenty and fifty metres wide, its width changing along it, and the forest is cut back to an
//! edge that steps in and out a few metres every few tens of metres, as a run's edge does where it
//! was cleared tree by tree ([`Run::edge`]). The mountain round them is thickly wooded
//! ([`woods`]).
//!
//! Laid out once, the same every time, from the ground's heights alone, after everything else
//! (`terrain::laying_out`): each is the cheapest way down on a ten-metre grid that never drops more
//! steeply than a red run along itself ([`PLAN_GRADE`]) over the ground smoothed over thirty
//! metres, keeps its width clear of the houses and gardens, the streets and paths, the stream, the
//! railway, the farms, the cross-country loop and the lift's pylons, crosses the hiking trails,
//! the lift's line and the other runs only where it must, keeps going down and prefers the gentler
//! ground; then its corners are rounded into curves, and a way whose curves would leave a stretch
//! steeper than [`MAX_GRADE`] is laid out again at a gentler grade. The ground on a run is graded
//! to that smoothed slope ([`graded`], which `terrain::ground_height` applies), banked back into
//! the slope past its edges. The terrain keeps the forest off the runs ([`clearing`]); in winter
//! the engine grooms them in corduroy, floodlights two of them ([`Run::lit`]) and sends skiers and
//! a snowcat down them, and in summer they are meadow strips through the trees.

use crate::terrain;
use glam::{Vec2, Vec3Swizzles};
use std::sync::OnceLock;

/// No stretch of a run (over [`GRADE_OVER`] metres along it) drops more steeply than this.
pub const MAX_GRADE: f32 = 0.45;
pub const GRADE_OVER: f32 = 20.0;
/// What the runs are laid out to, a little under [`MAX_GRADE`] to leave room for smoothing.
const PLAN_GRADE: f32 = 0.36;
/// A run's points are this far apart (m).
pub const STEP: f32 = 4.0;
/// The forest's edge steps in and out by up to this much either side of a run's half width (m).
pub const EDGE_STEP: f32 = 3.0;
/// Past the edge the trees come back within this (m).
const EDGE_SOFT: f32 = 2.5;

/// A run: its middle line from the top down, [`STEP`] metres apart, and its half width at each
/// point.
#[derive(Clone, Debug)]
pub struct Run {
    pub name: &'static str,
    pub line: Vec<Vec2>,
    pub half: Vec<f32>,
    /// Floodlit for night skiing.
    pub lit: bool,
    /// The run it leaves near its top, if it does not start at the top station.
    pub from: Option<usize>,
    /// The run it ends in, if it does not run down to the valley itself.
    pub into: Option<usize>,
    /// How far the ground as it lies stands above the smoothed ground at its top and at its foot,
    /// where its grading comes round to meet it ([`GRADE_ENDS`]): 0 where it leaves or joins
    /// another run, which is graded already.
    ends: (f32, f32),
}

impl Run {
    /// How far the graded ground `along` metres down the run is above the smoothed ground: come
    /// round to the ground as it lies at its top and foot.
    fn ends(&self, along: f32) -> f32 {
        self.ends.0 * (1.0 - terrain::smoothstep(0.0, GRADE_ENDS, along))
            + self.ends.1 * (1.0 - terrain::smoothstep(0.0, GRADE_ENDS, self.length() - along))
    }

    /// Its length (m).
    pub fn length(&self) -> f32 {
        STEP * (self.line.len() - 1) as f32
    }

    /// The point `s` metres down it, the way down there, and its half width.
    pub fn at(&self, s: f32) -> (Vec2, Vec2, f32) {
        let n = self.line.len();
        let u = (s / STEP).clamp(0.0, (n - 1) as f32);
        let i = (u as usize).min(n - 2);
        let f = u - i as f32;
        let (a, b) = (self.line[i], self.line[i + 1]);
        let dir = (b - a).normalize_or(Vec2::X);
        (a.lerp(b, f), dir, self.half[i] + (self.half[i + 1] - self.half[i]) * f)
    }

    /// Where the forest's edge is on one side of it (`side` -1 on the left looking down, 1 on the
    /// right), `along` metres down it: its half width, stepped in or out a little in straight
    /// stretches, as a cleared edge is.
    pub fn edge(&self, k: usize, along: f32, side: f32) -> f32 {
        let (_, _, half) = self.at(along);
        let len = 24.0 + 10.0 * rnd(k as i32 * 3 + 1, (side > 0.0) as i32);
        let u = along / len;
        let i = u.floor();
        let f = u - i;
        let seed = k as i32 * 977 + if side > 0.0 { 5 } else { 0 };
        let a = rnd(seed, i as i32);
        let b = rnd(seed, i as i32 + 1);
        let step = a + (b - a) * terrain::smoothstep(0.82, 1.0, f);
        half + (step * 2.0 - 1.0) * EDGE_STEP + 0.7 * terrain::gradient_noise(along / 7.0, seed as f32 * 0.37)
    }
}

/// The runs, and a grid to find the nearest quickly.
pub struct Runs {
    pub runs: Vec<Run>,
    grid: Grid,
    smooth: Field,
    /// How much thicker the forest grows round the runs, on the planning grid.
    woods: Vec<f32>,
    /// What the grading leaves as it is: the feet of the lift's pylons and of the cableway's, and
    /// how far round each (m).
    keep: Vec<(Vec2, f32)>,
}

fn rnd(i: i32, k: i32) -> f32 {
    terrain::hash_pub(i.wrapping_mul(7919).wrapping_add(433), k.wrapping_mul(104_729).wrapping_sub(71))
}

static RUNS: OnceLock<Runs> = OnceLock::new();

/// The ski area's runs (none but in the Alpine Valley). They are laid out round everything else,
/// so while anything else is being laid out (`terrain::laying_out`) they are not there yet.
pub fn runs() -> Option<&'static Runs> {
    if !crate::environment::has_village() {
        return None;
    }
    if let Some(r) = RUNS.get() {
        return Some(r);
    }
    if terrain::is_laying_out() {
        return None;
    }
    Some(RUNS.get_or_init(|| terrain::laying_out(lay_out)))
}

/// Past a run's half width and a margin, its grading blends back into the slope over this (m).
pub const BANK: f32 = 12.0;
/// Over this much (m) from the top of a run that starts at the top station, and from the foot of
/// one that ends on the town's piste, its grading comes round to meet the ground as it lies there.
const GRADE_ENDS: f32 = 100.0;

/// The ground at (x, z), `ground` high before the runs are graded: on a run, the ground smoothed
/// over about thirty metres, as a bulldozer evens out a run's bumps and hollows, blending back into
/// the slope over a bank past its edges.
pub fn graded(x: f32, z: f32, ground: f32) -> f32 {
    let Some(r) = runs() else { return ground };
    let p = Vec2::new(x, z);
    let Some(cell) = r.grid.cell(p) else { return ground };
    let (mut w, mut target) = (0.0f32, ground);
    for &(k, i) in &r.grid.cells[cell] {
        let run = &r.runs[k as usize];
        let (a, b) = (run.line[i as usize], run.line[i as usize + 1]);
        let ab = b - a;
        let t = ((p - a).dot(ab) / ab.length_squared().max(1e-6)).clamp(0.0, 1.0);
        let d = p.distance(a + ab * t);
        let half = run.half[i as usize] + (run.half[i as usize + 1] - run.half[i as usize]) * t;
        let across = 1.0 - terrain::smoothstep(half + 2.0, half + 2.0 + BANK, d);
        if across <= w {
            continue;
        }
        let along = (i as f32 + t) * STEP;
        w = across;
        target = r.smooth.at(p) + run.ends(along);
    }
    if w <= 0.0 {
        return ground;
    }
    for &(at, r) in &r.keep {
        let d = at.distance(p);
        if d < r + 10.0 {
            w *= terrain::smoothstep(r, r + 10.0, d);
        }
    }
    ground + (target - ground) * w
}

/// Where (x, z) is on the nearest run: which run, how far down it (m), how far across it (m, to
/// the right looking down) and the forest's edge on that side (m from its middle).
#[derive(Clone, Copy, Debug)]
pub struct On {
    pub run: usize,
    pub along: f32,
    pub across: f32,
    pub edge: f32,
}

/// The run (x, z) is most inside, if it is within reach of one.
pub fn on(x: f32, z: f32) -> Option<On> {
    let r = runs()?;
    let p = Vec2::new(x, z);
    let cell = r.grid.cell(p)?;
    let mut best: Option<On> = None;
    let mut best_out = f32::MAX;
    for &(k, i) in &r.grid.cells[cell] {
        let run = &r.runs[k as usize];
        let (a, b) = (run.line[i as usize], run.line[i as usize + 1]);
        let ab = b - a;
        let t = ((p - a).dot(ab) / ab.length_squared().max(1e-6)).clamp(0.0, 1.0);
        let q = a + ab * t;
        let d = p.distance(q);
        if d - run.half[i as usize].max(run.half[i as usize + 1]) - EDGE_STEP - 1.0 > best_out {
            continue;
        }
        let along = (i as f32 + t) * STEP;
        let side = if ab.perp_dot(p - a) >= 0.0 { 1.0 } else { -1.0 };
        let edge = run.edge(k as usize, along, side);
        let out = d - edge;
        if out < best_out {
            best_out = out;
            best = Some(On { run: k as usize, along, across: side * d, edge });
        }
    }
    best
}

/// How much of (x, z) is run, 0 to 1: the groomed snow (or the meadow) out to a little inside the
/// forest's edge.
pub fn cover(x: f32, z: f32) -> f32 {
    on(x, z).map_or(0.0, |o| 1.0 - terrain::smoothstep(o.edge - 2.5, o.edge - 0.5, o.across.abs()))
}

/// How much the runs keep the forest away from (x, z), 0 to 1: everything inside their edges.
pub fn clearing(x: f32, z: f32) -> f32 {
    on(x, z).map_or(0.0, |o| 1.0 - terrain::smoothstep(o.edge, o.edge + EDGE_SOFT, o.across.abs()))
}

// ---- the grid ----

struct Grid {
    lo: Vec2,
    nx: usize,
    nz: usize,
    /// For each cell, the segments (run, index of its first point) that reach into it.
    cells: Vec<Vec<(u16, u32)>>,
}

impl Grid {
    const CELL: f32 = 32.0;

    fn new(runs: &[Run]) -> Grid {
        let reach = (EDGE_STEP + EDGE_SOFT).max(2.0 + BANK) + 1.0;
        let all = runs.iter().flat_map(|r| r.line.iter());
        let lo = all.clone().fold(Vec2::MAX, |l, p| l.min(*p)) - Vec2::splat(60.0);
        let hi = all.fold(Vec2::MIN, |l, p| l.max(*p)) + Vec2::splat(60.0);
        let nx = ((hi.x - lo.x) / Self::CELL).ceil() as usize;
        let nz = ((hi.y - lo.y) / Self::CELL).ceil() as usize;
        let mut cells = vec![vec![]; nx * nz];
        for (k, r) in runs.iter().enumerate() {
            for i in 0..r.line.len() - 1 {
                let w = r.half[i].max(r.half[i + 1]) + reach;
                let (a, b) =
                    (r.line[i].min(r.line[i + 1]) - Vec2::splat(w), r.line[i].max(r.line[i + 1]) + Vec2::splat(w));
                let (i0, j0) = (((a.x - lo.x) / Self::CELL) as usize, ((a.y - lo.y) / Self::CELL) as usize);
                let (i1, j1) = (((b.x - lo.x) / Self::CELL) as usize, ((b.y - lo.y) / Self::CELL) as usize);
                for j in j0..=j1.min(nz - 1) {
                    for ii in i0..=i1.min(nx - 1) {
                        cells[j * nx + ii].push((k as u16, i as u32));
                    }
                }
            }
        }
        Grid { lo, nx, nz, cells }
    }

    fn cell(&self, p: Vec2) -> Option<usize> {
        let c = (p - self.lo) / Self::CELL;
        if c.x < 0.0 || c.y < 0.0 || c.x >= self.nx as f32 || c.y >= self.nz as f32 {
            return None;
        }
        Some(c.y as usize * self.nx + c.x as usize)
    }
}

// ---- laying them out ----

/// Where a run starts: at the top station, `out` metres from its bullwheel toward the bottom
/// station and `across` to the right looking up the lift; or partway down another run.
#[derive(Clone, Copy)]
enum From {
    Top { out: f32, across: f32 },
    Off { run: usize, share: f32 },
}

/// Where a run ends: partway down another run (between two shares of its length), or on the
/// town's piste (between two shares of its length from its top), which runs on down to the bottom
/// station.
#[derive(Clone, Copy)]
enum To {
    Into { run: usize, share: (f32, f32) },
    Piste { share: (f32, f32) },
}

struct Spec {
    name: &'static str,
    from: From,
    to: To,
    /// The narrowest and widest it is (half widths, m).
    half: (f32, f32),
    lit: bool,
}

/// The runs, top station first. The town's piste runs straight down the fall line beside the lift;
/// these wind down the forest either side of it.
fn specs() -> Vec<Spec> {
    vec![
        Spec {
            name: "the north run",
            from: From::Top { out: 15.0, across: -35.0 },
            to: To::Piste { share: (0.45, 0.92) },
            half: (12.0, 24.0),
            lit: true,
        },
        Spec {
            name: "the forest run",
            from: From::Top { out: -30.0, across: 70.0 },
            to: To::Piste { share: (0.5, 0.92) },
            half: (10.0, 18.0),
            lit: true,
        },
        Spec {
            name: "the valley run",
            from: From::Off { run: 0, share: 0.42 },
            to: To::Piste { share: (0.88, 0.97) },
            half: (15.0, 25.0),
            lit: false,
        },
        Spec {
            name: "the wood run",
            from: From::Off { run: 0, share: 0.7 },
            to: To::Into { run: 2, share: (0.55, 0.85) },
            half: (10.0, 16.0),
            lit: false,
        },
    ]
}

const LO: Vec2 = Vec2::new(560.0, 600.0);
const HI: Vec2 = Vec2::new(1760.0, 1760.0);
const CELL: f32 = 10.0;

/// The ways on from a cell, in order round the compass: to the cells up to three away whose
/// direction no nearer cell has.
const DIRS: [(i32, i32); NDIRS] = [
    (1, 0),
    (3, 1),
    (2, 1),
    (3, 2),
    (1, 1),
    (2, 3),
    (1, 2),
    (1, 3),
    (0, 1),
    (-1, 3),
    (-1, 2),
    (-2, 3),
    (-1, 1),
    (-3, 2),
    (-2, 1),
    (-3, 1),
    (-1, 0),
    (-3, -1),
    (-2, -1),
    (-3, -2),
    (-1, -1),
    (-2, -3),
    (-1, -2),
    (-1, -3),
    (0, -1),
    (1, -3),
    (1, -2),
    (2, -3),
    (1, -1),
    (3, -2),
    (2, -1),
    (3, -1),
];
const NDIRS: usize = 32;

/// The ground on the planning grid: heights (smoothed, [`Field`]), the fall line's slope, how far
/// each cell is (m) from anything a run must keep clear of, from the hiking trails, the lift's
/// line, the town's piste and the runs already laid out.
struct Ground {
    nx: i32,
    nz: i32,
    h: Vec<f32>,
    slope: Vec<f32>,
    clear: Vec<f32>,
    trail: Vec<f32>,
    lift: Vec<f32>,
    piste: Vec<f32>,
    taken: Vec<f32>,
    smooth: Field,
}

/// The ground under the runs as they are graded: the land as it lies, smoothed over about thirty
/// metres, on a five-metre grid.
struct Field {
    nx: usize,
    nz: usize,
    v: Vec<f32>,
    /// The ground as it lies.
    raw: Vec<f32>,
}

impl Field {
    const CELL: f32 = 5.0;

    /// The ground (before the runs are graded) over the ski area, blurred twice by a box 35 m
    /// across.
    fn smoothed() -> Field {
        let nx = ((HI.x - LO.x) / Self::CELL) as usize + 1;
        let nz = ((HI.y - LO.y) / Self::CELL) as usize + 1;
        let raw = par_map(nx * nz, |k| {
            let p = LO + Vec2::new((k % nx) as f32, (k / nx) as f32) * Self::CELL;
            terrain::ground_height(p.x, p.y)
        });
        let mut v = raw.clone();
        const R: i32 = 3;
        for _ in 0..2 {
            for (len, stride, lines, step) in [(nx, 1, nz, nx), (nz, nx, nx, 1)] {
                let mut out = v.clone();
                for l in 0..lines {
                    let base = l * step;
                    for i in 0..len as i32 {
                        let mut s = 0.0;
                        for d in -R..=R {
                            let j = (i + d).clamp(0, len as i32 - 1) as usize;
                            s += v[base + j * stride];
                        }
                        out[base + i as usize * stride] = s / (2 * R + 1) as f32;
                    }
                }
                v = out;
            }
        }
        Field { nx, nz, v, raw }
    }

    /// The smoothed ground at `p`, between the grid's points.
    fn at(&self, p: Vec2) -> f32 {
        self.sample(&self.v, p)
    }

    /// The ground as it lies at `p`, between the grid's points.
    fn raw_at(&self, p: Vec2) -> f32 {
        self.sample(&self.raw, p)
    }

    fn sample(&self, v: &[f32], p: Vec2) -> f32 {
        bilinear(v, self.nx, self.nz, Self::CELL, p)
    }
}

/// `v`, on a grid `nx` by `nz` points `cell` apart from `LO`, at `p` between its points.
fn bilinear(v: &[f32], nx: usize, nz: usize, cell: f32, p: Vec2) -> f32 {
    let c = ((p - LO) / cell).clamp(Vec2::ZERO, Vec2::new((nx - 1) as f32, (nz - 1) as f32));
    let (i, j) = ((c.x as usize).min(nx - 2), (c.y as usize).min(nz - 2));
    let (fx, fz) = (c.x - i as f32, c.y - j as f32);
    let g = |i: usize, j: usize| v[j * nx + i];
    let a = g(i, j) + (g(i + 1, j) - g(i, j)) * fx;
    let b = g(i, j + 1) + (g(i + 1, j + 1) - g(i, j + 1)) * fx;
    a + (b - a) * fz
}

/// The distance (m) from each cell to the nearest marked one, by a two-pass chamfer.
fn distances(nx: i32, nz: i32, marked: &[bool]) -> Vec<f32> {
    let mut d: Vec<f32> = marked.iter().map(|&m| if m { 0.0 } else { 1e9 }).collect();
    let (a, b) = (CELL, CELL * std::f32::consts::SQRT_2);
    let idx = |i: i32, j: i32| (j * nx + i) as usize;
    for j in 0..nz {
        for i in 0..nx {
            let mut v = d[idx(i, j)];
            for (di, dj, w) in [(-1, 0, a), (0, -1, a), (-1, -1, b), (1, -1, b)] {
                let (ii, jj) = (i + di, j + dj);
                if ii >= 0 && jj >= 0 && ii < nx {
                    v = v.min(d[idx(ii, jj)] + w);
                }
            }
            d[idx(i, j)] = v;
        }
    }
    for j in (0..nz).rev() {
        for i in (0..nx).rev() {
            let mut v = d[idx(i, j)];
            for (di, dj, w) in [(1, 0, a), (0, 1, a), (1, 1, b), (-1, 1, b)] {
                let (ii, jj) = (i + di, j + dj);
                if ii >= 0 && ii < nx && jj < nz {
                    v = v.min(d[idx(ii, jj)] + w);
                }
            }
            d[idx(i, j)] = v;
        }
    }
    d
}

impl Ground {
    fn at(&self, i: i32, j: i32) -> Vec2 {
        LO + Vec2::new(i as f32, j as f32) * CELL
    }

    fn cell(&self, p: Vec2) -> (i32, i32) {
        let c = ((p - LO) / CELL).round();
        ((c.x as i32).clamp(0, self.nx - 1), (c.y as i32).clamp(0, self.nz - 1))
    }

    fn idx(&self, (i, j): (i32, i32)) -> usize {
        (j * self.nx + i) as usize
    }

    fn new() -> Ground {
        let nx = ((HI.x - LO.x) / CELL) as i32 + 1;
        let nz = ((HI.y - LO.y) / CELL) as i32 + 1;
        let n = (nx * nz) as usize;
        // Everything asked about below laid out first, here, rather than on the workers.
        let _ = (
            crate::village::village(),
            crate::trails::mountainside(),
            crate::railway::railway(),
            crate::stream::stream(),
            crate::farms::outskirts(),
            crate::recreation::recreation(),
            crate::lakeside::lakeside(),
            terrain::ground_height(LO.x, LO.y),
        );
        let at = |k: usize| LO + Vec2::new((k as i32 % nx) as f32, (k as i32 / nx) as f32) * CELL;
        let smooth = Field::smoothed();
        let mut h = vec![0.0; n];
        let mut slope = vec![0.0; n];
        for k in 0..n {
            let p = at(k);
            h[k] = smooth.at(p);
            let e = 2.0 * CELL;
            let gx = (smooth.at(p + Vec2::X * e) - smooth.at(p - Vec2::X * e)) / (2.0 * e);
            let gz = (smooth.at(p + Vec2::Y * e) - smooth.at(p - Vec2::Y * e)) / (2.0 * e);
            slope[k] = gx.hypot(gz);
        }

        // What a run keeps clear of.
        let v = crate::village::village();
        let mut solid: Vec<bool> = par_map(n, |k| {
            let p = at(k);
            let (x, z) = (p.x, p.y);
            crate::village::street(x, z) < crate::village::STREET_HALF_WIDTH + 3.0
                || crate::village::indoors(x, z)
                || crate::farms::clearing(x, z) > 0.8
                || crate::stream::distance(x, z) < 10.0
                || crate::railway::clearing(x, z) > 0.5
                || crate::recreation::clearing(x, z) > 0.5
                || terrain::lake_factor(x, z) < 1.2
                || v.is_some_and(|v| v.car_park.contains(p, 4.0) || v.rink.contains(p, 4.0))
        });
        let mark_line = |marks: &mut Vec<bool>, line: &[Vec2]| {
            for w in line.windows(2) {
                let steps = (w[0].distance(w[1]) / 2.0).ceil().max(1.0) as usize;
                for s in 0..=steps {
                    let p = w[0].lerp(w[1], s as f32 / steps as f32);
                    let c = ((p - LO) / CELL).round();
                    if c.x >= 0.0 && c.y >= 0.0 && (c.x as i32) < nx && (c.y as i32) < nz {
                        marks[(c.y as i32 * nx + c.x as i32) as usize] = true;
                    }
                }
            }
        };
        if let Some(v) = v {
            for path in &v.paths {
                mark_line(&mut solid, &path.points);
            }
            for f in &v.fences {
                mark_line(&mut solid, f);
            }
        }
        let buildings = crate::village::buildings()
            .into_iter()
            .chain(crate::farms::buildings())
            .chain(crate::lakeside::buildings())
            .chain(crate::trails::buildings())
            .chain(crate::railway::buildings())
            .chain(crate::stream::buildings());
        for b in buildings {
            let r = b.size.x.max(b.size.z) * 0.6 + 4.0;
            let c = b.center.xz();
            let (i0, j0) = (((c.x - r - LO.x) / CELL).floor() as i32, ((c.y - r - LO.y) / CELL).floor() as i32);
            let (i1, j1) = (((c.x + r - LO.x) / CELL).ceil() as i32, ((c.y + r - LO.y) / CELL).ceil() as i32);
            for j in j0.max(0)..=j1.min(nz - 1) {
                for i in i0.max(0)..=i1.min(nx - 1) {
                    if (LO + Vec2::new(i as f32, j as f32) * CELL).distance(c) <= r {
                        solid[(j * nx + i) as usize] = true;
                    }
                }
            }
        }
        let clear = distances(nx, nz, &solid);
        let mut trails = vec![false; n];
        if let Some(m) = crate::trails::mountainside() {
            for t in &m.trails {
                mark_line(&mut trails, &t.points);
            }
        }
        let trail = distances(nx, nz, &trails);
        let mut lift = vec![false; n];
        if let Some(v) = v {
            mark_line(&mut lift, &[v.lift.bottom.xz(), v.lift.top.xz()]);
        }
        let lift = distances(nx, nz, &lift);
        let mut piste = vec![false; n];
        if let Some(v) = v {
            mark_line(&mut piste, &[v.piste.0, v.piste.1]);
        }
        let piste = distances(nx, nz, &piste);
        Ground { nx, nz, h, slope, clear, trail, lift, piste, taken: vec![1e9; n], smooth }
    }

    /// Marks `line` as taken by a run.
    fn take(&mut self, line: &[Vec2]) {
        let mut marks = vec![false; self.h.len()];
        for p in line {
            let c = self.cell(*p);
            marks[self.idx(c)] = true;
        }
        let d = distances(self.nx, self.nz, &marks);
        for (t, d) in self.taken.iter_mut().zip(d) {
            *t = t.min(d);
        }
    }

    /// The cheapest way down from `from` to any of `goals` for a run `half` wide, if there is one:
    /// never steeper along itself than `plan_grade` nor climbing, turning a little at each step,
    /// clear of everything by its width and its bank; dearer where it runs level, across the
    /// trails, the lift's line and the piste, beside the other runs and on steep ground.
    fn descend(&self, from: Vec2, goals: &[Vec2], half: f32, plan_grade: f32) -> Option<Vec<Vec2>> {
        use std::cmp::Reverse;
        use std::collections::BinaryHeap;
        let s = self.cell(from);
        let goal_cells: Vec<(i32, i32)> = goals.iter().map(|g| self.cell(*g)).collect();
        let goal_h: Vec<f32> = goal_cells.iter().map(|&c| self.h[self.idx(c)]).collect();
        let is_goal = |c: (i32, i32)| goal_cells.iter().any(|g| (g.0 - c.0).abs() <= 1 && (g.1 - c.1).abs() <= 1);
        let guess = |c: (i32, i32)| {
            let p = self.at(c.0, c.1);
            let hh = self.h[self.idx(c)];
            goals.iter().zip(&goal_h).map(|(g, gh)| p.distance(*g).max((hh - gh) / plan_grade)).fold(f32::MAX, f32::min)
        };
        let n = self.h.len() * NDIRS;
        let mut best = vec![f32::MAX; n];
        let mut came = vec![u32::MAX; n];
        let mut open = BinaryHeap::new();
        for k in 0..NDIRS {
            let st = self.idx(s) * NDIRS + k;
            best[st] = 0.0;
            open.push(Reverse((guess(s).to_bits(), st as u32)));
        }
        let room = half + 2.0 + BANK + 2.0;
        let mut end = None;
        while let Some(Reverse((f, st))) = open.pop() {
            let st = st as usize;
            let (c, k) = (st / NDIRS, st % NDIRS);
            if f32::from_bits(f) > best[st] + guess(((c as i32) % self.nx, (c as i32) / self.nx)) + 1e-3 {
                continue;
            }
            let here = ((c as i32) % self.nx, (c as i32) / self.nx);
            if is_goal(here) {
                end = Some(st);
                break;
            }
            let hc = self.h[c];
            for dk in -3i32..=3 {
                let k2 = (k as i32 + dk).rem_euclid(NDIRS as i32) as usize;
                let (di, dj) = DIRS[k2];
                let nb = (here.0 + di, here.1 + dj);
                if nb.0 < 0 || nb.1 < 0 || nb.0 >= self.nx || nb.1 >= self.nz {
                    continue;
                }
                let ni = self.idx(nb);
                // Clear of everything, but at the start and the goal (the station and the run it
                // joins are cleared already).
                let p = self.at(nb.0, nb.1);
                let near_ends = p.distance(from) < room + 10.0 || goals.iter().any(|g| p.distance(*g) < room + 10.0);
                if self.clear[ni] < if near_ends { half + 4.0 } else { room } {
                    continue;
                }
                let run = CELL * ((di * di + dj * dj) as f32).sqrt();
                let grade = (hc - self.h[ni]) / run;
                if grade > plan_grade || grade < -0.08 {
                    continue;
                }
                // Dearer in some places than others, gently, so that a way across easy ground
                // still sweeps from side to side rather than running dead straight.
                let mut per = 1.0 + 0.7 * (0.5 + 0.5 * terrain::gradient_noise(p.x / 140.0 + 7.3, p.y / 140.0 - 2.1));
                per += 2.5 * (self.slope[ni] - 0.55).max(0.0);
                // A run keeps going down: dearer where it runs level or climbs, as skiers would
                // have to skate.
                per += 1.5 * ((0.06 - grade) / 0.06).clamp(0.0, 2.0);
                if self.trail[ni] < half + 3.0 {
                    per += 2.0;
                } else if self.trail[ni] < half + 20.0 {
                    per += 0.4;
                }
                let at_goal = goals.iter().any(|g| p.distance(*g) < 2.0 * room);
                if self.piste[ni] < crate::village::PISTE_HALF_WIDTH + half + 5.0 && !at_goal {
                    per += 2.0;
                }
                if self.lift[ni] < half + 6.0 && !near_ends {
                    per += 1.5;
                }
                // Apart from the runs laid out already, but where it leaves or joins them.
                if self.taken[ni] < 2.0 * half + 30.0 && !near_ends {
                    per += 2.0;
                }
                let (a, b) = (DIRS[k], DIRS[k2]);
                let turn = (a.0 as f32).atan2(a.1 as f32) - (b.0 as f32).atan2(b.1 as f32);
                let turn = (turn + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI;
                let turn = turn * turn * 8.0;
                let cost = best[st] + run * per + turn;
                let st2 = ni * NDIRS + k2;
                if cost < best[st2] {
                    best[st2] = cost;
                    came[st2] = st as u32;
                    open.push(Reverse(((cost + guess(nb)).to_bits(), st2 as u32)));
                }
            }
        }
        let mut st = end?;
        let mut cells = vec![];
        loop {
            let c = (st / NDIRS) as i32;
            cells.push(self.at(c % self.nx, c / self.nx));
            if came[st] == u32::MAX {
                break;
            }
            st = came[st] as usize;
        }
        cells.reverse();
        // From the start itself, not the cell it was rounded to, nor one next to it (which may lie
        // behind it): a run sets off without a hook.
        let mut out = vec![from];
        let last = cells.len() - 1;
        out.extend(
            cells.into_iter().enumerate().filter(|&(i, c)| i == last || c.distance(from) > 1.6 * CELL).map(|(_, c)| c),
        );
        Some(out)
    }
}

/// `f` of 0 to `n`, worked out on every core.
fn par_map<T: Send + Default + Clone>(n: usize, f: impl Fn(usize) -> T + Sync) -> Vec<T> {
    let threads = std::thread::available_parallelism().map_or(4, |t| t.get());
    let mut out = vec![T::default(); n];
    let per = n.div_ceil(threads);
    std::thread::scope(|s| {
        for (c, chunk) in out.chunks_mut(per).enumerate() {
            let f = &f;
            // The workers lay out too: they ask about the ground as it was before the runs.
            s.spawn(move || {
                terrain::laying_out(|| {
                    for (i, o) in chunk.iter_mut().enumerate() {
                        *o = f(c * per + i);
                    }
                })
            });
        }
    });
    out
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

/// `line` relaxed `times` over, each point drawn halfway toward the middle of its neighbours (but
/// its ends): its corners rounded into curves a skier can carve, tens of metres round.
fn relax(line: &[Vec2], times: usize) -> Vec<Vec2> {
    let mut a = line.to_vec();
    for _ in 0..times {
        let b = a.clone();
        for i in 1..a.len() - 1 {
            a[i] = b[i] * 0.5 + (b[i - 1] + b[i + 1]) * 0.25;
        }
    }
    a
}

/// `line` resampled every `step` metres.
fn resample(line: &[Vec2], step: f32) -> Vec<Vec2> {
    let total: f32 = line.windows(2).map(|w| w[0].distance(w[1])).sum();
    let n = (total / step).round().max(1.0) as usize;
    let step = total / n as f32;
    let mut out = Vec::with_capacity(n + 1);
    let (mut seg, mut from) = (0, 0.0);
    for k in 0..=n {
        let s = k as f32 * step;
        while seg + 2 < line.len() && from + line[seg].distance(line[seg + 1]) < s {
            from += line[seg].distance(line[seg + 1]);
            seg += 1;
        }
        let (a, b) = (line[seg], line[(seg + 1).min(line.len() - 1)]);
        let f = ((s - from) / a.distance(b).max(1e-6)).clamp(0.0, 1.0);
        out.push(a.lerp(b, f));
    }
    out
}

fn lay_out() -> Runs {
    let v = crate::village::village().expect("the valley has its town");
    let mut ground = Ground::new();
    let mut runs: Vec<Run> = vec![];
    let (ptop, pfoot) = v.piste;
    for (k, spec) in specs().into_iter().enumerate() {
        // Where it starts, or failing that a little up or down from there.
        let starts: Vec<Vec2> = [0.0, -1.0, 1.0, -2.0, 2.0]
            .iter()
            .map(|&k| match spec.from {
                From::Top { out, across } => v.lift.at_station(1, out + 15.0 * k, across),
                From::Off { run, share } => {
                    let r: &Run = &runs[run];
                    r.at(r.length() * (share + 0.03 * k)).0
                }
            })
            .collect();
        let goals: Vec<Vec2> = match spec.to {
            To::Into { run, share } => {
                let r = &runs[run];
                (0..=20).map(|i| r.at(r.length() * (share.0 + (share.1 - share.0) * i as f32 / 20.0)).0).collect()
            }
            To::Piste { share } => {
                (0..=20).map(|i| ptop.lerp(pfoot, share.0 + (share.1 - share.0) * i as f32 / 20.0)).collect()
            }
        };
        // The steepest grade it is laid out to: the red run's, or less where the corners cut in
        // smoothing it would leave a stretch steeper than a red run may be.
        let smooth = &ground.smooth;
        let (meet_top, meet_foot) = (matches!(spec.from, From::Top { .. }), !matches!(spec.to, To::Into { .. }));
        let ends_of = |line: &[Vec2]| {
            let off = |p: Vec2| smooth.raw_at(p) - smooth.at(p);
            (if meet_top { off(line[0]) } else { 0.0 }, if meet_foot { off(*line.last().unwrap()) } else { 0.0 })
        };
        // The middle of the run as it will be graded (see `graded`).
        let profile = |line: &[Vec2]| -> Vec<f32> {
            let run = Run {
                name: "",
                line: line.to_vec(),
                half: vec![],
                lit: false,
                from: None,
                into: None,
                ends: ends_of(line),
            };
            line.iter().enumerate().map(|(i, &p)| smooth.at(p) + run.ends(i as f32 * STEP)).collect()
        };
        let steepest =
            |line: &[Vec2]| profile(line).windows(6).map(|w| (w[0] - w[5]) / (5.0 * STEP)).fold(f32::MIN, f32::max);
        let tries = starts.iter().flat_map(|&s| [PLAN_GRADE, 0.34, 0.32, 0.30, 0.38].map(|g| (s, g)));
        let line = tries
            .filter_map(|(start, g)| {
                let mut line = ground.descend(start, &goals, spec.half.1, g)?;
                // Ending exactly on the goal nearest the way's end (without a hook to it).
                let last = *line.last().unwrap();
                let goal = goals.iter().copied().min_by(|a, b| a.distance(last).total_cmp(&b.distance(last))).unwrap();
                while line.len() > 2 && line[line.len() - 1].distance(goal) < 1.6 * CELL {
                    line.pop();
                }
                line.push(goal);
                Some(resample(&relax(&resample(&chaikin(&chaikin(&line)), STEP), 40), STEP))
            })
            .find(|line| steepest(line) < MAX_GRADE - 0.03)
            .unwrap_or_else(|| panic!("no way down for {} at a red run's grade", spec.name));
        let half = (0..line.len())
            .map(|i| {
                let s = i as f32 * STEP;
                let n = 0.5 + 0.7 * terrain::gradient_noise(s / 90.0 + k as f32 * 3.7, 1.3 * k as f32);
                // Narrow where it leaves the top and widening out over its first hundred metres.
                let (lo, hi) = spec.half;
                let w = lo + (hi - lo) * n.clamp(0.0, 1.0);
                w.min(lo + s * 0.15)
            })
            .collect();
        let ends = ends_of(&line);
        ground.take(&line);
        let from = match spec.from {
            From::Off { run, .. } => Some(run),
            From::Top { .. } => None,
        };
        let into = match spec.to {
            To::Into { run, .. } => Some(run),
            _ => None,
        };
        runs.push(Run { name: spec.name, line, half, lit: spec.lit, from, into, ends });
    }
    let grid = Grid::new(&runs);
    // The mountain the runs are cut through is forested thickly, below the treeline, as a ski
    // mountain's slopes are: denser the nearer the runs, out to a couple of hundred metres.
    let woods = ground.taken.iter().map(|&d| WOODS * (1.0 - terrain::smoothstep(40.0, 260.0, d))).collect();
    let mut keep: Vec<(Vec2, f32)> = v.lift.pylons.iter().map(|&(foot, _)| (foot.xz(), 4.0)).collect();
    if let Some(m) = crate::trails::mountainside() {
        keep.extend(m.cableway.supports.iter().map(|(p, _)| (p.xz(), 6.0)));
    }
    Runs { runs, grid, smooth: ground.smooth, woods, keep }
}

/// How much thicker the forest is right by the runs (see [`woods`]).
const WOODS: f32 = 0.9;

/// How much thicker the forest grows at (x, z) for the runs cut through it: the ski mountain is
/// wooded thickly round its runs (`terrain::forest_density`).
pub fn woods(x: f32, z: f32) -> f32 {
    let Some(r) = runs() else { return 0.0 };
    let p = Vec2::new(x, z);
    if p.cmplt(LO).any() || p.cmpgt(HI).any() {
        return 0.0;
    }
    let (nx, nz) = (((HI.x - LO.x) / CELL) as usize + 1, ((HI.y - LO.y) / CELL) as usize + 1);
    let w = bilinear(&r.woods, nx, nz, CELL, p);
    // But not crowding the town's piste, whose masts and cannons stand at its edge.
    let Some(v) = crate::village::village() else { return w };
    let (a, b) = v.piste;
    let ab = b - a;
    let d = p.distance(a + ab * ((p - a).dot(ab) / ab.length_squared()).clamp(0.0, 1.0));
    w * terrain::smoothstep(PISTE_CLEAR, PISTE_CLEAR + 15.0, d)
}

/// The thicker woods keep this far from the middle of the town's piste (m).
const PISTE_CLEAR: f32 = crate::village::PISTE_HALF_WIDTH + 4.0;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terrain::ground_height;
    use crate::village::{self, PISTE_HALF_WIDTH};

    fn all() -> &'static [Run] {
        &runs().expect("the valley has its runs").runs
    }

    fn h(p: Vec2) -> f32 {
        ground_height(p.x, p.y)
    }

    fn seg_dist(p: Vec2, a: Vec2, b: Vec2) -> f32 {
        let ab = b - a;
        let t = ((p - a).dot(ab) / ab.length_squared().max(1e-6)).clamp(0.0, 1.0);
        p.distance(a + ab * t)
    }

    /// Every point of a run inside its edges: along it every two metres, across it every two.
    fn on_runs() -> Vec<(usize, Vec2)> {
        let mut out = vec![];
        for (k, r) in all().iter().enumerate() {
            let mut s = 0.0;
            while s < r.length() {
                let (p, d, half) = r.at(s);
                let mut u = -half;
                while u <= half {
                    out.push((k, p + d.perp() * u));
                    u += 2.0;
                }
                s += 2.0;
            }
        }
        out
    }

    /// Three to five runs besides the town's piste, each 20 to 50 m wide and wider in places than
    /// in others; one leaves another partway down, and one joins another.
    #[test]
    fn there_are_several_wide_runs_that_split_and_join() {
        let runs = all();
        assert!((3..=5).contains(&runs.len()), "{} runs", runs.len());
        for r in runs {
            let (lo, hi) = r.half.iter().fold((f32::MAX, f32::MIN), |(lo, hi), &w| (lo.min(w), hi.max(w)));
            assert!(lo >= 10.0 - 1e-3 && hi <= 25.0 + 1e-3, "{} is {:.0} to {:.0} m wide", r.name, 2.0 * lo, 2.0 * hi);
            assert!(hi - lo > 3.0, "{} is as wide all the way", r.name);
            assert!(r.length() > 120.0, "{} is {:.0} m long", r.name, r.length());
        }
        assert!(runs.iter().any(|r| r.from.is_some()), "a run splits from another");
        assert!(runs.iter().any(|r| r.into.is_some()), "a run joins another");
        assert_eq!(runs.iter().filter(|r| r.lit).count(), 2, "two runs are floodlit");
    }

    /// The runs sweep down the slope: their line turns from side to side as it goes, rather than
    /// running dead straight.
    #[test]
    fn the_runs_sweep_in_curves() {
        for r in all().iter().filter(|r| r.length() > 400.0) {
            let dirs: Vec<Vec2> = r.line.windows(2).map(|w| (w[1] - w[0]).normalize()).collect();
            let turned: f32 = dirs.windows(2).map(|w| w[0].angle_to(w[1]).abs()).sum();
            assert!(turned > 1.5, "{} turns only {turned:.2} rad in {:.0} m", r.name, r.length());
        }
    }

    /// Each run starts at the top station or on a run that does, and comes down, by way of the runs
    /// it joins, to the lower part of the town's piste, which runs on down to the bottom station:
    /// a skier can get from the top of the lift to its foot down any of them.
    #[test]
    fn every_run_leads_from_the_top_station_down_to_the_bottom_station() {
        let v = village::village().unwrap();
        let runs = all();
        let (top, foot) = v.piste;
        for (k, r) in runs.iter().enumerate() {
            // Up: to the top station.
            let mut up = k;
            for _ in 0..runs.len() {
                match runs[up].from {
                    Some(j) => {
                        let parent = &runs[j];
                        let d = parent.line.iter().map(|p| p.distance(runs[up].line[0])).fold(f32::MAX, f32::min);
                        assert!(d < STEP, "{} leaves {} from {d:.0} m off it", runs[up].name, parent.name);
                        up = j;
                    }
                    None => break,
                }
            }
            let start = runs[up].line[0];
            assert!(start.distance(v.lift.top.xz()) < 120.0, "{} starts at {start}, not at the top station", r.name);
            // Down: to the piste.
            let mut down = k;
            for _ in 0..runs.len() {
                match runs[down].into {
                    Some(j) => {
                        let end = *runs[down].line.last().unwrap();
                        let d = runs[j].line.iter().map(|p| p.distance(end)).fold(f32::MAX, f32::min);
                        assert!(d < STEP, "{} ends {d:.0} m off {}", runs[down].name, runs[j].name);
                        down = j;
                    }
                    None => break,
                }
            }
            let end = *runs[down].line.last().unwrap();
            assert!(seg_dist(end, top, foot) < PISTE_HALF_WIDTH, "{} ends at {end}, off the piste", r.name);
            let share = (end - top).dot(foot - top) / top.distance_squared(foot);
            assert!(share > 0.4, "{} comes onto the piste {share:.2} of the way down", r.name);
            assert!(h(start) - h(end) > 100.0, "{} comes down only {:.0} m", r.name, h(start) - h(end));
        }
    }

    /// The runs stay on the mountainside above the town: off the lake, out of the town, within the
    /// slopes north-east of it, and never below the bottom station.
    #[test]
    fn the_runs_stay_on_the_mountain() {
        let v = village::village().unwrap();
        for r in all() {
            for &p in &r.line {
                assert!(p.cmpge(LO + 20.0).all() && p.cmple(HI - 20.0).all(), "{} strays to {p}", r.name);
                assert!(terrain::lake_factor(p.x, p.y) > 1.5, "{} in the lake at {p}", r.name);
                assert!(p.distance(village::CENTRE) > village::RADIUS * 0.6, "{} through the town at {p}", r.name);
                assert!(h(p) > v.lift.bottom.y - 2.0, "{} below the bottom station at {p}", r.name);
            }
        }
    }

    /// No stretch of a run, 20 m along it, drops more steeply than a red run's 45 % (the ground as
    /// it is graded, down its middle and down a line either side halfway to its edge), nor climbs
    /// much.
    #[test]
    fn no_stretch_of_a_run_is_steeper_than_a_red_run() {
        for r in all() {
            let n = (GRADE_OVER / STEP) as usize;
            for lane in [-0.5f32, 0.0, 0.5] {
                let line: Vec<Vec2> = (0..r.line.len())
                    .map(|i| {
                        let (p, d, half) = r.at(i as f32 * STEP);
                        p + d.perp() * half * lane
                    })
                    .collect();
                for (i, w) in line.windows(n + 1).enumerate() {
                    let run: f32 = w.windows(2).map(|s| s[0].distance(s[1])).sum();
                    let grade = (h(w[0]) - h(w[n])) / run.max(1.0);
                    let at = i as f32 * STEP;
                    assert!(
                        grade <= MAX_GRADE,
                        "{} drops {:.0} % at {at:.0} m ({}, lane {lane})",
                        r.name,
                        grade * 100.0,
                        w[0]
                    );
                    assert!(grade > -0.2, "{} climbs {:.0} % at {at:.0} m ({})", r.name, -grade * 100.0, w[0]);
                }
            }
        }
    }

    /// The runs keep clear of the town's houses and gardens, its streets and paths, the railway, the
    /// stream, the farms, the cross-country loop and the lift's pylons, and cross a hiking trail
    /// only now and then, never running along it.
    #[test]
    fn the_runs_keep_clear_of_houses_roads_railway_and_stream() {
        let v = village::village().unwrap();
        let solid: Vec<_> = village::buildings()
            .into_iter()
            .chain(crate::farms::buildings())
            .chain(crate::lakeside::buildings())
            .chain(crate::trails::buildings())
            .chain(crate::railway::buildings())
            .chain(crate::stream::buildings())
            .collect();
        for (k, p) in on_runs() {
            let name = all()[k].name;
            assert!(!village::indoors(p.x, p.y) && !crate::farms::indoors(p.x, p.y), "{name} through a house at {p}");
            assert!(village::street(p.x, p.y) > village::STREET_HALF_WIDTH + 2.0, "{name} on a street at {p}");
            assert!(village::path(p.x, p.y) == 0.0, "{name} on a path at {p}");
            assert!(crate::railway::bed(p.x, p.y) == 0.0, "{name} on the railway at {p}");
            assert!(crate::stream::distance(p.x, p.y) > 8.0, "{name} in the stream at {p}");
            assert!(crate::farms::track(p.x, p.y) == 0.0, "{name} on a farm track at {p}");
            assert!(crate::recreation::clearing(p.x, p.y) < 0.5, "{name} on the cross-country loop at {p}");
            assert!(!v.car_park.contains(p, 2.0) && !v.rink.contains(p, 2.0), "{name} in the car park at {p}");
            for b in &solid {
                let d = b.center.xz().distance(p);
                assert!(d > b.size.x.max(b.size.z) * 0.5 + 3.0, "{name} {d:.0} m from a building at {}", b.center);
            }
        }
        // Along the trails: no run covers more than a short crossing of one at a time.
        let m = crate::trails::mountainside().unwrap();
        for t in &m.trails {
            let mut covered = 0.0f32;
            for w in t.points.windows(2) {
                if cover(w[0].x, w[0].y) > 0.5 {
                    covered += w[0].distance(w[1]);
                    assert!(covered < 90.0, "{} runs down a ski run at {}", t.name, w[0]);
                } else {
                    covered = 0.0;
                }
            }
        }
    }

    /// No tree stands on a run, and the forest stands close along its edges: the runs are cut
    /// through the woods.
    #[test]
    fn no_trees_stand_on_the_runs_and_the_forest_lines_them() {
        let mut near_edge = 0;
        for t in &terrain::trees() {
            let p = t.pos.xz();
            if let Some(o) = on(p.x, p.y) {
                let inside = o.edge - o.across.abs();
                assert!(inside < 0.5, "a tree on {} at {p}, {inside:.1} m in from its edge", all()[o.run].name);
                if inside > -6.0 {
                    near_edge += 1;
                }
            }
            assert!(cover(p.x, p.y) == 0.0, "a tree on a run at {p}");
        }
        let length: f32 = all().iter().map(|r| r.length()).sum();
        assert!(near_edge as f32 > length / 40.0, "only {near_edge} trees along {length:.0} m of runs");
    }

    /// The forest's edge along a run steps in and out: in straight stretches a few tens of metres
    /// long, each a few metres in or out from the last.
    #[test]
    fn the_forest_edge_steps_in_and_out() {
        let r = &all()[0];
        let at = |i: usize| 100.0 + i as f32 * 2.0;
        let edges: Vec<f32> = (0..200).map(|i| r.edge(0, at(i), 1.0) - r.at(at(i)).2).collect();
        let (lo, hi) = edges.iter().fold((f32::MAX, f32::MIN), |(lo, hi), &e| (lo.min(e), hi.max(e)));
        assert!(hi - lo > 2.5 && hi - lo < 2.0 * EDGE_STEP + 2.0, "the edge moves {:.1} m", hi - lo);
        // Mostly straight: the edge moves little from one two-metre step to the next, most of the way.
        let still = edges.windows(2).filter(|w| (w[1] - w[0]).abs() < 0.4).count();
        assert!(still > 140, "the edge wanders: {still} of 199 steps straight");
    }

    /// The lift's line is cut clear through the trees: none within 10 m of it.
    #[test]
    fn the_lift_line_is_clear_of_trees() {
        let v = village::village().unwrap();
        let (a, b) = (v.lift.bottom.xz(), v.lift.top.xz());
        for t in terrain::trees() {
            let d = seg_dist(t.pos.xz(), a, b);
            assert!(d > 10.0, "a tree {d:.1} m from the lift's line at {}", t.pos);
        }
    }

    /// The runs are graded: down the middle the ground is smooth, and away from them it is as it
    /// lies.
    #[test]
    fn the_runs_are_graded_smooth() {
        for r in all() {
            let hs: Vec<f32> = r.line.iter().map(|p| h(*p)).collect();
            let bump = hs.windows(3).map(|w| (w[0] - 2.0 * w[1] + w[2]).abs()).fold(0.0, f32::max);
            assert!(bump < 0.8, "a bump of {bump:.2} m in {}", r.name);
        }
        let r = &all()[0];
        let (p, d, half) = r.at(r.length() / 2.0);
        let away = p + d.perp() * (half + 2.0 + BANK + 40.0);
        if on(away.x, away.y).is_none_or(|o| o.across.abs() > o.edge + BANK + 6.0) {
            assert_eq!(graded(away.x, away.y, 123.0), 123.0, "the ground beside the run as it lies");
        }
    }
}
