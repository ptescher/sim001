//! The docks of the marinas, from OpenStreetMap's piers, and the boats in their slips, from the
//! aerial photo: a boat lies where the photo shows one, bright on dark water. (The photo itself does
//! not show in the sim: the water covers it.)

use crate::footprint::{self, Point, turn};
use crate::osm::{Feature, chance};
use visualization_mappack::{PackBoat, PackBox, PackDock};

/// How high a floating dock's deck is over the water, and that of a pier on piles (m).
const FLOATING: f32 = 0.55;
const PIER: f32 = 4.0;
/// How wide a dock is that has no width in the map (m).
const WALKWAY: f32 = 2.2;
/// What a boat leaves to the next one, and the finger between two pairs (m).
const GAP: f32 = 0.8;
const FINGER: f32 = 0.8;
/// How much brighter than the water a slip is that has a boat in it (of 255).
const BRIGHTER: f32 = 38.0;

/// What the marina is built from.
pub struct Site<'a> {
    pub features: &'a [Feature],
    /// How bright the photo is (0 to 255).
    pub bright: &'a dyn Fn(Point) -> f32,
    pub water: &'a dyn Fn(Point) -> bool,
}

pub struct Marina {
    pub docks: Vec<PackDock>,
    pub boats: Vec<PackBoat>,
}

/// How boats lie at a dock.
#[derive(Clone, Copy, PartialEq)]
enum Moored {
    /// None do.
    No,
    /// Side by side, their ends to it, with fingers between them that the map does not show.
    Slips,
    /// The same, but the map has the fingers.
    Mapped,
    /// Along it: big ones.
    Alongside,
}

pub fn marina(site: &Site) -> Marina {
    let basins: Vec<_> =
        site.features.iter().filter(|f| f.tag("leisure") == Some("marina")).filter_map(|f| f.shape()).collect();
    let mut docks: Vec<PackDock> = vec![];
    let mut lines: Vec<(PackBox, Moored, u64)> = vec![];
    for f in site.features {
        if f.tag("man_made") != Some("pier") || f.tag("building").is_some() {
            continue;
        }
        let middle = f.lines[0][f.lines[0].len() / 2];
        let floating = match f.tag("floating") {
            Some(v) => v == "yes",
            None => basins.iter().any(|b| b.contains(middle)),
        };
        let deck = if floating { FLOATING } else { PIER };
        let area = f.shape().filter(|s| s.area() > 4.0);
        let boxes = match &area {
            Some(s) => footprint::dock_boxes(s, deck),
            None => {
                let width = f.number("width").unwrap_or(if floating { WALKWAY } else { 3.0 });
                f.lines[0].windows(2).map(|w| stretch(w[0], w[1], width, deck)).collect()
            }
        };
        let moored = match (floating, f.tag("mooring")) {
            (true, Some("alongside")) => Moored::Alongside,
            (true, _) if area.is_some() => Moored::Mapped,
            (true, _) => Moored::Slips,
            _ => Moored::No,
        };
        for (i, b) in boxes.into_iter().enumerate() {
            // Not the end of a gangway that is well up on the land.
            let on_land = |t: f32| !(site.water)(at(&b, t * b.length, 0.0));
            if [-0.4, 0.0, 0.4].iter().all(|t| on_land(*t)) {
                continue;
            }
            docks.push(PackDock { shape: b, floating });
            lines.push((b, moored, f.id * 64 + i as u64));
        }
    }
    let dark = water_brightness(site, &basins);
    let mut boats: Vec<PackBoat> = vec![];
    // The long docks first: a boat between two belongs to the longer.
    lines.sort_by(|a, b| b.0.length.total_cmp(&a.0.length).then(a.2.cmp(&b.2)));
    let walkways: Vec<PackBox> = docks.iter().map(|d| d.shape).collect();
    let clear = |b: &PackBox, boats: &[PackBoat]| {
        let corners = [(-0.5, -0.5), (-0.5, 0.5), (0.5, -0.5), (0.5, 0.5), (0.0, 0.0)];
        corners.iter().all(|c| (site.water)(at(b, c.0 * b.length, c.1 * b.width)))
            && boats.iter().all(|o| !overlap(b, &o.shape))
            && walkways.iter().all(|d| !overlap(b, d))
    };
    for (dock, moored, id) in lines {
        let long = match moored {
            Moored::No => continue,
            Moored::Mapped => 24.0,
            _ => 12.0,
        };
        if dock.length < long || dock.width > 6.0 {
            continue;
        }
        for side in [-1.0f32, 1.0] {
            let row = Row { site, dock: &dock, side, lit: dark + BRIGHTER, id: id * 2 + u64::from(side > 0.0) };
            if moored == Moored::Alongside {
                row.alongside(&mut boats, &clear);
            } else {
                row.slips(&mut boats, &mut docks, moored == Moored::Slips, &clear);
            }
        }
    }
    Marina { docks, boats }
}

/// One side of a dock.
struct Row<'a> {
    site: &'a Site<'a>,
    dock: &'a PackBox,
    side: f32,
    /// As bright as a boat.
    lit: f32,
    id: u64,
}

type Clear<'a> = dyn Fn(&PackBox, &[PackBoat]) -> bool + 'a;

impl Row<'_> {
    /// The point `t` along the dock from its start and `out` from its edge.
    fn at(&self, t: f32, out: f32) -> Point {
        at(self.dock, t - self.dock.length / 2.0, self.side * (self.dock.width / 2.0 + out))
    }

    /// How bright the photo is from `t` for `wide`, from `out` to `to` metres off the dock.
    fn mean(&self, t: f32, wide: f32, out: f32, to: f32) -> f32 {
        let (mut sum, mut k) = (0.0, 0.0);
        for i in 0..5 {
            let mut o = out;
            while o <= to {
                sum += (self.site.bright)(self.at(t + wide * (i as f32 + 0.5) / 5.0, o));
                k += 1.0;
                o += 0.7;
            }
        }
        sum / k
    }

    fn slips(&self, boats: &mut Vec<PackBoat>, docks: &mut Vec<PackDock>, fingers: bool, clear: &Clear) {
        let (mut t, mut taken) = (0.4, 0);
        while t + 2.6 < self.dock.length {
            if self.mean(t, 3.0, 1.5, 6.0) < self.lit {
                t += 0.5;
                continue;
            }
            // It reaches as far out as the photo stays bright.
            let mut long = 6.5;
            while long < 14.5 && self.mean(t, 3.0, long, long + 0.7) > self.lit {
                long += 0.7;
            }
            let k = self.id * 512 + (t * 2.0) as u64;
            let long: f32 = (long + 0.5 * chance(k, 1)).min(14.5);
            let beam = (0.24 * long + 0.95).clamp(2.5, 4.3);
            let (north, east) = self.at(t + beam / 2.0, 0.5 + long / 2.0);
            // Mostly bow in.
            let out = self.dock.heading + 90.0 * self.side;
            let heading = (out + if chance(k, 2) < 0.75 { 180.0 } else { 0.0 }).rem_euclid(360.0);
            let height = 0.75 + 0.04 * long;
            let shape = PackBox { north, east, length: long, width: beam, height, heading };
            if t + beam > self.dock.length + 0.5 || !clear(&shape, boats) {
                t += 0.5;
                continue;
            }
            boats.push(PackBoat { shape, sail: chance(k, 3) < 0.8 });
            t += beam + GAP / 2.0;
            taken += 1;
            if fingers && taken % 2 == 0 {
                let reach = long * 0.8;
                let (north, east) = self.at(t + FINGER / 2.0, reach / 2.0);
                let heading = out.rem_euclid(180.0);
                let shape = PackBox { north, east, length: reach, width: FINGER, height: FLOATING - 0.05, heading };
                docks.push(PackDock { shape, floating: true });
                t += FINGER;
            }
            t += GAP / 2.0;
        }
    }

    /// Big ones, end to end along the dock.
    fn alongside(&self, boats: &mut Vec<PackBoat>, clear: &Clear) {
        let mut t = 1.0;
        while t + 14.0 < self.dock.length {
            let lit = |t: f32| self.mean(t, 1.0, 1.0, 5.0) > self.lit;
            if !lit(t) {
                t += 1.0;
                continue;
            }
            let mut long = 1.0;
            while t + long + 1.0 < self.dock.length && long < 34.0 && (lit(t + long) || lit(t + long + 1.0)) {
                long += 1.0;
            }
            let beam = (0.22 * long).clamp(4.0, 7.5);
            let (north, east) = self.at(t + long / 2.0, 0.6 + beam / 2.0);
            let shape = PackBox { north, east, length: long, width: beam, height: 1.8, heading: self.dock.heading };
            if long >= 14.0 && clear(&shape, boats) {
                boats.push(PackBoat { shape, sail: false });
            }
            t += long + 2.0;
        }
    }
}

/// The stretch of dock from `a` to `b`, its ends rounding the corners.
fn stretch(a: Point, b: Point, width: f32, height: f32) -> PackBox {
    let (n, e) = (b.0 - a.0, b.1 - a.1);
    PackBox {
        north: (a.0 + b.0) / 2.0,
        east: (a.1 + b.1) / 2.0,
        length: n.hypot(e) + width * 0.9,
        width,
        height,
        heading: e.atan2(n).to_degrees().rem_euclid(360.0),
    }
}

/// The point `along` and `across` from a box's middle.
fn at(b: &PackBox, along: f32, across: f32) -> Point {
    let p = turn((along, across), -b.heading.to_radians());
    (b.north + p.0, b.east + p.1)
}

/// Whether `p` is within `margin` of the box.
pub fn covers(b: &PackBox, p: Point, margin: f32) -> bool {
    let d = turn((p.0 - b.north, p.1 - b.east), b.heading.to_radians());
    d.0.abs() < b.length / 2.0 + margin && d.1.abs() < b.width / 2.0 + margin
}

/// Whether two boxes overlap, seen from above.
fn overlap(a: &PackBox, b: &PackBox) -> bool {
    let (dn, de) = (b.north - a.north, b.east - a.east);
    let reach = |x: &PackBox| x.length.hypot(x.width) / 2.0;
    if dn.hypot(de) > reach(a) + reach(b) {
        return false;
    }
    // Apart along a side of either.
    ![a, b].iter().any(|x| {
        [0.0f32, 90.0].iter().any(|quarter| {
            let h = x.heading.to_radians() + quarter.to_radians();
            let half = |y: &PackBox| {
                let d = y.heading.to_radians() - h;
                (d.cos() * y.length).abs() / 2.0 + (d.sin() * y.width).abs() / 2.0
            };
            turn((dn, de), h).0.abs() > half(a) + half(b) - 0.05
        })
    })
}

/// The brightness of open water in the basins: that of their darker third.
fn water_brightness(site: &Site, basins: &[footprint::Shape]) -> f32 {
    let mut seen = vec![];
    for b in basins {
        let r = &b.rings[0];
        let span =
            |k: fn(&Point) -> f32| (r.iter().map(k).fold(f32::MAX, f32::min), r.iter().map(k).fold(f32::MIN, f32::max));
        let ((n0, n1), (e0, e1)) = (span(|p| p.0), span(|p| p.1));
        for i in 0..60 {
            for j in 0..60 {
                let p = (n0 + (n1 - n0) * i as f32 / 60.0, e0 + (e1 - e0) * j as f32 / 60.0);
                if b.contains(p) && (site.water)(p) {
                    seen.push((site.bright)(p));
                }
            }
        }
    }
    seen.sort_by(f32::total_cmp);
    seen.get(seen.len() / 3).copied().unwrap_or(90.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn feature(id: u64, tags: &[(&str, &str)], line: &[Point], closed: bool) -> Feature {
        let tags = tags.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
        Feature { id, tags, lines: vec![line.to_vec()], closed }
    }

    /// A basin of 200 m with a dock 60 m long up its middle, and land north of it.
    fn basin(dock: &[(&str, &str)]) -> Vec<Feature> {
        let edge = [(-100.0, -100.0), (100.0, -100.0), (100.0, 100.0), (-100.0, 100.0)];
        let mut tags = vec![("man_made", "pier")];
        tags.extend(dock);
        vec![feature(1, &[("leisure", "marina")], &edge, true), feature(2, &tags, &[(-30.0, 0.0), (30.0, 0.0)], false)]
    }

    fn water(p: Point) -> bool {
        p.0 < 80.0
    }

    /// Boats, 9 m long and 3 m wide with 1.2 m between them, east of the dock only.
    fn photo(p: Point) -> f32 {
        let boat = (p.0 + 30.0).rem_euclid(4.2) < 3.0 && p.0.abs() < 29.0 && (1.6..10.6).contains(&p.1);
        if boat { 210.0 } else { 80.0 }
    }

    #[test]
    fn a_boat_lies_where_the_photo_shows_one() {
        let features = basin(&[]);
        let m = marina(&Site { features: &features, bright: &photo, water: &water });
        assert!((11..=15).contains(&m.boats.len()), "{} boats", m.boats.len());
        for b in &m.boats {
            assert!(b.shape.east > 1.1, "none on the empty side: {b:?}");
            assert!((7.0..12.0).contains(&b.shape.length) && (2.5..4.0).contains(&b.shape.width), "{b:?}");
            assert!((b.shape.heading - 90.0).abs() < 0.1 || (b.shape.heading - 270.0).abs() < 0.1, "{b:?}");
        }
        for (i, b) in m.boats.iter().enumerate() {
            assert!(m.boats[..i].iter().all(|o| !overlap(&o.shape, &b.shape)), "two boats in one slip");
            assert!(m.docks.iter().all(|d| !overlap(&d.shape, &b.shape)), "a boat through a dock: {b:?}");
        }
        assert!(m.docks.iter().all(|d| d.floating && d.shape.height < 1.0), "in a marina they float");
        assert!(m.docks.len() > 4, "with fingers between the boats");
        let again = marina(&Site { features: &features, bright: &photo, water: &water });
        assert_eq!(again.boats, m.boats, "the same each time");
    }

    #[test]
    fn no_boat_is_on_land_or_at_a_pier_on_piles() {
        let features = basin(&[]);
        let dry = |p: Point| p.1 < 5.0;
        assert!(marina(&Site { features: &features, bright: &photo, water: &dry }).boats.is_empty());
        let features = basin(&[("floating", "no")]);
        let m = marina(&Site { features: &features, bright: &photo, water: &water });
        assert!(m.boats.is_empty() && m.docks.len() == 1 && m.docks[0].shape.height > 2.0, "{:?}", m.docks);
    }

    #[test]
    fn big_boats_lie_along_the_dock_that_says_so() {
        let features = basin(&[("mooring", "alongside")]);
        let big = |p: Point| if (-25.0..3.0).contains(&p.0) && (1.5..8.0).contains(&p.1) { 220.0 } else { 80.0 };
        let m = marina(&Site { features: &features, bright: &big, water: &water });
        assert_eq!(m.boats.len(), 1, "{:?}", m.boats);
        let b = m.boats[0].shape;
        assert!((b.length - 28.0).abs() < 2.5 && b.heading.rem_euclid(180.0) < 0.1 && !m.boats[0].sail, "{b:?}");
    }

    #[test]
    fn boxes_overlap_or_do_not() {
        let b = |north, east, heading| PackBox { north, east, length: 10.0, width: 2.0, height: 1.0, heading };
        assert!(overlap(&b(0.0, 0.0, 0.0), &b(3.0, 1.0, 45.0)));
        assert!(!overlap(&b(0.0, 0.0, 0.0), &b(0.0, 2.1, 0.0)));
        assert!(!overlap(&b(0.0, 0.0, 45.0), &b(4.0, -4.0, 45.0)));
    }
}
