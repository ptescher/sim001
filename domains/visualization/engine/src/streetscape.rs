//! The town's streets and gardens, beyond their paving and paths (`terrain_render` paints those):
//! the cars in the car park by the lift, the fences round the gardens, the low lamps along the
//! walks, the ice rink with its boards (a court in summer), and in winter the banks of snow that
//! the plough leaves along both edges of every street and the strings of lights over the ice.

use crate::festive::{Bulbs, Palette};
use crate::mesh_util::GeoBuilder;
use crate::model::rt;
use bevy::light::NotShadowCaster;
use bevy::prelude::*;
use visualization_world::village::{self, CarPark, PATH_HALF_WIDTH, STREET_HALF_WIDTH, Village};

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

/// A beam from `a` to `b` (the middle of its underside), `w` wide and `h` high, its sides upright.
fn beam(g: &mut GeoBuilder, a: Vec3, b: Vec3, w: f32, h: f32) {
    let along = b - a;
    let side = Vec3::new(-along.z, 0.0, along.x).normalize_or_zero() * (w / 2.0);
    let up = Vec3::Y * h;
    // Its corners: at a, then at b; each low-left, low-right, high-right, high-left.
    let ring = |p: Vec3| [p - side, p + side, p + side + up, p - side + up];
    let (ra, rb) = (ring(a), ring(b));
    let mid = (a + b) / 2.0 + up / 2.0;
    let mut face = |q: [Vec3; 4]| {
        let c = (q[0] + q[1] + q[2] + q[3]) / 4.0;
        let ids: Vec<u32> = q.iter().map(|v| g.vert(*v, Vec2::ZERO)).collect();
        g.quad(ids[0], ids[1], ids[2], ids[3], c - mid);
    };
    for k in 0..4 {
        let j = (k + 1) % 4;
        face([ra[k], ra[j], rb[j], rb[k]]);
    }
    face(ra);
    face(rb);
}

/// How tall a garden fence's posts are, and the heights of its two rails (m).
const FENCE_POST: f32 = 1.15;
const FENCE_RAILS: [f32; 2] = [0.5, 0.95];

/// The fences' meshes, in the world's frame: the wood, and in winter the snow along the top rails
/// and on the posts.
pub struct FenceParts {
    pub wood: Mesh,
    pub snow: Option<Mesh>,
}

/// The fences along `lines` (posts at their points), on the ground `ground(x, z)`.
pub fn fence_parts(lines: &[Vec<Vec2>], snow: bool, ground: impl Fn(f32, f32) -> f32) -> FenceParts {
    let at = |p: Vec2| Vec3::new(p.x, ground(p.x, p.y), p.y);
    let mut wood = GeoBuilder::default();
    let mut cap = GeoBuilder::default();
    for line in lines {
        for &p in line {
            let foot = at(p);
            block(&mut wood, foot - Vec3::new(0.06, 0.2, 0.06), foot + Vec3::new(0.06, FENCE_POST, 0.06));
            block(
                &mut cap,
                foot + Vec3::new(-0.07, FENCE_POST, -0.07),
                foot + Vec3::new(0.07, FENCE_POST + 0.07, 0.07),
            );
        }
        for w in line.windows(2) {
            let (a, b) = (at(w[0]), at(w[1]));
            for y in FENCE_RAILS {
                beam(&mut wood, a + Vec3::Y * (y - 0.04), b + Vec3::Y * (y - 0.04), 0.05, 0.08);
            }
            let top = FENCE_RAILS[1] + 0.04;
            beam(&mut cap, a + Vec3::Y * top, b + Vec3::Y * top, 0.09, 0.05);
        }
    }
    FenceParts { wood: wood.build(), snow: snow.then(|| cap.build()) }
}

/// How far apart the low lamps along the walks stand (m), how tall they are, and how far from the
/// middle of the walk.
const BOLLARD_EVERY: f32 = 10.0;
const BOLLARD_HIGH: f32 = 0.9;
const BOLLARD_OUT: f32 = PATH_HALF_WIDTH + 0.4;

fn seg(p: Vec2, a: Vec2, b: Vec2) -> f32 {
    let ab = b - a;
    p.distance(a + ab * ((p - a).dot(ab) / ab.length_squared().max(1e-6)).clamp(0.0, 1.0))
}

/// Where the low lamps along the walks stand: every BOLLARD_EVERY on alternate sides, on the
/// ground, but not on a street, the ice or in a house.
pub fn bollards(v: &Village) -> Vec<Vec3> {
    let mut out = vec![];
    for walk in v.paths.iter().filter(|p| p.lit) {
        let mut carry = BOLLARD_EVERY / 2.0;
        let mut side = 1.0;
        for w in walk.points.windows(2) {
            let (a, b) = (w[0], w[1]);
            let d = (b - a).normalize_or_zero();
            let out_dir = Vec2::new(-d.y, d.x);
            let mut t = carry;
            while t < a.distance(b) {
                let p = a + d * t + out_dir * side * BOLLARD_OUT;
                t += BOLLARD_EVERY;
                side = -side;
                let on_walk = v
                    .paths
                    .iter()
                    .filter(|q| q.lit)
                    .any(|q| q.points.windows(2).any(|w| seg(p, w[0], w[1]) < PATH_HALF_WIDTH + 0.2));
                if on_walk || village::paved(p.x, p.y) > 0.1 || village::indoors(p.x, p.y) {
                    continue;
                }
                out.push(Vec3::new(p.x, crate::terrain::ground_height(p.x, p.y), p.y));
            }
            carry = t - a.distance(b);
        }
    }
    out
}

/// How high the rink's boards are, and how tall the poles its strings of lights hang from (m).
const BOARDS_HIGH: f32 = 1.15;
const RINK_POLE: f32 = 6.0;

/// The boards round the rink, along its edge, on the ground `ground(x, z)`.
pub fn rink_boards(r: &CarPark, ground: impl Fn(f32, f32) -> f32) -> Mesh {
    let mut g = GeoBuilder::default();
    let c = r.corners();
    for k in 0..4 {
        let (a, b) = (c[k], c[(k + 1) % 4]);
        let n = (a.distance(b) / 2.0).ceil() as usize;
        for j in 0..n {
            let (p, q) = (a.lerp(b, j as f32 / n as f32), a.lerp(b, (j + 1) as f32 / n as f32));
            let (p, q) = (Vec3::new(p.x, ground(p.x, p.y), p.y), Vec3::new(q.x, ground(q.x, q.y), q.y));
            beam(&mut g, p - Vec3::Y * 0.1, q - Vec3::Y * 0.1, 0.12, BOARDS_HIGH + 0.1);
        }
    }
    g.build()
}

/// The strings of lights over the rink: across it between poles on its long sides, from pole
/// top to pole top.
pub fn rink_strings(r: &CarPark, ground: impl Fn(f32, f32) -> f32) -> Vec<(Vec3, Vec3)> {
    let top = |local: Vec2| {
        let p = r.to_world(local);
        Vec3::new(p.x, ground(p.x, p.y) + RINK_POLE, p.y)
    };
    let n = 7;
    (0..n)
        .map(|k| {
            let x = (k as f32 / (n - 1) as f32 * 2.0 - 1.0) * (r.half.x - 1.0);
            (top(Vec2::new(x, -r.half.y - 0.6)), top(Vec2::new(x, r.half.y + 0.6)))
        })
        .collect()
}

/// The ice (or in summer the court's floor): the rink's rectangle on the ground, a little above it.
fn rink_floor(r: &CarPark) -> Mesh {
    let mut g = GeoBuilder::default();
    let cell = 2.0;
    let (nx, ny) = ((r.half.x * 2.0 / cell).ceil() as usize, (r.half.y * 2.0 / cell).ceil() as usize);
    let mut ids = vec![];
    for j in 0..=ny {
        for i in 0..=nx {
            let local = Vec2::new(
                -r.half.x + 2.0 * r.half.x * i as f32 / nx as f32,
                -r.half.y + 2.0 * r.half.y * j as f32 / ny as f32,
            );
            let p = r.to_world(local);
            let uv = local / (2.0 * r.half) + Vec2::splat(0.5);
            ids.push(g.vert(Vec3::new(p.x, crate::terrain::ground_height(p.x, p.y) + 0.06, p.y), uv));
        }
    }
    for j in 0..ny {
        for i in 0..nx {
            let at = |a: usize, b: usize| ids[b * (nx + 1) + a];
            g.quad(at(i, j), at(i + 1, j), at(i + 1, j + 1), at(i, j + 1), Vec3::Y);
        }
    }
    g.build()
}

/// The rink's markings (linear colour), at (u, v) across it (0 to 1, u along its length): in
/// winter white ice with a hockey rink's red centre line and circle and two blue lines; in summer
/// a green court with white lines.
pub fn rink_albedo(u: f32, v: f32, winter: bool, half: Vec2) -> [f32; 3] {
    let (x, y) = ((u - 0.5) * 2.0 * half.x, (v - 0.5) * 2.0 * half.y);
    let line = |d: f32, w: f32| d.abs() < w / 2.0;
    if winter {
        let blue_at = half.x * 0.36;
        if line(x, 0.5) || line(Vec2::new(x, y).length() - 4.5, 0.2) {
            [0.45, 0.03, 0.03]
        } else if line(x.abs() - blue_at, 0.5) {
            [0.03, 0.08, 0.40]
        } else {
            // The ice: white underneath, a little blue and scuffed.
            let scuff = 0.03 * ((x * 3.1).sin() * (y * 2.3).cos());
            [0.66 + scuff, 0.74 + scuff, 0.80 + scuff]
        }
    } else if line(x, 0.1) || line(x.abs() - (half.x - 1.0), 0.1) || line(y.abs() - (half.y - 1.0), 0.1) {
        [0.55, 0.55, 0.52]
    } else {
        // As dark as the meadow round it: a green court under a high sun.
        [0.02, 0.07, 0.045]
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
/// edge crosses paving (a junction, the square, the car park), a footpath, a farm track or a
/// house.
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
                    village::paved(q.x, q.y) < 0.2
                        && village::path(q.x, q.y) < 0.2
                        && visualization_world::farms::track(q.x, q.y) < 0.2
                        && !village::indoors(q.x, q.y)
                        // Not over the railway where the road crosses it.
                        && visualization_world::railway::across(q.x, q.y).is_none_or(|(v, _)| v.abs() > 5.0)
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

/// The banks are built of rings this far apart along their lines (m): close enough for the
/// plough's chunks to show.
const BANK_RING: f32 = 0.35;

/// The chunks of snow the plough throws up, at (x, z) on a bank: how far (m) the bank's surface
/// stands out from its smooth ridge there. Clods of a hand's breadth to half a metre, sharp-edged
/// where they broke, on lumps of a metre or so.
pub fn bank_lumps(x: f32, z: f32) -> f32 {
    use crate::terrain::gradient_noise;
    let clods = 0.2 * (0.35 - gradient_noise(x / 0.4 + 2.3, z / 0.4 - 7.1).abs() * 2.0);
    let chips = 0.06 * (0.35 - gradient_noise(x / 0.15 - 4.4, z / 0.15 + 1.9).abs() * 2.0);
    let swell = 0.07 * gradient_noise(x / 1.3 + 9.0, z / 1.3 + 4.0);
    clods + chips + swell
}

/// The points along a line every [`BANK_RING`] metres or so.
fn resample(line: &[Vec3]) -> Vec<Vec3> {
    let mut out = vec![line[0]];
    for w in line.windows(2) {
        let n = (w[0].distance(w[1]) / BANK_RING).ceil().max(1.0) as usize;
        out.extend((1..=n).map(|k| w[0].lerp(w[1], k as f32 / n as f32)));
    }
    out
}

/// The banks as one mesh: a low ridge along each line, its top rough with the plough's chunks.
fn bank_mesh(lines: &[Vec<Vec3>]) -> Mesh {
    let mut g = GeoBuilder::default();
    // The ridge's section, out from its crest: (across, up).
    let section = [
        (-1.0, 0.0),
        (-0.8, 0.4),
        (-0.55, 0.75),
        (-0.28, 0.94),
        (0.0, 1.0),
        (0.28, 0.94),
        (0.55, 0.75),
        (0.8, 0.4),
        (1.0, 0.0),
    ];
    for line in lines {
        let line = resample(line);
        let mut prev: Option<Vec<u32>> = None;
        for (i, &p) in line.iter().enumerate() {
            let along = (line[(i + 1).min(line.len() - 1)] - line[i.saturating_sub(1)]).normalize_or_zero();
            let across = Vec3::new(-along.z, 0.0, along.x).normalize_or_zero();
            let ring: Vec<u32> = section
                .iter()
                .map(|&(x, y): &(f32, f32)| {
                    let q = p + across * x * BANK_HALF_WIDTH;
                    // Chunky on top, the feet sitting on the ground.
                    let lump = bank_lumps(q.x, q.z) * y.powf(0.7);
                    let q = q + across * x.signum() * lump * 0.4;
                    let ground = crate::terrain::ground_height(q.x, q.z) - 0.05;
                    g.vert(Vec3::new(q.x, ground + y * BANK_HIGH + lump, q.z), Vec2::ZERO)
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

/// The cars in the car park, the fences, the lamps along the walks and the rink; in winter the
/// snow banks along the streets and the rink's lights (into `bulbs`).
pub fn spawn_streetscape(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    images: &mut Assets<Image>,
    bulbs: &mut Bulbs,
) {
    let Some(v) = village::village() else { return };
    let winter = crate::environment::winter();
    let festive = crate::festive::festive();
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
    let iron = materials.add(StandardMaterial {
        base_color: Color::srgb(0.05, 0.06, 0.06),
        perceptual_roughness: 0.5,
        metallic: 0.6,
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

    // The garden fences: weathered larch.
    let fences = fence_parts(&v.fences, winter, crate::terrain::ground_height);
    let larch = materials.add(StandardMaterial {
        base_color: Color::srgb(0.20, 0.13, 0.08),
        perceptual_roughness: 0.9,
        ..default()
    });
    crate::model::spawn_tiled(commands, meshes, fences.wood, &larch, Name::new("fences"));
    if let Some(cap) = fences.snow {
        crate::model::spawn_tiled(commands, meshes, cap, &snow, (Name::new("fence snow"), NotShadowCaster));
    }

    // The low lamps along the walks: lit at dusk in winter, dark glass in summer's day.
    let post = meshes.add(crate::mesh_util::finish(Cuboid::new(0.14, BOLLARD_HIGH, 0.14).mesh().build()));
    let head = meshes.add(crate::mesh_util::finish(Cuboid::new(0.18, 0.16, 0.18).mesh().build()));
    let lamp = if festive { crate::festive::lantern(materials) } else { glass.clone() };
    for foot in bollards(v) {
        commands.spawn(rt(
            post.clone(),
            iron.clone(),
            Transform::from_translation(foot + Vec3::Y * BOLLARD_HIGH / 2.0),
        ));
        commands.spawn((
            rt(head.clone(), lamp.clone(), Transform::from_translation(foot + Vec3::Y * (BOLLARD_HIGH + 0.08))),
            NotShadowCaster,
        ));
    }

    // The rink: ice in winter, a court in summer; white boards with a red cap round it.
    let half = v.rink.half;
    let markings = images.add(crate::mesh_util::texture(512, |u, w| rink_albedo(u, w, winter, half)));
    let floor = materials.add(StandardMaterial {
        base_color_texture: Some(markings),
        perceptual_roughness: if winter { 0.06 } else { 0.9 },
        reflectance: if winter { 0.9 } else { 0.2 },
        ..default()
    });
    commands.spawn((Name::new("rink"), rt(meshes.add(rink_floor(&v.rink)), floor, Transform::IDENTITY)));
    let boards = materials.add(StandardMaterial {
        base_color: Color::srgb(0.85, 0.86, 0.86),
        perceptual_roughness: 0.5,
        ..default()
    });
    commands.spawn(rt(meshes.add(rink_boards(&v.rink, crate::terrain::ground_height)), boards, Transform::IDENTITY));
    let strings = rink_strings(&v.rink, crate::terrain::ground_height);
    let pole = meshes.add(crate::mesh_util::finish(Cylinder::new(0.08, RINK_POLE).mesh().resolution(8).build()));
    for &(a, b) in &strings {
        for top in [a, b] {
            commands.spawn(rt(
                pole.clone(),
                iron.clone(),
                Transform::from_translation(top - Vec3::Y * RINK_POLE / 2.0),
            ));
        }
        if festive {
            bulbs.string(a - Vec3::Y * 0.2, b - Vec3::Y * 0.2, 1.2, Palette::Warm);
        }
    }
    // And a string along each long side, pole to pole.
    if festive {
        for w in strings.windows(2) {
            bulbs.string(w[0].0 - Vec3::Y * 0.2, w[1].0 - Vec3::Y * 0.2, 0.4, Palette::Many);
            bulbs.string(w[0].1 - Vec3::Y * 0.2, w[1].1 - Vec3::Y * 0.2, 0.4, Palette::Many);
        }
    }

    if winter {
        crate::model::spawn_tiled(commands, meshes, bank_mesh(&bank_lines()), &snow, Name::new("snow banks"));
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

    /// A fence: a post at every point, as tall as a garden fence, and two rails along it; in
    /// winter, snow along the top rail.
    #[test]
    fn a_fence_has_posts_and_rails() {
        let ground = |_: f32, _: f32| 10.0;
        let line = vec![Vec2::new(0.0, 0.0), Vec2::new(2.5, 0.0), Vec2::new(5.0, 0.0)];
        let f = fence_parts(std::slice::from_ref(&line), true, ground);
        let wood = points(&f.wood);
        let top = wood.iter().map(|p| p.y).fold(f32::MIN, f32::max);
        assert!((11.0..11.4).contains(&top), "the posts stand {:.2} m", top - 10.0);
        // A rail's vertices are at its ends, by the posts, a few centimetres either side of its height.
        let rail_at = |y: f32| wood.iter().filter(|p| (p.y - y).abs() < 0.05).count() >= 8;
        assert!(rail_at(10.5) && rail_at(10.95), "two rails between the posts");
        let snow = f.snow.expect("snow in winter");
        assert!(points(&snow).iter().all(|p| p.y >= 10.9), "the snow lies on the top rail");
        assert!(fence_parts(&[line], false, ground).snow.is_none());
    }

    /// Low lamps along the walks, every ten metres or so, just off the path.
    #[test]
    fn bollards_line_the_walks() {
        let v = village::village().expect("the town");
        let posts = bollards(v);
        let walk: f32 = v
            .paths
            .iter()
            .filter(|p| p.lit)
            .map(|p| p.points.windows(2).map(|w| w[0].distance(w[1])).sum::<f32>())
            .sum();
        let n = posts.len() as f32;
        assert!(n > walk / 14.0 && n < walk / 7.0, "{n} lamps along {walk:.0} m of walks");
        for b in &posts {
            let d = v
                .paths
                .iter()
                .filter(|p| p.lit)
                .flat_map(|p| p.points.windows(2).map(|w| seg(b.xz(), w[0], w[1])))
                .fold(f32::MAX, f32::min);
            assert!(
                (village::PATH_HALF_WIDTH..village::PATH_HALF_WIDTH + 1.0).contains(&d),
                "a lamp {d:.1} m from its walk"
            );
            assert!(!village::indoors(b.x, b.z), "a lamp in a house or on the ice at {b}");
        }
    }

    /// The rink: boards round the ice, waist high, and in winter strings of lights across it.
    #[test]
    fn the_rink_is_boarded_and_strung_with_lights() {
        let v = village::village().expect("the town");
        let ground = |_: f32, _: f32| 0.0;
        let boards = points(&rink_boards(&v.rink, ground));
        let top = boards.iter().map(|p| p.y).fold(f32::MIN, f32::max);
        assert!((1.0..1.3).contains(&top), "boards {top:.2} m high");
        for p in &boards {
            assert!(
                v.rink.contains(p.xz(), 0.2) && !v.rink.contains(p.xz(), -0.2),
                "a board off the rink's edge at {p}"
            );
        }
        let lights = rink_strings(&v.rink, ground);
        assert!(lights.len() >= 6, "{} strings over the ice", lights.len());
        for (a, b) in &lights {
            assert!(a.y > 4.0 && b.y > 4.0, "strung high");
            assert!(v.rink.contains(((*a + *b) / 2.0).xz(), 0.0), "a string across the ice");
        }
    }

    /// The ice is white with a red centre line and two blue lines; the summer court is green.
    #[test]
    fn the_ice_is_marked_like_a_hockey_rink() {
        let half = Vec2::new(27.0, 14.0);
        let ice = rink_albedo(0.3, 0.2, true, half);
        assert!(ice.iter().all(|&c| c > 0.6), "white ice {ice:?}");
        let red = rink_albedo(0.5, 0.2, true, half);
        assert!(red[0] > 4.0 * red[2], "a red centre line {red:?}");
        let blue = rink_albedo(0.5 + 0.18, 0.2, true, half);
        assert!(blue[2] > 4.0 * blue[0], "a blue line {blue:?}");
        let court = rink_albedo(0.3, 0.2, false, half);
        assert!(court[1] > court[0] && court[1] > court[2], "a green court {court:?}");
    }

    /// The plough leaves a bank of snow along each edge of the streets: never on the paving (a
    /// junction, the square, the car park), across a footpath or the railway, nor in a house.
    #[test]
    fn snow_banks_line_the_streets_and_keep_off_the_paving() {
        let banks = bank_lines();
        let length: f32 = banks.iter().map(|l| l.windows(2).map(|w| w[0].distance(w[1])).sum::<f32>()).sum();
        assert!(length > 2000.0, "{length:.0} m of banks");
        for p in banks.iter().flatten() {
            assert!(village::paved(p.x, p.z) < 0.2, "a bank on the paving at {p}");
            assert!(!village::indoors(p.x, p.z), "a bank in a house at {p}");
            assert!(village::path(p.x, p.z) < 0.2, "a bank across a path at {p}");
            assert!(visualization_world::farms::track(p.x, p.z) < 0.2, "a bank across a farm track at {p}");
            let on_line = visualization_world::railway::across(p.x, p.z).is_some_and(|(v, _)| v.abs() < 4.0);
            assert!(!on_line, "a bank across the railway at {p}");
        }
    }

    /// A plough's bank is not a smooth ridge: its top is rough with chunks of snow a hand's breadth
    /// to half a metre across, standing out several centimetres, so that its faces turn this way and
    /// that from one ring of the mesh to the next.
    #[test]
    fn snow_banks_have_rough_chunky_tops() {
        let banks = bank_lines();
        let line = banks.iter().max_by_key(|l| l.len()).unwrap();
        let mesh = bank_mesh(std::slice::from_ref(line));
        let pos = mesh.attribute(Mesh::ATTRIBUTE_POSITION).unwrap().as_float3().unwrap();
        let nrm = match mesh.attribute(Mesh::ATTRIBUTE_NORMAL).unwrap() {
            bevy::mesh::VertexAttributeValues::Float32x3(n) => n.clone(),
            _ => unreachable!(),
        };
        // The crest: the middle of each ring of nine.
        let crest: Vec<(Vec3, Vec3)> =
            (4..pos.len()).step_by(9).map(|k| (Vec3::from(pos[k]), Vec3::from(nrm[k]))).collect();
        assert!(crest.len() > 40, "{} rings", crest.len());
        let above: Vec<f32> =
            crest.iter().map(|(p, _)| p.y + 0.05 - crate::terrain::ground_height(p.x, p.z) - BANK_HIGH).collect();
        let mean = above.iter().sum::<f32>() / above.len() as f32;
        let spread = (above.iter().map(|a| (a - mean).powi(2)).sum::<f32>() / above.len() as f32).sqrt();
        assert!(spread > 0.035, "the crest stands {spread:.3} m in and out of a smooth ridge");
        assert!(above.iter().all(|a| a.abs() < 0.35), "a chunk sticks out over 35 cm");
        // Its faces turn: the crest's normal leans over 10° from the vertical at many rings.
        let leaning = crest.iter().filter(|(_, n)| n.angle_between(Vec3::Y) > 10f32.to_radians()).count();
        assert!(leaning * 3 > crest.len(), "only {leaning} of {} rings lean", crest.len());
        // From one ring to the next it changes: chunks, not a long swell.
        let step: f32 = above.windows(2).map(|w| (w[1] - w[0]).abs()).sum::<f32>() / (above.len() - 1) as f32;
        assert!(step > 0.02, "the crest changes only {step:.3} m from ring to ring");
    }
}
