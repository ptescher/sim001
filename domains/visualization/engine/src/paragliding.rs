//! The paragliders over the summer valley (`visualization_world::paragliding`): their wings, their
//! lines and their pilots, the windsocks at the launch and on the landing field, and the target
//! cross the pilots land on.
//!
//! A wing is the elliptical ram-air shape of a real paraglider: about eleven metres across, flat in
//! the middle and curving down to its tips, a thick aerofoil with its cells open at the leading
//! edge and the ribs pulling the cloth in between them, in bright two-tone colours. Its lines run
//! from the lower surface to the risers at the pilot's shoulders, and the pilot sits back in a pod
//! harness with the brakes in their hands. On the ground the wing lies in a crescent behind the
//! pilot until it comes up overhead, and after landing it lies in a heap until the pilot bags it.
//!
//! Where each one is is a function of the time (`paragliding::paragliders`); [`move_paragliders`]
//! puts them there every frame. They are only drawn: the drone flies through them. Nothing here
//! casts a shadow but the wings.

use crate::mesh_util::{GeoBuilder, texture};
use crate::model::rt;
use crate::people::{ellipsoid, limb};
use bevy::camera::visibility::VisibilityRange;
use bevy::light::NotShadowCaster;
use bevy::prelude::*;
use visualization_world::paragliding::{self as pg, GLIDERS, Glider, HANG, LINES, Wing};

/// The wing's span laid flat (m), its chord in the middle (m), its thickness (share of the chord)
/// and how many cells it has.
pub const SPAN: f32 = 11.2;
pub const CHORD: f32 = 2.6;
const THICK: f32 = 0.15;
const CELLS: usize = 32;
/// How far the tips curve down from the line across the middle: the curve tightens toward the
/// tips (rad of turn over the half span).
const ARC: f32 = 1.15;
/// Past these distances (m) the lines, the pilot and the wing are not drawn.
const LINES_TO: f32 = 250.0;
const PILOT_TO: f32 = 1500.0;
const WING_TO: f32 = 5000.0;

/// The wings' colours (sRGB): the main colour, the second, and the leading edge's.
const DESIGNS: [[[f32; 3]; 3]; GLIDERS] = [
    [[0.93, 0.18, 0.08], [0.98, 0.78, 0.10], [0.95, 0.95, 0.95]],
    [[0.10, 0.35, 0.85], [0.95, 0.95, 0.95], [0.98, 0.55, 0.05]],
    [[0.55, 0.85, 0.10], [0.08, 0.08, 0.10], [0.95, 0.95, 0.95]],
    [[0.95, 0.40, 0.65], [0.30, 0.10, 0.55], [0.98, 0.88, 0.20]],
    [[0.98, 0.62, 0.05], [0.05, 0.55, 0.65], [0.95, 0.95, 0.95]],
];

fn linear(c: [f32; 3]) -> [f32; 3] {
    c.map(|x| x.powf(2.2))
}

/// The wing's chord (m) at `s` (-1 at the left tip to 1 at the right): elliptical, the tips a
/// quarter of the middle.
pub fn chord(s: f32) -> f32 {
    CHORD * (1.0 - 0.93 * s * s).sqrt()
}

/// Where the leading edge is (m forward of the pilot) at `s`: swept back to the tips, the trailing
/// edge nearly straight.
pub fn leading_edge(s: f32) -> f32 {
    -0.68 * CHORD + 0.12 * CHORD * s * s + chord(s)
}

/// The middle of the wing's span at `s`, in the pilot's frame (facing +x, +z to the right, the
/// pilot's feet at the origin): curving down to the tips, its top [`LINES`] over the risers; and
/// the way out of its upper surface there (unit, in y and z).
pub fn arc(s: f32) -> (Vec3, Vec3) {
    // Integrate the curve from the middle out: its turn grows with the square of the way out.
    let half = SPAN / 2.0;
    let n = 64;
    let target = s.abs() * half;
    let (mut y, mut z, mut a) = (0.0f32, 0.0f32, 0.0f32);
    let turn = |a: f32| ARC * (0.45 * a / half + 0.55 * (a / half).powi(3));
    let da = target / n as f32;
    for k in 0..n {
        let mid = turn((k as f32 + 0.5) * da);
        z += mid.cos() * da;
        y -= mid.sin() * da;
        a += da;
    }
    let ang = turn(a);
    let side = s.signum();
    let up = Vec3::new(0.0, ang.cos(), side * ang.sin());
    (Vec3::new(0.0, HANG + LINES + y, side * z), up)
}

/// The aerofoil at `x` (0 at the leading edge to 1 at the trailing edge): the upper surface's and
/// the lower's height over the chord line, as shares of the chord.
fn aerofoil(x: f32) -> (f32, f32) {
    let t = THICK;
    let half = 5.0 * t * (0.2969 * x.sqrt() - 0.126 * x - 0.3516 * x * x + 0.2843 * x.powi(3) - 0.1036 * x.powi(4));
    let camber = 0.045 * if x < 0.4 { (0.8 * x - x * x) / 0.16 } else { (0.2 + 0.8 * x - x * x) / 0.36 };
    (camber + half, camber - half * 0.55)
}

/// The chordwise stations of the upper surface (leading edge to trailing edge).
const XS: [f32; 10] = [0.0, 0.02, 0.06, 0.13, 0.24, 0.38, 0.54, 0.7, 0.85, 1.0];

/// The wing inflated overhead, in the pilot's frame (see [`arc`]). Its texture's u runs along the
/// span, its v down the upper surface (0 to 0.5) and back along the lower (0.5 to 1).
pub fn wing() -> Mesh {
    let mut g = GeoBuilder::default();
    let stations = 2 * CELLS + 1;
    let mut rows: Vec<Vec<u32>> = vec![];
    for k in 0..stations {
        let s = k as f32 / (stations - 1) as f32 * 2.0 - 1.0;
        let (mid, up) = arc(s);
        let c = chord(s);
        let le = leading_edge(s);
        // The ribs pull the cloth in; between them the cells bulge.
        let rib = k % 2 == 0;
        let swell = if rib { 0.82 } else { 1.0 };
        let u = (k as f32 / (stations - 1) as f32).clamp(0.002, 0.998);
        let mut row = vec![];
        let point = |x: f32, h: f32| mid + Vec3::X * (le - x * c) + up * h * c;
        // Upper: leading edge to trailing edge.
        for (i, &x) in XS.iter().enumerate() {
            let (hu, _) = aerofoil(x);
            let hu = hu * if i == 0 { 1.0 } else { swell };
            row.push(g.vert(point(x, hu), Vec2::new(u, 0.5 * i as f32 / (XS.len() - 1) as f32)));
        }
        // Lower: trailing edge back to the leading edge (its own vertices: a sharp trailing edge).
        for (i, &x) in XS.iter().rev().enumerate() {
            let (_, hl) = aerofoil(x);
            let hl = if i == XS.len() - 1 { aerofoil(0.0).0 } else { hl * swell.sqrt() };
            row.push(g.vert(point(x, hl), Vec2::new(u, 0.5 + 0.5 * i as f32 / (XS.len() - 1) as f32)));
        }
        rows.push(row);
    }
    let n = rows[0].len();
    for k in 0..stations - 1 {
        let s = (k as f32 + 0.5) / (stations - 1) as f32 * 2.0 - 1.0;
        let (_, up) = arc(s);
        for i in 0..n - 1 {
            if i == XS.len() - 1 {
                continue;
            }
            let (a, b, c, d) = (rows[k][i], rows[k + 1][i], rows[k + 1][i + 1], rows[k][i + 1]);
            let out = if i < XS.len() { up } else { -up };
            // The nose faces forward.
            let out = if i == 0 || i + 2 >= n { Vec3::X } else { out };
            g.quad(a, b, c, d, out);
        }
    }
    // Close the tips.
    for (k, side) in [(0, -1.0f32), (stations - 1, 1.0)] {
        let row = &rows[k];
        for i in 1..XS.len() - 1 {
            let j = n - 1 - i;
            let (a, b, c, d) = (row[i], row[i + 1], row[j - 1], row[j]);
            g.quad(a, b, c, d, Vec3::Z * side);
        }
    }
    g.build()
}

/// The wing laid out on the grass behind the pilot in a crescent, its upper surface up, its
/// leading edge toward the pilot ([`LINES`] off) and crumpled a little. With `heap`, gathered in a
/// heap after landing instead.
pub fn laid_wing(heap: bool) -> Mesh {
    let mut g = GeoBuilder::default();
    let stations = CELLS + 1;
    let reach = if heap { 2.2 } else { LINES - 0.5 };
    let mut rows: Vec<Vec<u32>> = vec![];
    for k in 0..stations {
        let s = k as f32 / (stations - 1) as f32 * 2.0 - 1.0;
        let u = (k as f32 / (stations - 1) as f32).clamp(0.002, 0.998);
        let (spread, depth) = if heap { (0.45, 0.35) } else { (1.0, 1.0) };
        // Round the pilot: the crescent spans about 110 degrees.
        let a = s * 0.95 * spread;
        let dir = Vec2::new(-a.cos(), a.sin());
        let c = chord(s) * depth;
        let row = (0..5)
            .map(|i| {
                let f = i as f32 / 4.0;
                let r = reach + f * c;
                let p = dir * r;
                // On top of the grass it presses down; the heap bunched up in folds.
                let crumple = if heap {
                    0.35 + 0.45 * (k as f32 * 1.7 + i as f32 * 2.3).sin().abs()
                } else {
                    0.28 + 0.08 * (k as f32 * 2.1 + i as f32).sin().abs()
                };
                g.vert(Vec3::new(p.x, crumple, p.y), Vec2::new(u, 0.5 * f))
            })
            .collect();
        rows.push(row);
    }
    for k in 0..stations - 1 {
        for i in 0..4 {
            g.quad(rows[k][i], rows[k + 1][i], rows[k + 1][i + 1], rows[k][i + 1], Vec3::Y);
        }
    }
    g.build()
}

/// A cord from `a` to `b`, `w` thick: a thin three-sided prism.
fn cord(g: &mut GeoBuilder, a: Vec3, b: Vec3, w: f32) {
    let along = (b - a).normalize_or(Vec3::Y);
    let u = along.any_orthonormal_vector();
    let v = along.cross(u);
    let ring = |p: Vec3, g: &mut GeoBuilder| {
        [0.0f32, 2.094, 4.189].map(|t| g.vert(p + (u * t.cos() + v * t.sin()) * w * 0.5, Vec2::ZERO))
    };
    let (ra, rb) = (ring(a, g), ring(b, g));
    for i in 0..3 {
        let j = (i + 1) % 3;
        let out = (g.pos[ra[i] as usize] + g.pos[ra[j] as usize]) / 2.0 - a;
        g.quad(ra[i], ra[j], rb[j], rb[i], out);
    }
}

/// The lines, from the lower surface of the wing in four rows (A to C, and the brake lines at the
/// trailing edge) down to the risers at the pilot's shoulders: the upper lines from every other
/// rib meet in fours at cascades a third of the way down, and a main line runs on from each to
/// its riser. Thin cords, a couple of centimetres across: they are hard to see but close to.
pub fn lines() -> Mesh {
    let mut g = GeoBuilder::default();
    let w = 0.022;
    for side in [-1.0f32, 1.0] {
        let riser = Vec3::new(0.05, HANG + 0.45, side * 0.22);
        for x in [0.12, 0.38, 0.62, 0.97] {
            let tops: Vec<Vec3> = (1..=CELLS / 2)
                .step_by(2)
                .map(|k| {
                    let s = side * (k as f32 * 2.0 - 1.0) / CELLS as f32;
                    let s = s.clamp(-0.97, 0.97);
                    let (mid, up) = arc(s);
                    let c = chord(s);
                    let (_, hl) = aerofoil(x);
                    mid + Vec3::X * (leading_edge(s) - x * c) + up * hl * c
                })
                .collect();
            for group in tops.chunks(4) {
                let centre = group.iter().copied().sum::<Vec3>() / group.len() as f32;
                let knot = centre.lerp(riser, 0.35);
                for &t in group {
                    cord(&mut g, t, knot, w * 0.8);
                }
                cord(&mut g, knot, riser, w);
            }
        }
    }
    g.build()
}

/// The pilot in flight, in the same frame: sitting back in a pod harness, the legs out in front
/// inside it, the hands up at the brakes; the harness and the pod (`harness`), the jacket and arms
/// (`body`), the head and the helmet.
pub fn seated() -> (Mesh, Mesh, Mesh, Mesh) {
    let seat = HANG - 0.45;
    let mut harness = GeoBuilder::default();
    // The seat and back protector, and the pod round the legs.
    ellipsoid(&mut harness, Vec3::new(-0.05, seat + 0.05, 0.0), Vec3::new(0.32, 0.2, 0.24), Quat::IDENTITY);
    limb(&mut harness, Vec3::new(0.05, seat, 0.0), Vec3::new(1.1, seat - 0.05, 0.0), Vec2::new(0.2, 0.22));
    ellipsoid(
        &mut harness,
        Vec3::new(-0.2, seat + 0.35, 0.0),
        Vec3::new(0.14, 0.35, 0.22),
        Quat::from_rotation_z(-0.25),
    );
    let mut body = GeoBuilder::default();
    limb(&mut body, Vec3::new(-0.05, seat + 0.1, 0.0), Vec3::new(-0.12, seat + 0.62, 0.0), Vec2::new(0.15, 0.2));
    for side in [-1.0f32, 1.0] {
        let shoulder = Vec3::new(-0.1, seat + 0.6, side * 0.2);
        let elbow = Vec3::new(0.0, seat + 0.8, side * 0.3);
        let hand = Vec3::new(0.05, HANG + 0.55, side * 0.26);
        limb(&mut body, shoulder, elbow, Vec2::splat(0.055));
        limb(&mut body, elbow, hand, Vec2::splat(0.05));
    }
    let mut head = GeoBuilder::default();
    ellipsoid(&mut head, Vec3::new(-0.1, seat + 0.82, 0.0), Vec3::new(0.1, 0.12, 0.095), Quat::IDENTITY);
    let mut helmet = GeoBuilder::default();
    ellipsoid(&mut helmet, Vec3::new(-0.12, seat + 0.86, 0.0), Vec3::new(0.135, 0.12, 0.125), Quat::IDENTITY);
    (harness.build(), body.build(), head.build(), helmet.build())
}

/// The pilot on the ground, standing (facing +x, feet on y = 0): legs, jacket and arms, head and
/// helmet, and the harness on their back; `packed`, the rucksack with the wing in it instead.
pub fn standing(packed: bool) -> (Mesh, Mesh, Mesh, Mesh) {
    let b = crate::people::body();
    let mut legs = GeoBuilder::default();
    for side in [-1.0f32, 1.0] {
        let z = side * crate::people::HIP_SIDE;
        limb(&mut legs, Vec3::new(0.0, 0.88, z), Vec3::new(0.0, 0.06, z), Vec2::new(0.1, 0.095));
        ellipsoid(&mut legs, Vec3::new(0.04, 0.05, z), Vec3::new(0.13, 0.06, 0.07), Quat::IDENTITY);
    }
    let mut pack = GeoBuilder::default();
    if packed {
        ellipsoid(&mut pack, Vec3::new(-0.3, 1.15, 0.0), Vec3::new(0.22, 0.45, 0.25), Quat::IDENTITY);
    } else {
        ellipsoid(&mut pack, Vec3::new(-0.24, 1.05, 0.0), Vec3::new(0.14, 0.35, 0.22), Quat::IDENTITY);
    }
    let mut helmet = GeoBuilder::default();
    ellipsoid(&mut helmet, Vec3::new(0.0, 1.67, 0.0), Vec3::new(0.135, 0.12, 0.125), Quat::IDENTITY);
    (legs.build(), b.jacket, pack.build(), helmet.build())
}

/// A glider's wing's texture: the design's colours in bands along the span, the leading edge's
/// band and the cell inlets dark under it, the ribs' seams a shade darker, the lower surface a
/// little darker than the upper.
fn design(d: &[[f32; 3]; 3], k: usize) -> impl Fn(f32, f32) -> [f32; 3] {
    let (main, second, edge) = (linear(d[0]), linear(d[1]), linear(d[2]));
    move |u: f32, v: f32| {
        let s = (u * 2.0 - 1.0).abs();
        let upper = v < 0.5;
        let x = if upper { v * 2.0 } else { (1.0 - v) * 2.0 };
        // Bands: the second colour sweeping in from the tips, a stripe along the middle.
        let sweep = 0.55 + 0.25 * x - if k.is_multiple_of(2) { 0.0 } else { 0.15 };
        let mut c = if s > sweep { second } else { main };
        if upper && x < 0.12 {
            c = edge;
        }
        if k % 3 == 1 && (s - 0.2).abs() < 0.04 {
            c = edge;
        }
        // The seams of the ribs.
        let cell = (u * CELLS as f32).fract();
        let seam = (cell < 0.04 || cell > 0.96) as u8 as f32;
        let mut c = c.map(|x| x * (1.0 - 0.18 * seam));
        if !upper {
            c = c.map(|x| x * 0.85);
            // The open cells at the nose.
            if x < 0.05 {
                c = [0.02, 0.02, 0.025];
            }
        }
        c
    }
}

/// One glider's parts, by what they show.
#[derive(Component, Clone, Copy, PartialEq, Eq, Debug)]
pub enum Part {
    Wing,
    Laid,
    Heap,
    Lines,
    Seated,
    Standing,
    Packed,
}

/// A glider's root (at the pilot's feet, turned the way it goes and banked).
#[derive(Component)]
pub struct Paraglider(pub usize);

/// The paragliders, the windsocks and the target: in summer only.
pub fn spawn_paragliding(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    images: &mut Assets<Image>,
) {
    if crate::environment::winter() {
        return;
    }
    let Some(p) = pg::paragliding() else { return };
    let plain = |m: &mut Assets<StandardMaterial>, c: [f32; 3], rough: f32| {
        m.add(StandardMaterial { base_color: Color::srgb(c[0], c[1], c[2]), perceptual_roughness: rough, ..default() })
    };
    let wing = meshes.add(wing());
    let laid = meshes.add(laid_wing(false));
    let heap = meshes.add(laid_wing(true));
    let line_mesh = meshes.add(lines());
    let line_mat = materials.add(StandardMaterial {
        base_color: Color::srgb(0.3, 0.28, 0.26),
        perceptual_roughness: 0.8,
        ..default()
    });
    let s = seated();
    let seated = (meshes.add(s.0), meshes.add(s.1), meshes.add(s.2), meshes.add(s.3));
    let st = standing(false);
    let standing_parts = (meshes.add(st.0), meshes.add(st.1), meshes.add(st.2), meshes.add(st.3));
    let packed = meshes.add(standing(true).2);
    let harness = plain(materials, [0.08, 0.08, 0.1], 0.6);
    let trousers = plain(materials, [0.12, 0.12, 0.14], 0.8);
    let skin = plain(materials, [0.8, 0.62, 0.5], 0.6);
    let jackets = [[0.85, 0.1, 0.08], [0.1, 0.12, 0.2], [0.9, 0.9, 0.9], [0.1, 0.4, 0.7], [0.2, 0.5, 0.2]];
    let helmets = [[0.95, 0.95, 0.95], [0.95, 0.75, 0.05], [0.9, 0.2, 0.1], [0.08, 0.08, 0.1], [0.1, 0.5, 0.9]];
    let near = |d: f32| VisibilityRange::abrupt(0.0, d);
    for id in 0..p.flights.len() {
        let tex = images.add(texture(128, design(&DESIGNS[id % DESIGNS.len()], id)));
        let cloth = materials.add(StandardMaterial {
            base_color_texture: Some(tex),
            perceptual_roughness: 0.55,
            reflectance: 0.35,
            // Ripstop nylon lets some light through: a wing seen against the sun glows.
            diffuse_transmission: 0.25,
            ..default()
        });
        let jacket = plain(materials, jackets[id % jackets.len()], 0.7);
        let helmet = plain(materials, helmets[id % helmets.len()], 0.35);
        commands.spawn((Paraglider(id), Transform::default(), Visibility::Hidden)).with_children(|c| {
            c.spawn((rt(wing.clone(), cloth.clone(), Transform::IDENTITY), Part::Wing, near(WING_TO)));
            c.spawn((
                rt(laid.clone(), cloth.clone(), Transform::IDENTITY),
                Part::Laid,
                near(PILOT_TO),
                NotShadowCaster,
            ));
            c.spawn((
                rt(heap.clone(), cloth.clone(), Transform::from_xyz(-0.6, 0.0, 0.0)),
                Part::Heap,
                near(PILOT_TO),
                NotShadowCaster,
            ));
            c.spawn((
                rt(line_mesh.clone(), line_mat.clone(), Transform::IDENTITY),
                Part::Lines,
                near(LINES_TO),
                NotShadowCaster,
            ));
            for (m, mat) in [(&seated.0, &harness), (&seated.1, &jacket), (&seated.2, &skin), (&seated.3, &helmet)] {
                c.spawn((
                    rt(m.clone(), mat.clone(), Transform::IDENTITY),
                    Part::Seated,
                    near(PILOT_TO),
                    NotShadowCaster,
                ));
            }
            for (m, mat) in [(&standing_parts.0, &trousers), (&standing_parts.1, &jacket), (&standing_parts.3, &helmet)]
            {
                c.spawn((
                    rt(m.clone(), mat.clone(), Transform::IDENTITY),
                    Part::Standing,
                    near(PILOT_TO),
                    NotShadowCaster,
                ));
                c.spawn((
                    rt(m.clone(), mat.clone(), Transform::IDENTITY),
                    Part::Packed,
                    near(PILOT_TO),
                    NotShadowCaster,
                ));
            }
            c.spawn((
                rt(standing_parts.2.clone(), harness.clone(), Transform::IDENTITY),
                Part::Standing,
                near(PILOT_TO),
                NotShadowCaster,
            ));
            c.spawn((
                rt(packed.clone(), harness.clone(), Transform::IDENTITY),
                Part::Packed,
                near(PILOT_TO),
                NotShadowCaster,
            ));
        });
    }

    // The windsocks: a pole and an orange sock that turns with the wind (`field::update_windsock`).
    let pole = meshes.add(crate::mesh_util::finish(Cylinder::new(0.05, 6.0).mesh().build()));
    let pole_mat = materials.add(StandardMaterial {
        base_color: Color::srgb(0.75, 0.75, 0.77),
        metallic: 1.0,
        perceptual_roughness: 0.4,
        ..default()
    });
    let sock = meshes.add(crate::mesh_util::finish(
        ConicalFrustum { radius_top: 0.14, radius_bottom: 0.35, height: 2.2 }.mesh().build(),
    ));
    let orange = materials.add(StandardMaterial {
        base_color: Color::srgb(1.0, 0.36, 0.05),
        perceptual_roughness: 0.7,
        ..default()
    });
    for s in &p.socks {
        let h = crate::terrain::ground_height(s.x, s.y);
        commands.spawn((rt(pole.clone(), pole_mat.clone(), Transform::from_xyz(s.x, h + 3.0, s.y)), NotShadowCaster));
        commands
            .spawn((crate::field::Windsock, Transform::from_xyz(s.x, h + 5.85, s.y), Visibility::default()))
            .with_children(|c| {
                c.spawn((
                    rt(
                        sock.clone(),
                        orange.clone(),
                        Transform::from_xyz(0.0, 0.0, 1.1)
                            .with_rotation(Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2)),
                    ),
                    NotShadowCaster,
                ));
            });
    }
    // The target: an orange cross on the field where they land, pegged out on the grass.
    let f = &p.field;
    let t = p.circuit.target;
    let strip = meshes.add(crate::mesh_util::cuboid(Vec3::new(9.0, 0.03, 1.4)));
    for a in [std::f32::consts::FRAC_PI_4, -std::f32::consts::FRAC_PI_4] {
        let h = crate::terrain::ground_height(t.x, t.y);
        commands.spawn((
            rt(
                strip.clone(),
                orange.clone(),
                Transform::from_xyz(t.x, h + 0.03, t.y).with_rotation(Quat::from_rotation_y(f.yaw() + a)),
            ),
            NotShadowCaster,
        ));
    }
}

/// Where the wing is, for its state: overhead, coming up from behind the pilot, or on the grass.
fn wing_pose(w: Wing) -> Transform {
    match w {
        Wing::Rising(f) => {
            // Swung back about the risers and down to the grass behind.
            let pivot = Vec3::new(0.0, HANG, 0.0);
            let rot = Quat::from_rotation_z((1.0 - f).powf(1.3) * 1.45);
            Transform::from_translation(pivot - rot * pivot).with_rotation(rot)
        }
        _ => Transform::IDENTITY,
    }
}

/// Which parts show for a glider now.
fn shows(g: &Glider, part: Part) -> bool {
    let flying = matches!(g.wing, Wing::Flying | Wing::Rising(_));
    let on_ground = g.height() < 0.3;
    match part {
        Part::Wing | Part::Lines => flying,
        Part::Laid => g.wing == Wing::Laid,
        Part::Heap => g.wing == Wing::Down,
        Part::Seated => flying && !on_ground,
        Part::Standing => g.wing != Wing::Packed && (on_ground || !flying),
        Part::Packed => g.wing == Wing::Packed,
    }
}

/// Puts the paragliders where they are now.
pub fn move_paragliders(
    time: Res<Time>,
    mut roots: Query<(&Paraglider, &mut Transform, &mut Visibility, &Children)>,
    mut parts: Query<(&Part, &mut Transform, &mut Visibility), Without<Paraglider>>,
) {
    if roots.is_empty() {
        return;
    }
    let now = pg::paragliders(time.elapsed_secs());
    for (pid, mut at, mut vis, children) in &mut roots {
        let Some(g) = now.iter().find(|g| g.id == pid.0) else {
            *vis = Visibility::Hidden;
            continue;
        };
        *vis = Visibility::Inherited;
        *at = Transform::from_translation(g.pos)
            .with_rotation(Quat::from_rotation_y(g.yaw()) * Quat::from_rotation_x(g.bank));
        for &c in children {
            if let Ok((part, mut t, mut v)) = parts.get_mut(c) {
                *v = if shows(g, *part) { Visibility::Inherited } else { Visibility::Hidden };
                if *part == Part::Wing || *part == Part::Lines {
                    *t = wing_pose(g.wing);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::mesh::VertexAttributeValues;

    fn points(m: &Mesh) -> Vec<Vec3> {
        match m.attribute(Mesh::ATTRIBUTE_POSITION) {
            Some(VertexAttributeValues::Float32x3(v)) => v.iter().map(|p| Vec3::from_array(*p)).collect(),
            _ => panic!("no positions"),
        }
    }

    /// The wing is a paraglider's: about ten metres across seen from below, its tips curving down
    /// a couple of metres, a deep chord in the middle and narrow tips, a few tens of centimetres
    /// thick; overhead of the pilot, its lowest point well above their head.
    #[test]
    fn the_wing_is_shaped_like_a_paraglider() {
        let p = points(&wing());
        let (lo, hi) = p.iter().fold((Vec3::MAX, Vec3::MIN), |(l, h), q| (l.min(*q), h.max(*q)));
        let span = hi.z - lo.z;
        assert!((9.0..11.0).contains(&span), "projected span {span:.1} m");
        let droop = hi.y - lo.y;
        assert!((1.5..3.5).contains(&droop), "the tips curve down {droop:.1} m");
        assert!(lo.y > HANG + 3.5, "the wing hangs only {:.1} m over the risers", lo.y - HANG);
        let depth = hi.x - lo.x;
        assert!((2.4..3.6).contains(&depth), "the wing is {depth:.1} m deep");
        assert!(chord(0.0) > 3.0 * chord(0.98), "the tips narrow");
        let (hu, hl) = aerofoil(0.3);
        assert!((0.1..0.2).contains(&((hu - hl) * 1.0)), "the aerofoil is {:.2} of its chord thick", hu - hl);
        // Low-poly: a few thousand triangles.
        let tris = wing().indices().map_or(0, |i| i.len() / 3);
        assert!(tris < 3000, "{tris} triangles");
    }

    /// Laid out, the wing lies in a crescent on the grass behind the pilot.
    #[test]
    fn the_wing_lies_behind_the_pilot_on_the_grass() {
        let p = points(&laid_wing(false));
        assert!(
            p.iter().all(|q| q.x < -1.0 && q.y < 0.5),
            "the laid-out wing is in front of the pilot or off the grass"
        );
        let ends = p.iter().map(|q| q.z).fold((f32::MAX, f32::MIN), |(l, h), z| (l.min(z), h.max(z)));
        assert!(ends.1 - ends.0 > 8.0, "the crescent is only {} m across", ends.1 - ends.0);
    }
}
