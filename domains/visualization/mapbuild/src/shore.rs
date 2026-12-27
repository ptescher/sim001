//! The boulders of a sea wall and the low brush of a meadow, in the circles that a place's `map.txt`
//! names (`rocks.N`, `brush.N`): the boulders along the water's edge, the brush where the aerial photo
//! has a dark patch in the grass.

use crate::footprint::Point;
use crate::osm::chance;
use visualization_mappack::{Circle, PackSpot};

/// From one boulder to the next, and how far the wall goes from the water's edge up the bank and out
/// into the water (m).
const ROCK_STEP: f32 = 1.55;
const BANK: f32 = 6.0;
const OUT: f32 = 1.6;
/// How high over the sea the wall goes (m).
const CREST: f32 = 3.6;
const BRUSH_STEP: f32 = 2.6;
/// How much darker than the grass round it a patch of brush is.
const DARKER: f32 = 0.86;

/// Spots on a jittered grid in the circles, each once.
fn spots(circles: &[Circle], step: f32, salt: u64) -> impl Iterator<Item = (Point, u64)> + '_ {
    circles.iter().enumerate().flat_map(move |(i, c)| {
        let k = |v: f32| (v / step).floor() as i64;
        let (n0, n1, e0, e1) =
            (k(c.north - c.radius), k(c.north + c.radius), k(c.east - c.radius), k(c.east + c.radius));
        (n0..=n1).flat_map(move |a| (e0..=e1).map(move |b| (a, b))).filter_map(move |(a, b)| {
            let id = (a as u64) << 32 ^ (b as u64 & 0xffff_ffff) ^ salt << 60;
            let p = ((a as f32 + chance(id, 1)) * step, (b as f32 + chance(id, 2)) * step);
            let inside = |c: &Circle| (p.0 - c.north).hypot(p.1 - c.east) < c.radius;
            (inside(c) && !circles[..i].iter().any(inside)).then_some((p, id))
        })
    })
}

/// The points on rings round `p`, out to `far`.
fn round(p: Point, far: f32) -> impl Iterator<Item = (f32, Point)> {
    let rings = (far / 1.2).ceil() as usize;
    (1..=rings).flat_map(move |r| {
        let d = far * r as f32 / rings as f32;
        (0..12).map(move |k| {
            let (s, c) = (k as f32 * std::f32::consts::TAU / 12.0).sin_cos();
            (d, (p.0 + d * c, p.1 + d * s))
        })
    })
}

/// The boulders: `height` is the ground's over the sea, `water` where the sea is, `keep` where one
/// may lie.
pub fn rocks(
    circles: &[Circle],
    height: impl Fn(Point) -> f32,
    water: impl Fn(Point) -> bool,
    keep: impl Fn(Point) -> bool,
) -> Vec<PackSpot> {
    spots(circles, ROCK_STEP, 1)
        .filter(|(p, _)| {
            let at_sea = water(*p);
            // The nearest point of the other kind is the water's edge.
            let far = if at_sea { OUT } else { BANK };
            keep(*p) && height(*p) < CREST && round(*p, far).any(|(_, q)| water(q) != at_sea)
        })
        .map(|((north, east), id)| PackSpot { north, east, size: 0.6 + 0.65 * chance(id, 3) })
        .collect()
}

/// The brush: `bright` is the photo's brightness, `grass` where the ground is open.
pub fn brush(circles: &[Circle], bright: impl Fn(Point) -> f32, grass: impl Fn(Point) -> bool) -> Vec<PackSpot> {
    spots(circles, BRUSH_STEP, 2)
        .filter(|(p, id)| {
            if !grass(*p) || chance(*id, 4) < 0.2 {
                return false;
            }
            let here = (bright(*p) + round(*p, 1.2).map(|(_, q)| bright(q)).sum::<f32>()) / 13.0;
            let around: Vec<f32> = round(*p, 14.0).filter(|(d, _)| *d > 5.0).map(|(_, q)| bright(q)).collect();
            here < DARKER * around.iter().sum::<f32>() / around.len() as f32
        })
        .map(|((north, east), id)| PackSpot { north, east, size: 0.5 + 0.9 * chance(id, 3).powi(2) })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const HERE: [Circle; 1] = [Circle { north: 0.0, east: 0.0, radius: 50.0 }];

    #[test]
    fn boulders_line_the_waters_edge_and_leave_the_meadow_free() {
        // The sea is west of east = 0, the bank rises 1 m in 2 to a meadow.
        let height = |p: Point| (p.1 * 0.5).clamp(-2.0, 5.0);
        let r = rocks(&HERE, height, |p| p.1 < 0.0, |_| true);
        assert!(r.len() > 150, "{}", r.len());
        assert!(r.iter().all(|r| (-1.7..6.2).contains(&r.east) && r.north.hypot(r.east) < 50.0));
        assert!(r.iter().any(|r| r.east < 0.0), "down into the water");
        // No gap along the shore.
        let mut n: Vec<f32> = r.iter().map(|r| r.north).collect();
        n.sort_by(f32::total_cmp);
        assert!(n.windows(2).all(|w| w[1] - w[0] < 2.0));
        assert!(rocks(&HERE, height, |p| p.1 < 0.0, |p| p.0 > 0.0).iter().all(|r| r.north > 0.0));
        assert!(rocks(&HERE, |_| 9.0, |p| p.1 < 0.0, |_| true).is_empty(), "not on a cliff");
    }

    #[test]
    fn overlapping_circles_do_not_double_what_is_there() {
        let twice = [HERE[0], Circle { north: 5.0, ..HERE[0] }];
        let (one, two) = (spots(&HERE, 2.0, 1).count(), spots(&twice, 2.0, 1).count());
        assert!(two < one * 12 / 10, "{one} {two}");
    }

    #[test]
    fn brush_grows_in_the_dark_patches_of_the_grass() {
        let patch = |p: Point| (p.0 - 10.0).hypot(p.1) < 4.0;
        let b = brush(&HERE, |p| if patch(p) { 90.0 } else { 150.0 }, |p| p.0 < 45.0);
        assert!((3..20).contains(&b.len()), "{}", b.len());
        assert!(b.iter().all(|b| (b.north - 10.0).hypot(b.east) < 6.0), "{b:?}");
        assert!(brush(&HERE, |_| 150.0, |_| true).is_empty(), "even grass has none");
    }
}
