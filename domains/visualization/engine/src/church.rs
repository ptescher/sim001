//! The village church (`visualization_world::village`), built as a Tyrolean parish church, and
//! its churchyard: rendered walls with painted quoins, cornices and window surrounds; tall
//! round-arched windows of leaded glass that glow warm on a winter evening; a gabled porch on its
//! front with a wooden door; a tower with a clock on each side, louvred belfry openings and a
//! copper onion dome under a gilt cross; and round it, rows of graves with crosses of wrought iron
//! and of wood, snow-capped in winter with a few red lanterns, planted with flowers in summer, in
//! a low wall. Every part is merged into the town's tiles, a few draws for the lot; only the
//! church's body, its roofs, its dome and the walls cast shadows.

use crate::mesh_util::{GeoBuilder, texture};
use bevy::light::NotShadowCaster;
use bevy::math::Affine2;
use bevy::prelude::*;
use std::f32::consts::{PI, TAU};
use visualization_world::village::{self, GRAVE_LENGTH, GRAVE_WIDTH, Grave, Kind, PORCH_DEPTH, PORCH_HALF, Structure};

/// The parts of the church, by what they are made of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum P {
    /// White lime render.
    Plaster,
    /// Painted ochre architecture: quoins, cornices, window surrounds.
    Trim,
    /// Dressed grey stone: the socle, the sills, the door's surround, the graves' kerbs.
    Stone,
    /// Shingles (in winter, the snow on them).
    Roof,
    /// The dome's verdigris copper.
    Copper,
    /// Leaded glass.
    Glass,
    /// Dark oak: the door, the belfry's louvres, the wooden crosses.
    Wood,
    /// The dark inside of the belfry.
    Dark,
    /// The clock's dial.
    Dial,
    /// Wrought iron: the clock's hands, the iron crosses, the lanterns' lids.
    Iron,
    Gold,
    Snow,
    /// A grave lantern's red glass.
    Lantern,
    /// The graves' planting, and its flowers.
    Leaves,
    Red,
    Yellow,
}

pub const PARTS: usize = 16;
const ALL: [P; PARTS] = [
    P::Plaster,
    P::Trim,
    P::Stone,
    P::Roof,
    P::Copper,
    P::Glass,
    P::Wood,
    P::Dark,
    P::Dial,
    P::Iron,
    P::Gold,
    P::Snow,
    P::Lantern,
    P::Leaves,
    P::Red,
    P::Yellow,
];

/// The church's meshes in the world's frame, one a material; texture coordinates in metres (each
/// material scales them to its own texture), but for the dial's, which span it.
#[derive(Default)]
pub struct Parts(pub [GeoBuilder; PARTS]);

impl Parts {
    pub fn g(&mut self, p: P) -> &mut GeoBuilder {
        &mut self.0[p as usize]
    }

    /// A box centred at `c`, `h` either way along the axes `ax` (unit, square to one another).
    fn block(&mut self, p: P, c: Vec3, ax: [Vec3; 3], h: Vec3) {
        let g = self.g(p);
        for axis in 0..3 {
            let (u, v) = ((axis + 1) % 3, (axis + 2) % 3);
            for s in [-1.0f32, 1.0] {
                let n = ax[axis] * s;
                let at = |a: f32, b: f32| c + n * h[axis] + ax[u] * a * h[u] + ax[v] * b * h[v];
                // Laid in metres: up the face where it stands, along it across.
                let uv = |q: Vec3| {
                    let (du, dv) = (ax[u], ax[v]);
                    if du.y.abs() > 0.5 {
                        Vec2::new(q.dot(dv), -q.y)
                    } else if dv.y.abs() > 0.5 {
                        Vec2::new(q.dot(du), -q.y)
                    } else {
                        Vec2::new(q.dot(du), q.dot(dv))
                    }
                };
                let ids = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)].map(|(a, b)| {
                    let q = at(a, b);
                    g.vert(q, uv(q))
                });
                g.quad(ids[0], ids[1], ids[2], ids[3], n);
            }
        }
    }

    /// A flat polygon (convex, its points in order) on `face`, `out` proud of it, as a fan.
    fn polygon(&mut self, p: P, face: &Face, pts: &[Vec2], out: f32, uv: impl Fn(Vec2) -> Vec2) {
        let g = self.g(p);
        let mid = pts.iter().sum::<Vec2>() / pts.len() as f32;
        let c = g.vert(face.at(mid.x, mid.y, out), uv(mid));
        let ids: Vec<u32> = pts.iter().map(|&q| g.vert(face.at(q.x, q.y, out), uv(q))).collect();
        for k in 0..ids.len() {
            g.tri(c, ids[k], ids[(k + 1) % ids.len()], face.n);
        }
    }

    /// A band between two outlines of as many points (open: not closed back to the first).
    fn band(&mut self, p: P, face: &Face, inner: &[Vec2], outer: &[Vec2], out: f32) {
        let g = self.g(p);
        let v = |g: &mut GeoBuilder, q: Vec2| g.vert(face.at(q.x, q.y, out), Vec2::new(q.x, -q.y));
        for k in 0..inner.len() - 1 {
            let ids = [v(g, inner[k]), v(g, inner[k + 1]), v(g, outer[k + 1]), v(g, outer[k])];
            g.quad(ids[0], ids[1], ids[2], ids[3], face.n);
        }
    }

    /// A body of revolution about the vertical through `base`: `profile` its (radius, height)
    /// from the bottom up, `segs` sides.
    fn lathe(&mut self, p: P, base: Vec3, profile: &[(f32, f32)], segs: usize) {
        let g = self.g(p);
        let mut rings = vec![];
        for &(r, y) in profile {
            let ring: Vec<u32> = (0..=segs)
                .map(|k| {
                    let a = k as f32 / segs as f32 * TAU;
                    g.vert(base + Vec3::new(r * a.cos(), y, r * a.sin()), Vec2::new(a * 0.5, -y))
                })
                .collect();
            rings.push(ring);
        }
        for w in rings.windows(2) {
            for k in 0..segs {
                let a = (k as f32 + 0.5) / segs as f32 * TAU;
                let out = Vec3::new(a.cos(), 0.35, a.sin());
                g.quad(w[0][k], w[0][k + 1], w[1][k + 1], w[1][k], out);
            }
        }
    }
}

/// A face of a wall: `o` the middle of its foot, `r` along it (to the right, looking at it from
/// outside), `n` out of it.
#[derive(Clone, Copy)]
struct Face {
    o: Vec3,
    r: Vec3,
    n: Vec3,
}

impl Face {
    fn new(o: Vec3, n: Vec3) -> Face {
        Face { o, r: Vec3::Y.cross(n), n }
    }

    fn at(&self, a: f32, y: f32, out: f32) -> Vec3 {
        self.o + self.r * a + Vec3::Y * y + self.n * out
    }

    /// A box on the face: from `a.0` to `a.1` along it, `y.0` to `y.1` up it, `o.0` to `o.1` out.
    fn block(&self, parts: &mut Parts, p: P, a: (f32, f32), y: (f32, f32), o: (f32, f32)) {
        let c = self.at((a.0 + a.1) / 2.0, (y.0 + y.1) / 2.0, (o.0 + o.1) / 2.0);
        let h = Vec3::new((a.1 - a.0).abs() / 2.0, (y.1 - y.0).abs() / 2.0, (o.1 - o.0).abs() / 2.0);
        parts.block(p, c, [self.r, Vec3::Y, self.n], h);
    }
}

/// A round-arched opening in a wall: its middle `x` along the wall, its sill, where its arch
/// springs, and half its width (the arch's radius), all in metres.
#[derive(Clone, Copy, Debug)]
pub struct Opening {
    pub x: f32,
    pub sill: f32,
    pub spring: f32,
    pub half: f32,
}

impl Opening {
    /// Its outline, `grow` larger all round, from the foot of its left side up and over the arch
    /// to the foot of its right side.
    fn outline(&self, grow: f32) -> Vec<Vec2> {
        const STEPS: usize = 10;
        let h = self.half + grow;
        let mut pts = vec![Vec2::new(self.x - h, self.sill - grow), Vec2::new(self.x - h, self.spring)];
        for i in 1..STEPS {
            let a = PI - PI * i as f32 / STEPS as f32;
            pts.push(Vec2::new(self.x + h * a.cos(), self.spring + h * a.sin()));
        }
        pts.push(Vec2::new(self.x + h, self.spring));
        pts.push(Vec2::new(self.x + h, self.sill - grow));
        pts
    }

    /// A window of leaded glass in it, in a painted surround, on a stone sill (in winter, with
    /// snow on it).
    fn window(&self, parts: &mut Parts, face: &Face, winter: bool) {
        parts.polygon(P::Glass, face, &self.outline(0.0), 0.012, |q| Vec2::new(q.x - self.x, -q.y));
        parts.band(P::Trim, face, &self.outline(0.0), &self.outline(0.2), 0.025);
        let w = (self.x - self.half - 0.25, self.x + self.half + 0.25);
        face.block(parts, P::Stone, w, (self.sill - 0.16, self.sill), (0.0, 0.14));
        if winter {
            face.block(parts, P::Snow, w, (self.sill, self.sill + 0.05), (0.0, 0.13));
        }
    }
}

/// The time on the church clock (hours, minutes): a December dusk as the lights come on, or a
/// summer afternoon under the west-south-west sun.
pub fn clock_time(winter: bool) -> (u32, u32) {
    if winter { (16, 40) } else { (16, 10) }
}

/// The clock's hands at `h`:`m` (rad, clockwise from twelve): the hour hand's and the minute
/// hand's.
pub fn hand_angles(h: u32, m: u32) -> (f32, f32) {
    let hour = ((h % 12) as f32 + m as f32 / 60.0) / 12.0 * TAU;
    (hour, m as f32 / 60.0 * TAU)
}

/// A leaded window's quarries: diamonds this wide and tall (m), and the lead between them (as a
/// share of a quarry).
const QUARRY: (f32, f32) = (0.15, 0.2);
const CAME: f32 = 0.07;
/// The glass texture covers this many metres either way (iron saddle bars cross it at its foot).
const GLASS_TILE: f32 = 0.6;

/// How much light comes through a leaded window at `along` and `up` metres: none through the
/// lead cames between the diamond quarries and the iron saddle bars across, through each quarry
/// a little more or less, as old glass is uneven.
pub fn glass_light(along: f32, up: f32) -> f32 {
    let (u, w) = (along / QUARRY.0, up / QUARRY.1);
    let (s, t) = (u + w, u - w);
    let near = |x: f32| (x - x.round()).abs();
    if near(s) < CAME / 2.0 || near(t) < CAME / 2.0 || near(up / GLASS_TILE) < 0.025 {
        return 0.0;
    }
    let pane = crate::terrain::hash_pub(s.floor() as i32 * 7 + 3, t.floor() as i32 * 13 + 5);
    0.7 + 0.3 * pane
}

/// The nave's windows down each long side, as openings along the wall from its middle, a bay of
/// five metres apart.
pub fn nave_windows(size: Vec3) -> Vec<Opening> {
    let bays = ((size.x - 4.0) / 5.0).floor().max(1.0) as usize;
    let first = -(bays as f32 - 1.0) * 5.0 / 2.0;
    (0..bays).map(|k| Opening { x: first + 5.0 * k as f32, sill: 2.3, spring: 5.1, half: 0.7 }).collect()
}

/// The pitch of the nave's roof (deg, as the village lays it out) and the eaves' height over the
/// floor (m).
const PITCH: f32 = 50.0;
fn eaves(size: Vec3) -> f32 {
    size.y - (size.z / 2.0) * PITCH.to_radians().tan()
}

/// The clock's middle, as a share of the tower's height; its dial's radius (m).
const CLOCK_AT: f32 = 0.7;
const DIAL: f32 = 1.05;

/// The tower's clocks: each dial's middle (world) and the way it faces, one on each side, high up
/// under the belfry.
pub fn clock_faces(tower: &Structure) -> Vec<(Vec3, Vec3)> {
    let rot = Quat::from_rotation_y(tower.yaw);
    let foot = Vec3::new(tower.center.x, tower.floor(), tower.center.z);
    let half = tower.size.x / 2.0;
    [Vec3::X, -Vec3::X, Vec3::Z, -Vec3::Z]
        .iter()
        .map(|&d| {
            let n = rot * d;
            (foot + n * (half + 0.06) + Vec3::Y * (tower.size.y * CLOCK_AT), n)
        })
        .collect()
}

/// The church: its nave, porch and tower, in the world's frame.
pub fn church_parts(church: &Structure, tower: &Structure, winter: bool) -> Parts {
    let mut parts = Parts::default();
    nave(&mut parts, church, winter);
    tower_parts(&mut parts, tower, winter);
    parts
}

/// Quoins painted up a corner: on each of its two faces (each from the corner inward along `d`,
/// out along `n`), blocks long and short in turn, the next course the other way round.
fn quoins(parts: &mut Parts, corner: Vec3, faces: [(Vec3, Vec3); 2], (y0, y1): (f32, f32)) {
    const COURSE: f32 = 0.55;
    let n = ((y1 - y0) / COURSE).floor() as usize;
    for k in 0..n {
        let (lo, hi) = (y0 + COURSE * k as f32, y0 + COURSE * (k as f32 + 1.0) - 0.06);
        for (j, &(d, out)) in faces.iter().enumerate() {
            let w = if (k + j) % 2 == 0 { 0.85 } else { 0.5 };
            let pts = [
                corner + out * 0.015 + Vec3::Y * lo,
                corner + out * 0.015 + d * w + Vec3::Y * lo,
                corner + out * 0.015 + d * w + Vec3::Y * hi,
                corner + out * 0.015 + Vec3::Y * hi,
            ];
            let g = parts.g(P::Trim);
            let ids = pts.map(|p| g.vert(p, Vec2::new(p.x + p.z, -p.y)));
            g.quad(ids[0], ids[1], ids[2], ids[3], out);
        }
    }
}

/// A gabled roof over a box in `frame` (its own x along the ridge, from `xs.0` to `xs.1`, `half`
/// either side of it), from the eaves at `eaves` up to the ridge at `ridge`, reaching `over` past
/// the walls, `thick` thick; its shingles laid in metres down the slope.
#[allow(clippy::too_many_arguments)]
fn gable_roof(
    parts: &mut Parts,
    frame: &Transform,
    (x0, x1): (f32, f32),
    half: f32,
    eaves: f32,
    ridge: f32,
    over: f32,
    thick: f32,
) {
    let slope = (ridge - eaves) / half;
    let (c, low) = (half + over, eaves - over * slope);
    let at = |x: f32, y: f32, z: f32| frame.transform_point(Vec3::new(x, y, z));
    let fall = (c * c + (ridge - low) * (ridge - low)).sqrt();
    let g = parts.g(P::Roof);
    for s in [-1.0f32, 1.0] {
        let n = frame.rotation * Vec3::new(0.0, 1.0, s * slope).normalize();
        for (dy, out) in [(thick, n), (0.0, -n)] {
            let q = [
                g.vert(at(x0, ridge + dy, 0.0), Vec2::new(x0, 0.0)),
                g.vert(at(x1, ridge + dy, 0.0), Vec2::new(x1, 0.0)),
                g.vert(at(x1, low + dy, s * c), Vec2::new(x1, fall)),
                g.vert(at(x0, low + dy, s * c), Vec2::new(x0, fall)),
            ];
            g.quad(q[0], q[1], q[2], q[3], out);
        }
        // The fascia along the eaves, and the verge at each end.
        let side = frame.rotation * Vec3::Z * s;
        let q = [
            g.vert(at(x0, low, s * c), Vec2::new(x0, 0.0)),
            g.vert(at(x1, low, s * c), Vec2::new(x1, 0.0)),
            g.vert(at(x1, low + thick, s * c), Vec2::new(x1, thick)),
            g.vert(at(x0, low + thick, s * c), Vec2::new(x0, thick)),
        ];
        g.quad(q[0], q[1], q[2], q[3], side);
        for x in [x0, x1] {
            let end = frame.rotation * Vec3::X * (x - (x0 + x1) / 2.0).signum();
            let q = [
                g.vert(at(x, ridge, 0.0), Vec2::new(0.0, 0.0)),
                g.vert(at(x, low, s * c), Vec2::new(c, 0.0)),
                g.vert(at(x, low + thick, s * c), Vec2::new(c, thick)),
                g.vert(at(x, ridge + thick, 0.0), Vec2::new(0.0, thick)),
            ];
            g.quad(q[0], q[1], q[2], q[3], end);
        }
    }
}

/// Walls of a gabled box in `frame`: from `xs.0` to `xs.1` along, `half` either side, up to
/// `eaves`, and a gable up to `ridge` at its far end (and with `both`, at its near end too).
fn gabled_walls(
    parts: &mut Parts,
    frame: &Transform,
    (x0, x1): (f32, f32),
    half: f32,
    (eaves, ridge): (f32, f32),
    both: bool,
) {
    let at = |x: f32, y: f32, z: f32| frame.transform_point(Vec3::new(x, y, z));
    let g = parts.g(P::Plaster);
    for s in [-1.0f32, 1.0] {
        let n = frame.rotation * Vec3::Z * s;
        let q = [
            g.vert(at(x0, 0.0, s * half), Vec2::new(x0, 0.0)),
            g.vert(at(x1, 0.0, s * half), Vec2::new(x1, 0.0)),
            g.vert(at(x1, eaves, s * half), Vec2::new(x1, -eaves)),
            g.vert(at(x0, eaves, s * half), Vec2::new(x0, -eaves)),
        ];
        g.quad(q[0], q[1], q[2], q[3], n);
    }
    for (x, s) in [(x0, -1.0f32), (x1, 1.0)] {
        if s < 0.0 && !both {
            continue;
        }
        let n = frame.rotation * Vec3::X * s;
        let pts = [(-half, 0.0), (half, 0.0), (half, eaves), (0.0, ridge), (-half, eaves)];
        let ids: Vec<u32> = pts.iter().map(|&(z, y)| g.vert(at(x, y, z), Vec2::new(z, -y))).collect();
        g.quad(ids[0], ids[1], ids[2], ids[4], n);
        g.tri(ids[4], ids[2], ids[3], n);
    }
}

/// The nave: its walls, roof, socle, quoins and cornices, its windows, and the porch on its front
/// with the door.
fn nave(parts: &mut Parts, s: &Structure, winter: bool) {
    let frame = Transform::from_translation(Vec3::new(s.center.x, s.floor(), s.center.z))
        .with_rotation(Quat::from_rotation_y(s.yaw));
    let (la, lc) = (s.size.x / 2.0, s.size.z / 2.0);
    let (eaves, ridge) = (eaves(s.size), s.size.y);
    let local = |x: f32, y: f32, z: f32| frame.transform_point(Vec3::new(x, y, z));
    let dir = |v: Vec3| frame.rotation * v;
    gabled_walls(parts, &frame, (-la, la), lc, (eaves, ridge), true);
    gable_roof(parts, &frame, (-la - 0.6, la + 0.6), lc, eaves, ridge, 0.7, if winter { 0.45 } else { 0.18 });
    // The socle of dressed stone, and the cornice under the eaves (on the gables, at their foot).
    let sides = [
        (local(0.0, 0.0, lc), dir(Vec3::Z), la),
        (local(0.0, 0.0, -lc), -dir(Vec3::Z), la),
        (local(la, 0.0, 0.0), dir(Vec3::X), lc),
        (local(-la, 0.0, 0.0), -dir(Vec3::X), lc),
    ];
    for (o, n, half) in sides {
        let face = Face::new(o, n);
        face.block(parts, P::Stone, (-half - 0.05, half + 0.05), (0.0, 0.6), (0.0, 0.05));
        face.block(parts, P::Trim, (-half - 0.1, half + 0.1), (eaves - 0.45, eaves - 0.05), (0.0, 0.12));
        if winter {
            face.block(parts, P::Snow, (-half - 0.1, half + 0.1), (eaves - 0.05, eaves), (0.0, 0.12));
        }
    }
    for (sx, sz) in [(-1.0f32, -1.0f32), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
        let corner = local(sx * la, 0.0, sz * lc);
        let faces = [(dir(-Vec3::X * sx), dir(Vec3::Z * sz)), (dir(-Vec3::Z * sz), dir(Vec3::X * sx))];
        quoins(parts, corner, faces, (0.6, eaves - 0.5));
    }
    // Tall round-arched windows down both sides.
    for side in [-1.0f32, 1.0] {
        let face = Face::new(local(0.0, 0.0, side * lc), dir(Vec3::Z * side));
        for w in nave_windows(s.size) {
            w.window(parts, &face, winter);
        }
    }
    // The front: the porch, a window either side of it and a round window in the gable.
    let front = Face::new(local(la, 0.0, 0.0), dir(Vec3::X));
    for x in [-3.6f32, 3.6] {
        Opening { x, sill: 2.8, spring: 5.2, half: 0.5 }.window(parts, &front, winter);
    }
    let oculus = |grow: f32| -> Vec<Vec2> {
        (0..=24).map(|k| Vec2::from_angle(k as f32 / 24.0 * TAU) * (0.85 + grow) + Vec2::new(0.0, 9.4)).collect()
    };
    parts.polygon(P::Glass, &front, &oculus(0.0)[..24], 0.012, |q| Vec2::new(q.x, -q.y));
    parts.band(P::Trim, &front, &oculus(0.0), &oculus(0.22), 0.025);
    porch(parts, s, &frame, winter);
}

/// The porch on the church's front: a little gabled house of its own, its arched wooden door in a
/// stone surround, up a step.
fn porch(parts: &mut Parts, s: &Structure, frame: &Transform, winter: bool) {
    let la = s.size.x / 2.0;
    let (x0, x1) = (la - 0.1, la + PORCH_DEPTH);
    let (eaves, ridge) = (3.3, 3.3 + PORCH_HALF);
    gabled_walls(parts, frame, (x0, x1), PORCH_HALF, (eaves, ridge), false);
    gable_roof(parts, frame, (x0, x1 + 0.35), PORCH_HALF, eaves, ridge, 0.35, if winter { 0.35 } else { 0.14 });
    let face = Face::new(frame.transform_point(Vec3::new(x1, 0.0, 0.0)), frame.rotation * Vec3::X);
    face.block(parts, P::Stone, (-PORCH_HALF - 0.05, PORCH_HALF + 0.05), (0.0, 0.5), (0.0, 0.05));
    let door = Opening { x: 0.0, sill: 0.0, spring: 2.0, half: 0.8 };
    parts.polygon(P::Wood, &face, &door.outline(0.0), 0.02, |q| Vec2::new(q.x, -q.y));
    parts.band(P::Stone, &face, &door.outline(0.0), &door.outline(0.22), 0.04);
    // Its ring handle, and the step up to it.
    face.block(parts, P::Iron, (0.18, 0.28), (1.0, 1.1), (0.02, 0.06));
    face.block(parts, P::Stone, (-1.1, 1.1), (-0.1, 0.12), (0.0, 0.5));
    // Painted quoins on its front corners, the cornice along its gable's foot.
    let side = frame.rotation * Vec3::Z;
    for sz in [-1.0f32, 1.0] {
        let corner = frame.transform_point(Vec3::new(x1, 0.0, sz * PORCH_HALF));
        quoins(parts, corner, [(-side * sz, face.n), (-face.n, side * sz)], (0.5, eaves - 0.3));
    }
    face.block(parts, P::Trim, (-PORCH_HALF - 0.08, PORCH_HALF + 0.08), (eaves - 0.3, eaves), (0.0, 0.1));
}

/// The onion dome on the tower, (radius, height over the tower's top): a flared skirt, a neck, the
/// swelling bulb, a lantern, a second small onion and its spike.
const ONION: [(f32, f32); 18] = [
    (3.0, 0.0),
    (2.85, 0.35),
    (2.3, 1.1),
    (1.8, 1.7),
    (1.7, 2.2),
    (2.1, 2.9),
    (2.3, 3.6),
    (2.1, 4.4),
    (1.45, 5.2),
    (0.7, 5.8),
    (0.45, 6.1),
    (0.45, 7.0),
    (0.78, 7.05),
    (0.85, 7.5),
    (0.7, 8.0),
    (0.35, 8.5),
    (0.12, 9.0),
    (0.05, 9.8),
];

/// The tower: its rendered shaft, quoins and string courses, small windows lighting its stair, a
/// clock on each side, the belfry's twin louvred openings, and over its cornice the copper onion
/// dome under a gilt ball and cross.
fn tower_parts(parts: &mut Parts, t: &Structure, winter: bool) {
    let rot = Quat::from_rotation_y(t.yaw);
    let foot = Vec3::new(t.center.x, t.floor(), t.center.z);
    let (half, h) = (t.size.x / 2.0, t.size.y);
    let (hour, minute) = hand_angles(clock_time(winter).0, clock_time(winter).1);
    let belfry = h * 0.79;
    for d in [Vec3::X, -Vec3::X, Vec3::Z, -Vec3::Z] {
        let n = rot * d;
        let face = Face::new(foot + n * half, n);
        let g = parts.g(P::Plaster);
        let q = [(-half, 0.0), (half, 0.0), (half, h), (-half, h)]
            .map(|(a, y)| g.vert(face.at(a, y, 0.0), Vec2::new(a, -y)));
        g.quad(q[0], q[1], q[2], q[3], n);
        face.block(parts, P::Stone, (-half - 0.05, half + 0.05), (0.0, 0.6), (0.0, 0.05));
        // String courses at the nave's eaves, under the clock and at the belfry's floor, and the
        // cornice at the top.
        for (y, tall, proud) in
            [(8.0, 0.25, 0.08), (h * CLOCK_AT - 1.7, 0.25, 0.08), (belfry, 0.3, 0.1), (h - 0.55, 0.55, 0.22)]
        {
            face.block(parts, P::Trim, (-half - proud, half + proud), (y, y + tall), (0.0, proud));
            if winter {
                face.block(parts, P::Snow, (-half - proud, half + proud), (y + tall, y + tall + 0.05), (0.0, proud));
            }
        }
        // A slit window lighting the stair (not on the side the nave stands against).
        if d != Vec3::X {
            Opening { x: 0.0, sill: 10.8, spring: 12.2, half: 0.25 }.window(parts, &face, winter);
        }
        // The clock: its dial, a gilt ring round it, its hands.
        let (cy, out) = (h * CLOCK_AT, 0.06);
        let g = parts.g(P::Dial);
        let c = g.vert(face.at(0.0, cy, out), Vec2::splat(0.5));
        let ring: Vec<u32> = (0..=32)
            .map(|k| {
                let a = k as f32 / 32.0 * TAU;
                let uv = Vec2::new(0.5 + 0.5 * a.cos(), 0.5 - 0.5 * a.sin());
                g.vert(face.at(DIAL * a.cos(), cy + DIAL * a.sin(), out), uv)
            })
            .collect();
        for k in 0..32 {
            g.tri(c, ring[k], ring[k + 1], n);
        }
        let circle = |r: f32| -> Vec<Vec2> {
            (0..=32).map(|k| Vec2::from_angle(k as f32 / 32.0 * TAU) * r + Vec2::new(0.0, cy)).collect()
        };
        parts.band(P::Gold, &face, &circle(DIAL), &circle(DIAL + 0.12), out + 0.01);
        for (angle, len, width, proud) in [(hour, 0.6, 0.09, 0.03), (minute, 0.9, 0.06, 0.05)] {
            let d2 = Vec2::new(angle.sin(), angle.cos());
            let side = d2.perp() * width / 2.0;
            let base = Vec2::new(0.0, cy) - d2 * 0.12;
            let tip = Vec2::new(0.0, cy) + d2 * len;
            parts.polygon(
                P::Iron,
                &face,
                &[base - side, base + side, tip + side * 0.3, tip - side * 0.3],
                out + proud,
                |q| q,
            );
        }
        // The belfry: twin round-arched openings, dark within, closed by wooden louvres.
        for x in [-0.62f32, 0.62] {
            let o = Opening { x, sill: belfry + 0.6, spring: belfry + 2.6, half: 0.42 };
            parts.polygon(P::Dark, &face, &o.outline(0.0), 0.005, |q| q);
            parts.band(P::Trim, &face, &o.outline(0.0), &o.outline(0.16), 0.025);
            let mut y = o.sill + 0.15;
            while y < o.spring {
                face.block(parts, P::Wood, (x - o.half + 0.02, x + o.half - 0.02), (y, y + 0.06), (0.0, 0.1));
                y += 0.28;
            }
            face.block(parts, P::Stone, (x - o.half - 0.15, x + o.half + 0.15), (o.sill - 0.15, o.sill), (0.0, 0.14));
        }
    }
    for (sx, sz) in [(-1.0f32, -1.0f32), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
        let corner = foot + rot * Vec3::new(sx * half, 0.0, sz * half);
        let (dx, dz) = (rot * Vec3::X * sx, rot * Vec3::Z * sz);
        quoins(parts, corner, [(-dx, dz), (-dz, dx)], (0.6, h - 0.6));
    }
    // The top of the shaft, under the dome.
    let top = foot + Vec3::Y * h;
    let ax = [rot * Vec3::X, Vec3::Y, rot * Vec3::Z];
    parts.block(P::Trim, top, ax, Vec3::new(half + 0.22, 0.02, half + 0.22));
    if winter {
        parts.block(P::Snow, top + Vec3::Y * 0.06, ax, Vec3::new(half + 0.2, 0.05, half + 0.2));
    }
    parts.lathe(P::Copper, top, &ONION, 16);
    // The gilt ball on the spike, and the cross on it.
    let tip = ONION[ONION.len() - 1].1;
    let ball: Vec<(f32, f32)> = (0..=8)
        .map(|k| {
            let a = k as f32 / 8.0 * PI;
            (a.sin() * 0.22, tip + 0.22 - a.cos() * 0.22)
        })
        .collect();
    parts.lathe(P::Gold, top, &ball, 10);
    parts.block(P::Gold, top + Vec3::Y * (tip + 1.25), ax, Vec3::new(0.06, 0.85, 0.06));
    parts.block(P::Gold, top + Vec3::Y * (tip + 1.6), ax, Vec3::new(0.06, 0.06, 0.45));
}

/// A grave, `k` its number: its bed (in winter a mound of snow, in summer planted with flowers in
/// a stone kerb), and at its head its cross of wrought iron with a gilt plaque or of wood under a
/// little gable roof; in winter snow on the cross, and on a few graves a red lantern.
pub fn grave_parts(g: &Grave, k: usize, winter: bool, parts: &mut Parts) {
    let f = Vec3::new(g.facing.x, 0.0, g.facing.y);
    let s = Vec3::new(-g.facing.y, 0.0, g.facing.x);
    let ax = [s, Vec3::Y, f];
    let at = |along: f32, up: f32, across: f32| g.head + f * along + Vec3::Y * up + s * across;
    let rnd = |n: i32| crate::terrain::hash_pub(k as i32 * 31 + 7, n);
    let bed = GRAVE_LENGTH / 2.0;
    if winter {
        parts.block(P::Snow, at(bed, 0.05, 0.0), ax, Vec3::new(GRAVE_WIDTH / 2.0, 0.13, bed - 0.05));
        parts.block(P::Snow, at(bed, 0.2, 0.0), ax, Vec3::new(GRAVE_WIDTH / 2.0 - 0.1, 0.05, bed - 0.18));
    } else {
        let kerb = [
            (at(0.12, 0.04, 0.0), Vec3::new(GRAVE_WIDTH / 2.0, 0.08, 0.05)),
            (at(GRAVE_LENGTH - 0.05, 0.04, 0.0), Vec3::new(GRAVE_WIDTH / 2.0, 0.08, 0.05)),
            (at(bed + 0.03, 0.04, GRAVE_WIDTH / 2.0 - 0.05), Vec3::new(0.05, 0.08, bed - 0.1)),
            (at(bed + 0.03, 0.04, -GRAVE_WIDTH / 2.0 + 0.05), Vec3::new(0.05, 0.08, bed - 0.1)),
        ];
        for (c, h) in kerb {
            parts.block(P::Stone, c, ax, h);
        }
        parts.block(P::Leaves, at(bed + 0.03, 0.07, 0.0), ax, Vec3::new(GRAVE_WIDTH / 2.0 - 0.1, 0.06, bed - 0.15));
        for j in 0..14 {
            let along = 0.35 + (GRAVE_LENGTH - 0.6) * rnd(j * 3);
            let across = (rnd(j * 3 + 1) - 0.5) * (GRAVE_WIDTH - 0.3);
            let p = if rnd(j * 3 + 2) < 0.55 { P::Red } else { P::Yellow };
            parts.block(p, at(along, 0.17, across), ax, Vec3::splat(0.038));
        }
    }
    let base = 0.1;
    if g.iron {
        parts.block(P::Iron, at(base, 0.62, 0.0), ax, Vec3::new(0.022, 0.62, 0.022));
        parts.block(P::Iron, at(base, 0.9, 0.0), ax, Vec3::new(0.27, 0.02, 0.02));
        // A ring round the crossing, as four bars set on the diagonal, and the gilt plaque.
        for q in 0..4 {
            let a = (q as f32 + 0.5) * PI / 2.0;
            let c = at(base, 0.9 + 0.13 * a.sin(), 0.13 * a.cos());
            let along = Vec3::Y * (a + PI / 2.0).sin() + s * (a + PI / 2.0).cos();
            parts.block(P::Iron, c, [along, f.cross(along), f], Vec3::new(0.1, 0.012, 0.012));
        }
        parts.block(P::Gold, at(base + 0.03, 0.9, 0.0), ax, Vec3::new(0.08, 0.06, 0.006));
        parts.block(P::Iron, at(base, 1.27, 0.0), ax, Vec3::new(0.16, 0.012, 0.07));
        if winter {
            parts.block(P::Snow, at(base, 0.935, 0.0), ax, Vec3::new(0.26, 0.016, 0.03));
            parts.block(P::Snow, at(base, 1.3, 0.0), ax, Vec3::new(0.15, 0.025, 0.07));
        }
    } else {
        parts.block(P::Wood, at(base, 0.66, 0.0), ax, Vec3::new(0.045, 0.66, 0.04));
        parts.block(P::Wood, at(base, 0.98, 0.0), ax, Vec3::new(0.32, 0.04, 0.035));
        // A little gable roof over it.
        for side in [-1.0f32, 1.0] {
            let down = (s * side * 0.8 - Vec3::Y * 0.6).normalize();
            let up = (s * side * 0.6 + Vec3::Y * 0.8).normalize();
            let c = at(base, 1.36, 0.0) + down * 0.12;
            parts.block(P::Wood, c, [down, up, f], Vec3::new(0.13, 0.012, 0.09));
            if winter {
                parts.block(P::Snow, c + up * 0.03, [down, up, f], Vec3::new(0.12, 0.02, 0.085));
            }
        }
        if winter {
            parts.block(P::Snow, at(base, 1.035, 0.0), ax, Vec3::new(0.3, 0.015, 0.035));
        }
    }
    if winter && g.lantern {
        let c = at(0.32, 0.37, 0.18);
        parts.block(P::Lantern, c, ax, Vec3::new(0.065, 0.1, 0.065));
        parts.block(P::Iron, c + Vec3::Y * 0.115, ax, Vec3::new(0.075, 0.015, 0.075));
        parts.block(P::Snow, c + Vec3::Y * 0.145, ax, Vec3::new(0.07, 0.015, 0.07));
    }
}

/// The churchyard's low walls: rendered, under a stone coping (in winter, snow on it).
fn yard_walls(parts: &mut Parts, walls: &[village::RetainingWall], winter: bool) {
    for w in walls {
        let (sin, cos) = w.yaw.sin_cos();
        let ax = [Vec3::new(cos, 0.0, -sin), Vec3::Y, Vec3::new(sin, 0.0, cos)];
        let c = Vec3::new(w.center.x, (w.top + w.foot) / 2.0, w.center.y);
        parts.block(P::Plaster, c, ax, Vec3::new(w.length / 2.0, (w.top - w.foot) / 2.0, w.thick / 2.0));
        let cap = Vec3::new(w.center.x, w.top + 0.05, w.center.y);
        parts.block(P::Stone, cap, ax, Vec3::new(w.length / 2.0, 0.05, w.thick / 2.0 + 0.05));
        if winter {
            parts.block(P::Snow, cap + Vec3::Y * 0.1, ax, Vec3::new(w.length / 2.0, 0.06, w.thick / 2.0 + 0.04));
        }
    }
}

/// How far the textures reach before they repeat (m).
const PLASTER_TILE: f32 = 3.0;
const ROOF_TILE: f32 = 1.5;
const WOOD_TILE: f32 = 1.0;
const STONE_TILE: f32 = 2.0;

/// The render at `along` and `up` metres: lime, white with a little warmth and the faint
/// unevenness of a hand-laid coat.
fn plaster_albedo(along: f32, up: f32) -> [f32; 3] {
    let n = crate::terrain::fbm(along * 2.1, up * 2.1, 3);
    let v = 0.86 + 0.1 * n;
    [v, v * 0.985, v * 0.95]
}

/// Larch shingles at `along` and `up` metres: rows of split shingles, each its own weathered
/// grey-brown, dark in the gaps and under each row's edge.
fn shingle_albedo(along: f32, up: f32) -> [f32; 3] {
    const ROW: f32 = 0.25;
    const WIDE: f32 = 0.15;
    let row = (up / ROW).floor();
    let shift = if row as i32 % 2 == 0 { 0.0 } else { WIDE / 2.0 };
    let col = ((along + shift) / WIDE).floor();
    let wrap = |c: f32, n: f32| c.rem_euclid(n) as i32;
    let tone =
        0.55 + 0.45 * crate::terrain::hash_pub(wrap(col, ROOF_TILE / WIDE) * 3 + 1, wrap(row, ROOF_TILE / ROW) * 5 + 2);
    let gap = ((along + shift) / WIDE).fract() < 0.06;
    let shade = 1.0 - 0.45 * (1.0 - (up / ROW).fract()).powi(6);
    let grain = 0.9 + 0.1 * crate::terrain::fbm(along * 40.0, up * 4.0, 2);
    let v = if gap { 0.05 } else { 0.27 * tone * shade * grain };
    [v * 1.08, v, v * 0.92]
}

/// Oak boards at `along` and `up` metres: upright, each its own shade, dark at the joints.
fn plank_albedo(along: f32, up: f32) -> [f32; 3] {
    let wide = WOOD_TILE / 6.0;
    let board = (along / wide).floor();
    let joint = (along / wide).fract() < 0.05;
    let tone = 0.8 + 0.4 * crate::terrain::hash_pub(board.rem_euclid(6.0) as i32 + 11, 3);
    let grain = 0.85 + 0.15 * crate::terrain::fbm(along * 30.0, up * 2.0, 2);
    let v = if joint { 0.3 } else { tone * grain };
    [0.13 * v, 0.07 * v, 0.035 * v]
}

/// The dial at (u, v) across it: an ivory face, black hour marks and a black chapter ring.
fn dial_albedo(u: f32, v: f32) -> [f32; 3] {
    let d = Vec2::new(u - 0.5, v - 0.5) * 2.0;
    let r = d.length();
    let a = d.x.atan2(-d.y).rem_euclid(TAU / 12.0);
    let mark = (0.7..0.9).contains(&r) && (a < 0.05 || a > TAU / 12.0 - 0.05);
    if mark || (0.9..0.96).contains(&r) || r < 0.05 { [0.02, 0.02, 0.02] } else { [0.86, 0.82, 0.7] }
}

fn rgb(c: [f32; 3]) -> Color {
    Color::srgb(c[0], c[1], c[2])
}

/// A texture of `f` (in metres) over `tile` metres, `size` pixels a side.
fn tiled(f: fn(f32, f32) -> [f32; 3], tile: f32, size: u32) -> Image {
    texture(size, move |u, v| f(u * tile, (1.0 - v) * tile))
}

/// Draws the church and its churchyard.
pub fn spawn_church(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    images: &mut Assets<Image>,
    v: &village::Village,
) {
    let find = |k: Kind| v.structures.iter().find(|s| s.kind == k);
    let (Some(church), Some(tower)) = (find(Kind::Church), find(Kind::Tower)) else { return };
    let winter = crate::environment::winter();
    let lit = crate::festive::festive();
    let mut body = church_parts(church, tower, winter);
    yard_walls(&mut body, &v.churchyard.walls, winter);
    let mut graves = Parts::default();
    for (k, g) in v.churchyard.graves.iter().enumerate() {
        grave_parts(g, k, winter, &mut graves);
    }
    let scale = |tile: f32| Affine2::from_scale(Vec2::splat(1.0 / tile));
    let plain = |c: [f32; 3], rough: f32, metal: f32| StandardMaterial {
        base_color: rgb(c),
        perceptual_roughness: rough,
        metallic: metal,
        ..default()
    };
    // The windows: candlelight through the leaded panes on a winter evening.
    let glow = if lit { LinearRgba::rgb(3.4, 1.35, 0.3) } else { LinearRgba::BLACK };
    let mats: Vec<Handle<StandardMaterial>> = ALL
        .iter()
        .map(|&p| {
            let m = match p {
                P::Plaster => StandardMaterial {
                    base_color: rgb([0.98, 0.97, 0.94]),
                    base_color_texture: Some(images.add(tiled(plaster_albedo, PLASTER_TILE, 256))),
                    uv_transform: scale(PLASTER_TILE),
                    perceptual_roughness: 0.9,
                    ..default()
                },
                P::Trim => plain([0.80, 0.63, 0.36], 0.85, 0.0),
                P::Stone => StandardMaterial {
                    base_color: rgb([1.0, 1.0, 0.98]),
                    base_color_texture: Some(images.add(tiled(crate::building::stone_albedo, STONE_TILE, 256))),
                    uv_transform: scale(STONE_TILE),
                    perceptual_roughness: 0.9,
                    ..default()
                },
                P::Roof if winter => plain([0.90, 0.92, 0.95], 0.7, 0.0),
                P::Roof => StandardMaterial {
                    base_color_texture: Some(images.add(tiled(shingle_albedo, ROOF_TILE, 256))),
                    uv_transform: scale(ROOF_TILE),
                    perceptual_roughness: 0.85,
                    ..default()
                },
                P::Copper => plain([0.30, 0.55, 0.47], 0.55, 0.3),
                P::Glass => StandardMaterial {
                    base_color_texture: Some(images.add(tiled(
                        |u, v| {
                            let l = glass_light(u, v);
                            if l == 0.0 { [0.03, 0.03, 0.03] } else { [0.1 * l, 0.12 * l, 0.11 * l] }
                        },
                        GLASS_TILE,
                        256,
                    ))),
                    emissive: glow,
                    emissive_texture: lit.then(|| images.add(tiled(|u, v| [glass_light(u, v); 3], GLASS_TILE, 256))),
                    uv_transform: scale(GLASS_TILE),
                    perceptual_roughness: 0.15,
                    reflectance: 0.6,
                    ..default()
                },
                P::Wood => StandardMaterial {
                    base_color_texture: Some(images.add(tiled(plank_albedo, WOOD_TILE, 128))),
                    uv_transform: scale(WOOD_TILE),
                    perceptual_roughness: 0.8,
                    ..default()
                },
                P::Dark => plain([0.015, 0.015, 0.015], 0.95, 0.0),
                P::Dial => StandardMaterial {
                    base_color_texture: Some(images.add(texture(128, dial_albedo))),
                    emissive: if lit { LinearRgba::rgb(0.6, 0.5, 0.35) } else { LinearRgba::BLACK },
                    perceptual_roughness: 0.6,
                    ..default()
                },
                P::Iron => plain([0.035, 0.035, 0.04], 0.5, 0.6),
                P::Gold => plain([0.9, 0.68, 0.28], 0.3, 1.0),
                P::Snow => plain([0.90, 0.92, 0.95], 0.7, 0.0),
                P::Lantern => StandardMaterial {
                    base_color: rgb([0.6, 0.05, 0.03]),
                    emissive: LinearRgba::rgb(6.0, 0.5, 0.15),
                    perceptual_roughness: 0.3,
                    ..default()
                },
                P::Leaves => plain([0.08, 0.17, 0.05], 0.9, 0.0),
                P::Red => plain([0.72, 0.05, 0.05], 0.7, 0.0),
                P::Yellow => plain([0.95, 0.82, 0.3], 0.7, 0.0),
            };
            materials.add(m)
        })
        .collect();
    // Only the church's body, its roofs, its dome and the walls cast shadows.
    let casts = |p: P| matches!(p, P::Plaster | P::Roof | P::Copper | P::Stone);
    for (i, g) in body.0.into_iter().enumerate() {
        if g.idx.is_empty() {
            continue;
        }
        if casts(ALL[i]) {
            crate::model::spawn_tiled(commands, meshes, g.build(), &mats[i], Name::new("church"));
        } else {
            crate::model::spawn_tiled(
                commands,
                meshes,
                g.build(),
                &mats[i],
                (Name::new("church detail"), NotShadowCaster),
            );
        }
    }
    for (i, g) in graves.0.into_iter().enumerate() {
        if !g.idx.is_empty() {
            crate::model::spawn_tiled(commands, meshes, g.build(), &mats[i], (Name::new("graves"), NotShadowCaster));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::{FRAC_PI_2, PI, TAU};
    use visualization_world::village::{self, Kind};

    fn church() -> (&'static Structure, &'static Structure) {
        let v = village::village().expect("the alpine valley has its village");
        let c = v.structures.iter().find(|s| s.kind == Kind::Church).unwrap();
        let t = v.structures.iter().find(|s| s.kind == Kind::Tower).unwrap();
        (c, t)
    }

    fn top(g: &GeoBuilder) -> f32 {
        g.pos.iter().map(|p| p.y).fold(f32::MIN, f32::max)
    }

    /// The clock on the tower tells the time of the scene: a December dusk, a summer afternoon.
    #[test]
    fn the_clock_tells_the_time_of_the_scene() {
        let hours = |(h, m): (u32, u32)| h as f32 + m as f32 / 60.0;
        assert!((16.0..17.5).contains(&hours(clock_time(true))), "{:?} at dusk", clock_time(true));
        assert!((14.0..17.5).contains(&hours(clock_time(false))), "{:?} in the afternoon", clock_time(false));
        let (h, m) = hand_angles(3, 0);
        assert!((h - FRAC_PI_2).abs() < 1e-5 && m.abs() < 1e-5, "3:00 is {h}, {m}");
        let (h, m) = hand_angles(16, 30);
        assert!((h - 4.5 / 12.0 * TAU).abs() < 1e-5 && (m - PI).abs() < 1e-5, "16:30 is {h}, {m}");
    }

    /// The windows are leaded glass: small diamond panes between lead cames, the light through
    /// them a little uneven, as old glass is.
    #[test]
    fn the_windows_are_leaded_glass() {
        let mut light = vec![];
        for i in 0..100 {
            for j in 0..100 {
                light.push(glass_light(i as f32 * 0.0123, j as f32 * 0.0117));
            }
        }
        let lead = light.iter().filter(|&&l| l < 0.2).count() as f32 / light.len() as f32;
        assert!((0.06..0.3).contains(&lead), "{:.0} % lead", lead * 100.0);
        let panes: Vec<f32> = light.iter().copied().filter(|&l| l >= 0.2).collect();
        let (lo, hi) = panes.iter().fold((f32::MAX, f32::MIN), |(a, b), &l| (a.min(l), b.max(l)));
        assert!(hi > 0.9 && lo < 0.85, "the panes' light from {lo:.2} to {hi:.2}");
    }

    /// The church reads as an alpine parish church: tall round-arched windows down both sides of
    /// the nave, a porch, a tower with a clock on each side and louvred belfry openings, a copper
    /// onion dome and a gilt cross over it all; and it stays cheap to draw.
    #[test]
    fn the_church_reads_as_an_alpine_parish_church() {
        let (c, t) = church();
        let windows = nave_windows(c.size);
        assert!(windows.len() >= 4, "{} windows a side", windows.len());
        let eaves = c.size.y - (c.size.z / 2.0) * 50f32.to_radians().tan();
        for w in &windows {
            assert!(w.spring - w.sill > 3.0 * w.half, "a window {:.1} m tall, {:.1} wide", w.spring - w.sill, w.half);
            assert!(w.sill > 1.5 && w.spring + w.half < eaves - 0.5, "a window from {} to under eaves {eaves}", w.sill);
        }
        let faces = clock_faces(t);
        assert_eq!(faces.len(), 4, "a clock on each side");
        for (i, a) in faces.iter().enumerate() {
            assert!(a.1.y.abs() < 1e-4, "the clock faces out level");
            assert!(faces[i + 1..].iter().all(|b| a.1.dot(b.1) < 0.5), "on different sides");
            assert!(a.0.y > t.center.y && a.0.y < t.center.y + t.size.y / 2.0, "up the tower");
        }
        for winter in [false, true] {
            let mut parts = church_parts(c, t, winter);
            let tower_top = t.center.y + t.size.y / 2.0;
            assert!(top(parts.g(P::Copper)) > tower_top + 6.0, "an onion dome over the tower");
            assert!(top(parts.g(P::Gold)) > top(parts.g(P::Copper)), "a cross on the dome");
            assert!(!parts.g(P::Glass).idx.is_empty() && !parts.g(P::Dial).idx.is_empty());
            // Louvres in the belfry, a wooden door in the porch.
            let wood = &parts.g(P::Wood).pos;
            assert!(wood.iter().any(|p| p.y > tower_top - 7.0), "no louvres");
            assert!(wood.iter().any(|p| p.y < c.floor() + 3.0), "no door");
            assert!(!parts.g(P::Trim).idx.is_empty(), "no quoins nor surrounds");
            let tris: usize = parts.0.iter().map(|g| g.idx.len() / 3).sum();
            assert!(tris < 40_000, "{tris} triangles");
        }
    }

    /// In winter the graves are under snow, the crosses capped with it, a few with a red lantern;
    /// in summer they are planted with flowers.
    #[test]
    fn graves_are_snow_capped_in_winter_and_flowered_in_summer() {
        let v = village::village().unwrap();
        for winter in [false, true] {
            let mut parts = Parts::default();
            for (k, g) in v.churchyard.graves.iter().enumerate() {
                grave_parts(g, k, winter, &mut parts);
            }
            let has = |parts: &mut Parts, p: P| !parts.g(p).idx.is_empty();
            assert_eq!(has(&mut parts, P::Snow), winter, "snow");
            assert_eq!(has(&mut parts, P::Lantern), winter, "lanterns");
            assert_eq!(has(&mut parts, P::Red) || has(&mut parts, P::Yellow), !winter, "flowers");
            assert!(has(&mut parts, P::Iron) && has(&mut parts, P::Wood), "crosses of iron and of wood");
        }
    }
}
