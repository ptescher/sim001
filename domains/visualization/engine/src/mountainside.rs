//! The mountainside (`visualization_world::trails`): what walkers find on the slopes above the
//! valley. Red-white-red waymarks painted on rocks and on posts beside the trails, yellow
//! signposts where they start, meet and end, a bench at each viewpoint and a wooden cross on a
//! knot of rock on each top, cairns on the high ground. At the hut (a chalet, drawn with the
//! town's houses) a terrace on a dry-stone wall with tables and parasols in summer, its flag, and
//! the head of its goods cableway, whose cable runs down over steel pylons to a shed on the valley
//! floor. The shepherds' huts are log huts on stone bases with dry-stone pens beside them. In
//! winter snow lies on the walls, the benches, the terrace and every roof.
//!
//! Everything is built in the world's frame and merged, a mesh for each material, but for the
//! rocks, which are the vegetation's granite boulders (`rocks`).

use crate::mesh_util::{GeoBuilder, texture};
use crate::model::rt;
use crate::outskirts::{self, ShedParts};
use crate::rocks::{self, Size};
use bevy::light::NotShadowCaster;
use bevy::prelude::*;
use std::f32::consts::TAU;
use visualization_world::lakeside::Spot;
use visualization_world::terrain::ground_height;
use visualization_world::trails::{self, Cableway, Mountainside, Signpost, Waymark};

/// The wall and roof textures repeat every this many metres (as the farms' do).
const TILE: f32 = 4.0;
/// The terrace's deck stands this far above the highest ground under it (m).
const DECK_UP: f32 = 0.35;
/// The paint of a waymark: three bands this tall (m).
const BAND: f32 = 0.09;

fn h(p: Vec2) -> f32 {
    ground_height(p.x, p.y)
}

fn rnd(i: u32, k: u32) -> f32 {
    visualization_world::terrain::hash_pub(i as i32 * 7919 + 29, k as i32 * 104_729 + 5)
}

/// A thing's own +x, for `yaw`, in (x, z).
fn ahead(yaw: f32) -> Vec2 {
    Vec2::new(yaw.cos(), -yaw.sin())
}

/// A box from `lo` to `hi` in a frame placed by `at` (flat faces; UVs in metres across each face).
fn block(g: &mut GeoBuilder, at: &Transform, lo: Vec3, hi: Vec3) {
    let local = |m: u32| {
        Vec3::new(
            if m & 1 != 0 { hi.x } else { lo.x },
            if m & 2 != 0 { hi.y } else { lo.y },
            if m & 4 != 0 { hi.z } else { lo.z },
        )
    };
    for (q, n, uv) in [
        ([0, 2, 6, 4], -Vec3::X, 2usize),
        ([1, 3, 7, 5], Vec3::X, 2),
        ([0, 1, 5, 4], -Vec3::Y, 1),
        ([2, 3, 7, 6], Vec3::Y, 1),
        ([0, 1, 3, 2], -Vec3::Z, 0),
        ([4, 5, 7, 6], Vec3::Z, 0),
    ] {
        let ids = q.map(|m| {
            let l = local(m);
            let uv = match uv {
                0 => Vec2::new(l.x, l.y),
                1 => Vec2::new(l.x, l.z),
                _ => Vec2::new(l.z, l.y),
            };
            g.vert(at.transform_point(l), uv / TILE)
        });
        g.quad(ids[0], ids[1], ids[2], ids[3], at.rotation * n);
    }
}

/// A frame at `p` on the ground (or `y` above the world's zero), turned by `yaw`.
fn frame(p: Vec2, y: f32, yaw: f32) -> Transform {
    Transform::from_xyz(p.x, y, p.y).with_rotation(Quat::from_rotation_y(yaw))
}

/// A square bar `w` across from `a` to `b`.
fn bar(g: &mut GeoBuilder, a: Vec3, b: Vec3, w: f32) {
    let d = b - a;
    let at = Transform::from_translation(a).with_rotation(Quat::from_rotation_arc(Vec3::X, d.normalize()));
    block(g, &at, Vec3::new(0.0, -w / 2.0, -w / 2.0), Vec3::new(d.length(), w / 2.0, w / 2.0));
}

/// A boulder: which of the vegetation's shapes, its size and where it lies.
pub struct Rock {
    pub seed: u32,
    pub size: Size,
    pub at: Transform,
}

/// The mountainside's parts, by material.
#[derive(Default)]
pub struct Parts {
    pub timber: GeoBuilder,
    pub deck: GeoBuilder,
    pub red: GeoBuilder,
    pub white: GeoBuilder,
    pub yellow: GeoBuilder,
    pub lettering: GeoBuilder,
    pub steel: GeoBuilder,
    pub cable: GeoBuilder,
    pub stone: GeoBuilder,
    pub snow: GeoBuilder,
    pub canvas: GeoBuilder,
    pub sheds: ShedParts,
    pub rocks: Vec<Rock>,
}

/// A waymark: on a post, three bands of paint round its top; on a rock, a patch of them on the
/// face that looks down the trail.
fn waymark(p: &mut Parts, w: &Waymark, n: u32, winter: bool) {
    let y = h(w.at);
    if w.on_rock {
        let s = Vec3::new(0.7 + 0.3 * rnd(n, 1), 0.55 + 0.25 * rnd(n, 2), 0.6 + 0.3 * rnd(n, 3));
        let at = frame(w.at, y + rocks::BOTTOM * s.y - 0.08, w.yaw).with_scale(s);
        p.rocks.push(Rock { seed: n % 10 + 1, size: Size::Boulder, at });
        // The paint, on the face towards a walker coming up (its own -x), a hand proud of it.
        let face = frame(w.at - ahead(w.yaw) * (0.62 * s.x), y + 0.45 * s.y, w.yaw);
        for k in 0..3 {
            let g = if k == 1 { &mut p.white } else { &mut p.red };
            let y0 = BAND * (1.0 - k as f32);
            block(g, &face, Vec3::new(-0.02, y0, -0.12), Vec3::new(0.0, y0 + BAND, 0.12));
        }
    } else {
        let at = frame(w.at, y, w.yaw);
        block(&mut p.timber, &at, Vec3::new(-0.05, -0.3, -0.05), Vec3::new(0.05, 1.3, 0.05));
        for k in 0..3 {
            let g = if k == 1 { &mut p.white } else { &mut p.red };
            let y0 = 1.25 - BAND * (k as f32 + 1.0);
            block(g, &at, Vec3::new(-0.052, y0, -0.052), Vec3::new(0.052, y0 + BAND, 0.052));
        }
        if winter {
            block(&mut p.snow, &at, Vec3::new(-0.06, 1.3, -0.06), Vec3::new(0.06, 1.38, 0.06));
        }
    }
}

/// A signpost: a galvanised pole with a yellow arm for each way on, pointed at the end, a line of
/// lettering along it.
fn signpost(p: &mut Parts, s: &Signpost, winter: bool) {
    let y = h(s.at);
    let pole = frame(s.at, y, 0.0);
    block(&mut p.steel, &pole, Vec3::new(-0.04, -0.4, -0.04), Vec3::new(0.04, 2.5, 0.04));
    for (k, &yaw) in s.arms.iter().enumerate() {
        let top = 2.35 - 0.24 * k as f32;
        let at = frame(s.at, y, yaw);
        block(&mut p.yellow, &at, Vec3::new(0.05, top - 0.18, -0.015), Vec3::new(0.85, top, 0.015));
        // The pointed end: a wedge of two triangles.
        let tip = |x: f32, yy: f32, z: f32| at.transform_point(Vec3::new(x, yy, z));
        for z in [-0.015, 0.015] {
            let ids = [
                p.yellow.vert(tip(0.85, top, z), Vec2::ZERO),
                p.yellow.vert(tip(0.85, top - 0.18, z), Vec2::ZERO),
                p.yellow.vert(tip(1.0, top - 0.09, z), Vec2::ZERO),
            ];
            p.yellow.tri(ids[0], ids[1], ids[2], at.rotation * Vec3::Z * z.signum());
        }
        block(&mut p.lettering, &at, Vec3::new(0.15, top - 0.11, -0.018), Vec3::new(0.7, top - 0.07, 0.018));
    }
    if winter {
        block(&mut p.snow, &pole, Vec3::new(-0.05, 2.5, -0.05), Vec3::new(0.05, 2.58, 0.05));
    }
}

/// A bench facing the view (its own +x); in winter snow on its seat.
fn bench(p: &mut Parts, s: &Spot, winter: bool) {
    let at = frame(s.at, h(s.at), s.yaw);
    block(&mut p.deck, &at, Vec3::new(-0.2, 0.42, -0.85), Vec3::new(0.2, 0.47, 0.85));
    block(&mut p.deck, &at, Vec3::new(-0.26, 0.55, -0.85), Vec3::new(-0.21, 0.9, 0.85));
    for z in [-0.7, 0.7] {
        block(&mut p.timber, &at, Vec3::new(-0.22, -0.2, z - 0.04), Vec3::new(0.18, 0.42, z + 0.04));
        block(&mut p.timber, &at, Vec3::new(-0.27, -0.2, z - 0.04), Vec3::new(-0.21, 0.9, z + 0.04));
    }
    if winter {
        block(&mut p.snow, &at, Vec3::new(-0.2, 0.47, -0.85), Vec3::new(0.2, 0.58, 0.85));
    }
}

/// A summit cross: larch, 4.5 m tall, set in a knot of boulders.
fn cross(p: &mut Parts, c: Vec2, n: u32, winter: bool) {
    let y = h(c);
    let yaw = rnd(n, 9) * TAU;
    let at = frame(c, y, yaw);
    block(&mut p.timber, &at, Vec3::new(-0.11, -0.5, -0.11), Vec3::new(0.11, 4.5, 0.11));
    block(&mut p.timber, &at, Vec3::new(-0.1, 3.1, -1.0), Vec3::new(0.1, 3.3, 1.0));
    if winter {
        block(&mut p.snow, &at, Vec3::new(-0.11, 3.3, -1.0), Vec3::new(0.11, 3.4, 1.0));
        block(&mut p.snow, &at, Vec3::new(-0.12, 4.5, -0.12), Vec3::new(0.12, 4.6, 0.12));
    }
    for k in 0..4 {
        let a = yaw + k as f32 * TAU / 4.0 + 0.4;
        let q = c + Vec2::from_angle(a) * 0.9;
        let s = Vec3::new(1.0 + 0.4 * rnd(n, k), 0.6 + 0.3 * rnd(n, k + 7), 0.9 + 0.4 * rnd(n, k + 3));
        let at = frame(q, h(q) + rocks::BOTTOM * s.y - 0.1, a).with_scale(s);
        p.rocks.push(Rock { seed: (n + k) % 10 + 1, size: Size::Boulder, at });
    }
}

/// A cairn: stones piled, smaller to the top.
fn cairn(p: &mut Parts, c: Vec2, n: u32) {
    let mut y = h(c) - 0.1;
    for k in 0..5 {
        let r = 0.55 - 0.09 * k as f32;
        let s = Vec3::new(r, r * 0.6, r * 0.9);
        let off = Vec2::from_angle(rnd(n, k) * TAU) * 0.06;
        let at = frame(c + off, y + rocks::BOTTOM * s.y, rnd(n, k + 9) * TAU).with_scale(s);
        p.rocks.push(Rock { seed: (n * 3 + k) % 10 + 1, size: Size::Cobble, at });
        y += s.y * 0.95;
    }
}

/// A dry-stone wall along `line`: stones laid in courses, a little uneven; in winter a cap of snow.
fn wall(p: &mut Parts, line: &[Vec2], n: u32, winter: bool) {
    for w in line.windows(2) {
        let (a, b) = (w[0], w[1]);
        let pieces = (a.distance(b) / 1.1).ceil().max(1.0) as usize;
        for k in 0..pieces {
            let (s0, s1) = (k as f32 / pieces as f32, (k + 1) as f32 / pieces as f32);
            let (q0, q1) = (a.lerp(b, s0), a.lerp(b, s1));
            let mid = (q0 + q1) / 2.0;
            let tall = 0.85 + 0.2 * rnd(n, k as u32 * 3 + 1);
            let at = frame(q0, h(mid), visualization_world::lakeside::yaw_along(q1 - q0));
            let len = q0.distance(q1) + 0.05;
            block(&mut p.stone, &at, Vec3::new(0.0, -0.3, -0.35), Vec3::new(len, tall, 0.35));
            if winter {
                block(&mut p.snow, &at, Vec3::new(0.0, tall, -0.3), Vec3::new(len, tall + 0.14, 0.3));
            }
        }
    }
}

/// The hut's terrace: a plank deck on a dry-stone base, its rail, and (in summer) tables with
/// benches under red parasols; in winter snow on the deck.
fn terrace(p: &mut Parts, m: &Mountainside, winter: bool) {
    let t = m.terrace;
    let corners = t.corners();
    let lo = corners.iter().map(|c| h(*c)).fold(f32::MAX, f32::min);
    let top = corners.iter().map(|c| h(*c)).fold(f32::MIN, f32::max) + DECK_UP;
    let at = frame(t.centre, 0.0, t.yaw);
    let (hx, hz) = (t.half.x, t.half.y);
    block(&mut p.stone, &at, Vec3::new(-hx, lo - 0.4, -hz), Vec3::new(hx, top - 0.06, hz));
    block(&mut p.deck, &at, Vec3::new(-hx, top - 0.06, -hz), Vec3::new(hx, top, hz));
    // The rail round its three open sides (not along the hut).
    let towards_hut = (m.hut.centre - t.centre).dot(Vec2::new(t.yaw.sin(), t.yaw.cos())).signum();
    let far = -towards_hut * hz;
    for (a, b) in [
        (Vec3::new(-hx, 0.0, far), Vec3::new(hx, 0.0, far)),
        (Vec3::new(-hx, 0.0, -hz), Vec3::new(-hx, 0.0, hz)),
        (Vec3::new(hx, 0.0, -hz), Vec3::new(hx, 0.0, hz)),
    ] {
        let rail = |y: f32| (at.transform_point(a + Vec3::Y * y), at.transform_point(b + Vec3::Y * y));
        let (r0, r1) = rail(top + 1.0);
        bar(&mut p.timber, r0, r1, 0.08);
        let posts = (a.distance(b) / 1.8).ceil() as usize;
        for k in 0..=posts {
            let q = at.transform_point(a.lerp(b, k as f32 / posts as f32));
            bar(&mut p.timber, Vec3::new(q.x, top, q.z), Vec3::new(q.x, top + 1.0, q.z), 0.08);
        }
        if winter {
            bar(&mut p.snow, r0 + Vec3::Y * 0.07, r1 + Vec3::Y * 0.07, 0.1);
        }
    }
    if winter {
        block(&mut p.snow, &at, Vec3::new(-hx, top, -hz), Vec3::new(hx, top + 0.12, hz));
        return;
    }
    for k in 0..3 {
        let x = -hx + 2.5 + k as f32 * (2.0 * hx - 5.0) / 2.0;
        let tab = Transform::from_translation(at.transform_point(Vec3::new(x, top, 0.0))).with_rotation(at.rotation);
        block(&mut p.deck, &tab, Vec3::new(-0.45, 0.72, -0.9), Vec3::new(0.45, 0.77, 0.9));
        block(&mut p.timber, &tab, Vec3::new(-0.05, 0.0, -0.05), Vec3::new(0.05, 0.72, 0.05));
        for s in [-1.0, 1.0] {
            block(&mut p.deck, &tab, Vec3::new(s * 0.8 - 0.15, 0.42, -0.9), Vec3::new(s * 0.8 + 0.15, 0.46, 0.9));
            block(&mut p.timber, &tab, Vec3::new(s * 0.8 - 0.04, 0.0, -0.04), Vec3::new(s * 0.8 + 0.04, 0.42, 0.04));
        }
        parasol(p, tab.translation, 1.4);
    }
}

/// A parasol standing at `foot`, `r` across: a pole and an eight-sided canopy.
fn parasol(p: &mut Parts, foot: Vec3, r: f32) {
    bar(&mut p.timber, foot, foot + Vec3::Y * 2.4, 0.05);
    let rim: Vec<u32> = (0..8)
        .map(|k| {
            let a = TAU * k as f32 / 8.0;
            p.canvas.vert(foot + Vec3::new(a.cos() * r, 2.05, a.sin() * r), Vec2::new(a.cos(), a.sin()))
        })
        .collect();
    let apex = p.canvas.vert(foot + Vec3::Y * 2.5, Vec2::ZERO);
    for k in 0..8 {
        p.canvas.tri(apex, rim[k], rim[(k + 1) % 8], Vec3::Y);
    }
}

/// The flag by the hut: a steel pole and a red-white-red flag, standing out in the wind.
fn flag(p: &mut Parts, at: Vec2) {
    let foot = Vec3::new(at.x, h(at) - 0.3, at.y);
    bar(&mut p.steel, foot, foot + Vec3::Y * 8.3, 0.07);
    let yaw = 0.7;
    let f = Transform::from_translation(foot + Vec3::Y * 8.0).with_rotation(Quat::from_rotation_y(yaw));
    for k in 0..3 {
        let g = if k == 1 { &mut p.white } else { &mut p.red };
        let y1 = -(k as f32) * 0.4;
        block(g, &f, Vec3::new(0.05, y1 - 0.4, -0.01), Vec3::new(1.85, y1, 0.01));
    }
}

/// The goods cableway: a steel lattice pylon at each support between the stations, two cables
/// (the one that carries, the one that hauls) sagging from support to support, a shelter at its
/// head by the hut, and the valley station's shed.
fn cableway(p: &mut Parts, c: &Cableway, winter: bool) {
    let s = &c.supports;
    let across = {
        let d = (s[s.len() - 1].0.xz() - s[0].0.xz()).normalize();
        Vec3::new(-d.y, 0.0, d.x)
    };
    for (i, (foot, top)) in s.iter().enumerate() {
        let inner = i > 0 && i + 1 < s.len();
        if inner {
            // Four legs from a square at the foot to a narrow one at the top, braced, and the
            // cross arm that carries the cables.
            let tall = top - foot.y;
            let along = across.cross(Vec3::Y);
            let corner = |a: f32, b: f32, w: f32, y: f32| *foot + (across * a + along * b) * w + Vec3::Y * y;
            for (a, b) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
                bar(&mut p.steel, corner(a, b, 1.1, -0.3), corner(a, b, 0.3, tall), 0.12);
            }
            let rungs = (tall / 3.0) as usize;
            for k in 1..=rungs {
                let y = tall * k as f32 / (rungs + 1) as f32;
                let w = 1.1 + (0.3 - 1.1) * y / tall;
                for (a0, b0, a1, b1) in
                    [(-1.0, -1.0, 1.0, -1.0), (1.0, -1.0, 1.0, 1.0), (1.0, 1.0, -1.0, 1.0), (-1.0, 1.0, -1.0, -1.0)]
                {
                    bar(&mut p.steel, corner(a0, b0, w, y), corner(a1, b1, w, y), 0.06);
                }
            }
            bar(&mut p.steel, *foot + Vec3::Y * tall - across * 1.2, *foot + Vec3::Y * tall + across * 1.2, 0.18);
        }
    }
    // The shelter at the head: four posts and a pitched roof over the cables' end.
    let (head, _) = s[s.len() - 1];
    let yaw = {
        let d = head.xz() - s[s.len() - 2].0.xz();
        (-d.y).atan2(d.x)
    };
    let at = frame(head.xz(), head.y, yaw);
    for (x, z) in [(-1.5, -1.6), (1.5, -1.6), (1.5, 1.6), (-1.5, 1.6)] {
        block(&mut p.timber, &at, Vec3::new(x - 0.1, -0.4, z - 0.1), Vec3::new(x + 0.1, 4.6, z + 0.1));
    }
    block(&mut p.deck, &at, Vec3::new(-1.6, 1.0, -1.7), Vec3::new(1.6, 1.15, 1.7));
    let roof = if winter { &mut p.snow } else { &mut p.timber };
    for side in [-1.0, 1.0] {
        let r = Transform::from_translation(at.transform_point(Vec3::new(0.0, 5.1, side * 1.0)))
            .with_rotation(at.rotation * Quat::from_rotation_x(side * 0.45));
        block(roof, &r, Vec3::new(-1.9, -0.06, -1.2), Vec3::new(1.9, 0.06, 1.2));
    }
    // The cables, from support to support.
    for off in [-1.0, 1.0] {
        for i in 0..s.len() - 1 {
            let n = 24;
            let pts: Vec<Vec3> = (0..=n).map(|k| c.cable_at(i, k as f32 / n as f32) + across * off).collect();
            for w in pts.windows(2) {
                bar(&mut p.cable, w[0], w[1], 0.05);
            }
        }
    }
    outskirts::shed(&c.station, winter, &mut p.sheds);
}

/// The static parts of the mountainside, for the season.
pub fn parts(m: &Mountainside, winter: bool) -> Parts {
    let mut p = Parts::default();
    for (n, w) in m.waymarks.iter().enumerate() {
        waymark(&mut p, w, n as u32, winter);
    }
    for s in &m.signposts {
        signpost(&mut p, s, winter);
    }
    for b in &m.benches {
        bench(&mut p, b, winter);
    }
    for (n, c) in m.crosses.iter().enumerate() {
        cross(&mut p, *c, n as u32 * 11 + 3, winter);
    }
    for (n, c) in m.cairns.iter().enumerate() {
        cairn(&mut p, *c, n as u32 + 40);
    }
    for (n, w) in m.walls.iter().enumerate() {
        wall(&mut p, w, n as u32, winter);
    }
    for a in &m.alps {
        outskirts::shed(a, winter, &mut p.sheds);
    }
    terrace(&mut p, m, winter);
    flag(&mut p, m.flag);
    cableway(&mut p, &m.cableway, winter);
    p
}

/// The mountainside (none if the place has none).
pub fn spawn_mountainside(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    images: &mut Assets<Image>,
) {
    let Some(m) = trails::mountainside() else { return };
    let winter = crate::environment::winter();
    let p = parts(m, winter);
    let plain = |m: &mut Assets<StandardMaterial>, c: [f32; 3], rough: f32, metal: f32| {
        m.add(StandardMaterial {
            base_color: Color::srgb(c[0], c[1], c[2]),
            perceptual_roughness: rough,
            metallic: metal,
            ..default()
        })
    };
    let tex = |f: fn(f32, f32) -> [f32; 3], images: &mut Assets<Image>| {
        images.add(texture(256, move |u, v| f(u * TILE, (1.0 - v) * TILE)))
    };
    let textured = |m: &mut Assets<StandardMaterial>, tex: &Handle<Image>, rough: f32| {
        m.add(StandardMaterial { base_color_texture: Some(tex.clone()), perceptual_roughness: rough, ..default() })
    };
    let stone_tex = tex(crate::building::stone_albedo, images);
    let logs = tex(outskirts::log_albedo, images);
    let shingles = tex(outskirts::shingle_albedo, images);
    let boards = tex(outskirts::board_albedo, images);
    let stone = textured(materials, &stone_tex, 0.92);
    let snow = plain(materials, [0.90, 0.92, 0.95], 0.75, 0.0);
    let timber = plain(materials, [0.16, 0.10, 0.06], 0.88, 0.0);
    let deck = textured(materials, &boards, 0.9);
    let red = plain(materials, [0.78, 0.05, 0.04], 0.6, 0.0);
    let white = plain(materials, [0.92, 0.92, 0.90], 0.6, 0.0);
    let yellow = plain(materials, [0.95, 0.72, 0.04], 0.5, 0.0);
    let lettering = plain(materials, [0.03, 0.03, 0.03], 0.6, 0.0);
    let steel = plain(materials, [0.55, 0.57, 0.60], 0.45, 0.7);
    let cable = plain(materials, [0.10, 0.10, 0.11], 0.4, 0.8);
    let canvas = materials.add(StandardMaterial {
        base_color: Color::srgb(0.80, 0.12, 0.08),
        perceptual_roughness: 0.8,
        double_sided: true,
        cull_mode: None,
        ..default()
    });
    let logs = textured(materials, &logs, 0.92);
    let shingles = textured(materials, &shingles, 0.85);
    let dark = plain(materials, [0.025, 0.02, 0.018], 0.9, 0.0);
    let mut put = |g: GeoBuilder, m: &Handle<StandardMaterial>, shadow: bool| {
        if g.idx.is_empty() {
            return;
        }
        if shadow {
            crate::model::spawn_tiled(commands, meshes, g.build(), m, Name::new("mountainside"));
        } else {
            crate::model::spawn_tiled(commands, meshes, g.build(), m, (Name::new("mountainside"), NotShadowCaster));
        }
    };
    let Parts {
        timber: pt,
        deck: pd,
        red: pr,
        white: pw,
        yellow: py,
        lettering: pl,
        steel: ps,
        cable: pc,
        stone: pst,
        snow: psn,
        canvas: pca,
        sheds,
        rocks: rock_list,
    } = p;
    put(pt, &timber, true);
    put(pd, &deck, true);
    put(pr, &red, false);
    put(pw, &white, false);
    put(py, &yellow, true);
    put(pl, &lettering, false);
    put(ps, &steel, true);
    put(pc, &cable, false);
    put(pst, &stone, true);
    put(psn, &snow, true);
    put(pca, &canvas, true);
    put(sheds.base, &stone, true);
    put(sheds.walls, &logs, true);
    put(sheds.door, &dark, true);
    put(sheds.roof, if winter { &snow } else { &shingles }, true);
    put(sheds.snow, &snow, true);

    // The rocks: the vegetation's granite.
    let granite = images.add(rocks::granite_texture());
    let granite_normal = images.add(rocks::granite_normal());
    let rock = materials.add(StandardMaterial {
        base_color: Color::linear_rgb(1.0, 1.0, 0.98),
        base_color_texture: Some(granite),
        normal_map_texture: Some(granite_normal),
        perceptual_roughness: 0.82,
        reflectance: 0.3,
        ..default()
    });
    let mut shapes: std::collections::HashMap<(u32, bool), Handle<Mesh>> = Default::default();
    for r in rock_list {
        let mesh = shapes
            .entry((r.seed, r.size == Size::Boulder))
            .or_insert_with(|| meshes.add(rocks::rock(r.seed + 300, r.size)))
            .clone();
        commands.spawn(rt(mesh, rock.clone(), r.at));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn m() -> &'static Mountainside {
        trails::mountainside().expect("the valley has its mountainside")
    }

    fn span(g: &GeoBuilder, f: impl Fn(Vec3) -> f32) -> (f32, f32) {
        g.pos.iter().map(|p| f(*p)).fold((f32::MAX, f32::MIN), |(lo, hi), v| (lo.min(v), hi.max(v)))
    }

    #[test]
    fn waymarks_are_painted_red_white_red() {
        let p = parts(m(), false);
        // Two bands of red to each of white, on every waymark.
        let boxes = |g: &GeoBuilder| g.idx.len() / 36;
        assert!(boxes(&p.white) >= m().waymarks.len());
        assert!(boxes(&p.red) >= 2 * m().waymarks.len());
        assert!(p.rocks.len() >= m().waymarks.iter().filter(|w| w.on_rock).count());
    }

    #[test]
    fn signposts_have_a_yellow_arm_for_each_way() {
        let p = parts(m(), false);
        let arms: usize = m().signposts.iter().map(|s| s.arms.len()).sum();
        // A board and its pointed end (two triangles) for each arm.
        assert_eq!(p.yellow.idx.len() / 3, arms * (12 + 2));
    }

    #[test]
    fn the_cable_hangs_from_the_pylons_tops() {
        let c = &m().cableway;
        let p = parts(m(), false);
        let (lo, hi) = span(&p.cable, |v| v.y);
        let tops = c.supports.iter().map(|s| s.1).fold(f32::MIN, f32::max);
        assert!(hi <= tops + 0.1 && lo >= c.supports[0].1 - 1.0, "the cable from {lo} to {hi}");
        // The pylons reach up to the cable.
        let (_, steel_top) = span(&p.steel, |v| v.y);
        let pylon_top = c.supports[1..c.supports.len() - 1].iter().map(|s| s.1).fold(f32::MIN, f32::max);
        assert!(steel_top >= pylon_top - 0.2);
    }

    #[test]
    fn summer_has_tables_and_parasols_and_winter_snow_on_everything() {
        let summer = parts(m(), false);
        let winter = parts(m(), true);
        assert!(!summer.canvas.idx.is_empty() && summer.snow.idx.is_empty());
        assert!(winter.canvas.idx.is_empty() && !winter.snow.idx.is_empty());
        assert!(!winter.sheds.snow.idx.is_empty(), "no snow on the shepherds' huts");
        // The terrace's deck is above the ground all over.
        let t = m().terrace;
        let top = t.corners().iter().map(|c| h(*c)).fold(f32::MIN, f32::max);
        let (_, deck) = span(&summer.deck, |v| v.y);
        assert!(deck >= top);
    }
}
