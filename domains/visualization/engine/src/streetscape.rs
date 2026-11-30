//! The town's streets, beyond their paving (`terrain_render` paints that): the cars in the car
//! park by the lift, and in winter the banks of snow that the plough leaves along both edges of
//! every street.

use crate::mesh_util::GeoBuilder;
use crate::model::rt;
use bevy::prelude::*;
use visualization_world::village::{self, STREET_HALF_WIDTH};

/// How far out from the middle of a street the crest of its snow bank runs, and how high and wide
/// the bank is (m).
const BANK_OUT: f32 = STREET_HALF_WIDTH + 1.4;
const BANK_HIGH: f32 = 0.6;
const BANK_HALF_WIDTH: f32 = 0.9;
/// The banks are drawn from points this far apart along the street (m).
const BANK_STEP: f32 = 2.0;

/// A car's meshes, in its own frame (length along x, standing on y = 0): the body, the cabin
/// (glass, dark), and in winter the snow on its roof.
pub struct CarParts {
    pub body: Mesh,
    pub cabin: Mesh,
    pub snow: Option<Mesh>,
}

/// A box from `lo` to `hi`.
fn block(g: &mut GeoBuilder, lo: Vec3, hi: Vec3) {
    let c = (lo + hi) / 2.0;
    let p = |a: bool, b: bool, d: bool| {
        Vec3::new(if a { hi.x } else { lo.x }, if b { hi.y } else { lo.y }, if d { hi.z } else { lo.z })
    };
    let faces: [[(bool, bool, bool); 4]; 6] = [
        [(false, false, false), (true, false, false), (true, true, false), (false, true, false)],
        [(false, false, true), (true, false, true), (true, true, true), (false, true, true)],
        [(false, false, false), (false, false, true), (false, true, true), (false, true, false)],
        [(true, false, false), (true, false, true), (true, true, true), (true, true, false)],
        [(false, false, false), (true, false, false), (true, false, true), (false, false, true)],
        [(false, true, false), (true, true, false), (true, true, true), (false, true, true)],
    ];
    for f in faces {
        let q = f.map(|(a, b, d)| p(a, b, d));
        let mid = (q[0] + q[1] + q[2] + q[3]) / 4.0;
        let ids: Vec<u32> = q.iter().map(|v| g.vert(*v, Vec2::ZERO)).collect();
        g.quad(ids[0], ids[1], ids[2], ids[3], mid - c);
    }
}

/// A plain hatchback, 4.4 m by 1.8 m and 1.5 m high, its cabin a little back of the middle.
pub fn car_parts(snow: bool) -> CarParts {
    let mut body = GeoBuilder::default();
    block(&mut body, Vec3::new(-2.2, 0.18, -0.9), Vec3::new(2.2, 0.92, 0.9));
    let mut cabin = GeoBuilder::default();
    block(&mut cabin, Vec3::new(-1.55, 0.92, -0.8), Vec3::new(0.95, 1.45, 0.8));
    let snow = snow.then(|| {
        let mut g = GeoBuilder::default();
        block(&mut g, Vec3::new(-1.5, 1.45, -0.76), Vec3::new(0.9, 1.53, 0.76));
        block(&mut g, Vec3::new(-2.15, 0.92, -0.86), Vec3::new(-1.6, 0.97, 0.86));
        g.build()
    });
    CarParts { body: body.build(), cabin: cabin.build(), snow }
}

/// The lines along which the snow banks run: along each edge of every street, broken where the
/// edge crosses paving (a junction, the square, the car park) or a house.
pub fn bank_lines() -> Vec<Vec<Vec3>> {
    let Some(v) = village::village() else { return vec![] };
    let mut lines = vec![];
    for street in polylines(&v.streets) {
        // Points every BANK_STEP along the street, and the way out from it at each.
        let mut along: Vec<(Vec2, Vec2)> = vec![];
        for w in street.windows(2) {
            let (a, b) = (w[0], w[1]);
            let n = (a.distance(b) / BANK_STEP).ceil().max(1.0) as usize;
            for k in 0..n {
                along.push((a.lerp(b, k as f32 / n as f32), Vec2::ZERO));
            }
        }
        along.push((*street.last().unwrap(), Vec2::ZERO));
        for i in 0..along.len() {
            let ahead = along[(i + 1).min(along.len() - 1)].0 - along[i.saturating_sub(1)].0;
            let d = ahead.normalize_or_zero();
            along[i].1 = Vec2::new(-d.y, d.x);
        }
        for side in [-1.0f32, 1.0] {
            let mut line: Vec<Vec3> = vec![];
            for &(m, out) in &along {
                let p = m + out * side * BANK_OUT;
                let clear = [-BANK_HALF_WIDTH, 0.0, BANK_HALF_WIDTH].iter().all(|&d| {
                    let q = p + out * side * d;
                    village::paved(q.x, q.y) < 0.2 && !village::indoors(q.x, q.y)
                });
                if clear {
                    line.push(Vec3::new(p.x, crate::terrain::ground_height(p.x, p.y), p.y));
                } else if line.len() > 1 {
                    lines.push(std::mem::take(&mut line));
                } else {
                    line.clear();
                }
            }
            if line.len() > 1 {
                lines.push(line);
            }
        }
    }
    lines
}

/// The street segments joined end to end into polylines (a curved road is many short segments).
fn polylines(segments: &[(Vec2, Vec2)]) -> Vec<Vec<Vec2>> {
    let mut out: Vec<Vec<Vec2>> = vec![];
    for &(a, b) in segments {
        match out.last_mut() {
            Some(line) if line.last().is_some_and(|&end| end.distance(a) < 0.01) => line.push(b),
            _ => out.push(vec![a, b]),
        }
    }
    out
}

/// The banks as one mesh: a low rounded ridge along each line.
fn bank_mesh(lines: &[Vec<Vec3>]) -> Mesh {
    let mut g = GeoBuilder::default();
    // The ridge's section, out from its crest: (across, up).
    let section = [(-1.0, 0.0), (-0.55, 0.75), (0.0, 1.0), (0.55, 0.75), (1.0, 0.0)];
    for line in lines {
        let mut prev: Option<Vec<u32>> = None;
        for (i, &p) in line.iter().enumerate() {
            let along = (line[(i + 1).min(line.len() - 1)] - line[i.saturating_sub(1)]).normalize_or_zero();
            let across = Vec3::new(-along.z, 0.0, along.x).normalize_or_zero();
            let ring: Vec<u32> = section
                .iter()
                .map(|&(x, y)| {
                    let q = p + across * x * BANK_HALF_WIDTH;
                    let ground = crate::terrain::ground_height(q.x, q.z) - 0.05;
                    g.vert(Vec3::new(q.x, ground + y * BANK_HIGH, q.z), Vec2::ZERO)
                })
                .collect();
            if let Some(r) = &prev {
                for j in 0..section.len() - 1 {
                    g.quad(r[j], ring[j], ring[j + 1], r[j + 1], Vec3::Y);
                }
            }
            prev = Some(ring);
        }
    }
    g.build()
}

/// The cars in the car park, and in winter the snow banks along the streets.
pub fn spawn_streetscape(commands: &mut Commands, meshes: &mut Assets<Mesh>, materials: &mut Assets<StandardMaterial>) {
    let Some(v) = village::village() else { return };
    let winter = crate::environment::winter();
    let paint = [
        [0.03, 0.03, 0.035],
        [0.6, 0.6, 0.62],
        [0.8, 0.8, 0.8],
        [0.12, 0.12, 0.13],
        [0.04, 0.07, 0.16],
        [0.25, 0.03, 0.03],
        [0.05, 0.1, 0.07],
        [0.45, 0.4, 0.33],
    ]
    .map(|c| {
        materials.add(StandardMaterial {
            base_color: Color::srgb(c[0], c[1], c[2]),
            metallic: 0.15,
            perceptual_roughness: 0.3,
            ..default()
        })
    });
    let glass = materials.add(StandardMaterial {
        base_color: Color::srgb(0.03, 0.035, 0.04),
        perceptual_roughness: 0.1,
        reflectance: 0.6,
        ..default()
    });
    let snow = materials.add(StandardMaterial {
        base_color: Color::srgb(0.90, 0.92, 0.95),
        perceptual_roughness: 0.8,
        ..default()
    });
    let parts = car_parts(winter);
    let (body, cabin) = (meshes.add(parts.body), meshes.add(parts.cabin));
    let roof_snow = parts.snow.map(|m| meshes.add(m));
    for c in &v.cars {
        let at = Transform::from_translation(c.pos).with_rotation(Quat::from_rotation_y(c.yaw));
        commands.spawn(rt(body.clone(), paint[c.colour as usize % paint.len()].clone(), at));
        commands.spawn(rt(cabin.clone(), glass.clone(), at));
        if let Some(s) = &roof_snow {
            commands.spawn(rt(s.clone(), snow.clone(), at));
        }
    }
    if winter {
        commands.spawn((Name::new("snow banks"), rt(meshes.add(bank_mesh(&bank_lines())), snow, Transform::IDENTITY)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::mesh::VertexAttributeValues;

    fn points(m: &Mesh) -> Vec<Vec3> {
        match m.attribute(Mesh::ATTRIBUTE_POSITION) {
            Some(VertexAttributeValues::Float32x3(p)) => p.iter().map(|v| Vec3::from_array(*v)).collect(),
            _ => vec![],
        }
    }

    /// A car: about 4.4 m long (along its x) and 1.8 m wide, standing on the ground, 1.5 m high.
    #[test]
    fn a_car_is_the_size_of_a_car() {
        let c = car_parts(false);
        let all: Vec<Vec3> = [&c.body, &c.cabin].iter().flat_map(|m| points(m)).collect();
        let span = |f: fn(&Vec3) -> f32| {
            all.iter().map(f).fold(f32::MIN, f32::max) - all.iter().map(f).fold(f32::MAX, f32::min)
        };
        assert!((4.2..4.7).contains(&span(|p| p.x)), "{:.2} m long", span(|p| p.x));
        assert!((1.7..1.9).contains(&span(|p| p.z)), "{:.2} m wide", span(|p| p.z));
        let lo = all.iter().map(|p| p.y).fold(f32::MAX, f32::min);
        let hi = all.iter().map(|p| p.y).fold(f32::MIN, f32::max);
        assert!(lo >= 0.0 && (1.3..1.7).contains(&hi), "from {lo:.2} m to {hi:.2} m");
        assert!(c.snow.is_none(), "no snow in summer");
        assert!(car_parts(true).snow.is_some(), "snow on the roof in winter");
    }

    /// The plough leaves a bank of snow along each edge of the streets: never on the paving (a
    /// junction, the square, the car park), nor in a house.
    #[test]
    fn snow_banks_line_the_streets_and_keep_off_the_paving() {
        let banks = bank_lines();
        let length: f32 = banks.iter().map(|l| l.windows(2).map(|w| w[0].distance(w[1])).sum::<f32>()).sum();
        assert!(length > 2000.0, "{length:.0} m of banks");
        for p in banks.iter().flatten() {
            assert!(village::paved(p.x, p.z) < 0.2, "a bank on the paving at {p}");
            assert!(!village::indoors(p.x, p.z), "a bank in a house at {p}");
        }
    }
}
