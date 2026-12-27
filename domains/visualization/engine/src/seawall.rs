//! The sea wall of a real place: broken rock, a metre or two across, tipped down the bank into the
//! water. Each boulder is a lump of twenty flat faces, dark where the tide wets it, and all of them
//! are one material.

use crate::facade::{mix, unit};
use crate::painted::Painted;
use crate::terrain;
use bevy::prelude::*;

/// The side of the tiles the wall is cut into (m).
const TILE: f32 = 128.0;
/// How high over the water a boulder is wet (m).
const WET: f32 = 0.7;
/// How much rock the texture shows (m).
const GRAIN: f32 = 2.5;

/// The corners of an icosahedron, and its faces, counter-clockwise from outside.
fn lump() -> ([Vec3; 12], [[usize; 3]; 20]) {
    let g = std::f32::consts::GOLDEN_RATIO;
    let p = [
        [-1.0, g, 0.0],
        [1.0, g, 0.0],
        [-1.0, -g, 0.0],
        [1.0, -g, 0.0],
        [0.0, -1.0, g],
        [0.0, 1.0, g],
        [0.0, -1.0, -g],
        [0.0, 1.0, -g],
        [g, 0.0, -1.0],
        [g, 0.0, 1.0],
        [-g, 0.0, -1.0],
        [-g, 0.0, 1.0],
    ];
    #[rustfmt::skip]
    let f = [
        [0, 11, 5], [0, 5, 1], [0, 1, 7], [0, 7, 10], [0, 10, 11], [1, 5, 9], [5, 11, 4], [11, 10, 2], [10, 7, 6],
        [7, 1, 8], [3, 9, 4], [3, 4, 2], [3, 2, 6], [3, 6, 8], [3, 8, 9], [4, 9, 5], [2, 4, 11], [6, 2, 10],
        [8, 6, 7], [9, 8, 1],
    ];
    (p.map(|p| Vec3::from_array(p).normalize()), f)
}

/// Adds a boulder of about `radius` round `middle`.
pub fn boulder(out: &mut Painted, middle: Vec3, radius: f32, water: f32, seed: u32) {
    let r = |k: u32| unit(mix(seed, k));
    let (corners, faces) = lump();
    let turn = Quat::from_euler(EulerRot::YXZ, r(1) * 6.3, (r(2) - 0.5) * 0.7, (r(3) - 0.5) * 0.7);
    let shape = Vec3::new(0.85 + 0.4 * r(4), 0.6 + 0.3 * r(5), 0.75 + 0.35 * r(6)) * radius;
    // Broken, not round: every corner pushed in or out.
    let p: [Vec3; 12] =
        std::array::from_fn(|k| middle + turn * (corners[k] * shape * (0.80 + 0.34 * r(10 + k as u32))));
    let light = 0.17 + 0.17 * r(7);
    let tan = 0.10 * r(8);
    for (k, f) in faces.iter().enumerate() {
        let q = f.map(|i| p[i]);
        let normal = (q[1] - q[0]).cross(q[2] - q[0]).normalize_or(Vec3::Y);
        // Nothing sees what lies on the ground.
        if normal.y < -0.55 {
            continue;
        }
        let high = (q[0].y + q[1].y + q[2].y) / 3.0 - water;
        let wet = 1.0 - 0.6 * (1.0 - high / WET).clamp(0.0, 1.0);
        let c = light * (0.9 + 0.2 * r(30 + k as u32)) * wet;
        // The grain, laid on from the side the face looks to.
        let n = normal.abs();
        let uv = q.map(|p| {
            let p = if n.y > n.x.max(n.z) {
                p.xz()
            } else if n.x > n.z {
                p.zy()
            } else {
                p.xy()
            };
            p / GRAIN
        });
        out.face(&q, &uv, [c * (1.0 + tan), c, c * (0.97 - 1.4 * tan)]);
    }
}

/// Cracks, grit and blotches, bright on the whole: the boulders have their own colours.
fn grain() -> Image {
    crate::mesh_util::texture(256, |u, v| {
        // The same at both edges.
        let noise = |k: f32, o: f32| {
            let at = |u: f32, v: f32| terrain::fbm(u * k + o, v * k + o, 4);
            let (a, b) =
                (at(u, v) * (1.0 - u) + at(u - 1.0, v) * u, at(u, v - 1.0) * (1.0 - u) + at(u - 1.0, v - 1.0) * u);
            a * (1.0 - v) + b * v
        };
        let crack = 1.0 - ((noise(5.0, 3.0) - 0.5).abs() * 22.0).min(1.0);
        let c = 0.72 + 0.9 * (noise(28.0, 9.0) - 0.5) + 0.8 * (noise(4.0, 17.0) - 0.5) - 0.30 * crack;
        [c.clamp(0.2, 1.0); 3]
    })
}

pub fn spawn_seawall(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    images: &mut Assets<Image>,
) {
    let Some(site) = terrain::real() else { return };
    let mut all = Painted::default();
    for (i, (middle, radius)) in site.rocks.iter().enumerate() {
        boulder(&mut all, *middle, *radius, site.water_level, mix(i as u32, 8081));
    }
    let mat = materials.add(StandardMaterial {
        base_color_texture: Some(images.add(grain())),
        perceptual_roughness: 0.95,
        reflectance: 0.25,
        ..default()
    });
    all.spawn(commands, meshes, &mat, TILE, "sea wall");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_boulder_is_a_closed_lump_of_its_size_and_dark_at_the_water() {
        let (corners, faces) = lump();
        for f in faces {
            let q = f.map(|i| corners[i]);
            assert!((q[1] - q[0]).cross(q[2] - q[0]).dot(q[0]) > 0.0, "{f:?} looks inwards");
        }
        for seed in 0..50 {
            let (mut dry, mut wet) = (Painted::default(), Painted::default());
            let middle = Vec3::new(3.0, 5.0, -7.0);
            boulder(&mut dry, middle, 1.2, -10.0, seed);
            boulder(&mut wet, middle, 1.2, 5.0, seed);
            let far = |p: &[f32; 3]| Vec3::from(*p).distance(middle);
            assert!(dry.pos.iter().all(|p| far(p) < 1.2 * 1.5) && dry.pos.iter().any(|p| far(p) > 0.8));
            assert!((10..=20).contains(&(dry.idx.len() / 3)));
            let mean = |p: &Painted| p.colour.iter().map(|c| c[1]).sum::<f32>() / p.colour.len() as f32;
            assert!(mean(&wet) < 0.9 * mean(&dry));
        }
    }
}
