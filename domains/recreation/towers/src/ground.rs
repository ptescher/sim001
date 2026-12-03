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

use crate::map::TreeSpot;
use glam::Vec2;
use serde::{Deserialize, Serialize};
use std::sync::{Arc, OnceLock};

/// Where a game is played.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Place {
    /// The valley made for the game (`map`).
    #[default]
    Valley,
    /// The Alpine Valley of the simulator, read from its world.
    Alpine,
}

/// A base needs this much open ground round it (m): a drone takes off straight up and climbs over
/// the trees before it flies on the wing.
pub const BASE_OPEN: f32 = 40.0;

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
    /// Where the bases are (Blue's, Red's). Worked out the first time they are asked for.
    #[serde(skip)]
    bases: OnceLock<[Vec2; 2]>,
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
            bases: OnceLock::new(),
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
        let depth = self.depth.get_or_init(|| self.depths());
        self.index(p).map_or(self.half, |(i, j)| depth[i * self.n + j])
    }

    /// The distance of each cell to the nearest cell of the other kind (open or not), signed, by
    /// two sweeps of a chamfer distance.
    fn depths(&self) -> Vec<f32> {
        let n = self.n;
        let open: Vec<bool> = self.cover.iter().map(|c| c.open()).collect();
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

    /// The shortest way across the open ground from `from` to `to`, as its corners (the ends
    /// included). `None` if no open ground joins them. Ends that are not on open ground start and
    /// end at the open ground nearest them.
    pub fn path(&self, from: Vec2, to: Vec2) -> Option<Vec<Vec2>> {
        let (a, b) = (self.nearest_open(from), self.nearest_open(to));
        let (s, t) = (self.index(a)?, self.index(b)?);
        let n = self.n;
        let key = |(i, j): (usize, usize)| i * n + j;
        // A* on the cells, with the straight distance as the estimate.
        let mut cost = vec![f32::INFINITY; n * n];
        let mut prev = vec![usize::MAX; n * n];
        let mut open = std::collections::BinaryHeap::new();
        cost[key(s)] = 0.0;
        let estimate = |k: usize| self.centre(k / n, k % n).distance(self.centre(t.0, t.1));
        open.push(Node(estimate(key(s)), key(s)));
        while let Some(Node(_, u)) = open.pop() {
            if u == key(t) {
                break;
            }
            let (i, j) = (u / n, u % n);
            for (di, dj) in STEPS {
                let (ni, nj) = (i as i32 + di, j as i32 + dj);
                if ni < 0 || nj < 0 || ni as usize >= n || nj as usize >= n {
                    continue;
                }
                let v = ni as usize * n + nj as usize;
                // A diagonal step needs both cells beside it open: no squeezing between two trees.
                if !self.cover[v].open()
                    || (di != 0
                        && dj != 0
                        && !(self.cover[i * n + nj as usize].open() && self.cover[ni as usize * n + j].open()))
                {
                    continue;
                }
                let c = cost[u] + self.cell * ((di * di + dj * dj) as f32).sqrt();
                if c < cost[v] {
                    cost[v] = c;
                    prev[v] = u;
                    open.push(Node(c + estimate(v), v));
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
        pts[0] = a;
        *pts.last_mut().unwrap() = b;
        // Pull the string tight: keep a corner only where the line past it is not open.
        let mut way = vec![pts[0]];
        let mut at = 0;
        while at < pts.len() - 1 {
            let mut next = at + 1;
            for k in (at + 2..pts.len()).rev() {
                if self.line_open(pts[at], pts[k]) {
                    next = k;
                    break;
                }
            }
            way.push(pts[next]);
            at = next;
        }
        Some(way)
    }

    /// Where the bases are, Blue's then Red's. Until the draw places them (plans/towers-alpine.md,
    /// step 2): Blue's on the open ground nearest the airfield (or the centre of the field), and
    /// Red's on the open ground farthest from it within 1100 m of the centre.
    pub fn bases(&self) -> [Vec2; 2] {
        *self.bases.get_or_init(|| {
            let blue = self.nearest_open_by(self.place("the airfield").unwrap_or(Vec2::ZERO), BASE_OPEN);
            let mut red = blue;
            for i in 0..self.n {
                for j in 0..self.n {
                    let p = self.centre(i, j);
                    if p.length() <= 1100.0
                        && p.distance(blue) > red.distance(blue)
                        && self.open_distance(p) <= -BASE_OPEN
                    {
                        red = p;
                    }
                }
            }
            [blue, red]
        })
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
