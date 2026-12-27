//! The town and the marina of a real place, put on its ground from the pack's boxes
//! (`visualization_mappack::town`): what the renderer draws and the physics runs into.

use crate::terrain::{Building, Look, Roof, block};
use glam::{Vec2, Vec3};
use simulation_physics::{Obstacle, Shape};
use std::collections::HashMap;
pub use visualization_mappack::Use;
use visualization_mappack::{PackBoat, PackBox, PackBuilding, PackDock};

/// A box of a building, on its foundation.
#[derive(Clone, Copy, Debug)]
pub struct TownBuilding {
    /// From the lowest ground at its corners up to the ridge.
    pub body: Building,
    /// The height of its ground floor, the same for all of a building's boxes (world y).
    pub floor: f32,
    pub used: Use,
    /// Of its gable, whose ridge is along the body's z (degrees). 0 is a flat roof.
    pub pitch: f32,
    pub group: u32,
}

/// A stretch of dock, its deck from `a` to `b`. A gangway goes down from the shore to the dock.
#[derive(Clone, Copy, Debug)]
pub struct Dock {
    pub a: Vec3,
    pub b: Vec3,
    pub width: f32,
    /// It floats. (Else it stands on piles.)
    pub floating: bool,
}

/// A moored boat.
#[derive(Clone, Copy, Debug)]
pub struct Boat {
    /// Its middle, on the water.
    pub pos: Vec3,
    pub length: f32,
    pub beam: f32,
    /// How high its deck is over the water (m).
    pub deck: f32,
    /// About +Y: 0 is a bow to the north (-z).
    pub yaw: f32,
    pub sail: bool,
}

impl Boat {
    /// How high a sailing boat's mast is over the water (m).
    pub fn mast(&self) -> Option<f32> {
        self.sail.then_some(1.0 + 1.22 * self.length)
    }

    /// Where the mast stands: a little before the middle.
    pub fn mast_foot(&self) -> Vec3 {
        self.pos + glam::Quat::from_rotation_y(self.yaw) * Vec3::NEG_Z * 0.08 * self.length
    }
}

/// How thick a dock's deck is (m).
pub const DECK: f32 = 0.45;

fn corners(b: &PackBox) -> [Vec2; 4] {
    let (s, c) = b.heading.to_radians().sin_cos();
    [(-0.5, -0.5), (-0.5, 0.5), (0.5, -0.5), (0.5, 0.5)].map(|(l, w)| {
        let (l, w) = (l * b.length, w * b.width);
        Vec2::new(b.east + l * s + w * c, -(b.north + l * c - w * s))
    })
}

/// The buildings on the ground: each building's boxes share a floor, and none hangs over a slope.
pub fn buildings(pack: &[PackBuilding], ground: impl Fn(f32, f32) -> f32) -> Vec<TownBuilding> {
    let mut floors: HashMap<u32, (f32, f32)> = HashMap::new();
    let under: Vec<[f32; 4]> = pack.iter().map(|b| corners(&b.shape).map(|p| ground(p.x, p.y))).collect();
    for (b, at) in pack.iter().zip(&under) {
        let area = b.shape.length * b.shape.width;
        let f = floors.entry(b.group).or_default();
        *f = (f.0 + area * at.iter().sum::<f32>() / 4.0, f.1 + area);
    }
    pack.iter()
        .zip(&under)
        .map(|(b, at)| {
            let s = &b.shape;
            let floor = floors[&b.group].0 / floors[&b.group].1.max(1e-3);
            let bottom = at.iter().fold(floor, |a, h| a.min(*h)) - 0.3;
            let top = floor + s.height;
            let body = Building {
                center: Vec3::new(s.east, 0.5 * (bottom + top), -s.north),
                // Long axis along local z, rotated by `yaw` (heading clockwise from north).
                size: Vec3::new(s.width, top - bottom, s.length),
                yaw: -s.heading.to_radians(),
                roof: if b.pitch > 0.0 { Roof::Gable(b.pitch) } else { Roof::Auto },
                look: Look::Plain,
            };
            TownBuilding { body, floor, used: b.used, pitch: b.pitch, group: b.group }
        })
        .collect()
}

pub fn docks(pack: &[PackDock], water: f32, ground: impl Fn(f32, f32) -> f32) -> Vec<Dock> {
    let ends = |b: &PackBox| {
        let (s, c) = b.heading.to_radians().sin_cos();
        [-0.5, 0.5].map(|t| Vec2::new(b.east + t * b.length * s, -(b.north + t * b.length * c)))
    };
    // Whether a floating dock is at `p`.
    let floats = |p: Vec2| {
        pack.iter().filter(|d| d.floating).any(|d| {
            let [a, b] = ends(&d.shape);
            let t = ((p - a).dot(b - a) / (b - a).length_squared().max(1e-3)).clamp(0.0, 1.0);
            p.distance(a + (b - a) * t) < d.shape.width / 2.0 + 1.5
        })
    };
    let floating_deck = pack.iter().find(|d| d.floating).map_or(0.55, |d| d.shape.height);
    pack.iter()
        .map(|d| {
            let [a, b] = ends(&d.shape).map(|p| {
                let deck = if !d.floating && floats(p) { floating_deck } else { d.shape.height };
                Vec3::new(p.x, (water + deck).max(ground(p.x, p.y) + 0.12), p.y)
            });
            Dock { a, b, width: d.shape.width, floating: d.floating }
        })
        .collect()
}

pub fn boats(pack: &[PackBoat], water: f32) -> Vec<Boat> {
    pack.iter()
        .map(|b| Boat {
            pos: Vec3::new(b.shape.east, water, -b.shape.north),
            length: b.shape.length,
            beam: b.shape.width,
            deck: b.shape.height,
            yaw: -b.shape.heading.to_radians(),
            sail: b.sail,
        })
        .collect()
}

/// The docks, the boats and their masts, to fly into.
pub fn obstacles(docks: &[Dock], boats: &[Boat]) -> Vec<Obstacle> {
    let mut out: Vec<Obstacle> = docks
        .iter()
        .map(|d| {
            let along = d.b - d.a;
            let size = Vec3::new(d.width, DECK, along.x.hypot(along.z));
            let deck = block((d.a + d.b) / 2.0 - Vec3::Y * DECK / 2.0, size, along.x.atan2(along.z));
            // One can fly under a pier on piles.
            Obstacle { bottom: deck.top - DECK, ..deck }
        })
        .collect();
    for b in boats {
        out.push(block(b.pos + Vec3::Y * b.deck / 2.0, Vec3::new(b.beam * 0.9, b.deck, b.length * 0.95), b.yaw));
        if let Some(high) = b.mast() {
            let (foot, water) = (b.mast_foot(), b.pos.y);
            out.push(Obstacle { pos: foot, radius: 0.2, top: water + high, bottom: water, shape: Shape::Solid });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(north: f32, east: f32, length: f32, width: f32, height: f32, heading: f32) -> PackBox {
        PackBox { north, east, length, width, height, heading }
    }

    #[test]
    fn a_building_on_a_slope_has_one_floor_and_does_not_hang_over_it() {
        // The ground rises 1 m in 10 towards the east.
        let slope = |x: f32, _z: f32| x * 0.1;
        let b = |shape, group| PackBuilding { shape, used: Use::House, pitch: 20.0, group };
        let all = [b(at(0.0, 0.0, 10.0, 20.0, 6.0, 0.0), 1), b(at(0.0, 20.0, 10.0, 20.0, 4.0, 0.0), 1)];
        let t = buildings(&all, slope);
        assert!((t[0].floor - 1.0).abs() < 1e-3 && t[0].floor == t[1].floor, "{t:?}");
        let (bottom, top) = (|b: &Building| b.center.y - b.size.y / 2.0, |b: &Building| b.center.y + b.size.y / 2.0);
        assert!(bottom(&t[0].body) <= -1.0, "its low corners are on the ground: {t:?}");
        assert!((top(&t[0].body) - 7.0).abs() < 1e-3 && (top(&t[1].body) - 5.0).abs() < 1e-3, "{t:?}");
    }

    #[test]
    fn a_box_turned_by_its_heading_has_its_length_along_it() {
        // 30 m long towards the east.
        let far = corners(&at(0.0, 0.0, 30.0, 4.0, 1.0, 90.0));
        assert!(far.iter().all(|p| (p.x.abs() - 15.0).abs() < 1e-3 && (p.y.abs() - 2.0).abs() < 1e-3), "{far:?}");
        let d = docks(&[PackDock { shape: at(0.0, 0.0, 30.0, 4.0, 0.5, 90.0), floating: true }], -3.0, |_, _| -9.0);
        assert!((d[0].b - Vec3::new(15.0, -2.5, 0.0)).length() < 1e-3, "{d:?}");
    }

    #[test]
    fn a_gangway_goes_from_the_shore_down_to_the_dock() {
        let shore = |_x: f32, z: f32| if z < -20.0 { 1.0 } else { -9.0 };
        let d = docks(
            &[
                PackDock { shape: at(16.0, 0.0, 12.0, 2.0, 4.0, 0.0), floating: false },
                PackDock { shape: at(9.0, 0.0, 40.0, 2.0, 0.5, 90.0), floating: true },
            ],
            -3.0,
            shore,
        );
        assert!((d[0].a.y + 2.5).abs() < 1e-3 && (d[0].b.y - 1.12).abs() < 1e-3, "{d:?}");
    }

    #[test]
    fn a_boat_its_mast_and_its_dock_are_solid_and_a_pier_can_be_flown_under() {
        let b = boats(&[PackBoat { shape: at(10.0, 5.0, 10.0, 3.0, 1.1, 90.0), sail: true }], -3.0);
        let d = docks(&[PackDock { shape: at(0.0, 0.0, 30.0, 4.0, 4.0, 0.0), floating: false }], -3.0, |_, _| -9.0);
        let o = obstacles(&d, &b);
        assert_eq!(o.len(), 3);
        assert!((o[0].top - 1.0).abs() < 1e-3 && o[0].bottom > 0.0, "{:?}", o[0]);
        assert!((o[1].top + 1.9).abs() < 1e-3, "{:?}", o[1]);
        // The bow is to the east, the mast a little before the middle.
        assert!(o[2].pos.x > 5.2 && (o[2].pos.z + 10.0).abs() < 1e-3 && o[2].top > 9.0, "{:?}", o[2]);
    }
}
