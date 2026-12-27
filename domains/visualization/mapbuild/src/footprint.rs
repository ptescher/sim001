//! A building's outline as a few boxes that follow it: an L is two, a ring round a courtyard four.
//! One box round it all would fill the courtyard, and make a tower with wings a giant block.

use visualization_mappack::PackBox;

/// North and east (m).
pub type Point = (f32, f32);

/// An outline that fills this much of its bounding rectangle is that rectangle.
const RECTANGLE: f32 = 0.88;
/// What is left of the outline is let go when it is less than this much of it.
const REST: f32 = 0.03;
/// The least side of a building's box (m), and the most boxes for an outline.
const LEAST_SIDE: f32 = 1.6;
const MOST: usize = 24;

/// Closed lines, by the even-odd rule: an outline, and the courtyards in it.
#[derive(Clone, Debug, Default)]
pub struct Shape {
    pub rings: Vec<Vec<Point>>,
}

impl Shape {
    pub fn contains(&self, p: Point) -> bool {
        self.rings.iter().filter(|r| in_ring(r, p)).count() % 2 == 1
    }

    /// Without the courtyards.
    pub fn area(&self) -> f32 {
        let inside = |i: usize| {
            let p = self.rings[i][0];
            self.rings.iter().enumerate().filter(|(k, r)| *k != i && in_ring(r, p)).count() % 2 == 1
        };
        (0..self.rings.len()).map(|i| ring_area(&self.rings[i]) * if inside(i) { -1.0 } else { 1.0 }).sum()
    }

    pub fn centre(&self) -> Point {
        let r = &self.rings[0];
        let k = r.len() as f32;
        r.iter().fold((0.0, 0.0), |c, p| (c.0 + p.0 / k, c.1 + p.1 / k))
    }

    fn turned(&self, heading: f32) -> Shape {
        Shape { rings: self.rings.iter().map(|r| r.iter().map(|&p| turn(p, heading)).collect()).collect() }
    }
}

fn in_ring(ring: &[Point], p: Point) -> bool {
    let mut inside = false;
    for (i, &a) in ring.iter().enumerate() {
        let b = ring[(i + 1) % ring.len()];
        if (a.1 > p.1) != (b.1 > p.1) && p.0 < (b.0 - a.0) * (p.1 - a.1) / (b.1 - a.1) + a.0 {
            inside = !inside;
        }
    }
    inside
}

fn ring_area(r: &[Point]) -> f32 {
    let k = r.len();
    // From the first point: the coordinates are kilometres, the sides metres.
    let q = |i: usize| (r[i % k].0 - r[0].0, r[i % k].1 - r[0].1);
    (0..k).map(|i| q(i).0 * q(i + 1).1 - q(i + 1).0 * q(i).1).sum::<f32>().abs() / 2.0
}

/// (north, east) as (along, across) a heading (radians).
pub fn turn(p: Point, h: f32) -> Point {
    let (s, c) = h.sin_cos();
    (p.0 * c + p.1 * s, -p.0 * s + p.1 * c)
}

/// A rectangle in the frame of a heading.
#[derive(Clone, Copy, Debug)]
struct Rect {
    heading: f32,
    lo: Point,
    hi: Point,
}

impl Rect {
    fn contains(&self, p: Point) -> bool {
        let q = turn(p, self.heading);
        q.0 > self.lo.0 && q.0 < self.hi.0 && q.1 > self.lo.1 && q.1 < self.hi.1
    }

    fn boxed(&self, height: f32) -> PackBox {
        let (a, b) = (self.hi.0 - self.lo.0, self.hi.1 - self.lo.1);
        let mid = ((self.lo.0 + self.hi.0) / 2.0, (self.lo.1 + self.hi.1) / 2.0);
        let (north, east) = turn(mid, -self.heading);
        // The length is the longer side.
        let quarter = if a >= b { 0.0 } else { 90.0 };
        let heading = (self.heading.to_degrees() + quarter).rem_euclid(180.0);
        PackBox { north, east, length: a.max(b), width: a.min(b), height, heading }
    }
}

/// The headings of the outline's sides (radians, in a quarter turn), the one with the most length of
/// side first, each with its share of the whole. A heading with little of it is left out.
fn headings(shape: &Shape) -> Vec<(f32, f32)> {
    let quarter = std::f32::consts::FRAC_PI_2;
    let apart = |a: f32, b: f32| (a - b + quarter / 2.0).rem_euclid(quarter) - quarter / 2.0;
    let mut sides: Vec<(f32, f32)> = vec![];
    for r in &shape.rings {
        for (i, a) in r.iter().enumerate() {
            let b = r[(i + 1) % r.len()];
            let (n, e) = (b.0 - a.0, b.1 - a.1);
            if n.hypot(e) > 0.05 {
                sides.push((e.atan2(n).rem_euclid(quarter), n.hypot(e)));
            }
        }
    }
    sides.sort_by(|a, b| b.1.total_cmp(&a.1));
    let whole: f32 = sides.iter().map(|s| s.1).sum();
    let mut out: Vec<(f32, f32)> = vec![];
    for (h, len) in sides {
        match out.iter_mut().find(|o| apart(h, o.0).abs() < 5f32.to_radians()) {
            Some(o) => *o = (o.0 + apart(h, o.0) * len / (o.1 + len), o.1 + len),
            None => out.push((h, len)),
        }
    }
    out.sort_by(|a, b| b.1.total_cmp(&a.1));
    out.iter().map(|o| (o.0, o.1 / whole)).enumerate().filter(|(i, o)| *i == 0 || o.1 > 0.15).map(|(_, o)| o).collect()
}

fn bounds(shape: &Shape) -> (Point, Point) {
    let mut b = ((f32::MAX, f32::MAX), (f32::MIN, f32::MIN));
    for p in shape.rings.iter().flatten() {
        b.0 = (b.0.0.min(p.0), b.0.1.min(p.1));
        b.1 = (b.1.0.max(p.0), b.1.1.max(p.1));
    }
    b
}

/// The lines of a grid: through the corners (those `near` each other are one), and between them
/// where they are more than `step` apart.
fn grid(mut at: Vec<f32>, near: f32, step: f32) -> Vec<f32> {
    at.sort_by(f32::total_cmp);
    let last = at[at.len() - 1];
    let mut corners = vec![at[0]];
    for x in at {
        if x - corners[corners.len() - 1] >= near {
            corners.push(x);
        }
    }
    // The far edge is where it is.
    if corners.len() > 1 {
        *corners.last_mut().unwrap() = last;
    } else {
        corners.push(last);
    }
    let mut out = vec![corners[0]];
    for w in corners.windows(2) {
        let parts = ((w[1] - w[0]) / step).ceil().max(1.0) as usize;
        out.extend((1..=parts).map(|k| w[0] + (w[1] - w[0]) * k as f32 / parts as f32));
    }
    out
}

/// A heading's grid over the outline, and which of its cells no box has yet.
struct Grid {
    heading: f32,
    us: Vec<f32>,
    vs: Vec<f32>,
    free: Vec<bool>,
}

impl Grid {
    fn new(shape: &Shape, heading: f32, near: f32, step: f32) -> Grid {
        let s = shape.turned(heading);
        let us = grid(s.rings.iter().flatten().map(|p| p.0).collect(), near, step);
        let vs = grid(s.rings.iter().flatten().map(|p| p.1).collect(), near, step);
        let mut free = Vec::with_capacity(us.len() * vs.len());
        for v in vs.windows(2) {
            for u in us.windows(2) {
                let hits = (0..9).filter(|k| {
                    let (a, b) = ((k % 3) as f32 / 3.0 + 1.0 / 6.0, (k / 3) as f32 / 3.0 + 1.0 / 6.0);
                    s.contains((u[0] + (u[1] - u[0]) * a, v[0] + (v[1] - v[0]) * b))
                });
                free.push(hits.count() >= 5);
            }
        }
        Grid { heading, us, vs, free }
    }

    /// The largest rectangle of free cells with no side under `least`, and its area.
    fn largest(&self, least: f32) -> Option<(f32, Rect)> {
        let (w, h) = (self.us.len() - 1, self.vs.len() - 1);
        let mut best: Option<(f32, Rect)> = None;
        // The first row of the free run of each column that ends at this row.
        let mut from = vec![0usize; w];
        for j in 0..h {
            for (i, f) in from.iter_mut().enumerate() {
                if !self.free[j * w + i] {
                    *f = j + 1;
                }
            }
            for i in 0..w {
                let mut top = from[i];
                for (k, f) in from.iter().enumerate().skip(i) {
                    top = top.max(*f);
                    if top > j {
                        break;
                    }
                    let r = Rect {
                        heading: self.heading,
                        lo: (self.us[i], self.vs[top]),
                        hi: (self.us[k + 1], self.vs[j + 1]),
                    };
                    let (a, b) = (r.hi.0 - r.lo.0, r.hi.1 - r.lo.1);
                    if a.min(b) >= least && best.is_none_or(|x| a * b > x.0 + 0.01) {
                        best = Some((a * b, r));
                    }
                }
            }
        }
        best
    }

    fn take(&mut self, r: &Rect) {
        let w = self.us.len() - 1;
        for (k, free) in self.free.iter_mut().enumerate() {
            let (i, j) = (k % w, k / w);
            let mid = ((self.us[i] + self.us[i + 1]) / 2.0, (self.vs[j] + self.vs[j + 1]) / 2.0);
            *free &= !r.contains(turn(mid, -self.heading));
        }
    }
}

/// The boxes of a building's outline, `height` high, the largest first. `joined` runs a wing on into
/// the building it stands against, so that their pitched roofs meet.
pub fn boxes(shape: &Shape, height: f32, joined: bool) -> Vec<PackBox> {
    decompose(shape, height, joined, LEAST_SIDE)
}

/// The boxes of a dock: its fingers are narrower than any wing.
pub fn dock_boxes(shape: &Shape, height: f32) -> Vec<PackBox> {
    decompose(shape, height, false, 0.5)
}

fn decompose(shape: &Shape, height: f32, joined: bool, least: f32) -> Vec<PackBox> {
    let heads = headings(shape);
    let Some(&(main, share)) = heads.first() else { return vec![] };
    let area = shape.area();
    let (lo, hi) = bounds(&shape.turned(main));
    let round = Rect { heading: main, lo, hi };
    let full = (hi.0 - lo.0) * (hi.1 - lo.1);
    if area >= RECTANGLE * full || full < 12.0 {
        return vec![round.boxed(height)];
    }
    // A grid through the corners is exact when all the sides are along it. Else it is a finer one.
    let dock = least < LEAST_SIDE;
    let step = if share > 0.93 || dock { f32::MAX } else { (area.sqrt() / 25.0).clamp(0.8, 3.0) };
    let near = if dock { 0.15 } else { 0.4 };
    let mut grids: Vec<Grid> = heads.iter().take(3).map(|h| Grid::new(shape, h.0, near, step)).collect();
    let mut rects: Vec<Rect> = vec![];
    let mut rest = area;
    let most = if dock { 200 } else { MOST };
    while rects.len() < most && rest > REST * area {
        // The main heading wins unless another is clearly better.
        let worth = |i: usize, size: f32| size * if i == 0 { 1.1 } else { 1.0 };
        let found = grids.iter().enumerate().filter_map(|(i, g)| g.largest(least).map(|(size, r)| (i, size, r)));
        let Some((_, size, rect)) = found.max_by(|a, b| worth(a.0, a.1).total_cmp(&worth(b.0, b.1))) else { break };
        let trifle = if dock { 2.0 } else { (0.012 * area).max(4.0) };
        if !rects.is_empty() && size < trifle {
            break;
        }
        rects.push(rect);
        rest -= size;
        for g in &mut grids {
            g.take(&rect);
        }
    }
    if rects.is_empty() {
        return vec![round.boxed(height)];
    }
    if joined {
        let alone = rects.clone();
        for (k, r) in rects.iter_mut().enumerate().skip(1) {
            join(r, &alone[..k]);
        }
    }
    rects.iter().map(|r| r.boxed(height)).collect()
}

/// Runs the ends of `r` on to the middle of the larger box each stands against.
fn join(r: &mut Rect, larger: &[Rect]) {
    let along = r.hi.0 - r.lo.0 >= r.hi.1 - r.lo.1;
    for end in [-1.0f32, 1.0] {
        let edge = if end > 0.0 { r.hi } else { r.lo };
        let edge = if along { edge.0 } else { edge.1 };
        let point = |out: f32, t: f32| {
            let across = |lo: f32, hi: f32| lo + (hi - lo) * t;
            let a = edge + end * out;
            turn(if along { (a, across(r.lo.1, r.hi.1)) } else { (across(r.lo.0, r.hi.0), a) }, -r.heading)
        };
        let inside = |out: f32| [0.15, 0.5, 0.85].iter().all(|&t| larger.iter().any(|l| l.contains(point(out, t))));
        let deep = (1..80).take_while(|k| inside(*k as f32 * 0.5)).count() as f32 * 0.5;
        if (2.0..39.0).contains(&deep) {
            let side = if end > 0.0 { &mut r.hi } else { &mut r.lo };
            *(if along { &mut side.0 } else { &mut side.1 }) = edge + end * deep / 2.0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shape(rings: &[&[Point]], heading: f32) -> Shape {
        let far = |p: &Point| {
            let q = turn(*p, -heading.to_radians());
            (q.0 + 2500.0, q.1 + 1100.0)
        };
        Shape { rings: rings.iter().map(|r| r.iter().map(far).collect()).collect() }
    }

    /// How much of the outline the boxes cover, and how much of them is outside it (shares of it).
    fn fit(s: &Shape, boxes: &[PackBox]) -> (f32, f32) {
        let (lo, hi) = bounds(s);
        let (mut all, mut covered, mut outside) = (0, 0, 0);
        let mut n = lo.0 - 4.87;
        while n < hi.0 + 5.0 {
            let mut e = lo.1 - 4.87;
            while e < hi.1 + 5.0 {
                let inside = s.contains((n, e));
                let boxed = boxes.iter().any(|b| {
                    let q = turn((n - b.north, e - b.east), b.heading.to_radians());
                    q.0.abs() < b.length / 2.0 && q.1.abs() < b.width / 2.0
                });
                all += inside as u32;
                covered += (inside && boxed) as u32;
                outside += (!inside && boxed) as u32;
                e += 0.5;
            }
            n += 0.5;
        }
        (covered as f32 / all as f32, outside as f32 / all as f32)
    }

    #[test]
    fn a_house_is_one_box_along_its_walls() {
        let b = boxes(&shape(&[&[(0.0, 0.0), (14.0, 0.0), (14.0, 9.0), (0.0, 9.0)]], 20.0), 6.0, true);
        assert_eq!(b.len(), 1);
        assert!((b[0].length - 14.0).abs() < 0.01 && (b[0].width - 9.0).abs() < 0.01, "{b:?}");
        assert!((b[0].heading - 20.0).abs() < 0.1 && b[0].height == 6.0, "{b:?}");
    }

    #[test]
    fn an_l_is_two_boxes_and_its_corner_stays_open() {
        let l: &[Point] = &[(0.0, 0.0), (60.0, 0.0), (60.0, 15.0), (15.0, 15.0), (15.0, 50.0), (0.0, 50.0)];
        let s = shape(&[l], 33.0);
        let b = boxes(&s, 9.0, false);
        assert_eq!(b.len(), 2, "{b:?}");
        let (covered, outside) = fit(&s, &b);
        assert!(covered > 0.98 && outside < 0.02, "covers {covered}, {outside} outside");
    }

    #[test]
    fn a_courtyard_stays_open() {
        let outer: &[Point] = &[(0.0, 0.0), (80.0, 0.0), (80.0, 60.0), (0.0, 60.0)];
        let yard: &[Point] = &[(15.0, 15.0), (65.0, 15.0), (65.0, 45.0), (15.0, 45.0)];
        let s = shape(&[outer, yard], 0.0);
        assert!((s.area() - 3300.0).abs() < 1.0, "{}", s.area());
        let b = boxes(&s, 9.0, false);
        assert_eq!(b.len(), 4, "{b:?}");
        let (covered, outside) = fit(&s, &b);
        assert!(covered > 0.98 && outside < 0.02, "covers {covered}, {outside} outside");
    }

    #[test]
    fn wings_at_an_angle_each_have_their_own_heading() {
        // A wing along north, and one from its end at 45 degrees.
        let v: &[Point] = &[(0.0, 0.0), (50.0, 0.0), (85.4, 35.4), (74.8, 46.0), (43.8, 15.0), (0.0, 15.0)];
        let s = shape(&[v], 10.0);
        let b = boxes(&s, 9.0, false);
        assert!(b.len() <= 6, "{} boxes", b.len());
        let mut two = [b[0].heading, b[1].heading];
        two.sort_by(f32::total_cmp);
        assert!((two[0] - 10.0).abs() < 2.0 && (two[1] - 55.0).abs() < 2.0, "{b:?}");
        let (covered, outside) = fit(&s, &b);
        assert!(covered > 0.9 && outside < 0.06, "covers {covered}, {outside} outside");
    }

    #[test]
    fn a_wing_runs_on_to_the_ridge_of_the_house_it_stands_against() {
        let t: &[Point] = &[
            (0.0, 0.0),
            (30.0, 0.0),
            (30.0, 10.0),
            (19.0, 10.0),
            (19.0, 22.0),
            (11.0, 22.0),
            (11.0, 10.0),
            (0.0, 10.0),
        ];
        let b = boxes(&shape(&[t], 0.0), 7.0, true);
        assert_eq!(b.len(), 2, "{b:?}");
        assert!((b[1].length - 17.0).abs() < 0.6, "12 m of wing and 5 m to the ridge: {:?}", b[1]);
        assert!((b[1].width - 8.0).abs() < 0.1);
    }

    #[test]
    fn a_dock_is_its_walkway_and_its_fingers() {
        // 40 m of walkway, 2 m wide, with a finger of 0.8 x 9 m every 10 m on one side.
        let mut comb: Vec<Point> = vec![(0.0, 0.0), (40.0, 0.0), (40.0, 2.0)];
        for k in (0..4).rev() {
            let n = 5.0 + 10.0 * k as f32;
            comb.extend([(n + 0.8, 2.0), (n + 0.8, 11.0), (n, 11.0), (n, 2.0)]);
        }
        comb.push((0.0, 2.0));
        let b = dock_boxes(&shape(&[&comb], 75.0), 0.5);
        assert_eq!(b.len(), 5, "{b:?}");
        assert!((b[0].length - 40.0).abs() < 0.1 && (b[0].width - 2.0).abs() < 0.1, "{:?}", b[0]);
        assert!(b[1..].iter().all(|f| (f.length - 9.0).abs() < 0.1 && (f.width - 0.8).abs() < 0.1), "{b:?}");
    }
}
