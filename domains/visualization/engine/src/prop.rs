//! Propeller blades: two or three (what the aircraft's motors say), pitched so that the way the
//! prop turns pushes the air back, and growing out of their hub.

use crate::mesh_util::GeoBuilder;
use bevy::prelude::*;
use std::f32::consts::TAU;

/// A propeller's size (m).
#[derive(Clone, Copy, Debug)]
pub struct Prop {
    pub radius: f32,
    /// The hub's radius: the blades start inside it.
    pub hub: f32,
    /// How far it would screw itself forward in a turn.
    pub pitch: f32,
    /// The blades' widest.
    pub chord: f32,
    pub blades: u8,
}

/// How wide a blade is along its length, as a fraction of its chord: narrow where it leaves the
/// hub, a paddle further out, and round at the tip.
const PLANFORM: [(f32, f32); 11] = [
    (0.0, 0.40),
    (0.10, 0.46),
    (0.22, 0.66),
    (0.36, 0.88),
    (0.50, 0.99),
    (0.64, 1.0),
    (0.78, 0.93),
    (0.88, 0.80),
    (0.94, 0.63),
    (0.98, 0.40),
    (1.0, 0.12),
];

/// The blades round the Z axis, thrusting towards -Z, for a prop that turns about +Z by `turn` (1
/// or -1). The first lies along +X.
pub fn blades(p: &Prop, turn: f32) -> Mesh {
    // In millimetres: `GeoBuilder` leaves out the triangles that are too small.
    let mut b = GeoBuilder::default();
    let mm = 1000.0;
    let start = 0.8 * p.hub * mm;
    let across = 6;
    for k in 0..p.blades {
        let round = Quat::from_rotation_z(k as f32 / p.blades as f32 * TAU);
        let mut last: Option<Vec<u32>> = None;
        for (u, wide) in PLANFORM {
            let r = start + (p.radius * mm - start) * u;
            let chord = p.chord * mm * wide;
            // The angle that screws it forward by the pitch in a turn.
            let (sin, cos) = (p.pitch * mm / (TAU * r)).atan().sin_cos();
            let row: Vec<u32> = (0..=across)
                .map(|i| {
                    // From the trailing edge to the leading one, bowed towards the thrust.
                    let t = i as f32 / across as f32;
                    let (along, bow) = ((t - 0.5) * chord, 0.28 * chord * t * (1.0 - t));
                    let ahead = along * sin + bow * cos;
                    b.vert(round * Vec3::new(r, turn * (along * cos - bow * sin), -ahead), Vec2::new(t, u))
                })
                .collect();
            if let Some(last) = last {
                for i in 0..across {
                    b.quad(last[i], last[i + 1], row[i + 1], row[i], Vec3::NEG_Z);
                }
            }
            last = Some(row);
        }
    }
    b.build().scaled_by(Vec3::splat(1.0 / mm))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) fn points(m: &Mesh) -> Vec<Vec3> {
        let p = m.attribute(Mesh::ATTRIBUTE_POSITION).and_then(|a| a.as_float3()).expect("positions");
        p.iter().map(|p| Vec3::from_array(*p)).collect()
    }

    fn props() -> [Prop; 3] {
        let p = |radius, hub, pitch, chord, blades| Prop { radius, hub, pitch, chord, blades };
        [p(0.0155, 0.0023, 0.019, 0.0058, 3), p(0.0381, 0.006, 0.076, 0.0135, 3), p(0.056, 0.0105, 0.1, 0.012, 2)]
    }

    /// The points of blade `i`, turned to lie along +X.
    fn blade(m: &Mesh, p: &Prop, i: u8) -> Vec<Vec3> {
        let each = TAU / f32::from(p.blades);
        let back = Quat::from_rotation_z(-each * f32::from(i));
        points(m).into_iter().map(|q| back * q).filter(|q| q.y.atan2(q.x).abs() < 0.5 * each).collect()
    }

    #[test]
    fn a_prop_has_as_many_blades_as_its_motor_says_each_as_long_as_the_prop() {
        for p in props() {
            let m = blades(&p, 1.0);
            for i in 0..p.blades {
                let tip = blade(&m, &p, i).iter().map(|q| q.x).fold(0.0, f32::max);
                assert!((tip - p.radius).abs() < 0.03 * p.radius, "{p:?}: blade {i} reaches {tip}");
            }
        }
    }

    /// No gap between the hub and the blades: they float otherwise.
    #[test]
    fn the_blades_grow_out_of_the_hub() {
        for p in props() {
            let root = points(&blades(&p, 1.0)).iter().map(|q| q.truncate().length()).fold(1.0, f32::min);
            assert!(root < p.hub, "{p:?}: the blades start at {root}");
        }
    }

    /// Whichever way it turns, every blade's leading edge is ahead (-Z) of its trailing edge.
    #[test]
    fn every_blade_pushes_the_air_back() {
        for p in props() {
            for turn in [1.0, -1.0] {
                let m = blades(&p, turn);
                for i in 0..p.blades {
                    let mid = blade(&m, &p, i).into_iter().filter(|q| q.x > 0.4 * p.radius && q.x < 0.8 * p.radius);
                    let slope: f32 = mid.map(|q| q.y * turn * -q.z).sum();
                    assert!(slope > 0.0, "{p:?} turning {turn}: blade {i} pushes the wrong way");
                }
            }
        }
    }
}
