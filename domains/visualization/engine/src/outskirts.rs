//! The farms round the town (`visualization_world::farms`): the barns of dark weathered boards on
//! their stone bases under broad shallow roofs, the small log hay huts across the meadows, the
//! wayside chapel and cross, the rail fences, and the life of a farm: cows with bells in the
//! pasture and bales in the mown meadow in summer, a tractor and stacks of firewood all year, and
//! in winter snow on every roof, rail and bonnet and a lantern lit by each barn door at dusk. The
//! farmhouses are chalets, drawn with the town's houses (`field`).
//!
//! Everything is built in the world's frame and merged, a mesh for each material: there are few
//! of them, small and spread over the valley.

use crate::mesh_util::{GeoBuilder, texture};
use crate::model::rt;
use bevy::light::NotShadowCaster;
use bevy::prelude::*;
use visualization_world::farms::{self, Kind, Placed, Shed};

/// How far a roof reaches past the walls, at the eaves and at the gables (m).
fn overhang(kind: Kind) -> (f32, f32) {
    match kind {
        Kind::Barn => (1.1, 0.9),
        Kind::Hut => (0.5, 0.45),
        _ => (0.35, 0.3),
    }
}

/// How high the chapel's bell turret stands over its ridge (m): the chapel's box holds it.
const TURRET: f32 = 2.4;
/// The wall and roof textures repeat every this many metres.
const TILE: f32 = 4.0;

/// Builds into a [`GeoBuilder`] in the world's frame, through a building's transform.
struct Put<'a> {
    g: &'a mut GeoBuilder,
    t: Transform,
}

impl Put<'_> {
    fn quad(&mut self, p: [Vec3; 4], uv: [Vec2; 4], out: Vec3) {
        let ids: Vec<u32> = p.iter().zip(uv).map(|(p, uv)| self.g.vert(self.t.transform_point(*p), uv)).collect();
        self.g.quad(ids[0], ids[1], ids[2], ids[3], self.t.rotation * out);
    }

    fn tri(&mut self, p: [Vec3; 3], uv: [Vec2; 3], out: Vec3) {
        let ids: Vec<u32> = p.iter().zip(uv).map(|(p, uv)| self.g.vert(self.t.transform_point(*p), uv)).collect();
        self.g.tri(ids[0], ids[1], ids[2], self.t.rotation * out);
    }

    /// A hexahedron from its four top corners and four bottom ones (in the same order round).
    fn solid(&mut self, top: [Vec3; 4], bottom: [Vec3; 4]) {
        let mid = (top.iter().chain(&bottom).copied().sum::<Vec3>()) / 8.0;
        let mut face = |q: [Vec3; 4]| {
            let c = (q[0] + q[1] + q[2] + q[3]) / 4.0;
            let uv = [Vec2::ZERO, Vec2::X, Vec2::ONE, Vec2::Y];
            self.quad(q, uv, c - mid);
        };
        face(top);
        face(bottom);
        for k in 0..4 {
            let j = (k + 1) % 4;
            face([top[k], top[j], bottom[j], bottom[k]]);
        }
    }

    /// A box from `lo` to `hi`.
    fn block(&mut self, lo: Vec3, hi: Vec3) {
        let at = |x: f32, y: f32, z: f32| Vec3::new(x, y, z);
        let ring = |y: f32| [at(lo.x, y, lo.z), at(hi.x, y, lo.z), at(hi.x, y, hi.z), at(lo.x, y, hi.z)];
        self.solid(ring(hi.y), ring(lo.y));
    }

    /// A cylinder of radius `r` along x from `x0` to `x1`, its axis at (y, z), `n` sides.
    fn cylinder(&mut self, x0: f32, x1: f32, y: f32, z: f32, r: f32, n: usize) {
        let ring: Vec<(f32, f32)> = (0..n)
            .map(|k| {
                let a = k as f32 / n as f32 * std::f32::consts::TAU;
                (y + r * a.sin(), z + r * a.cos())
            })
            .collect();
        for k in 0..n {
            let (a, b) = (ring[k], ring[(k + 1) % n]);
            let out = Vec3::new(0.0, (a.0 + b.0) / 2.0 - y, (a.1 + b.1) / 2.0 - z);
            let p =
                [Vec3::new(x0, a.0, a.1), Vec3::new(x1, a.0, a.1), Vec3::new(x1, b.0, b.1), Vec3::new(x0, b.0, b.1)];
            let u = k as f32 / n as f32 * 2.0 * std::f32::consts::PI * r / TILE;
            let du = 2.0 * std::f32::consts::PI * r / n as f32 / TILE;
            self.quad(p, [Vec2::new(u, 0.0), Vec2::new(u, 1.0), Vec2::new(u + du, 1.0), Vec2::new(u + du, 0.0)], out);
        }
        for (x, s) in [(x0, -1.0f32), (x1, 1.0)] {
            let c = Vec3::new(x, y, z);
            for k in 0..n {
                let (a, b) = (ring[k], ring[(k + 1) % n]);
                let p = [c, Vec3::new(x, a.0, a.1), Vec3::new(x, b.0, b.1)];
                let uv = [
                    Vec2::splat(0.5),
                    Vec2::new(0.5 + (a.1 - z) / (2.0 * r), 0.5 - (a.0 - y) / (2.0 * r)),
                    Vec2::new(0.5 + (b.1 - z) / (2.0 * r), 0.5 - (b.0 - y) / (2.0 * r)),
                ];
                self.tri(p, uv, Vec3::X * s);
            }
        }
    }
}

/// A building's parts, by material: its stone base, its walls (boards, logs or plaster), its door
/// and openings (dark), its roof and, in winter, the snow on the roof.
#[derive(Default)]
pub struct ShedParts {
    pub base: GeoBuilder,
    pub walls: GeoBuilder,
    pub door: GeoBuilder,
    pub roof: GeoBuilder,
    pub snow: GeoBuilder,
}

/// The building `s`, its box filled (roof and all, the overhangs past its walls), into `parts`.
pub fn shed(s: &Shed, snow: bool, parts: &mut ShedParts) {
    let t = Transform::from_translation(s.center).with_rotation(Quat::from_rotation_y(s.yaw));
    let (la, lc) = (s.size.x / 2.0, s.size.z / 2.0);
    let (foot, top) = (-s.size.y / 2.0, s.size.y / 2.0 - if s.kind == Kind::Chapel { TURRET } else { 0.0 });
    let slope = s.pitch.to_radians().tan();
    let rise = (lc * slope).min(top - foot - 2.0);
    let eaves = top - rise;
    let plinth = (foot + s.plinth).min(eaves - 1.0);
    let (ov, ov_gable) = overhang(s.kind);

    // The stone base, a little proud of the walls.
    Put { g: &mut parts.base, t }
        .block(Vec3::new(-la - 0.06, foot, -lc - 0.06), Vec3::new(la + 0.06, plinth, lc + 0.06));
    // The walls above it, laid in metres from the corner and up from the foot, and the gables.
    let mut w = Put { g: &mut parts.walls, t };
    let uv = |along: f32, y: f32| Vec2::new(along / TILE, -(y - foot) / TILE);
    for (s_, out_x) in [(-1.0f32, true), (1.0, true), (-1.0, false), (1.0, false)] {
        let half = if out_x { lc } else { la };
        let at = |u: f32, y: f32| if out_x { Vec3::new(s_ * la, y, u) } else { Vec3::new(u, y, s_ * lc) };
        let out = if out_x { Vec3::X * s_ } else { Vec3::Z * s_ };
        let p = [at(-half, plinth - 0.05), at(half, plinth - 0.05), at(half, eaves), at(-half, eaves)];
        w.quad(p, [uv(0.0, plinth), uv(2.0 * half, plinth), uv(2.0 * half, eaves), uv(0.0, eaves)], out);
        if out_x {
            w.tri(
                [at(-half, eaves), at(half, eaves), at(0.0, top)],
                [uv(0.0, eaves), uv(2.0 * half, eaves), uv(half, top)],
                out,
            );
        }
    }
    // The door in the gable end at +x, from the top of the base; a barn's is a wide one for the
    // hay wagon, with a hay hatch high in the gable over it; the chapel has a round window.
    let (door_w, door_h) = match s.kind {
        Kind::Barn => (3.8f32, 3.6f32),
        Kind::Hut => (1.1, 1.8),
        _ => (1.3, 2.4),
    };
    let door_h = door_h.min(eaves - plinth - 0.3);
    let mut d = Put { g: &mut parts.door, t };
    let x = la + 0.04;
    let door = |d: &mut Put, z0: f32, z1: f32, y0: f32, y1: f32| {
        let p = [Vec3::new(x, y0, z0), Vec3::new(x, y0, z1), Vec3::new(x, y1, z1), Vec3::new(x, y1, z0)];
        d.quad(
            p,
            [
                Vec2::new(z0 / TILE, -y0 / TILE),
                Vec2::new(z1 / TILE, -y0 / TILE),
                Vec2::new(z1 / TILE, -y1 / TILE),
                Vec2::new(z0 / TILE, -y1 / TILE),
            ],
            Vec3::X,
        );
    };
    door(&mut d, -door_w / 2.0, door_w / 2.0, plinth, plinth + door_h);
    let hatch = match s.kind {
        Kind::Barn => Some((1.0, 1.2)),
        Kind::Chapel => Some((0.35, 0.35)),
        _ => None,
    };
    if let Some((hw, hh)) = hatch {
        let y = (eaves + top) / 2.0 - hh / 2.0;
        door(&mut d, -hw, hw, y - hh, y + hh);
    }

    // The roof: two slabs from the ridge down past the eaves and past the gables.
    let thick = if s.kind == Kind::Barn { 0.25 } else { 0.18 };
    let ra = la + ov_gable;
    let rc = lc + ov;
    let low = eaves - ov * slope;
    let mut r = Put { g: &mut parts.roof, t };
    for side in [-1.0f32, 1.0] {
        let top_face = [
            Vec3::new(-ra, top, 0.0),
            Vec3::new(ra, top, 0.0),
            Vec3::new(ra, low, side * rc),
            Vec3::new(-ra, low, side * rc),
        ];
        r.solid(top_face, top_face.map(|p| p - Vec3::Y * thick));
    }
    if snow {
        let mut sn = Put { g: &mut parts.snow, t };
        let depth = 0.35;
        for side in [-1.0f32, 1.0] {
            let (sa, sc) = (ra - 0.1, rc - 0.15);
            let sl = top - (sc) * slope;
            let base = [
                Vec3::new(-sa, top, 0.0),
                Vec3::new(sa, top, 0.0),
                Vec3::new(sa, sl, side * sc),
                Vec3::new(-sa, sl, side * sc),
            ];
            sn.solid(base.map(|p| p + Vec3::Y * depth), base.map(|p| p - Vec3::Y * 0.02));
        }
    }

    // The chapel's bell turret on its ridge, over the door, and its little pyramid roof.
    if s.kind == Kind::Chapel {
        let tx = la - 1.4;
        let half = 0.6;
        Put { g: &mut parts.walls, t }
            .block(Vec3::new(tx - half, top - 0.6, -half), Vec3::new(tx + half, top + 1.2, half));
        let mut d = Put { g: &mut parts.door, t };
        for (axis, sgn) in [(0, 1.0f32), (0, -1.0), (2, 1.0), (2, -1.0)] {
            let face = half + 0.02;
            let at = |u: f32, y: f32| {
                if axis == 0 { Vec3::new(tx + sgn * face, y, u) } else { Vec3::new(tx + u, y, sgn * face) }
            };
            let out = if axis == 0 { Vec3::X * sgn } else { Vec3::Z * sgn };
            d.quad(
                [at(-0.25, top + 0.3), at(0.25, top + 0.3), at(0.25, top + 1.0), at(-0.25, top + 1.0)],
                [Vec2::ZERO; 4],
                out,
            );
        }
        let mut r = Put { g: &mut parts.roof, t };
        let apex = Vec3::new(tx, s.size.y / 2.0, 0.0);
        let eave = half + 0.15;
        let c = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]
            .map(|(a, b)| Vec3::new(tx + a * eave, top + 1.2, b * eave));
        for k in 0..4 {
            let (a, b) = (c[k], c[(k + 1) % 4]);
            r.tri(
                [a, b, apex],
                [Vec2::ZERO, Vec2::X, Vec2::Y],
                (a + b) / 2.0 - Vec3::new(tx, top + 1.2, 0.0) + Vec3::Y * 0.3,
            );
        }
        r.quad(c, [Vec2::ZERO; 4], -Vec3::Y);
    }
}

/// A wayside cross, its corpus to +x: a post, the cross bar, and a little gabled roof over it.
pub fn wayside_cross(p: &Placed, wood: &mut GeoBuilder, roof: &mut GeoBuilder, corpus: &mut GeoBuilder) {
    let t = Transform::from_translation(p.pos).with_rotation(Quat::from_rotation_y(p.yaw));
    let mut w = Put { g: wood, t };
    w.block(Vec3::new(-0.09, -0.3, -0.09), Vec3::new(0.09, 3.4, 0.09));
    w.block(Vec3::new(-0.08, 2.45, -0.75), Vec3::new(0.08, 2.62, 0.75));
    let mut r = Put { g: roof, t };
    for side in [-1.0f32, 1.0] {
        let top = [
            Vec3::new(-0.45, 3.55, 0.0),
            Vec3::new(0.45, 3.55, 0.0),
            Vec3::new(0.45, 3.15, side * 0.95),
            Vec3::new(-0.45, 3.15, side * 0.95),
        ];
        r.solid(top, top.map(|p| p - Vec3::Y * 0.05));
    }
    let mut c = Put { g: corpus, t };
    c.block(Vec3::new(0.09, 1.75, -0.08), Vec3::new(0.16, 2.55, 0.08));
    c.block(Vec3::new(0.09, 2.47, -0.6), Vec3::new(0.15, 2.57, 0.6));
}

/// A cow's parts, by material: its hide (brown, or red), its white (a red cow's face and legs),
/// the dark of its hooves, muzzle and horns' tips, and its bell.
#[derive(Default)]
pub struct CowParts {
    pub brown: GeoBuilder,
    pub red: GeoBuilder,
    pub white: GeoBuilder,
    pub dark: GeoBuilder,
    pub bell: GeoBuilder,
}

/// A cow standing on the ground at `p`, its head to +x: down in the grass, or up looking about.
pub fn cow(p: &Placed, parts: &mut CowParts) {
    let t = Transform::from_translation(p.pos).with_rotation(Quat::from_rotation_y(p.yaw));
    let red = p.pick == 1;
    let grazing = (p.yaw * 7.0).sin() > -0.3;
    let (hy0, hy1) = if grazing { (0.12, 0.62) } else { (0.95, 1.45) };
    let mut h = Put { g: if red { &mut parts.red } else { &mut parts.brown }, t };
    h.block(Vec3::new(-0.95, 0.72, -0.37), Vec3::new(0.75, 1.38, 0.37));
    h.block(Vec3::new(-0.98, 0.9, -0.3), Vec3::new(-0.9, 1.32, 0.3));
    // The belly, and the hips and the withers standing up over the back.
    h.block(Vec3::new(-0.7, 0.6, -0.3), Vec3::new(0.55, 0.75, 0.3));
    h.block(Vec3::new(-0.9, 1.38, -0.28), Vec3::new(-0.55, 1.45, 0.28));
    h.block(Vec3::new(0.35, 1.38, -0.22), Vec3::new(0.72, 1.44, 0.22));
    // The neck, down to the grass or up.
    let (neck_lo, neck_hi) = if grazing { (0.55, 1.15) } else { (0.95, 1.4) };
    h.block(Vec3::new(0.7, neck_lo + 0.15, -0.22), Vec3::new(1.05, neck_hi, 0.22));
    // The tail.
    h.block(Vec3::new(-1.0, 0.45, -0.04), Vec3::new(-0.94, 1.3, 0.04));
    // The head and the legs: white on a red cow.
    let mut l = if red { Put { g: &mut parts.white, t } } else { h };
    l.block(Vec3::new(1.0, hy0, -0.17), Vec3::new(1.5, hy1, 0.17));
    for (x, z) in [(0.55, 0.22), (0.55, -0.22), (-0.75, 0.22), (-0.75, -0.22)] {
        l.block(Vec3::new(x - 0.07, 0.1, z - 0.07), Vec3::new(x + 0.07, 0.8, z + 0.07));
    }
    let mut d = Put { g: &mut parts.dark, t };
    for (x, z) in [(0.55, 0.22), (0.55, -0.22), (-0.75, 0.22), (-0.75, -0.22)] {
        d.block(Vec3::new(x - 0.08, 0.0, z - 0.08), Vec3::new(x + 0.08, 0.1, z + 0.08));
    }
    d.block(Vec3::new(1.45, hy0, -0.15), Vec3::new(1.53, hy0 + 0.18, 0.15));
    for z in [-1.0f32, 1.0] {
        d.block(Vec3::new(1.02, hy1, z * 0.12), Vec3::new(1.1, hy1 + 0.16, z * 0.22));
    }
    let bell_y = if grazing { 0.5 } else { 0.85 };
    Put { g: &mut parts.bell, t }.block(Vec3::new(0.86, bell_y, -0.09), Vec3::new(1.0, bell_y + 0.2, 0.09));
}

/// A round bale of hay lying on its side, its axis along x: straw (pick 0) or wrapped (pick 1).
pub fn bale(p: &Placed, g: &mut GeoBuilder) {
    let t = Transform::from_translation(p.pos).with_rotation(Quat::from_rotation_y(p.yaw));
    Put { g, t }.cylinder(-0.6, 0.6, 0.62, 0.0, 0.65, 14);
}

/// A tractor's parts: its paint, the black of its tyres, the dark of its cab's glass, and in
/// winter the snow on its cab's roof and bonnet. Its nose to +x.
#[derive(Default)]
pub struct TractorParts {
    pub paint: GeoBuilder,
    pub tyres: GeoBuilder,
    pub glass: GeoBuilder,
    pub snow: GeoBuilder,
}

pub fn tractor(p: &Placed, snow: bool, parts: &mut TractorParts) {
    let t = Transform::from_translation(p.pos).with_rotation(Quat::from_rotation_y(p.yaw));
    let mut b = Put { g: &mut parts.paint, t };
    b.block(Vec3::new(-0.4, 0.65, -0.45), Vec3::new(1.7, 1.45, 0.45));
    b.block(Vec3::new(-1.3, 0.55, -0.55), Vec3::new(-0.3, 1.2, 0.55));
    // The cab: a roof on four posts, glass between them.
    b.block(Vec3::new(-1.35, 2.5, -0.7), Vec3::new(-0.15, 2.62, 0.7));
    for (x, z) in [(-1.3, -0.65), (-1.3, 0.6), (-0.25, -0.65), (-0.25, 0.6)] {
        b.block(Vec3::new(x, 1.2, z), Vec3::new(x + 0.06, 2.5, z + 0.06));
    }
    b.block(Vec3::new(-1.35, 0.95, -1.15), Vec3::new(-0.35, 1.0, 1.15));
    Put { g: &mut parts.glass, t }.block(Vec3::new(-1.27, 1.25, -0.62), Vec3::new(-0.28, 2.48, 0.62));
    let mut w = Put { g: &mut parts.tyres, t };
    for z in [-0.85f32, 0.85] {
        w.cylinder_z(-0.85, 0.78, z, 0.42, 16);
        w.cylinder_z(1.25, 0.45, z * 0.9, 0.28, 12);
    }
    if snow {
        let mut s = Put { g: &mut parts.snow, t };
        s.block(Vec3::new(-1.32, 2.62, -0.67), Vec3::new(-0.18, 2.78, 0.67));
        s.block(Vec3::new(-0.3, 1.45, -0.42), Vec3::new(1.6, 1.55, 0.42));
    }
}

impl Put<'_> {
    /// A wheel: a cylinder of radius `r` and width `w` across z, its hub at (x, r, z).
    fn cylinder_z(&mut self, x: f32, r: f32, z: f32, w: f32, n: usize) {
        let t = self.t
            * Transform::from_translation(Vec3::new(x, r, z))
                .with_rotation(Quat::from_rotation_y(std::f32::consts::FRAC_PI_2));
        Put { g: self.g, t }.cylinder(-w / 2.0, w / 2.0, 0.0, 0.0, r, n);
    }
}

/// A stack of firewood against a barn's wall, the log ends to -z (out from the wall), under a
/// plank; in winter, snow on the plank.
pub fn woodpile(p: &Placed, snow: bool, ends: &mut GeoBuilder, bark: &mut GeoBuilder, cap: &mut GeoBuilder) {
    let t = Transform::from_translation(p.pos).with_rotation(Quat::from_rotation_y(p.yaw));
    let (hx, h, z0, z1) = (2.6, 1.7, -0.4, 0.4);
    Put { g: ends, t }.quad(
        [Vec3::new(-hx, -0.1, z0), Vec3::new(hx, -0.1, z0), Vec3::new(hx, h, z0), Vec3::new(-hx, h, z0)],
        [Vec2::new(0.0, 1.8 / 2.0), Vec2::new(2.0 * hx / 2.0, 1.8 / 2.0), Vec2::new(2.0 * hx / 2.0, 0.0), Vec2::ZERO],
        -Vec3::Z,
    );
    let mut b = Put { g: bark, t };
    b.block(Vec3::new(-hx, -0.1, z0 + 0.02), Vec3::new(hx, h, z1));
    b.block(Vec3::new(-hx - 0.1, h, z0 - 0.15), Vec3::new(hx + 0.1, h + 0.06, z1));
    if snow {
        Put { g: cap, t }.block(Vec3::new(-hx - 0.08, h + 0.06, z0 - 0.13), Vec3::new(hx + 0.08, h + 0.24, z1 - 0.05));
    }
}

/// Weathered larch boards, laid upright: sun-burnt nearly black, silver-grey where the rain
/// washes them, with dark seams (linear colour, `along` and `up` in metres).
pub fn board_albedo(along: f32, up: f32) -> [f32; 3] {
    let board = along / 0.22;
    let k = board.floor();
    let seam = if board.fract() < 0.07 { 0.5 } else { 1.0 };
    let tone = 0.8 + 0.35 * crate::terrain::fbm(k * 3.7, up * 0.15, 2);
    let grain = 0.88 + 0.2 * crate::terrain::fbm(along * 12.0, up * 1.1, 3);
    let v = seam * tone * grain;
    let grey = 0.4 * crate::terrain::fbm(k * 1.3 + 9.0, up * 0.4, 2);
    [0.075 * v + 0.02 * grey, 0.052 * v + 0.02 * grey, 0.034 * v + 0.02 * grey]
}

/// Round logs, laid one on another, with dark chinks between them.
pub fn log_albedo(along: f32, up: f32) -> [f32; 3] {
    let log = up / 0.24;
    let f = log.fract();
    let round = 1.0 - 1.6 * (f - 0.5).powi(2);
    let chink = if !(0.06..0.94).contains(&f) { 0.35 } else { 1.0 };
    let tone = 0.85 + 0.3 * crate::terrain::fbm(log.floor() * 2.9, along * 0.2, 2);
    let grain = 0.9 + 0.15 * crate::terrain::fbm(along * 1.5, up * 14.0, 3);
    let v = round * chink * tone * grain;
    [0.085 * v, 0.058 * v, 0.036 * v]
}

/// Wooden shingles in courses, down the slope (`up` runs down it), each a little lighter or
/// darker.
pub fn shingle_albedo(along: f32, up: f32) -> [f32; 3] {
    let course = (up / 0.18).floor();
    let shift = if course as i32 % 2 == 0 { 0.0 } else { 0.06 };
    let k = ((along + shift) / 0.12).floor();
    let edge = if (up / 0.18).fract() > 0.85 { 0.55 } else { 1.0 };
    let tone = 0.75 + 0.4 * crate::terrain::hash_pub(k as i32, course as i32);
    let v = edge * tone;
    [0.05 * v, 0.042 * v, 0.036 * v]
}

/// The ends of stacked logs: pale rings in dark bark.
pub fn log_end_albedo(along: f32, up: f32) -> [f32; 3] {
    let cell = Vec2::new(along / 0.17, up / 0.17);
    let row = cell.y.floor();
    let x = cell.x + if row as i32 % 2 == 0 { 0.0 } else { 0.5 };
    let d = Vec2::new(x.fract() - 0.5, cell.y.fract() - 0.5).length();
    let tone = 0.85 + 0.3 * crate::terrain::hash_pub(x.floor() as i32, row as i32);
    if d < 0.42 {
        let ring = 0.92 + 0.08 * (d * 40.0).sin();
        [0.36 * tone * ring, 0.26 * tone * ring, 0.15 * tone * ring]
    } else {
        [0.05, 0.035, 0.025]
    }
}

/// The barns, the huts, the chapel and the cross, the fences, the cows and the bales, the
/// tractors and the woodpiles.
pub fn spawn_outskirts(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    images: &mut Assets<Image>,
) {
    let Some(o) = farms::outskirts() else { return };
    let winter = crate::environment::winter();
    let tex = |f: fn(f32, f32) -> [f32; 3], images: &mut Assets<Image>| {
        images.add(texture(256, move |u, v| f(u * TILE, (1.0 - v) * TILE)))
    };
    let boards = tex(board_albedo, images);
    let logs = tex(log_albedo, images);
    let shingles = tex(shingle_albedo, images);
    let stone = tex(crate::building::stone_albedo, images);
    let ends = images.add(texture(128, |u, v| log_end_albedo(u * 2.0, v * 2.0)));
    let textured = |m: &mut Assets<StandardMaterial>, c: [f32; 3], tex: &Handle<Image>, rough: f32| {
        m.add(StandardMaterial {
            base_color: Color::srgb(c[0], c[1], c[2]),
            base_color_texture: Some(tex.clone()),
            perceptual_roughness: rough,
            ..default()
        })
    };
    let plain = |m: &mut Assets<StandardMaterial>, c: [f32; 3], rough: f32, metal: f32| {
        m.add(StandardMaterial {
            base_color: Color::srgb(c[0], c[1], c[2]),
            perceptual_roughness: rough,
            metallic: metal,
            ..default()
        })
    };
    let snow = plain(materials, [0.90, 0.92, 0.95], 0.75, 0.0);
    let base = textured(materials, [0.55, 0.55, 0.55], &stone, 0.9);
    let dark = plain(materials, [0.025, 0.02, 0.018], 0.9, 0.0);

    // The buildings, a set of parts for each kind (the farmhouses are the town's chalets).
    let looks = [
        (
            Kind::Barn,
            textured(materials, [1.0, 1.0, 1.0], &boards, 0.92),
            textured(materials, [1.0, 1.0, 1.0], &shingles, 0.85),
        ),
        (
            Kind::Hut,
            textured(materials, [1.0, 1.0, 1.0], &logs, 0.92),
            textured(materials, [0.9, 0.9, 0.9], &shingles, 0.85),
        ),
        (
            Kind::Chapel,
            plain(materials, [0.93, 0.92, 0.88], 0.85, 0.0),
            textured(materials, [1.0, 1.0, 1.0], &shingles, 0.85),
        ),
    ];
    // A few of the huts have a rusty tin roof instead of shingles.
    let tin = plain(materials, [0.30, 0.13, 0.07], 0.6, 0.3);
    let mut tin_roofs = ShedParts::default();
    for (kind, walls, roof) in looks {
        let mut parts = ShedParts::default();
        for (i, s) in o.sheds.iter().enumerate().filter(|(_, s)| s.kind == kind) {
            if kind == Kind::Hut && i % 3 == 0 {
                let mut p = ShedParts::default();
                shed(s, winter, &mut p);
                merge(&mut parts.base, p.base);
                merge(&mut parts.walls, p.walls);
                merge(&mut parts.door, p.door);
                merge(&mut tin_roofs.roof, p.roof);
                merge(&mut parts.snow, p.snow);
            } else {
                shed(s, winter, &mut parts);
            }
        }
        let name = format!("{kind:?}s");
        commands.spawn((Name::new(name), rt(meshes.add(parts.walls.build()), walls, Transform::IDENTITY)));
        commands.spawn(rt(meshes.add(parts.base.build()), base.clone(), Transform::IDENTITY));
        commands.spawn(rt(meshes.add(parts.door.build()), dark.clone(), Transform::IDENTITY));
        commands.spawn(rt(
            meshes.add(parts.roof.build()),
            if winter { snow.clone() } else { roof },
            Transform::IDENTITY,
        ));
        if winter {
            commands.spawn(rt(meshes.add(parts.snow.build()), snow.clone(), Transform::IDENTITY));
        }
    }
    if !tin_roofs.roof.pos.is_empty() {
        commands.spawn(rt(
            meshes.add(tin_roofs.roof.build()),
            if winter { snow.clone() } else { tin },
            Transform::IDENTITY,
        ));
    }

    // The wayside cross.
    let (mut wood, mut cap, mut corpus) = Default::default();
    wayside_cross(&o.cross, &mut wood, &mut cap, &mut corpus);
    let larch = plain(materials, [0.16, 0.10, 0.06], 0.9, 0.0);
    commands.spawn(rt(meshes.add(GeoBuilder::build(wood)), larch.clone(), Transform::IDENTITY));
    commands.spawn(rt(
        meshes.add(GeoBuilder::build(cap)),
        if winter { snow.clone() } else { larch.clone() },
        Transform::IDENTITY,
    ));
    commands.spawn(rt(
        meshes.add(GeoBuilder::build(corpus)),
        plain(materials, [0.75, 0.68, 0.55], 0.6, 0.0),
        Transform::IDENTITY,
    ));

    // The rail fences: weathered, silver-grey larch; in winter, snow along the top rails.
    let fences = crate::streetscape::fence_parts(&o.fences, winter, crate::terrain::ground_height);
    let rails = plain(materials, [0.26, 0.22, 0.18], 0.9, 0.0);
    crate::model::spawn_tiled(commands, meshes, fences.wood, &rails, Name::new("farm fences"));
    if let Some(cap) = fences.snow {
        crate::model::spawn_tiled(commands, meshes, cap, &snow, (Name::new("fence snow"), NotShadowCaster));
    }

    // The tractors and the woodpiles, all year.
    let mut t = TractorParts::default();
    for p in &o.tractors {
        tractor(p, winter, &mut t);
    }
    let paint = plain(materials, [0.32, 0.04, 0.02], 0.35, 0.2);
    commands.spawn((Name::new("tractors"), rt(meshes.add(t.paint.build()), paint, Transform::IDENTITY)));
    commands.spawn(rt(
        meshes.add(t.tyres.build()),
        plain(materials, [0.02, 0.02, 0.02], 0.8, 0.0),
        Transform::IDENTITY,
    ));
    commands.spawn(rt(
        meshes.add(t.glass.build()),
        plain(materials, [0.03, 0.035, 0.04], 0.1, 0.0),
        Transform::IDENTITY,
    ));
    let (mut log_ends, mut bark, mut pile_snow) = Default::default();
    for p in &o.woodpiles {
        woodpile(p, winter, &mut log_ends, &mut bark, &mut pile_snow);
    }
    commands.spawn(rt(
        meshes.add(GeoBuilder::build(log_ends)),
        textured(materials, [1.0, 1.0, 1.0], &ends, 0.9),
        Transform::IDENTITY,
    ));
    commands.spawn(rt(
        meshes.add(GeoBuilder::build(bark)),
        plain(materials, [0.09, 0.06, 0.04], 0.95, 0.0),
        Transform::IDENTITY,
    ));
    if winter {
        commands.spawn(rt(meshes.add(GeoBuilder::build(t.snow)), snow.clone(), Transform::IDENTITY));
        commands.spawn(rt(meshes.add(GeoBuilder::build(pile_snow)), snow.clone(), Transform::IDENTITY));
    } else {
        // Summer: the cows in the pasture and the bales in the meadow.
        let mut c = CowParts::default();
        for p in &o.cows {
            cow(p, &mut c);
        }
        let hides = [
            (c.brown, [0.20, 0.14, 0.10], 0.8, 0.0),
            (c.red, [0.30, 0.10, 0.04], 0.8, 0.0),
            (c.white, [0.78, 0.75, 0.68], 0.8, 0.0),
            (c.dark, [0.03, 0.025, 0.02], 0.7, 0.0),
            (c.bell, [0.55, 0.42, 0.15], 0.35, 0.9),
        ];
        for (g, col, rough, metal) in hides {
            commands.spawn(rt(meshes.add(g.build()), plain(materials, col, rough, metal), Transform::IDENTITY));
        }
        let (mut straw, mut wrapped) = (GeoBuilder::default(), GeoBuilder::default());
        for p in &o.bales {
            bale(p, if p.pick == 0 { &mut straw } else { &mut wrapped });
        }
        commands.spawn((
            Name::new("bales"),
            rt(meshes.add(straw.build()), plain(materials, [0.50, 0.40, 0.18], 0.95, 0.0), Transform::IDENTITY),
        ));
        commands.spawn(rt(
            meshes.add(wrapped.build()),
            plain(materials, [0.80, 0.82, 0.80], 0.35, 0.0),
            Transform::IDENTITY,
        ));
    }

    // At dusk in winter, a lantern lit by each barn's door.
    if crate::festive::festive() {
        let lantern = crate::festive::lantern(materials);
        let head = meshes.add(crate::mesh_util::finish(Cuboid::new(0.25, 0.32, 0.25).mesh().build()));
        for s in o.sheds.iter().filter(|s| matches!(s.kind, Kind::Barn | Kind::Chapel)) {
            let at = barn_lantern(s);
            commands.spawn((rt(head.clone(), lantern.clone(), Transform::from_translation(at)), NotShadowCaster));
        }
    }
}

/// Where the lantern by a barn's (or the chapel's) door hangs: on the gable wall beside the door,
/// above head height.
pub fn barn_lantern(s: &Shed) -> Vec3 {
    let side = if s.kind == Kind::Barn { 2.5 } else { 1.0 };
    let p = s.to_world(Vec2::new(s.size.x / 2.0 + 0.2, side));
    Vec3::new(p.x, s.foot() + s.plinth + if s.kind == Kind::Barn { 3.0 } else { 2.3 }, p.y)
}

/// Appends `b` to `a`.
fn merge(a: &mut GeoBuilder, b: GeoBuilder) {
    let n = a.pos.len() as u32;
    a.pos.extend(b.pos);
    a.uv.extend(b.uv);
    a.idx.extend(b.idx.into_iter().map(|i| i + n));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn a_shed(kind: Kind, pitch: f32) -> Shed {
        Shed {
            kind,
            center: Vec3::new(100.0, 5.0, 200.0),
            size: Vec3::new(22.0, 10.0, 14.0),
            yaw: 0.7,
            pitch,
            plinth: 1.5,
        }
    }

    /// Into the shed's own frame.
    fn local(s: &Shed, p: Vec3) -> Vec3 {
        Quat::from_rotation_y(-s.yaw) * (p - s.center)
    }

    /// A barn fills its box, as the drone sees it: its walls inside it, its roof's ridge at its
    /// top, the eaves and the gables reaching a little past the walls; and the door is at its +x
    /// end, low down, on the stone base.
    #[test]
    fn a_barn_fills_its_box() {
        let s = a_shed(Kind::Barn, 20.0);
        let mut parts = ShedParts::default();
        shed(&s, true, &mut parts);
        let half = s.size / 2.0;
        for p in &parts.walls.pos {
            let q = local(&s, *p);
            assert!(q.x.abs() <= half.x + 0.01 && q.z.abs() <= half.z + 0.01 && q.y.abs() <= half.y + 0.01, "{q}");
        }
        let roof: Vec<Vec3> = parts.roof.pos.iter().map(|p| local(&s, *p)).collect();
        let top = roof.iter().map(|q| q.y).fold(f32::MIN, f32::max);
        assert!((top - half.y).abs() < 0.01, "the ridge at {top}, the box's top at {}", half.y);
        let reach = roof.iter().map(|q| q.z.abs()).fold(0.0, f32::max);
        assert!(reach > half.z + 0.5 && reach < half.z + 1.5, "the eaves reach {reach}");
        let door: Vec<Vec3> = parts.door.pos.iter().map(|p| local(&s, *p)).collect();
        assert!(door.iter().all(|q| q.x > half.x));
        let sill = door.iter().map(|q| q.y).fold(f32::MAX, f32::min);
        assert!((sill - (-half.y + s.plinth)).abs() < 0.01, "the door's sill at {sill}");
        let base_top = parts.base.pos.iter().map(|p| local(&s, *p).y).fold(f32::MIN, f32::max);
        assert!((base_top - sill).abs() < 0.01, "the stone base comes up to the door");
        assert!(!parts.snow.pos.is_empty(), "snow on the roof in winter");
        let mut summer = ShedParts::default();
        shed(&s, false, &mut summer);
        assert!(summer.snow.pos.is_empty());
    }

    /// A barn's roof is broad and shallow; the chapel's is steep, with its bell turret over the
    /// ridge, all inside its box.
    #[test]
    fn the_chapel_has_a_bell_turret_inside_its_box() {
        let s = Shed { size: Vec3::new(7.5, 9.0, 5.5), ..a_shed(Kind::Chapel, 48.0) };
        let mut parts = ShedParts::default();
        shed(&s, false, &mut parts);
        let ys: Vec<f32> = parts.roof.pos.iter().map(|p| local(&s, *p).y).collect();
        let top = ys.iter().copied().fold(f32::MIN, f32::max);
        assert!((top - s.size.y / 2.0).abs() < 0.01, "the turret's point at the box's top");
        let walls_top = parts.walls.pos.iter().map(|p| local(&s, *p).y).fold(f32::MIN, f32::max);
        assert!(walls_top > s.size.y / 2.0 - TURRET && walls_top < s.size.y / 2.0, "the turret above the ridge");
    }

    /// A cow stands on its hooves, about 1.4 m high and 2.5 m long, a bell at its neck.
    #[test]
    fn a_cow_stands_on_its_hooves() {
        let p = Placed { pos: Vec3::new(10.0, 2.0, -5.0), yaw: 1.0, pick: 1 };
        let mut c = CowParts::default();
        cow(&p, &mut c);
        let all: Vec<Vec3> = [&c.red, &c.white, &c.dark, &c.bell].iter().flat_map(|g| g.pos.iter().copied()).collect();
        let low = all.iter().map(|q| q.y).fold(f32::MAX, f32::min);
        let high = all.iter().map(|q| q.y).fold(f32::MIN, f32::max);
        assert!((low - p.pos.y).abs() < 0.01, "a cow's hooves on the ground");
        assert!((1.3..1.6).contains(&(high - p.pos.y)), "a cow {} m high", high - p.pos.y);
        let long = all.iter().map(|q| (q.xz() - p.pos.xz()).length()).fold(0.0, f32::max);
        assert!((1.2..1.8).contains(&long));
        assert!(!c.bell.pos.is_empty() && c.brown.pos.is_empty(), "a red cow, with a bell");
    }

    /// The textures stay within the albedo of real materials: weathered wood is dark, the log
    /// ends are pale.
    #[test]
    fn weathered_wood_is_dark() {
        for k in 0..200 {
            let (a, u) = (k as f32 * 0.137, k as f32 * 0.071);
            for c in [board_albedo(a, u), log_albedo(a, u), shingle_albedo(a, u)] {
                assert!(c.iter().all(|&v| (0.0..0.15).contains(&v)), "{c:?}");
            }
            assert!(log_end_albedo(a, u).iter().all(|&v| v < 0.5));
        }
    }

    /// Every barn and hut and the chapel has its lantern on its door's wall, outside it.
    #[test]
    fn the_lanterns_hang_outside_by_the_doors() {
        let Some(o) = farms::outskirts() else { return };
        for s in o.sheds.iter().filter(|s| matches!(s.kind, Kind::Barn | Kind::Chapel)) {
            let l = barn_lantern(s);
            assert!(!s.contains(l.xz(), 0.0) && s.contains(l.xz(), 0.5));
            assert!(l.y > crate::terrain::ground_height(l.x, l.z) + 1.8);
        }
    }
}
