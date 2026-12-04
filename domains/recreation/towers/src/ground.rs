//! The ground of a place that is not made for the game: the Alpine Valley of the simulator (see
//! expectations/09-towers/rules/29-alpine.expect). The valley of Towers is worked out from the
//! rules (`map`); a place like this one is read from the world that the 3D view draws, once, into a
//! grid, so that the referee, the server, the commanders and the view agree on it.
//!
//! Each cell of the grid is open ground, wooded, water or built on. A drone that flies low keeps
//! to the open ground and the water; a team sees a low drone only along a line of them. There are
//! no lanes: the way of a low drone is the shortest across the open cells.
//!
//! Positions are on the field, north and east of its centre (m), as everywhere in the game. The
//! centre of the field is the world's origin. Building the grid needs the world
//! (`visualization_world`): with the feature `place`, [`bake_alpine`] does it.

use crate::Kind;
use crate::map::TreeSpot;
use glam::Vec2;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

/// Where a game is played.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Place {
    /// The valley made for the game (`map`).
    #[default]
    Valley,
    /// The Alpine Valley of the simulator, read from its world.
    Alpine,
}

/// The season of the Alpine Valley. It changes how the valley looks, not the game: the ground,
/// the trees, the houses and the water are the same in both (`visualization_world`'s terrain does
/// not ask the season), and nearly all the trees are conifers, which keep their needles.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Season {
    #[default]
    Summer,
    Winter,
}

/// A drone below the treetops climbs on a circle whose middle has this much more open ground round
/// it than the circle's radius (m): a plane flies a circle up to 10 m wider than it is told, and a
/// tree's crown reaches up to 8 m into the open ground.
pub const CLIMB_ROOM: f32 = 18.0;

/// A base needs this much open ground round it (m): a drone takes off straight up and climbs over
/// the trees before it flies on the wing.
pub const BASE_OPEN: f32 = 40.0;

/// A tower needs this much dry open ground round it (m): a drone circles it low, 40 to 50 m from
/// it, clear of the trees.
pub const TOWER_OPEN: f32 = 65.0;

/// The draw puts the bases at least this far apart (m).
pub const BASES_APART: f32 = 1200.0;

/// Twins are as far from the bases to within this much (a fraction of the longer distance), and
/// so are the halves of the ground for towers.
pub const TWIN_TOLERANCE: f32 = 0.05;

/// The spire is as far from both bases to within this much (a fraction of the longer distance):
/// less than twins, as it has no twin to even it out, and a team nearer it won more often (2000
/// games with the spire within 5 %: 46 % in the quarter of draws worst for Blue, 56 % in the best).
pub const SPIRE_TOLERANCE: f32 = 0.015;

/// The draw puts every tower at least this far from each base (m), and the towers at least
/// [`APART`] from each other.
pub const FROM_BASE: f32 = 300.0;
pub const APART: f32 = 250.0;

/// The draw puts the bases and the towers within this distance of the centre of the field (m):
/// in the field, and 100 m in from its fence.
pub const DRAW_RADIUS: f32 = 1100.0;

/// A base's field is level: the ground round it is within this much of the ground at it (m).
const BASE_LEVEL: f32 = 5.0;

/// The towers that a draw puts on the field, by twin pairs, as well as the spire: two depots,
/// and two pairs of outposts.
const TWINS: [Kind; 3] = [Kind::Depot, Kind::Outpost, Kind::Outpost];

/// A tower that the draw put on the field.
#[derive(Clone, Debug, PartialEq)]
pub struct DrawnTower {
    pub name: String,
    pub kind: Kind,
    pub at: Vec2,
}

/// Where a game's bases and towers are, drawn from a seed: Blue's base then Red's, and the towers
/// other than the home towers (the spire, then the twins, each pair one after the other).
#[derive(Clone, Debug, PartialEq)]
pub struct Draw {
    pub bases: [Vec2; 2],
    pub towers: Vec<DrawnTower>,
}

/// The draws made so far, by their seed. A copy of a ground starts with none.
#[derive(Default)]
struct Draws(Mutex<HashMap<u64, Arc<Draw>>>);

impl Clone for Draws {
    fn clone(&self) -> Draws {
        Draws::default()
    }
}

/// A small generator of random numbers (splitmix64): the same seed gives the same numbers on
/// every machine.
struct Random(u64);

impl Random {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// One of `items`, any one as likely as another.
    fn pick<T: Copy>(&mut self, items: &[T]) -> T {
        items[(self.next() % items.len() as u64) as usize]
    }
}

/// Is `a` as long as `b`, to within [`TWIN_TOLERANCE`]?
fn even(a: f32, b: f32) -> bool {
    (a - b).abs() <= TWIN_TOLERANCE * a.max(b)
}

/// What covers a cell of the ground.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Cover {
    Open,
    Wooded,
    Water,
    Built,
}

impl Cover {
    /// Can a low drone fly here, and a team see a low drone across it?
    pub fn open(self) -> bool {
        matches!(self, Cover::Open | Cover::Water)
    }
}

/// The ground of a place, on a square grid round the centre of the field.
#[derive(Clone, Serialize, Deserialize)]
pub struct Ground {
    pub name: String,
    /// The side of a cell (m).
    pub cell: f32,
    /// The grid covers the square from -`half` to `half` north and east (m).
    pub half: f32,
    n: usize,
    /// By row (north), then column (east).
    heights: Vec<f32>,
    cover: Vec<Cover>,
    /// The trees, where they stand on the field.
    pub trees: Vec<TreeSpot>,
    /// Places a person knows by name (the airfield, the lake, ...), on the field.
    pub places: Vec<(String, Vec2)>,
    /// How far each cell is from the edge of the open ground: below 0 on it (m). Worked out the
    /// first time it is asked for.
    #[serde(skip)]
    depth: OnceLock<Vec<f32>>,
    /// The same for the dry open ground: the water is not dry.
    #[serde(skip)]
    dry: OnceLock<Vec<f32>>,
    /// The trees by the cell they stand in (each cell's start in the list, and the list), and the
    /// steps from each cell that keep clear of them. Worked out the first time a way is asked for.
    #[serde(skip)]
    tree_cells: OnceLock<(Vec<u32>, Vec<u32>)>,
    #[serde(skip)]
    steps: OnceLock<Vec<u8>>,
    /// Where the draw may put a base, and a tower. Worked out the first time a game is drawn.
    #[serde(skip)]
    spots: OnceLock<(Vec<Vec2>, Vec<Vec2>)>,
    #[serde(skip)]
    draws: Draws,
}

impl std::fmt::Debug for Ground {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Ground({}, {} x {} cells of {} m)", self.name, self.n, self.n, self.cell)
    }
}

/// Two grounds are the same place if they have the same name.
impl PartialEq for Ground {
    fn eq(&self, other: &Self) -> bool {
        self.name == other.name
    }
}

/// A low drone's way is searched on cells: it moves to one of the eight round it.
const STEPS: [(i32, i32); 8] = [(1, 0), (-1, 0), (0, 1), (0, -1), (1, 1), (1, -1), (-1, 1), (-1, -1)];

impl Ground {
    /// A ground of `n` by `n` cells of `cell` m, centred on the field's centre, from its heights and
    /// its cover by row (north) then column (east).
    pub fn new(
        name: &str,
        cell: f32,
        n: usize,
        heights: Vec<f32>,
        cover: Vec<Cover>,
        trees: Vec<TreeSpot>,
        places: Vec<(String, Vec2)>,
    ) -> Ground {
        assert_eq!(heights.len(), n * n);
        assert_eq!(cover.len(), n * n);
        Ground {
            name: name.to_string(),
            cell,
            half: cell * n as f32 * 0.5,
            n,
            heights,
            cover,
            trees,
            places,
            depth: OnceLock::new(),
            dry: OnceLock::new(),
            tree_cells: OnceLock::new(),
            steps: OnceLock::new(),
            spots: OnceLock::new(),
            draws: Draws::default(),
        }
    }

    /// The cell that `p` is in, if it is on the grid.
    fn index(&self, p: Vec2) -> Option<(usize, usize)> {
        let (i, j) = (((p.x + self.half) / self.cell).floor(), ((p.y + self.half) / self.cell).floor());
        (i >= 0.0 && j >= 0.0 && (i as usize) < self.n && (j as usize) < self.n).then_some((i as usize, j as usize))
    }

    /// The middle of cell (row `i`, column `j`).
    fn centre(&self, i: usize, j: usize) -> Vec2 {
        Vec2::new((i as f32 + 0.5) * self.cell - self.half, (j as f32 + 0.5) * self.cell - self.half)
    }

    /// What covers the ground at `p`. Off the grid it is wooded: no way leads there.
    pub fn cover(&self, p: Vec2) -> Cover {
        self.index(p).map_or(Cover::Wooded, |(i, j)| self.cover[i * self.n + j])
    }

    /// Is `p` open ground or water?
    pub fn open(&self, p: Vec2) -> bool {
        self.cover(p).open()
    }

    /// How high the ground is at `p` (m above the centre of the field).
    pub fn height(&self, p: Vec2) -> f32 {
        self.index(p).map_or(0.0, |(i, j)| self.heights[i * self.n + j])
    }

    /// How far `p` is from the edge of the open ground: below 0 on it (how far in), above 0 off it
    /// (m), to within a cell.
    pub fn open_distance(&self, p: Vec2) -> f32 {
        let depth = self.depth.get_or_init(|| self.depths(Cover::open));
        self.index(p).map_or(self.half, |(i, j)| depth[i * self.n + j])
    }

    /// As [`Ground::open_distance`], for the dry open ground: a base or a tower is not on water.
    pub fn dry_distance(&self, p: Vec2) -> f32 {
        let dry = self.dry.get_or_init(|| self.depths(|c| c == Cover::Open));
        self.index(p).map_or(self.half, |(i, j)| dry[i * self.n + j])
    }

    /// The distance of each cell to the nearest cell of the other kind (`open` or not), signed, by
    /// two sweeps of a chamfer distance.
    fn depths(&self, open: impl Fn(Cover) -> bool) -> Vec<f32> {
        let n = self.n;
        let open: Vec<bool> = self.cover.iter().map(|&c| open(c)).collect();
        let far = |want: bool| {
            let mut d: Vec<f32> = open.iter().map(|&o| if o == want { 0.0 } else { f32::MAX }).collect();
            let (a, b) = (self.cell, self.cell * std::f32::consts::SQRT_2);
            let forward = [(-1, -1, b), (-1, 0, a), (-1, 1, b), (0, -1, a)];
            let backward = [(1, 1, b), (1, 0, a), (1, -1, b), (0, 1, a)];
            let relax = |d: &mut Vec<f32>, i: usize, j: usize, mask: &[(i32, i32, f32)]| {
                for &(di, dj, w) in mask {
                    let (ni, nj) = (i as i32 + di, j as i32 + dj);
                    if ni >= 0 && nj >= 0 && (ni as usize) < n && (nj as usize) < n {
                        let v = d[ni as usize * n + nj as usize] + w;
                        if v < d[i * n + j] {
                            d[i * n + j] = v;
                        }
                    }
                }
            };
            for i in 0..n {
                for j in 0..n {
                    relax(&mut d, i, j, &forward);
                }
            }
            for i in (0..n).rev() {
                for j in (0..n).rev() {
                    relax(&mut d, i, j, &backward);
                }
            }
            d
        };
        // To the nearest closed cell from an open one, and to the nearest open cell from a closed one.
        let (to_closed, to_open) = (far(false), far(true));
        (0..n * n)
            .map(|k| if open[k] { -(to_closed[k] - self.cell * 0.5).max(0.0) } else { to_open[k] - self.cell * 0.5 })
            .collect()
    }

    /// Is the line from `a` to `b` open ground all the way?
    pub fn line_open(&self, a: Vec2, b: Vec2) -> bool {
        let n = ((a.distance(b) / (self.cell * 0.4)).ceil() as usize).max(1);
        (0..=n).all(|k| self.open(a.lerp(b, k as f32 / n as f32)))
    }

    /// The open ground nearest `p`: `p` itself if it is open.
    pub fn nearest_open(&self, p: Vec2) -> Vec2 {
        self.nearest(p, |g, q| g.open(q))
    }

    /// The point nearest `p` that is at least `depth` m into the open ground (on the grid).
    pub fn nearest_open_by(&self, p: Vec2, depth: f32) -> Vec2 {
        self.nearest(p, |g, q| g.open_distance(q) <= -depth)
    }

    fn nearest(&self, p: Vec2, ok: impl Fn(&Ground, Vec2) -> bool) -> Vec2 {
        if ok(self, p) {
            return p;
        }
        let rings = (2.0 * self.half / self.cell) as i32;
        let Some((ci, cj)) = self.index(p.clamp(Vec2::splat(-self.half + 1.0), Vec2::splat(self.half - 1.0))) else {
            return p;
        };
        for r in 1..rings {
            let mut best: Option<(f32, Vec2)> = None;
            for di in -r..=r {
                for dj in -r..=r {
                    if di.abs() != r && dj.abs() != r {
                        continue;
                    }
                    let (i, j) = (ci as i32 + di, cj as i32 + dj);
                    if i < 0 || j < 0 || i as usize >= self.n || j as usize >= self.n {
                        continue;
                    }
                    let q = self.centre(i as usize, j as usize);
                    if ok(self, q) && best.is_none_or(|(d, _)| q.distance(p) < d) {
                        best = Some((q.distance(p), q));
                    }
                }
            }
            if let Some((_, q)) = best {
                return q;
            }
        }
        p
    }

    /// The shortest way across the open ground from `from` to `to` that keeps [`WAY_CLEAR`] from
    /// the trees' crowns (but for its first and last few metres), as its corners (the ends
    /// included). Ends that are not on open ground start and end at the open ground nearest them.
    /// `None` if there is no such way, or if it winds far round (see [`DETOUR`]): a low drone
    /// flies over the trees instead.
    pub fn path(&self, from: Vec2, to: Vec2) -> Option<Vec<Vec2>> {
        let (a, b) = (self.nearest_open(from), self.nearest_open(to));
        let way = self.path_by(a, b, true)?;
        let length: f32 = way.windows(2).map(|w| w[0].distance(w[1])).sum();
        (length <= a.distance(b) * DETOUR + DETOUR_SLACK).then_some(way)
    }

    /// The shortest way from `a` to `b` across the open cells, by steps (and lines) that keep
    /// [`WAY_CLEAR`] from the trees if `clear`. `None` if there is none, or if no cell with such a
    /// step is near an end.
    fn path_by(&self, a: Vec2, b: Vec2, clear: bool) -> Option<Vec<Vec2>> {
        let n = self.n;
        let steps = self.steps.get_or_init(|| self.clear_steps());
        let open = |k: usize| self.cover[k].open();
        // A step from cell `u` by STEPS[d] to `v`.
        let step_ok = |u: usize, d: usize, v: usize| {
            if clear {
                steps[u] & (1 << d) != 0
            } else {
                let (di, dj) = STEPS[d];
                let (i, j) = (u / n, u % n);
                // A diagonal step needs both cells beside it open: no squeezing between two trees.
                open(v)
                    && (di == 0
                        || dj == 0
                        || (open(i * n + (j as i32 + dj) as usize) && open((i as i32 + di) as usize * n + j)))
            }
        };
        let usable =
            |p: Vec2| self.index(p).is_some_and(|(i, j)| if clear { steps[i * n + j] != 0 } else { open(i * n + j) });
        let (sa, sb) = (self.nearest(a, |_, q| usable(q)), self.nearest(b, |_, q| usable(q)));
        if !usable(sa) || !usable(sb) || sa.distance(a) > NEAR_THE_END || sb.distance(b) > NEAR_THE_END {
            return None;
        }
        let (s, t) = (self.index(sa)?, self.index(sb)?);
        let key = |(i, j): (usize, usize)| i * n + j;
        // A* on the cells, with the straight distance as the estimate.
        let mut cost = vec![f32::INFINITY; n * n];
        let mut prev = vec![usize::MAX; n * n];
        let mut queue = std::collections::BinaryHeap::new();
        cost[key(s)] = 0.0;
        let estimate = |k: usize| self.centre(k / n, k % n).distance(self.centre(t.0, t.1));
        queue.push(Node(estimate(key(s)), key(s)));
        while let Some(Node(_, u)) = queue.pop() {
            if u == key(t) {
                break;
            }
            let (i, j) = (u / n, u % n);
            for (d, (di, dj)) in STEPS.into_iter().enumerate() {
                let (ni, nj) = (i as i32 + di, j as i32 + dj);
                if ni < 0 || nj < 0 || ni as usize >= n || nj as usize >= n {
                    continue;
                }
                let v = ni as usize * n + nj as usize;
                if !step_ok(u, d, v) {
                    continue;
                }
                let c = cost[u] + self.cell * ((di * di + dj * dj) as f32).sqrt();
                if c < cost[v] {
                    cost[v] = c;
                    prev[v] = u;
                    queue.push(Node(c + estimate(v), v));
                }
            }
        }
        if !cost[key(t)].is_finite() {
            return None;
        }
        let mut cells = vec![key(t)];
        while *cells.last().unwrap() != key(s) {
            cells.push(prev[*cells.last().unwrap()]);
        }
        cells.reverse();
        let mut pts: Vec<Vec2> = cells.iter().map(|&k| self.centre(k / n, k % n)).collect();
        // The ends: from the open ground at `a` to the middle of the first cell, and back to `b`.
        pts.insert(0, a);
        pts.push(b);
        // Pull the string tight: keep a corner only where the line past it is not open (or not
        // clear of the trees).
        let line_ok = |p: Vec2, q: Vec2| if clear { self.line_clear(p, q) } else { self.line_open(p, q) };
        let mut way = vec![pts[0]];
        let mut at = 0;
        while at < pts.len() - 1 {
            let mut next = at + 1;
            for k in (at + 2..pts.len()).rev() {
                if line_ok(pts[at], pts[k]) {
                    next = k;
                    break;
                }
            }
            way.push(pts[next]);
            at = next;
        }
        way.dedup();
        Some(way)
    }

    /// How far `p` is from the nearest tree's crown (m): exact below [`CLEAR_REACH`].
    pub fn tree_gap(&self, p: Vec2) -> f32 {
        let (starts, ids) = self.tree_cells.get_or_init(|| self.trees_by_cell());
        let Some((ci, cj)) = self.index(p) else { return CLEAR_REACH };
        let r = (CLEAR_REACH / self.cell).ceil() as usize;
        let mut gap = CLEAR_REACH;
        for i in ci.saturating_sub(r)..=(ci + r).min(self.n - 1) {
            for j in cj.saturating_sub(r)..=(cj + r).min(self.n - 1) {
                let k = i * self.n + j;
                for &t in &ids[starts[k] as usize..starts[k + 1] as usize] {
                    let t = &self.trees[t as usize];
                    gap = gap.min(t.at.distance(p) - t.crown());
                }
            }
        }
        gap
    }

    /// Does the line from `a` to `b` keep [`WAY_CLEAR`] from the trees, on open ground?
    pub fn line_clear(&self, a: Vec2, b: Vec2) -> bool {
        let m = ((a.distance(b) / CLEAR_STEP).ceil() as usize).max(1);
        (0..=m).all(|k| {
            let q = a.lerp(b, k as f32 / m as f32);
            self.open(q) && self.tree_gap(q) >= WAY_CLEAR + CLEAR_STEP * 0.5
        })
    }

    /// The trees by the cell they stand in: where each cell's start in the list, and the list.
    fn trees_by_cell(&self) -> (Vec<u32>, Vec<u32>) {
        let n = self.n;
        let mut count = vec![0u32; n * n + 1];
        let cells: Vec<Option<usize>> = self.trees.iter().map(|t| self.index(t.at).map(|(i, j)| i * n + j)).collect();
        for k in cells.iter().flatten() {
            count[k + 1] += 1;
        }
        for k in 0..n * n {
            count[k + 1] += count[k];
        }
        let mut fill = count.clone();
        let mut ids = vec![0u32; *count.last().unwrap() as usize];
        for (t, k) in cells.iter().enumerate() {
            if let Some(k) = k {
                ids[fill[*k] as usize] = t as u32;
                fill[*k] += 1;
            }
        }
        (count, ids)
    }

    /// For each cell, which of its eight steps to the cells round it keep [`WAY_CLEAR`] from the
    /// trees on open ground (a bit per step of [`STEPS`]).
    fn clear_steps(&self) -> Vec<u8> {
        let n = self.n;
        let mut steps = vec![0u8; n * n];
        for i in 0..n {
            for j in 0..n {
                if !self.cover[i * n + j].open() || self.tree_gap(self.centre(i, j)) < WAY_CLEAR {
                    continue;
                }
                for (d, (di, dj)) in STEPS.into_iter().enumerate() {
                    let (ni, nj) = (i as i32 + di, j as i32 + dj);
                    if ni < 0 || nj < 0 || ni as usize >= n || nj as usize >= n {
                        continue;
                    }
                    // A diagonal step needs both cells beside it open: no squeezing between two
                    // woods.
                    let beside = |a: i32, b: i32| self.cover[a as usize * n + b as usize].open();
                    if (di == 0 || dj == 0 || (beside(i as i32, nj) && beside(ni, j as i32)))
                        && self.line_clear(self.centre(i, j), self.centre(ni as usize, nj as usize))
                    {
                        steps[i * n + j] |= 1 << d;
                    }
                }
            }
        }
        steps
    }

    /// The game drawn from `seed`: where its bases and its towers are.
    pub fn draw(&self, seed: u64) -> Arc<Draw> {
        if let Some(d) = self.draws.0.lock().unwrap().get(&seed) {
            return d.clone();
        }
        let d = Arc::new(self.draw_afresh(seed));
        self.draws.0.lock().unwrap().insert(seed, d.clone());
        d
    }

    /// Draws the game of `seed` (plans/towers-alpine.md, rules 2 and 3):
    /// - two bases on level dry open ground, at least [`BASES_APART`] apart, whose
    ///   [`halves`](Ground::halves) of the ground for towers are even to within
    ///   [`TWIN_TOLERANCE`];
    /// - the spire, as far from both bases to within [`SPIRE_TOLERANCE`];
    /// - pairs of twins: Blue's base is as far from one as Red's base is from the other.
    ///
    /// Every tower is on dry open ground where a drone circles it low, [`FROM_BASE`] or more from
    /// each base and [`APART`] or more from the others. A draw that cannot place them all starts
    /// again with the next numbers of the same seed.
    pub fn draw_afresh(&self, seed: u64) -> Draw {
        let (base_spots, tower_spots) = self.spots.get_or_init(|| self.spots());
        assert!(!base_spots.is_empty() && !tower_spots.is_empty(), "{} has no room for a game", self.name);
        let mut random = Random(seed);
        for _ in 0..10_000 {
            let blue = random.pick(base_spots);
            let reds: Vec<Vec2> = base_spots.iter().copied().filter(|p| p.distance(blue) >= BASES_APART).collect();
            if reds.is_empty() {
                continue;
            }
            // One pair at a time, so that every fair pair is as likely as another.
            let red = random.pick(&reds);
            let (b, r) = self.halves(blue, red);
            if !even(b as f32, r as f32) {
                continue;
            }
            let free = |p: Vec2, placed: &[Vec2]| {
                p.distance(blue) >= FROM_BASE
                    && p.distance(red) >= FROM_BASE
                    && placed.iter().all(|q| p.distance(*q) >= APART)
            };
            let middle: Vec<Vec2> = tower_spots
                .iter()
                .copied()
                .filter(|&p| {
                    let (b, r) = (p.distance(blue), p.distance(red));
                    free(p, &[]) && (b - r).abs() <= SPIRE_TOLERANCE * b.max(r)
                })
                .collect();
            if middle.is_empty() {
                continue;
            }
            let mut placed = vec![(Kind::Spire, random.pick(&middle))];
            for kind in TWINS {
                let at: Vec<Vec2> = placed.iter().map(|t| t.1).collect();
                let pair = (0..50).find_map(|_| {
                    let a = random.pick(tower_spots);
                    if !free(a, &at) {
                        return None;
                    }
                    let (ab, ar) = (a.distance(blue), a.distance(red));
                    let twins: Vec<Vec2> = tower_spots
                        .iter()
                        .copied()
                        .filter(|&q| {
                            free(q, &at)
                                && q.distance(a) >= APART
                                && even(q.distance(blue), ar)
                                && even(q.distance(red), ab)
                        })
                        .collect();
                    (!twins.is_empty()).then(|| (a, random.pick(&twins)))
                });
                let Some((a, b)) = pair else { break };
                placed.push((kind, a));
                placed.push((kind, b));
            }
            if placed.len() < 1 + 2 * TWINS.len() {
                continue;
            }
            let mut counts: HashMap<&str, usize> = HashMap::new();
            let towers = placed
                .into_iter()
                .map(|(kind, at)| {
                    let word = match kind {
                        Kind::Spire => return DrawnTower { name: "spire".into(), kind, at },
                        Kind::Depot => "depot",
                        _ => "outpost",
                    };
                    let k = counts.entry(word).or_default();
                    *k += 1;
                    DrawnTower { name: format!("{word} {k}"), kind, at }
                })
                .collect();
            // Blue's base is drawn first, so it is more often where the fields are: a coin says
            // which base is Blue's, and neither colour has a side of the valley.
            let bases = if random.next().is_multiple_of(2) { [blue, red] } else { [red, blue] };
            return Draw { bases, towers };
        }
        panic!("no fair game in {} from seed {seed}", self.name)
    }

    /// The open ground where a tower can stand: the middles of the cells of the field with
    /// [`TOWER_OPEN`] of dry open ground round them.
    pub fn room_for_towers(&self) -> &[Vec2] {
        &self.spots.get_or_init(|| self.spots()).1
    }

    /// The ground for towers on each side of the line halfway between bases `a` and `b`: how many
    /// of [`Ground::room_for_towers`] are nearer `a`, and nearer `b`, leaving out those within
    /// [`FROM_BASE`] of the nearer base, where no tower stands. A team searches its half first.
    pub fn halves(&self, a: Vec2, b: Vec2) -> (usize, usize) {
        let (mut na, mut nb) = (0, 0);
        for p in self.room_for_towers() {
            let (da, db) = (p.distance_squared(a), p.distance_squared(b));
            if da < db && da >= FROM_BASE * FROM_BASE {
                na += 1;
            } else if db < da && db >= FROM_BASE * FROM_BASE {
                nb += 1;
            }
        }
        (na, nb)
    }

    /// Where the draw may put a base (level dry open ground, [`BASE_OPEN`] round it), and a tower
    /// ([`TOWER_OPEN`] round it): the middles of the cells in the field that have the room.
    pub(crate) fn spots(&self) -> (Vec<Vec2>, Vec<Vec2>) {
        let (mut bases, mut towers) = (vec![], vec![]);
        for i in 0..self.n {
            for j in 0..self.n {
                let p = self.centre(i, j);
                if p.length() > DRAW_RADIUS {
                    continue;
                }
                let depth = self.dry_distance(p);
                let level = (0..8).all(|k| {
                    let a = k as f32 * std::f32::consts::FRAC_PI_4;
                    (self.height(p + Vec2::from_angle(a) * BASE_OPEN) - self.height(p)).abs() <= BASE_LEVEL
                });
                if depth <= -BASE_OPEN && level {
                    bases.push(p);
                }
                if depth <= -TOWER_OPEN {
                    towers.push(p);
                }
            }
        }
        (bases, towers)
    }

    /// The place with this name, on the field.
    pub fn place(&self, name: &str) -> Option<Vec2> {
        self.places.iter().find(|(n, _)| n == name).map(|&(_, p)| p)
    }
}

/// A cell to search from, by its estimated cost (the least first).
#[derive(PartialEq)]
struct Node(f32, usize);

impl Eq for Node {}

impl Ord for Node {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        other.0.total_cmp(&self.0).then(self.1.cmp(&other.1))
    }
}

impl PartialOrd for Node {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

static ALPINE: OnceLock<Arc<Ground>> = OnceLock::new();

/// Gives the game the Alpine Valley's ground. Call once, before a game is made there: a process
/// that plays in the Alpine Valley bakes it ([`bake_alpine`]) or reads it from a file.
pub fn install_alpine(ground: Ground) -> Arc<Ground> {
    ALPINE.get_or_init(|| Arc::new(ground)).clone()
}

/// The Alpine Valley's ground. With the feature `place` it is baked the first time it is asked
/// for; without it, it must have been installed.
pub fn alpine() -> Arc<Ground> {
    if let Some(g) = ALPINE.get() {
        return g.clone();
    }
    #[cfg(feature = "place")]
    {
        install_alpine(bake_alpine())
    }
    #[cfg(not(feature = "place"))]
    panic!("the Alpine Valley's ground is not installed: bake it with the feature `place`")
}

/// A low drone's way keeps this far from the crowns of the trees (m), where the open ground is
/// wide enough.
pub const WAY_CLEAR: f32 = 5.0;
/// A low way at most this many times as long as the straight line, and this many m more: a longer
/// one is no way, and the drone flies over the trees.
pub const DETOUR: f32 = 2.0;
pub const DETOUR_SLACK: f32 = 400.0;
/// How far the gap to the trees is worked out (m): beyond it a point is clear.
const CLEAR_REACH: f32 = 10.0;
/// A line is checked for its gap to the trees this often (m).
const CLEAR_STEP: f32 = 1.0;
/// A way that keeps clear of the trees starts and ends within this of its ends (m); if it cannot,
/// the way keeps less clear.
const NEAR_THE_END: f32 = 30.0;

/// The grid's cells are this big (m), and it reaches this far from the centre of the field.
pub const ALPINE_CELL: f32 = 10.0;
pub const ALPINE_HALF: f32 = 1400.0;

/// Reads the Alpine Valley from the world that the 3D view draws: its heights, its trees, its
/// buildings and its water, and the places a person knows by name.
#[cfg(feature = "place")]
pub fn bake_alpine() -> Ground {
    use visualization_world::terrain;
    let (cell, half) = (ALPINE_CELL, ALPINE_HALF);
    let n = (2.0 * half / cell) as usize;
    // A field point (north, east) is the world point (x east, z south) = (east, -north).
    let world = |p: Vec2| (p.y, -p.x);
    let field = |x: f32, z: f32| Vec2::new(-z, x);
    let centre = |i: usize, j: usize| Vec2::new((i as f32 + 0.5) * cell - half, (j as f32 + 0.5) * cell - half);
    let mut heights = vec![0.0; n * n];
    let mut cover = vec![Cover::Open; n * n];
    for i in 0..n {
        for j in 0..n {
            let (x, z) = world(centre(i, j));
            heights[i * n + j] = terrain::ground_height(x, z);
            if terrain::is_water(x, z) {
                cover[i * n + j] = Cover::Water;
            }
        }
    }
    let cell_of = |p: Vec2| {
        let (i, j) = (((p.x + half) / cell).floor(), ((p.y + half) / cell).floor());
        (i >= 0.0 && j >= 0.0 && (i as usize) < n && (j as usize) < n).then_some(i as usize * n + j as usize)
    };
    // A cell with a tree in it is wooded.
    let mut trees = vec![];
    for t in terrain::trees() {
        let at = field(t.pos.x, t.pos.z);
        if let Some(k) = cell_of(at) {
            if cover[k] != Cover::Water {
                cover[k] = Cover::Wooded;
            }
            trees.push(TreeSpot { at, height: t.height, conifer: t.conifer });
        }
    }
    // A cell that a building stands on is built on: every cell its footprint touches.
    for b in terrain::buildings() {
        let (c, s) = (field(b.center.x, b.center.z), Vec2::new(b.size.z, b.size.x) * 0.5);
        let r = s.length();
        let steps = (2.0 * r / (cell * 0.5)).ceil() as i32;
        let (cos, sin) = (b.yaw.cos(), b.yaw.sin());
        for a in 0..=steps {
            for bb in 0..=steps {
                let local = Vec2::new(-r + a as f32 * cell * 0.5, -r + bb as f32 * cell * 0.5);
                if local.x.abs() > s.x || local.y.abs() > s.y {
                    continue;
                }
                let turned = Vec2::new(local.x * cos - local.y * sin, local.x * sin + local.y * cos);
                if let Some(k) = cell_of(c + turned) {
                    cover[k] = Cover::Built;
                }
            }
        }
    }
    // The places a person knows by name.
    let nearest = |want: &dyn Fn(f32, f32) -> bool| {
        let mut best: Option<Vec2> = None;
        for i in 0..n {
            for j in 0..n {
                let p = centre(i, j);
                let (x, z) = world(p);
                if want(x, z) && best.is_none_or(|b| p.length() < b.length()) {
                    best = Some(p);
                }
            }
        }
        best
    };
    let mut places = vec![
        ("the airfield".to_string(), field(terrain::RUNWAY_CENTER.x, terrain::RUNWAY_CENTER.y)),
        ("the lake".to_string(), field(terrain::LAKE_CENTER.x, terrain::LAKE_CENTER.y)),
        ("the town".to_string(), field(visualization_world::village::CENTRE.x, visualization_world::village::CENTRE.y)),
    ];
    if let Some(p) = nearest(&|x, z| visualization_world::railway::across(x, z).is_some_and(|(a, _)| a.abs() < 2.0)) {
        places.push(("the railway".to_string(), p));
    }
    if let Some(p) = nearest(&|x, z| visualization_world::runs::on(x, z).is_some()) {
        places.push(("a ski run".to_string(), p));
    }
    let mut g = Ground::new("the Alpine Valley", cell, n, heights, cover, trees, places);
    // The woods north-east of the airfield: the deepest in them, within 600 m of it.
    let airfield = g.places[0].1;
    let mut woods: Option<(f32, Vec2)> = None;
    for i in 0..n {
        for j in 0..n {
            let p = centre(i, j);
            let off = p - airfield;
            if off.x > 0.0 && off.y > 0.0 && off.length() < 600.0 {
                let d = g.open_distance(p);
                if woods.is_none_or(|(best, _)| d > best) {
                    woods = Some((d, p));
                }
            }
        }
    }
    if let Some((_, p)) = woods {
        g.places.push(("the woods north-east of the airfield".to_string(), p));
    }
    g
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A ground of 40 by 40 cells of 10 m: open, with a wood across the middle from the west
    /// edge to 100 m short of the east edge, and a pond in the north-east.
    fn ground() -> Ground {
        let n = 40;
        let mut cover = vec![Cover::Open; n * n];
        for i in 18..22 {
            for j in 0..30 {
                cover[i * n + j] = Cover::Wooded;
            }
        }
        for i in 30..34 {
            for j in 30..34 {
                cover[i * n + j] = Cover::Water;
            }
        }
        Ground::new(
            "test",
            10.0,
            n,
            vec![0.0; n * n],
            cover,
            vec![],
            vec![("the pond".into(), Vec2::new(120.0, 120.0))],
        )
    }

    #[test]
    fn the_cover_is_read_from_the_grid_with_the_field_centre_in_the_middle() {
        let g = ground();
        assert_eq!(g.half, 200.0);
        assert_eq!(g.cover(Vec2::new(0.0, 0.0)), Cover::Wooded, "the wood runs across the middle");
        assert_eq!(g.cover(Vec2::new(-100.0, 0.0)), Cover::Open);
        assert_eq!(g.cover(Vec2::new(120.0, 120.0)), Cover::Water);
        assert!(g.open(Vec2::new(120.0, 120.0)), "a low drone flies over water");
        assert_eq!(g.cover(Vec2::new(0.0, 150.0)), Cover::Open, "the gap at the east end");
        assert_eq!(g.cover(Vec2::new(500.0, 0.0)), Cover::Wooded, "off the grid");
        assert_eq!(g.place("the pond"), Some(Vec2::new(120.0, 120.0)));
    }

    #[test]
    fn the_open_distance_is_below_0_on_open_ground_and_above_0_in_the_wood() {
        let g = ground();
        assert!(g.open_distance(Vec2::new(5.0, -50.0)) > 0.0, "in the wood");
        assert!(g.open_distance(Vec2::new(-95.0, -50.0)) < -60.0, "far from the wood");
        let edge = g.open_distance(Vec2::new(-25.0, -50.0));
        assert!((-15.0..=0.0).contains(&edge), "{edge}");
    }

    #[test]
    fn a_line_across_the_wood_is_not_open_and_one_beside_it_is() {
        let g = ground();
        assert!(!g.line_open(Vec2::new(-100.0, -50.0), Vec2::new(100.0, -50.0)));
        assert!(g.line_open(Vec2::new(-100.0, -50.0), Vec2::new(-100.0, 150.0)));
        assert!(g.line_open(Vec2::new(-100.0, 150.0), Vec2::new(100.0, 150.0)), "through the gap");
    }

    #[test]
    fn the_way_across_open_ground_goes_round_the_wood_through_the_gap() {
        let g = ground();
        let (from, to) = (Vec2::new(-100.0, -100.0), Vec2::new(100.0, -100.0));
        let way = g.path(from, to).expect("a way through the gap");
        assert_eq!((way[0], *way.last().unwrap()), (from, to));
        assert!(way.len() >= 3, "it turns: {way:?}");
        assert!(way.windows(2).all(|w| g.line_open(w[0], w[1])), "every leg is open: {way:?}");
        assert!(way.iter().any(|p| p.y > 100.0), "through the gap at the east end: {way:?}");
        // A straight way where it is open: just the two ends.
        assert_eq!(g.path(Vec2::new(-100.0, -100.0), Vec2::new(-100.0, 100.0)).unwrap().len(), 2);
    }

    #[test]
    fn the_nearest_open_ground_to_a_point_in_the_wood_is_at_its_edge() {
        let g = ground();
        let p = g.nearest_open(Vec2::new(-5.0, -50.0));
        assert!(g.open(p) && p.distance(Vec2::new(-5.0, -50.0)) <= 25.0, "{p}");
        let deep = g.nearest_open_by(Vec2::new(-5.0, -50.0), 40.0);
        assert!(g.open_distance(deep) <= -40.0, "{deep}");
    }
}

/// The draw on the Alpine Valley itself, over many seeds.
#[cfg(all(test, feature = "place"))]
mod draws {
    use super::*;
    use crate::Kind;

    fn near(a: f32, b: f32) -> bool {
        (a - b).abs() <= TWIN_TOLERANCE * a.max(b)
    }

    #[test]
    fn every_draw_is_fair_on_open_ground_and_the_same_for_the_same_seed() {
        let g = alpine();
        for seed in 0..300 {
            let d = g.draw(seed);
            let [b, r] = d.bases;
            assert!(b.distance(r) >= BASES_APART, "{seed}: the bases are {} m apart", b.distance(r));
            let (hb, hr) = g.halves(b, r);
            assert!(near(hb as f32, hr as f32), "{seed}: the halves of the ground for towers are {hb} and {hr}");
            for base in d.bases {
                assert!(base.length() <= DRAW_RADIUS, "{seed}: a base at {base} is in the field");
                assert!(g.dry_distance(base) <= -BASE_OPEN, "{seed}: the base at {base} has room");
            }
            assert_eq!(d.towers.len(), 7, "{seed}");
            for (k, t) in d.towers.iter().enumerate() {
                assert!(t.at.length() <= DRAW_RADIUS, "{seed}: {} is in the field", t.name);
                assert!(g.dry_distance(t.at) <= -TOWER_OPEN, "{seed}: {} has room to circle", t.name);
                assert!(
                    d.bases.iter().all(|&x| t.at.distance(x) >= FROM_BASE),
                    "{seed}: {} is far from the bases",
                    t.name
                );
                assert!(d.towers[..k].iter().all(|o| o.at.distance(t.at) >= APART), "{seed}: {} is apart", t.name);
                let (tb, tr) = (t.at.distance(b), t.at.distance(r));
                if t.kind == Kind::Spire {
                    assert!(
                        (tb - tr).abs() <= SPIRE_TOLERANCE * tb.max(tr),
                        "{seed}: the spire is {tb} and {tr} m from the bases"
                    );
                } else {
                    let twin = d.towers.iter().find(|o| {
                        o.name != t.name && o.kind == t.kind && near(tb, o.at.distance(r)) && near(tr, o.at.distance(b))
                    });
                    assert!(twin.is_some(), "{seed}: {} has a twin", t.name);
                }
            }
            assert_eq!(*d, g.draw_afresh(seed), "{seed}: the same seed draws the same game");
        }
    }

    #[test]
    fn the_draws_put_the_bases_all_over_the_valley() {
        let g = alpine();
        let blues: Vec<Vec2> = (0..60).map(|s| g.draw(s).bases[0]).collect();
        let moved = blues.windows(2).filter(|w| w[0].distance(w[1]) > 50.0).count();
        // A big field gets a base in two games in a row about one time in four: few pairs of
        // fields split the ground for towers fairly, and the big field in the west is in a third
        // of them. The towers move every game.
        assert!(moved >= 40, "a new seed, new bases: {moved} of 59");
        // Both halves of the valley, north and south, and east and west, get bases.
        for (axis, sign) in [(0, 1.0), (0, -1.0), (1, 1.0), (1, -1.0)] {
            assert!(blues.iter().any(|b| b[axis] * sign > 300.0), "a base out to {axis} {sign}");
        }
    }

    #[test]
    fn the_halves_of_the_ground_for_towers_leave_out_the_ground_near_the_bases() {
        let g = alpine();
        let (b, r) = (Vec2::new(-700.0, 0.0), Vec2::new(700.0, 0.0));
        let (hb, hr) = g.halves(b, r);
        let room = g.room_for_towers();
        let west = room.iter().filter(|p| p.x < 0.0 && p.distance(b) >= FROM_BASE).count();
        let east = room.iter().filter(|p| p.x > 0.0 && p.distance(r) >= FROM_BASE).count();
        assert_eq!((hb, hr), (west, east));
    }

    #[test]
    fn neither_colour_has_a_side_of_the_valley() {
        let g = alpine();
        let blues: Vec<Vec2> = (0..200).map(|s| g.draw(s).bases[0]).collect();
        for axis in [0, 1] {
            let out = blues.iter().filter(|b| b[axis] > 0.0).count();
            assert!((70..=130).contains(&out), "Blue's base on one side of axis {axis}: {out} of 200");
        }
    }

    #[test]
    fn a_draw_is_quick() {
        let g = alpine();
        let _ = g.draw_afresh(0);
        let t = std::time::Instant::now();
        for seed in 1000..1020 {
            let _ = g.draw_afresh(seed);
        }
        let each = t.elapsed().as_secs_f32() / 20.0;
        assert!(each < 0.05, "a draw takes {each} s");
    }
}

/// Writes the maps of the first `TOWERS_DRAWS_N` draws (12) as JSON lines to the file named by
/// `TOWERS_DRAWS`, for a picture of them or to compare with games:
/// `cargo test --release --lib write_draws -- --ignored`.
#[cfg(all(test, feature = "place"))]
#[test]
#[ignore]
fn write_draws() {
    let path = std::env::var("TOWERS_DRAWS").expect("TOWERS_DRAWS names the file");
    // TOWERS_DRAWS_N draws, from seed 0 (12 by default).
    let n = std::env::var("TOWERS_DRAWS_N").ok().and_then(|n| n.parse().ok()).unwrap_or(12);
    let mut out = String::new();
    for seed in 0..n {
        let m = crate::map::Map::new(&crate::Rules { draw: seed, ..crate::Rules::alpine() });
        let towers: Vec<_> = m.layout.towers.iter().map(|t| (t.name.clone(), format!("{:?}", t.kind), t.at)).collect();
        out += &serde_json::json!({ "seed": seed, "bases": m.bases, "towers": towers }).to_string();
        out.push('\n');
    }
    std::fs::write(path, out).unwrap();
}

#[cfg(all(test, feature = "place"))]
mod low_ways {
    use super::*;

    /// How far `p` is from the crown of the nearest tree (m), by the trees within 40 m.
    struct Trees(HashMap<(i32, i32), Vec<TreeSpot>>);
    impl Trees {
        fn of(g: &Ground) -> Trees {
            let mut m: HashMap<(i32, i32), Vec<TreeSpot>> = HashMap::new();
            for t in &g.trees {
                m.entry(((t.at.x / 40.0).floor() as i32, (t.at.y / 40.0).floor() as i32)).or_default().push(*t);
            }
            Trees(m)
        }
        fn gap(&self, p: Vec2) -> f32 {
            let (ci, cj) = ((p.x / 40.0).floor() as i32, (p.y / 40.0).floor() as i32);
            let mut best = 40.0f32;
            for di in -1..=1 {
                for dj in -1..=1 {
                    for t in self.0.get(&(ci + di, cj + dj)).into_iter().flatten() {
                        best = best.min(t.at.distance(p) - t.crown());
                    }
                }
            }
            best
        }
    }

    /// The least gap between the way and a tree's crown, and where.
    fn least_gap(trees: &Trees, way: &[Vec2]) -> (f32, Vec2) {
        let mut worst = (f32::MAX, Vec2::ZERO);
        for w in way.windows(2) {
            let n = (w[0].distance(w[1]) / 2.0).ceil().max(1.0) as usize;
            for k in 0..=n {
                let q = w[0].lerp(w[1], k as f32 / n as f32);
                let gap = trees.gap(q);
                if gap < worst.0 {
                    worst = (gap, q);
                }
            }
        }
        worst
    }

    #[test]
    fn a_low_way_keeps_clear_of_the_trees_and_does_not_wind_far_round() {
        let g = alpine();
        let trees = Trees::of(&g);
        // The way that took a light quad of Red's into a tree at the edge of the woods.
        let way = g.path(Vec2::new(-815.0, 395.0), Vec2::new(-325.0, 185.0)).unwrap();
        let (gap, at) = least_gap(&trees, &way);
        assert!(gap >= WAY_CLEAR, "the way passes {gap:.1} m from a tree at {at}: {way:?}");
        // From a meadow west of the airfield the open ground winds 2.8 km round to a point 620 m
        // off, and no way keeps clear: there is no low way, and the drone flies over the trees.
        assert_eq!(g.path(Vec2::new(45.0, -505.0), Vec2::new(-305.0, 5.0)), None);
        // And the ways from each base to each tower of a few draws.
        let (mut ways, mut none) = (0, 0);
        for seed in 0..4 {
            let d = g.draw(seed);
            for base in d.bases {
                for t in &d.towers {
                    let Some(way) = g.path(base, t.at) else {
                        none += 1;
                        continue;
                    };
                    ways += 1;
                    let (gap, at) = least_gap(&trees, &way);
                    assert!(gap >= WAY_CLEAR, "{seed}: {base} to {}: {gap:.1} m from a tree at {at}", t.name);
                    let length: f32 = way.windows(2).map(|w| w[0].distance(w[1])).sum();
                    let straight = base.distance(t.at);
                    assert!(length <= straight * DETOUR + DETOUR_SLACK, "{seed}: {base} to {}: {length} m", t.name);
                }
            }
        }
        assert!(ways >= 20, "{ways} low ways and {none} none");
    }
}
