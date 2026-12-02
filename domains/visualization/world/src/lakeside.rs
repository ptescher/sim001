//! The lakeside: the Alpine Valley's lake as a lake near a ski town lives it. On its south shore,
//! the one facing the field (and west of the runway's approaches), a lawn and a little beach, two
//! wooden jetties and a boathouse on stilts, a restaurant with a terrace over the water and a path
//! along the shore with benches. In summer rowing and pedal boats are moored at the jetties and a
//! few drift on the water; in winter the lake is frozen, a rink is swept on the ice, ice-fishing
//! huts stand out on it with sledge tracks to them, and the boats are pulled up on the shore.
//!
//! Laid out once, the same every time, from the shore's line (where the ground comes up out of
//! the water). The restaurant is a building like any other ([`buildings`]); the terrain keeps the
//! forest off the lawn ([`clearing`]); the engine's lakeside module draws the rest.

use crate::terrain::{self, Building, Look, Roof, WATER_LEVEL};
use crate::village::CarPark;
use glam::{Vec2, Vec3};
use std::sync::OnceLock;

/// Everything stays west of this (m): the runway's approaches are |x| < 150 for |z| < 400.
pub const WEST_OF: f32 = -160.0;
/// A jetty's deck is this far above the water (m), and this wide.
pub const DECK_ABOVE_WATER: f32 = 0.7;
pub const JETTY_WIDTH: f32 = 2.2;
/// The beach: from the waterline this far up the shore (m).
pub const BEACH_DEPTH: f32 = 7.0;
/// The path runs this far up from the waterline (m).
pub const PATH_FROM_WATER: f32 = 9.0;

/// Which way is out of the lake at angle `a` (rad, about the lake's centre, from +x towards +z),
/// and where the water ends that way: the first point out from the centre where the ground (as the
/// land lies: not up the stream's channel, `stream`) is above the water.
pub fn shore(a: f32) -> (Vec2, Vec2) {
    let c = terrain::LAKE_CENTER;
    let out = Vec2::new(a.cos(), a.sin());
    let mut r = 0.0;
    while terrain::natural_height(c.x + out.x * r, c.y + out.y * r) < WATER_LEVEL && r < 400.0 {
        r += 0.25;
    }
    (c + out * r, out)
}

/// A point `d` metres up the shore from the waterline at angle `deg` (degrees; negative `d` is out
/// on the water).
pub fn up_shore(deg: f32, d: f32) -> Vec2 {
    let (w, out) = shore(deg.to_radians());
    w + out * d
}

/// The yaw (about +Y) that turns a thing's own +x to point along `d` (x, z).
pub fn yaw_along(d: Vec2) -> f32 {
    (-d.y).atan2(d.x)
}

/// A wooden jetty: its deck from `from` (on the shore) to `to` (out on the water), with a T-shaped
/// head at the end `head` metres across.
#[derive(Clone, Copy, Debug)]
pub struct Jetty {
    pub from: Vec2,
    pub to: Vec2,
    pub head: f32,
}

/// Something standing at a spot, turned by `yaw` about +Y (its own +x pointing that way).
#[derive(Clone, Copy, Debug)]
pub struct Spot {
    pub at: Vec2,
    pub yaw: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BoatKind {
    Rowing,
    Pedal,
}

/// A boat on the water: moored (bobbing where it is) or drifting slowly round `at`.
#[derive(Clone, Copy, Debug)]
pub struct Boat {
    pub at: Vec2,
    pub yaw: f32,
    pub kind: BoatKind,
    pub drifting: bool,
    /// A colour, picked from the engine's palette.
    pub look: u32,
}

/// The lakeside, laid out.
#[derive(Clone, Debug)]
pub struct Lakeside {
    pub jetties: Vec<Jetty>,
    /// The boathouse: its box over the water (x along it, out onto the lake), on stilts.
    pub boathouse: CarPark,
    /// The restaurant (a chalet, see [`buildings`]) and its terrace, between it and the water.
    pub restaurant: CarPark,
    pub terrace: CarPark,
    /// The beach: its waterline from one end to the other, and which way is up the shore at each.
    pub beach: Vec<(Vec2, Vec2)>,
    /// Summer: people lying or sitting on the beach (facing the water), and swimming off it.
    pub sunbathers: Vec<Spot>,
    pub swimmers: Vec<Vec2>,
    /// The path along the shore, and its benches (facing the water).
    pub path: Vec<Vec2>,
    pub benches: Vec<Spot>,
    /// Summer: the boats.
    pub boats: Vec<Boat>,
    /// Winter: the boats pulled up on the shore, upside down.
    pub beached: Vec<Spot>,
    /// Winter: the rink swept on the ice.
    pub rink: CarPark,
    /// Winter: the ice-fishing huts; each one's hole, beside it (a fisher stands at the hole).
    pub huts: Vec<Spot>,
    pub holes: Vec<Vec2>,
    /// Winter: the sledge tracks out across the ice.
    pub tracks: Vec<Vec<Vec2>>,
    /// Winter: footpaths trodden across the snow on the ice, from the shore out to the rink and
    /// from the rink on to a hut.
    pub footpaths: Vec<Vec<Vec2>>,
}

/// The restaurant's size (m): along the shore, up it, high to the ridge.
pub const RESTAURANT_SIZE: Vec3 = Vec3::new(14.0, 7.5, 9.0);

fn lay_out() -> Lakeside {
    let tangent = |deg: f32| {
        let (_, out) = shore(deg.to_radians());
        Vec2::new(-out.y, out.x)
    };
    let inward = |deg: f32| -shore(deg.to_radians()).1;
    let jetty = |deg: f32, length: f32, head: f32| Jetty { from: up_shore(deg, 3.0), to: up_shore(deg, -length), head };
    let jetties = vec![jetty(83.0, 24.0, 7.0), jetty(128.0, 18.0, 0.0)];
    let boathouse = CarPark { centre: up_shore(117.0, -8.0), half: Vec2::new(7.0, 3.6), yaw: yaw_along(inward(117.0)) };
    let restaurant = CarPark {
        centre: up_shore(105.0, 23.0),
        half: Vec2::new(RESTAURANT_SIZE.x, RESTAURANT_SIZE.z) / 2.0,
        yaw: yaw_along(tangent(105.0)),
    };
    let terrace = CarPark { centre: up_shore(105.0, 14.0), half: Vec2::new(7.0, 3.5), yaw: restaurant.yaw };
    let beach: Vec<(Vec2, Vec2)> = (0..=12).map(|k| shore((88.0 + k as f32).to_radians())).collect();
    let toward_water = |deg: f32| yaw_along(inward(deg));
    let sunbathers = [(89.5, 3.0), (91.0, 4.5), (93.0, 2.6), (94.5, 4.8), (96.5, 3.4), (98.0, 5.2)]
        .map(|(deg, d)| Spot { at: up_shore(deg, d), yaw: toward_water(deg) })
        .into();
    let swimmers = [(90.0, -6.0), (92.5, -11.0), (95.5, -8.0), (97.0, -15.0)].map(|(deg, d)| up_shore(deg, d)).into();
    let path = (0..=70).map(|k| up_shore(79.0 + k as f32, PATH_FROM_WATER)).collect();
    let benches = [80.0, 101.0, 134.0, 140.0, 146.0]
        .map(|deg| Spot { at: up_shore(deg, PATH_FROM_WATER - 1.6), yaw: toward_water(deg) })
        .into();
    let along = |deg: f32| yaw_along(tangent(deg));
    let side = |deg: f32, d: f32, off: f32| up_shore(deg, -d) + tangent(deg) * off;
    let boat = |at: Vec2, yaw: f32, kind: BoatKind, drifting: bool, look: u32| Boat { at, yaw, kind, drifting, look };
    let boats = vec![
        // Moored either side of the first jetty, along it.
        boat(side(83.0, 14.0, 2.4), toward_water(83.0), BoatKind::Rowing, false, 0),
        boat(side(83.0, 10.0, -2.4), toward_water(83.0), BoatKind::Rowing, false, 1),
        boat(side(83.0, 18.5, -2.4), toward_water(83.0), BoatKind::Rowing, false, 2),
        // The pedal boats for hire, side by side off the second.
        boat(side(128.0, 8.0, 2.3), toward_water(128.0), BoatKind::Pedal, false, 0),
        boat(side(128.0, 11.0, 2.3), toward_water(128.0), BoatKind::Pedal, false, 1),
        boat(side(128.0, 14.0, 2.3), toward_water(128.0), BoatKind::Pedal, false, 2),
        boat(side(128.0, 10.0, -2.3), toward_water(128.0), BoatKind::Pedal, false, 3),
        // Out on the water.
        boat(up_shore(100.0, -45.0), along(100.0) + 0.6, BoatKind::Rowing, true, 3),
        boat(up_shore(124.0, -50.0), along(124.0) - 0.4, BoatKind::Rowing, true, 1),
        boat(up_shore(110.0, -30.0), along(110.0) + 1.9, BoatKind::Pedal, true, 1),
        boat(up_shore(140.0, -38.0), along(140.0) + 2.6, BoatKind::Pedal, true, 2),
    ];
    let beached = [(121.5, 3.5), (123.0, 4.2), (124.5, 3.2)]
        .map(|(deg, d)| Spot { at: up_shore(deg, d), yaw: toward_water(deg) })
        .into();
    let rink = CarPark { centre: up_shore(100.0, -48.0), half: Vec2::new(22.0, 11.0), yaw: along(100.0) };
    let huts: Vec<Spot> = [(130.0, -42.0, 0.3), (143.0, -55.0, -0.5), (157.0, -40.0, 1.1), (116.0, -62.0, 2.0)]
        .map(|(deg, d, turn)| Spot { at: up_shore(deg, d), yaw: along(deg) + turn })
        .into();
    // Each hole beside its hut's door (its own +x end), a pace out.
    let holes: Vec<Vec2> = huts.iter().map(|h| h.at + Vec2::new(h.yaw.cos(), -h.yaw.sin()) * 2.6).collect();
    // The tracks: from the shore by the boathouse out to each hut, bending a little.
    let tracks = huts
        .iter()
        .enumerate()
        .map(|(i, h)| {
            let from = up_shore(122.0 + 3.0 * i as f32, 1.0);
            let bend = (from - h.at).perp().normalize() * (4.0 + 2.0 * i as f32) * if i % 2 == 0 { 1.0 } else { -1.0 };
            (0..=16)
                .map(|k| {
                    let t = k as f32 / 16.0;
                    from.lerp(h.at, t) + bend * 4.0 * t * (1.0 - t)
                })
                .collect()
        })
        .collect();
    let footpaths = [
        (up_shore(96.0, 2.0), up_shore(98.5, -36.0)),
        (up_shore(108.0, 1.5), up_shore(104.0, -36.5)),
        (rink.to_world(Vec2::new(rink.half.x + 0.5, 0.0)), huts[3].at),
    ]
    .iter()
    .enumerate()
    .map(|(i, &(from, to))| {
        // Wandering a little, as people walk.
        let side = (to - from).perp().normalize();
        (0..=24)
            .map(|k| {
                let t = k as f32 / 24.0;
                from.lerp(to, t) + side * (1.2 * (t * 7.0 + i as f32).sin() * (t * (1.0 - t) * 4.0))
            })
            .collect()
    })
    .collect();
    Lakeside {
        jetties,
        boathouse,
        restaurant,
        terrace,
        beach,
        sunbathers,
        swimmers,
        path,
        benches,
        boats,
        beached,
        rink,
        huts,
        holes,
        tracks,
        footpaths,
    }
}

static LAKESIDE: OnceLock<Lakeside> = OnceLock::new();

/// The lakeside, if the place has it: the Alpine Valley does, in every season.
pub fn lakeside() -> Option<&'static Lakeside> {
    terrain::alpine().then(|| LAKESIDE.get_or_init(|| terrain::laying_out(lay_out)))
}

/// The restaurant: a chalet on the shore.
pub fn buildings() -> Vec<Building> {
    let Some(l) = lakeside() else { return vec![] };
    let r = l.restaurant;
    let foot = r.corners().iter().map(|c| terrain::ground_height(c.x, c.y)).fold(f32::MAX, f32::min);
    vec![Building {
        center: Vec3::new(r.centre.x, foot + RESTAURANT_SIZE.y / 2.0, r.centre.y),
        size: RESTAURANT_SIZE,
        yaw: r.yaw,
        roof: Roof::Gable(38.0),
        look: Look::Chalet,
    }]
}

/// How far the forest keeps back here: 1 on the restaurant, its terrace and the lawn and beach,
/// falling to 0 a little way off.
pub fn clearing(x: f32, z: f32) -> f32 {
    let Some(l) = lakeside() else { return 0.0 };
    let p = Vec2::new(x, z);
    // A quick way out: the lawn is all within this of the restaurant.
    if p.distance(l.restaurant.centre) > 90.0 {
        return 0.0;
    }
    let near = |c: &CarPark, m: f32| if c.contains(p, m) { 1.0f32 } else { 0.0 };
    let lawn = l.path.iter().map(|q| 1.0 - terrain::smoothstep(6.0, 12.0, q.distance(p))).fold(0.0, f32::max);
    near(&l.restaurant, 8.0).max(near(&l.terrace, 6.0)).max(lawn)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terrain::{ground_height, is_water};

    fn l() -> &'static Lakeside {
        lakeside().expect("the Alpine Valley has its lakeside")
    }

    fn wet(p: Vec2) -> bool {
        is_water(p.x, p.y)
    }

    fn clear_of_the_approaches(p: Vec2) -> bool {
        p.x < WEST_OF && (p.x.abs() > 150.0 || p.y.abs() > 400.0)
    }

    /// Everything we put by the lake, as points.
    fn everything() -> Vec<Vec2> {
        let l = l();
        let mut all: Vec<Vec2> = vec![];
        for j in &l.jetties {
            all.extend([j.from, j.to]);
        }
        for c in [l.boathouse, l.restaurant, l.terrace, l.rink] {
            all.extend(c.corners());
        }
        all.extend(l.beach.iter().map(|b| b.0));
        all.extend(l.sunbathers.iter().map(|s| s.at));
        all.extend(l.swimmers.iter().copied());
        all.extend(l.path.iter().copied());
        all.extend(l.benches.iter().map(|s| s.at));
        all.extend(l.boats.iter().map(|b| b.at));
        all.extend(l.beached.iter().map(|s| s.at));
        all.extend(l.huts.iter().map(|s| s.at));
        all.extend(l.holes.iter().copied());
        all.extend(l.tracks.iter().flatten().copied());
        all.extend(l.footpaths.iter().flatten().copied());
        all
    }

    #[test]
    fn nothing_on_the_runway_or_its_approaches() {
        for p in everything() {
            assert!(clear_of_the_approaches(p), "on the approach at {p}");
            assert!(!terrain::is_runway(p.x, p.y));
        }
        // Drifting boats wander up to 8 m off their spot.
        for b in &l().boats {
            assert!(b.at.x + 8.0 < WEST_OF, "a boat drifts onto the approach from {}", b.at);
        }
    }

    #[test]
    fn the_jetties_reach_from_the_shore_out_over_the_water() {
        assert!(l().jetties.len() >= 2);
        for j in &l().jetties {
            assert!(!wet(j.from), "a jetty starts in the water at {}", j.from);
            assert!(wet(j.to), "a jetty ends on land at {}", j.to);
            assert!(WATER_LEVEL - ground_height(j.to.x, j.to.y) > 0.8, "a jetty ends in the shallows");
            assert!(j.from.distance(j.to) > 15.0);
        }
    }

    #[test]
    fn the_boathouse_stands_over_the_water_from_the_shore() {
        let b = l().boathouse;
        let wet_corners = b.corners().iter().filter(|c| wet(**c)).count();
        assert_eq!(wet_corners, 4, "the boathouse's lake end and sides are over the water");
        // Its back is at the water's edge: a step from the shore.
        let back = b.to_world(Vec2::new(-b.half.x - 2.5, 0.0));
        assert!(!wet(back), "the boathouse's back is far out at {back}");
    }

    #[test]
    fn the_boats_float_on_open_water() {
        let l = l();
        assert!(l.boats.iter().filter(|b| b.drifting).count() >= 2);
        assert!(l.boats.iter().any(|b| b.kind == BoatKind::Pedal));
        for b in &l.boats {
            for d in [Vec2::ZERO, Vec2::X * 2.0, -Vec2::X * 2.0, Vec2::Y, -Vec2::Y] {
                let p = b.at + d;
                assert!(WATER_LEVEL - ground_height(p.x, p.y) > 0.4, "a boat aground at {p}");
            }
            for j in &l.jetties {
                let d = seg_dist(b.at, j.from, j.to);
                assert!(d > 1.6, "a boat in a jetty at {}", b.at);
            }
        }
    }

    fn seg_dist(p: Vec2, a: Vec2, b: Vec2) -> f32 {
        let t = ((p - a).dot(b - a) / (b - a).length_squared()).clamp(0.0, 1.0);
        p.distance(a.lerp(b, t))
    }

    #[test]
    fn the_rink_and_the_huts_are_out_on_the_ice() {
        let l = l();
        for c in l.rink.corners() {
            assert!(terrain::lake_factor(c.x, c.y) < 0.85, "the rink runs ashore at {c}");
        }
        assert!(l.huts.len() >= 3);
        for p in l.huts.iter().map(|h| h.at).chain(l.holes.iter().copied()) {
            assert!(terrain::lake_factor(p.x, p.y) < 0.85, "a hut or hole near the shore at {p}");
            assert!(!l.rink.contains(p, 4.0), "a hut on the rink at {p}");
        }
        for (i, a) in l.huts.iter().enumerate() {
            for b in &l.huts[i + 1..] {
                assert!(a.at.distance(b.at) > 12.0, "huts on top of each other");
            }
        }
    }

    #[test]
    fn footpaths_lead_from_the_shore_out_to_the_rink_and_a_hut() {
        let l = l();
        let ends = |f: &Vec<Vec2>| (f[0], *f.last().unwrap());
        let from_shore = l.footpaths.iter().filter(|f| !wet(ends(f).0) && l.rink.contains(ends(f).1, 1.5)).count();
        assert!(from_shore >= 2, "{from_shore} paths from the shore to the rink");
        assert!(
            l.footpaths.iter().any(|f| l.rink.contains(ends(f).0, 1.5) && l.huts.iter().any(|h| h.at == ends(f).1)),
            "no path from the rink to a hut"
        );
        for f in &l.footpaths {
            for w in f.windows(2) {
                assert!(w[0].distance(w[1]) < 4.0, "a footpath jumps");
            }
        }
    }

    #[test]
    fn sunbathers_lie_on_the_beach_and_swimmers_swim() {
        let l = l();
        for s in &l.sunbathers {
            assert!(!wet(s.at), "a sunbather in the water at {}", s.at);
            let up = ground_height(s.at.x, s.at.y) - WATER_LEVEL;
            assert!((0.0..1.5).contains(&up), "a sunbather {up} m above the water");
        }
        for p in &l.swimmers {
            assert!(WATER_LEVEL - ground_height(p.x, p.y) > 1.0, "a swimmer in the shallows at {p}");
        }
    }

    #[test]
    fn the_path_the_benches_and_the_restaurant_are_on_dry_land() {
        let l = l();
        // (Where it crosses the stream, on its footbridge.)
        let bridged = |p: &Vec2| crate::stream::deck(p.x, p.y, 0.5).is_some();
        for p in l.path.iter().filter(|p| !bridged(p)).chain(l.benches.iter().map(|b| &b.at)) {
            assert!(!wet(*p), "the path in the water at {p}");
        }
        for c in l.restaurant.corners().into_iter().chain(l.terrace.corners()).chain(l.beached.iter().map(|b| b.at)) {
            assert!(!wet(c), "in the water at {c}");
            assert!(ground_height(c.x, c.y) - WATER_LEVEL < 3.0, "up the hill at {c}");
        }
        // The path keeps off the terrace and the restaurant.
        for p in &l.path {
            assert!(!l.terrace.contains(*p, 1.0) && !l.restaurant.contains(*p, 1.0), "the path through the terrace");
        }
    }

    #[test]
    fn the_forest_keeps_off_the_restaurant_and_the_lawn() {
        let l = l();
        let trees = terrain::trees();
        for t in &trees {
            let p = Vec2::new(t.pos.x, t.pos.z);
            assert!(!l.restaurant.contains(p, 3.0), "a tree in the restaurant at {p}");
            assert!(!l.terrace.contains(p, 3.0), "a tree on the terrace at {p}");
            for s in &l.sunbathers {
                assert!(s.at.distance(p) > 4.0, "a tree on the beach at {p}");
            }
        }
        let b = &buildings()[0];
        assert!(b.center.y - b.size.y / 2.0 > WATER_LEVEL, "the restaurant stands in the lake");
    }
}
