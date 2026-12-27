//! The landmarks of the far scenery (`visualization_mappack::far::Landmark`): bridges as struts
//! (`ribbon`), towers as solids.

use super::ribbon::Strut;
use super::{Palette, Soup, place};
use bevy::prelude::*;
use visualization_mappack::far::{Bridge, Kind, Landmark, Point, Shape};
use visualization_world::far::Far;

/// A cable is at least this visible, however thin (see `ribbon`).
const CABLE_TRACE: f32 = 0.4;
/// The hangers are only seen through a long lens.
const HANGER_TRACE: f32 = 0.03;
const HANGER_HALF: f32 = 0.12;
/// Straight pieces in a span of a cable.
const CABLE_PIECES: usize = 24;

#[derive(Default)]
pub struct Structures {
    pub solids: Soup,
    pub struts: Vec<Strut>,
}

struct Site<'a> {
    far: &'a Far,
    sea: f32,
    uv: [f32; 2],
    /// Its colour has the haze in it already.
    hazed: bool,
}

impl Site<'_> {
    fn at(&self, north: f32, east: f32, alt: f32) -> Vec3 {
        place(self.far, self.sea, north, east, alt)
    }

    /// A strut between two points (`alt` above sea level), `extra` their half-widths.
    fn strut(&self, out: &mut Structures, a: Point, b: Point, trace: f32) {
        out.struts.push(Strut {
            a: self.at(a.north, a.east, a.alt),
            b: self.at(b.north, b.east, b.alt),
            half: [a.extra, b.extra],
            uv: self.uv,
            trace,
            hazed: self.hazed,
        });
    }
}

fn between(a: &Point, b: &Point, t: f32) -> Point {
    let l = |a: f32, b: f32| a + (b - a) * t;
    Point { north: l(a.north, b.north), east: l(a.east, b.east), alt: l(a.alt, b.alt), extra: l(a.extra, b.extra) }
}

fn apart(a: &Point, b: &Point) -> f32 {
    (a.north - b.north).hypot(a.east - b.east)
}

/// The nearest point of a line of points, and which way the line runs there (north, east).
fn nearest(line: &[Point], p: &Point) -> (Point, Vec2) {
    let mut best = (f32::MAX, line[0], Vec2::X);
    for w in line.windows(2) {
        let (a, d) = (&w[0], Vec2::new(w[1].north - w[0].north, w[1].east - w[0].east));
        let t = Vec2::new(p.north - a.north, p.east - a.east).dot(d) / d.length_squared().max(1e-6);
        let q = between(a, &w[1], t.clamp(0.0, 1.0));
        let off = apart(&q, p);
        if off < best.0 {
            best = (off, q, d.normalize_or(Vec2::X));
        }
    }
    (best.1, best.2)
}

/// `p` moved `side` metres to the right of `way`, to a height and half-width.
fn beside(p: &Point, way: Vec2, side: f32, alt: f32, half: f32) -> Point {
    Point { north: p.north - way.y * side, east: p.east + way.x * side, alt, extra: half }
}

/// For the ray tracer (`raytracing`), whose haze is a pass over the whole picture, every landmark has
/// its true colour.
pub fn build(far: &Far, sea: f32, raytracing: bool, palette: &mut Palette) -> Structures {
    let mut out = Structures::default();
    for mark in &far.landmarks {
        let seen = mark.seen.filter(|_| !raytracing);
        let site = Site { far, sea, uv: palette.uv(seen.unwrap_or(mark.colour)), hazed: seen.is_some() };
        match &mark.kind {
            Kind::Bridge(b) => bridge(&mut out, &site, b),
            Kind::Tower { shape: Shape::Mast, at, height, .. } => mast(&mut out, &site, mark, at, *height, palette),
            Kind::Tower { shape, at, height, width, length, heading } => {
                tower(&mut out.solids, &site, *shape, at, *height, [*width, *length], *heading)
            }
        }
    }
    out
}

fn bridge(out: &mut Structures, site: &Site, b: &Bridge) {
    // The deck, as deep as its truss or box is.
    for w in b.deck.windows(2) {
        let mid = |p: &Point| Point { alt: p.alt - b.deck_depth * 0.5, extra: b.deck_depth * 0.5, ..*p };
        site.strut(out, mid(&w[0]), mid(&w[1]), 0.0);
    }
    let half = b.width * 0.5;
    for t in &b.towers {
        let way = nearest(&b.deck, t).1;
        // Its legs, slimmer towards the top.
        let leg = |side: f32, alt: f32| beside(t, way, side * half, alt, b.leg * 0.5 * (1.2 - 0.4 * alt / t.alt));
        for side in [-1.0, 1.0] {
            for k in 0..4 {
                let h = |k: usize| t.alt * k as f32 / 4.0;
                site.strut(out, leg(side, h(k)), leg(side, h(k + 1)), 0.0);
            }
        }
        for (k, &h) in b.struts.iter().enumerate() {
            let thin = |p: Point, extra: f32| Point { extra, ..p };
            site.strut(out, thin(leg(-1.0, h), 2.5), thin(leg(1.0, h), 2.5), 0.0);
            if let Some(&next) = b.struts.get(k + 1).filter(|_| b.braced) {
                for s in [-1.0, 1.0] {
                    site.strut(out, thin(leg(s, h), 1.0), thin(leg(-s, next), 1.0), 0.0);
                }
            }
        }
    }
    cables(out, site, b);
    for p in &b.posts {
        let foot = Point { alt: site.far.ground(p.north, p.east).min(0.0), extra: p.extra * 0.5, ..*p };
        site.strut(out, foot, Point { extra: p.extra * 0.5, ..*p }, 0.0);
    }
    // Piers under the deck, but not by the towers.
    if b.piers > 0.0 {
        let mut next = 0.0;
        for w in b.deck.windows(2) {
            let length = apart(&w[0], &w[1]);
            while next < length {
                let p = between(&w[0], &w[1], next / length);
                next += b.piers;
                let cable =
                    b.cable.windows(2).any(|c| apart(&c[0], &p) + apart(&p, &c[1]) < apart(&c[0], &c[1]) + 15.0);
                if !cable && p.alt - b.deck_depth > 3.0 {
                    let to = Point { alt: p.alt - b.deck_depth, extra: 3.0, ..p };
                    site.strut(out, Point { alt: 0.0, extra: 4.0, ..p }, to, 0.0);
                }
            }
            next -= length;
        }
    }
    for t in &b.trusses {
        truss(out, site, b, t);
    }
}

/// A cantilever truss over the deck: highest over its two main piers, `alt` apart, `extra` high.
fn truss(out: &mut Structures, site: &Site, b: &Bridge, t: &Point) {
    let (_, way) = nearest(&b.deck, t);
    let (span, high) = (t.alt, t.extra);
    let top = |x: f32| {
        // From the end of an arm (one main span out) to the middle.
        let x = (x / span).abs();
        if x > 0.5 { high * (1.0 - x) * 2.0 } else { high * (0.4 + 1.2 * x * x / 0.5) }
    };
    let point = |x: f32, over: f32, half: f32| {
        let p = Point { north: t.north + way.x * x, east: t.east + way.y * x, ..*t };
        let deck = nearest(&b.deck, &p).0;
        Point { alt: deck.alt + over, extra: half, ..deck }
    };
    const PANELS: i32 = 20;
    let x = |k: i32| (k as f32 / PANELS as f32 * 2.0 - 1.0) * span;
    for k in 0..PANELS {
        let (p, q) = (x(k), x(k + 1));
        site.strut(out, point(p, top(p), 1.0), point(q, top(q), 1.0), 0.0);
        let (low, up) = if k % 2 == 0 { (p, q) } else { (q, p) };
        site.strut(out, point(low, 0.0, 0.6), point(up, top(up), 0.6), 0.3);
    }
}

/// The two main cables, each span a parabola, and the hangers down to the deck.
fn cables(out: &mut Structures, site: &Site, b: &Bridge) {
    for w in b.cable.windows(2) {
        let (from, to) = (&w[0], &w[1]);
        let sag = from.extra;
        let span = apart(from, to);
        // The cables come together at a tower and spread to the deck's edges at an anchorage.
        let spread = |p: &Point| {
            let at_tower = b.towers.iter().any(|t| apart(t, p) < 5.0);
            0.5 * if at_tower || b.splay == 0.0 { b.width } else { b.splay }
        };
        let (s0, s1) = (spread(from), spread(to));
        let way = Vec2::new(to.north - from.north, to.east - from.east).normalize_or(Vec2::X);
        let on = |t: f32, side: f32, half: f32| {
            let p = between(from, to, t);
            beside(&p, way, side * (s0 + (s1 - s0) * t), p.alt - 4.0 * sag * t * (1.0 - t), half)
        };
        for side in [-1.0, 1.0] {
            let half = b.cable_width * 0.5;
            for k in 0..CABLE_PIECES {
                let t = |k: usize| k as f32 / CABLE_PIECES as f32;
                site.strut(out, on(t(k), side, half), on(t(k + 1), side, half), CABLE_TRACE);
            }
            let hangers = if b.hangers > 0.0 { (span / b.hangers) as usize } else { 0 };
            for k in 1..hangers {
                let top = on(k as f32 / hangers as f32, side, HANGER_HALF);
                let deck = nearest(&b.deck, &top).0;
                if top.alt > deck.alt + 1.0 {
                    site.strut(out, top, Point { alt: deck.alt, ..top }, HANGER_TRACE);
                }
            }
        }
    }
}

/// Sutro Tower: three legs that lean in to a waist and out again to the platform with the aerials,
/// in the red and white bands of an air hazard.
fn mast(out: &mut Structures, site: &Site, mark: &Landmark, at: &Point, height: f32, palette: &mut Palette) {
    let ground = site.far.ground(at.north, at.east);
    let bands = [palette.uv(mark.colour), palette.uv([0.62, 0.61, 0.58])];
    // Height and distance from the middle, as fractions of the height.
    let rings: [(f32, f32); 6] =
        [(0.0, 0.088), (0.19, 0.068), (0.38, 0.048), (0.565, 0.034), (0.68, 0.045), (0.78, 0.058)];
    let leg = |k: usize, (h, r): (f32, f32), half: f32| {
        let (s, c) = (k as f32 / 3.0 * std::f32::consts::TAU + 0.4).sin_cos();
        let r = r * height;
        Point { north: at.north + c * r, east: at.east + s * r, alt: ground + h * height, extra: half }
    };
    for k in 0..3 {
        for (n, w) in rings.windows(2).enumerate() {
            let band = Site { uv: bands[n % 2], ..*site };
            band.strut(out, leg(k, w[0], 2.6), leg(k, w[1], 2.2), 0.0);
            band.strut(out, leg(k, w[1], 1.6), leg(k + 1, w[1], 1.6), 0.0);
            // The bracing between the legs.
            band.strut(out, leg(k, w[0], 0.5), leg(k + 1, w[1], 0.5), 0.3);
        }
        // The aerials.
        let top = rings[5];
        for (n, (lo, hi)) in [(top.0, 0.89), (0.89, if k == 0 { 1.0 } else { 0.98 })].into_iter().enumerate() {
            let band = Site { uv: bands[(n + 1) % 2], ..*site };
            band.strut(out, leg(k, (lo, top.1), 1.6), leg(k, (hi, top.1), 1.1), 0.0);
        }
    }
}

/// A tower as rings of corners, one over the other.
fn tower(soup: &mut Soup, site: &Site, shape: Shape, at: &Point, height: f32, [w, l]: [f32; 2], heading: f32) {
    // (Height, width) as fractions, from the foot up.
    let (sides, profile): (usize, &[(f32, f32)]) = match shape {
        Shape::Block => (4, &[(0.0, 1.0), (1.0, 1.0)]),
        Shape::Column => (12, &[(0.0, 1.0), (0.94, 0.94), (0.94, 0.8), (1.0, 0.8)]),
        Shape::Spire => (4, &[(0.0, 1.0), (0.72, 1.0), (0.72, 1.06), (0.80, 1.06), (0.80, 0.9), (1.0, 0.05)]),
        Shape::Pyramid => (4, &[(0.0, 1.0), (0.80, 0.22), (1.0, 0.02)]),
        Shape::Obelisk => (
            12,
            &[
                (0.0, 1.0),
                (0.45, 1.0),
                (0.62, 0.96),
                (0.75, 0.89),
                (0.86, 0.79),
                (0.94, 0.67),
                (0.985, 0.54),
                (1.0, 0.42),
            ],
        ),
        Shape::Mast => unreachable!("made of struts"),
    };
    let foot = site.at(at.north, at.east, site.far.ground(at.north, at.east).max(0.0) - 3.0);
    let (s, c) = heading.to_radians().sin_cos();
    let ring = |(h, r): (f32, f32)| -> Vec<Vec3> {
        (0..sides)
            .map(|k| {
                // Four sides are the walls of a box, more a round tower's.
                let a = (k as f32 + 0.5) / sides as f32 * std::f32::consts::TAU;
                let reach = if sides == 4 { std::f32::consts::FRAC_1_SQRT_2 } else { 0.5 } * r;
                let (along, across) = (a.cos() * reach * l, a.sin() * reach * w);
                foot + Vec3::new(along * s + across * c, h * (height + 3.0), across * s - along * c)
            })
            .collect()
    };
    let rings: Vec<Vec<Vec3>> = profile.iter().map(|p| ring(*p)).collect();
    for pair in rings.windows(2) {
        for k in 0..sides {
            let j = (k + 1) % sides;
            soup.face(&[pair[0][j], pair[0][k], pair[1][k], pair[1][j]], site.uv);
        }
    }
    let mut roof = rings[rings.len() - 1].clone();
    roof.reverse();
    soup.face(&roof, site.uv);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::farland::tests::{SEA, berkeley};

    fn seen(eye: Vec3, p: Vec3) -> (f32, f32) {
        let d = p - eye;
        (d.x.atan2(-d.z).to_degrees().rem_euclid(360.0), (d.y / d.x.hypot(d.z)).atan().to_degrees())
    }

    /// What a pilot in the park sees: the Golden Gate's two towers at their bearings, standing over
    /// the water, and the cable between them hanging down to the deck.
    #[test]
    fn the_golden_gate_as_drawn_from_the_park() {
        let far = berkeley();
        let mut palette = Palette::default();
        let all = build(&far, SEA, false, &mut palette);
        let orange = palette.uv([0.56, 0.135, 0.065]);
        let gate: Vec<&Strut> = all.struts.iter().filter(|s| s.uv == orange).collect();
        let eye = Vec3::new(0.0, 1.7, 0.0);
        let legs: Vec<&&Strut> =
            gate.iter().filter(|s| s.trace == 0.0 && s.b.y > 195.0 && s.b.y - s.a.y > 50.0).collect();
        assert_eq!(legs.len(), 4, "two legs to each of two towers");
        for bearing in [245.05, 249.7] {
            let (b, up) = legs
                .iter()
                .map(|s| seen(eye, s.b))
                .min_by(|a, b| (a.0 - bearing).abs().total_cmp(&(b.0 - bearing).abs()))
                .unwrap();
            assert!((b - bearing).abs() < 0.2, "a tower at {b}, not {bearing}");
            assert!((0.7..0.8).contains(&up), "{up} degrees high");
        }
        // The cable: from the towers' tops down to a few metres over the deck in the middle.
        let cable: Vec<f32> = gate
            .iter()
            .filter(|s| s.trace == CABLE_TRACE)
            .filter(|s| (246.5..248.0).contains(&seen(eye, s.a).0))
            .map(|s| s.a.y - SEA + far.drop(-s.a.z, s.a.x))
            .collect();
        let lowest = cable.iter().copied().fold(f32::MAX, f32::min);
        assert!((80.0..90.0).contains(&lowest), "the cable is {lowest} m over the water in the middle");
    }

    /// Nothing of the hills is in the way: the line of sight from the park to the Golden Gate runs
    /// over the water between Angel Island and Alcatraz.
    #[test]
    fn the_golden_gate_is_in_sight_of_the_park() {
        let far = berkeley();
        let gate = far.landmarks.iter().find(|l| l.name == "Golden Gate Bridge").unwrap();
        let Kind::Bridge(b) = &gate.kind else { panic!() };
        for t in &b.towers {
            for k in 20..98 {
                let f = k as f32 / 100.0;
                let (n, e) = (t.north * f, t.east * f);
                let line = 12.5 + (100.0 - far.drop(t.north, t.east) - 12.5) * f;
                assert!(far.ground(n, e) - far.drop(n, e) < line, "land in the way at {n:.0} north, {e:.0} east");
            }
        }
    }

    #[test]
    fn a_towers_faces_look_out() {
        let far = berkeley();
        let site = Site { far: &far, sea: SEA, uv: [0.0; 2], hazed: false };
        for shape in [Shape::Block, Shape::Column, Shape::Spire, Shape::Pyramid, Shape::Obelisk] {
            let mut soup = Soup::default();
            let at = Point { north: -9000.0, east: -7000.0, ..default() };
            tower(&mut soup, &site, shape, &at, 200.0, [30.0, 50.0], 20.0);
            let mut volume = 0.0;
            let origin = Vec3::from(soup.pos[0]);
            for t in soup.idx.as_chunks::<3>().0 {
                let [a, b, c] = t.map(|i| Vec3::from(soup.pos[i as usize]) - origin);
                volume += a.dot(b.cross(c)) / 6.0;
            }
            assert!(volume > 10_000.0, "{shape:?} is inside out: {volume}");
            let top = soup.pos.iter().map(|p| p[1]).fold(f32::MIN, f32::max);
            let ground = site.at(at.north, at.east, far.ground(at.north, at.east)).y;
            assert!((top - ground - 200.0).abs() < 0.1, "{shape:?} is {} m high", top - ground);
        }
    }
}
