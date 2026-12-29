//! The clubhouse's parts and things as meshes: boxes with soft or hewn edges, and turned, bent and
//! stuffed things. Every point has a place in its finish's texture and one in the bounced light's.

use super::bounce::{Face, Probe};
use super::{art, skins};
use crate::clubhouse::{Finish, HALF, Part, Prop, PropKind};
use crate::terrain::{fbm, hash_pub};
use bevy::asset::RenderAssetUsages;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use std::collections::{BTreeMap, HashMap};
use std::f32::consts::{FRAC_PI_2, PI, TAU};

/// A mesh as it is put together.
#[derive(Default)]
struct Shell {
    pos: Vec<Vec3>,
    normal: Vec<Vec3>,
    uv: Vec<Vec2>,
    light: Vec<Vec2>,
    idx: Vec<u32>,
}

impl Shell {
    fn vert(&mut self, p: Vec3, n: Vec3, uv: Vec2, light: Vec2) -> u32 {
        self.pos.push(p);
        self.normal.push(n);
        self.uv.push(uv);
        self.light.push(light);
        self.pos.len() as u32 - 1
    }

    /// A triangle, the way round that shows the side its points' normals look out of.
    fn tri(&mut self, a: u32, b: u32, c: u32) {
        let p = |k: u32| self.pos[k as usize];
        let n = (p(b) - p(a)).cross(p(c) - p(a));
        if n.length_squared() < 1e-16 {
            return;
        }
        let out = self.normal[a as usize] + self.normal[b as usize] + self.normal[c as usize];
        self.idx.extend(if n.dot(out) >= 0.0 { [a, b, c] } else { [a, c, b] });
    }

    fn mesh(self, lit: bool) -> Mesh {
        let list3 = |v: Vec<Vec3>| v.into_iter().map(|p| p.to_array()).collect::<Vec<_>>();
        let list2 = |v: Vec<Vec2>| v.into_iter().map(|p| p.to_array()).collect::<Vec<_>>();
        let m = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default())
            .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, list3(self.pos))
            .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, list3(self.normal))
            .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, list2(self.uv))
            .with_inserted_indices(Indices::U32(self.idx));
        let m = if lit { m.with_inserted_attribute(Mesh::ATTRIBUTE_UV_1, list2(self.light)) } else { m };
        m.with_generated_tangents().expect("tangents of the clubhouse")
    }
}

/// Which finish a face of a part shows: a bookcase has books in front only, and a picture its paint.
fn shows(p: &Part, f: &Face) -> Finish {
    let front = f.v.y > 0.0 && f.u.length() > 0.4;
    match p.finish {
        Finish::Books if !front => Finish::Wood,
        // The house is boarded all round, whatever is on its walls inside.
        Finish::Plaster if outside(f) => Finish::Barn,
        // All the pictures are in one texture.
        Finish::Art(_) => Finish::Art(0),
        f => f,
    }
}

/// Whether a face is on the outside of the outer walls.
fn outside(f: &Face) -> bool {
    f.corner.dot(f.out) > f.out.abs().dot(Vec3::new(HALF.x, 1e3, HALF.y)) - 0.01
}

/// Whether a part is stuffed.
pub fn soft(p: &Part) -> bool {
    use Finish::*;
    matches!(p.finish, Wool | Linen | Grey | Red | Blue | Gingham)
}

/// How round the edges of a part are (m): cloth is stuffed, wood is worn, walls meet each other.
fn round(p: &Part) -> f32 {
    let thin = (p.hi - p.lo).min_element();
    match p.finish {
        Finish::Timber => 0.022f32.min(0.3 * thin),
        _ if soft(p) => 0.065f32.min(0.45 * thin),
        Finish::Brass => 0.45 * thin,
        Finish::Wood | Finish::Marble | Finish::Hearth | Finish::Steel => 0.007f32.min(0.2 * thin),
        Finish::Paint => 0.003f32.min(0.2 * thin),
        _ => 0.0,
    }
}

/// Where to cut a side of length `long` whose ends are `r` round, as shares of it.
fn cuts(long: f32, r: f32, fine: bool) -> Vec<f32> {
    if r <= 0.0 {
        return vec![0.0, 1.0];
    }
    let bend = [1.0, 0.577, 0.268, 0.0].map(|t: f32| r * (1.0 - t) / long);
    let mut all = bend.to_vec();
    let (a, b) = (bend[3], 1.0 - bend[3]);
    let n = if fine { ((b - a) * long / 0.16).ceil() as usize } else { 1 };
    all.extend((1..n).map(|k| a + (b - a) * k as f32 / n as f32));
    all.extend(bend.iter().rev().map(|c| 1.0 - c));
    all
}

/// Adds a face of a part.
fn face(shell: &mut Shell, p: &Part, f: &Face, size: UVec2) {
    let r = round(p);
    let (half, middle, turn) = (0.5 * (p.hi - p.lo), p.middle(), p.turn());
    let hewn = p.finish == Finish::Timber;
    let uv = lay(p, f);
    let (ss, ts) = (cuts(f.u.length(), r, hewn), cuts(f.v.length(), r, hewn));
    let mut rows: Vec<Vec<u32>> = vec![];
    for &t in &ts {
        let row = ss.iter().map(|&s| {
            let q = f.corner + f.u * s + f.v * t;
            let light = f.uv(s, t, size);
            if r <= 0.0 {
                return shell.vert(q, f.out, uv(q, s, t), light);
            }
            let own = turn.inverse() * (q - middle);
            let core = own.clamp(-half + r, half - r);
            let n = (own - core).normalize_or(turn.inverse() * f.out);
            let mut at = core + n * r;
            if hewn {
                // An axe leaves no beam straight.
                let bumps = fbm(q.x * 2.3 + q.y * 1.7 + 50.0, q.z * 2.3 - q.y * 1.9 + 50.0, 3) - 0.5;
                at += n * bumps * 0.10 * half.min_element().min(0.18);
            }
            shell.vert(middle + turn * at, turn * n, uv(q, s, t), light)
        });
        rows.push(row.collect());
    }
    for w in rows.windows(2) {
        for k in 0..ss.len() - 1 {
            shell.tri(w[0][k], w[0][k + 1], w[1][k + 1]);
            shell.tri(w[0][k], w[1][k + 1], w[1][k]);
        }
    }
}

/// How a face's texture lies on it: the texture's place for a point, which is at (s, t) of the face.
fn lay(p: &Part, f: &Face) -> impl Fn(Vec3, f32, f32) -> Vec2 + use<> {
    let (f, finish) = (*f, shows(p, f));
    let number = if let Finish::Art(n) = p.finish { Some(n) } else { None };
    let (a, b) = (f.u.normalize(), f.v.normalize());
    // Boards run along a beam, and along a wall; a floor's run east.
    let upright = f.v.y > 0.5 * f.v.length();
    let long = f.u.length() >= f.v.length();
    let along = long || upright && !matches!(finish, Finish::Timber | Finish::Wood | Finish::Paint);
    let along = along && !(finish == Finish::Paint && upright) || finish == Finish::Floor;
    let repeat = skins::repeat(finish);
    // Walls in one plane go on from each other; each plane and each beam has boards of its own.
    let plane = (f.corner.dot(f.out) * 50.0).round() as i32 + (f.out.dot(Vec3::new(1.0, 5.0, 25.0)) * 977.0) as i32;
    let own = |k: i32| match finish {
        Finish::Timber | Finish::Wood | Finish::Paint => hash_pub(f.part as i32 * 7 + k, plane),
        _ => hash_pub(plane, k),
    };
    let shift = Vec2::new(own(1) * 3.0, (own(2) * 40.0).floor() * repeat.y / 40.0);
    // A beam is one piece of wood: it lies in one board of the texture, and between its ends if it can.
    let beam = (finish == Finish::Timber).then(|| {
        let spare = (repeat.x - 0.1 - if along { f.u.length() } else { f.v.length() }).max(0.0);
        (Vec2::new(0.05 + own(1) * spare, (own(3) * 5.0).floor() * 0.4 + 0.02), f.corner)
    });
    move |q, s, t| {
        if let Some(n) = number {
            let right = Vec3::Y.cross(f.out).dot(a) > 0.0;
            return art::uv(n, if right { s } else { 1.0 - s }, 1.0 - t);
        }
        if finish == Finish::Books {
            return Vec2::new(s, 1.0 - t);
        }
        let (u, v) = (q.dot(a), q.dot(b));
        if let Some((from, corner)) = beam {
            let (way, across) = if along { (a, b) } else { (b, a) };
            let d = q - corner;
            return (from + Vec2::new(d.dot(way), d.dot(across))) / repeat;
        }
        let (x, y) = if along { (u, -v) } else { (v, u) };
        (Vec2::new(x, y) + shift) / repeat
    }
}

/// The meshes of `faces` and `props`, one a finish. `size` is that of the bounced light's texture, if
/// there is one.
pub fn meshes(parts: &[Part], faces: &[Face], props: &[(Prop, Probe)], size: Option<UVec2>) -> Vec<(Finish, Mesh)> {
    let mut shells: BTreeMap<Finish, Shell> = BTreeMap::new();
    let of = size.unwrap_or(UVec2::ONE);
    for f in faces {
        let p = &parts[f.part];
        // A picture has a front, and nobody sees the rest of it.
        if matches!(p.finish, Finish::Art(_)) && f.u.length().min(f.v.length()) < 0.05 {
            continue;
        }
        face(shells.entry(shows(p, f)).or_default(), p, f, of);
    }
    for (k, (prop, probe)) in props.iter().enumerate() {
        let mut m = Maker { prop, seed: k as i32, made: BTreeMap::new() };
        m.make();
        for (finish, solid) in m.made {
            solid.put(shells.entry(finish).or_default(), prop, probe, of);
        }
    }
    shells.into_iter().map(|(f, s)| (f, s.mesh(size.is_some()))).collect()
}

/// A piece of a thing, in the thing's own frame.
#[derive(Default)]
struct Solid {
    verts: Vec<(Vec3, Vec3, Vec2)>,
    tris: Vec<[usize; 3]>,
}

impl Solid {
    /// Puts it in its place. The light it gets depends on which way each point looks.
    fn put(&self, shell: &mut Shell, prop: &Prop, probe: &Probe, size: UVec2) {
        let mut done: HashMap<(usize, bool), u32> = HashMap::new();
        for t in &self.tris {
            // The light from above and from below are apart in the texture: a triangle takes one.
            let up = t.iter().map(|k| (prop.turn * self.verts[*k].1).y).sum::<f32>() >= 0.0;
            let [a, b, c] = t.map(|k| {
                *done.entry((k, up)).or_insert_with(|| {
                    let (p, n, uv) = self.verts[k];
                    let n = prop.turn * n;
                    shell.vert(prop.at + prop.turn * p, n, uv, probe.uv(n, up, size))
                })
            });
            shell.tri(a, b, c);
        }
    }

    /// A net of `cols` by `rows` points, joined.
    fn net(&mut self, cols: usize, rows: usize, at: impl Fn(f32, f32) -> (Vec3, Vec3, Vec2)) {
        let from = self.verts.len();
        for j in 0..rows {
            for i in 0..cols {
                self.verts.push(at(i as f32 / (cols - 1) as f32, j as f32 / (rows - 1) as f32));
            }
        }
        for (i, j) in (0..rows - 1).flat_map(|j| (0..cols - 1).map(move |i| (i, j))) {
            let k = from + j * cols + i;
            self.tris.extend([[k, k + 1, k + cols + 1], [k, k + cols + 1, k + cols]]);
        }
    }
}

/// Makes a thing out of pieces.
struct Maker<'a> {
    prop: &'a Prop,
    seed: i32,
    made: BTreeMap<Finish, Solid>,
}

impl Maker<'_> {
    fn of(&mut self, f: Finish) -> &mut Solid {
        self.made.entry(f).or_default()
    }

    fn own(&self, k: i32) -> f32 {
        hash_pub(self.seed * 53 + k, 211)
    }

    /// Something turned on a lathe: its outline from the foot (radius, height), round the upright through
    /// `at`. The outline goes up the outside, and down the inside if it has one.
    fn lathe(&mut self, f: Finish, at: Vec3, line: &[(f32, f32)], sides: usize) {
        let size = skins::repeat(f);
        // Smooth along the line, but for its sharp corners.
        for w in line.windows(2) {
            let (a, b) = (Vec2::from(w[0]), Vec2::from(w[1]));
            let d = (b - a).normalize_or(Vec2::Y);
            let out = Vec2::new(d.y, -d.x);
            let near = |p: (f32, f32), q: (f32, f32)| {
                let e = (Vec2::from(q) - Vec2::from(p)).normalize_or(d);
                if e.dot(d) > 0.6 { (out + Vec2::new(e.y, -e.x)).normalize() } else { out }
            };
            let k = line.iter().position(|p| p == &w[0]).unwrap();
            let (na, nb) = (
                if k > 0 { near(line[k - 1], w[0]) } else { out },
                if k + 2 < line.len() { near(w[1], line[k + 2]) } else { out },
            );
            let round = TAU * a.x.max(b.x).max(0.03);
            self.of(f).net(sides + 1, 2, |s, t| {
                let (sin, cos) = (s * TAU).sin_cos();
                let (p, n) = (a.lerp(b, t), na.lerp(nb, t));
                let uv = Vec2::new(s * (round / size.x).round().max(1.0), -(p.y + (p.x - a.x.max(b.x)).abs()) / size.y);
                (at + Vec3::new(p.x * cos, p.y, p.x * sin), Vec3::new(n.x * cos, n.y, n.x * sin).normalize(), uv)
            });
        }
    }

    /// A round bar along `path`, `thick` at its start and `thin` at its end.
    fn bar(&mut self, f: Finish, path: &[Vec3], thick: f32, thin: f32) {
        const SIDES: usize = 9;
        let size = skins::repeat(f);
        let shift = self.own(7 + self.made.len() as i32);
        let n = path.len();
        let along: Vec<f32> = path
            .iter()
            .scan((0.0, path[0]), |(far, last), p| {
                *far += p.distance(*last);
                *last = *p;
                Some(*far)
            })
            .collect();
        self.of(f).net(SIDES + 1, n, |s, t| {
            let k = (t * (n - 1) as f32).round() as usize;
            let way = (path[(k + 1).min(n - 1)] - path[k.saturating_sub(1)]).normalize_or(Vec3::Y);
            let a = way.cross(if way.y.abs() > 0.9 { Vec3::X } else { Vec3::Y }).normalize();
            let b = way.cross(a);
            let (sin, cos) = (s * TAU).sin_cos();
            let out = a * cos + b * sin;
            let r = 0.5 * thick.lerp(thin, t);
            (path[k] + out * r, out, Vec2::new(along[k] + shift, s * TAU * r + shift) / size)
        });
        for (k, s) in [(0, -1.0), (n - 1, 1.0)] {
            let way =
                (path[if k == 0 { 1 } else { n - 1 }] - path[if k == 0 { 0 } else { n - 2 }]).normalize_or(Vec3::Y) * s;
            let a = way.cross(if way.y.abs() > 0.9 { Vec3::X } else { Vec3::Y }).normalize();
            let r = 0.5 * if k == 0 { thick } else { thin };
            let end = if f == Finish::Barn { Finish::Wood } else { f };
            self.of(end).net(SIDES + 1, 2, |u, v| {
                let out = Quat::from_axis_angle(way, u * TAU) * a * r * v;
                (path[k] + out, way, (Vec2::new(out.dot(a), out.dot(way.cross(a))) + shift) / size)
            });
        }
    }

    /// A block of `size` round its middle `at`, turned by `turn`, with edges `r` round.
    fn block(&mut self, f: Finish, at: Vec3, size: Vec3, turn: Quat, r: f32) {
        let half = 0.5 * size;
        let repeat = skins::repeat(f);
        let shift = Vec2::new(self.own(3), self.own(4));
        for axis in 0..3 {
            for s in [-1.0f32, 1.0] {
                let (mut out, mut u, mut v) = (Vec3::ZERO, Vec3::ZERO, Vec3::ZERO);
                out[axis] = s;
                u[(axis + 1) % 3] = 1.0;
                v[(axis + 2) % 3] = 1.0;
                let (lu, lv) = (size.dot(u), size.dot(v));
                let (us, vs) = (cuts(lu, r, false), cuts(lv, r, false));
                self.of(f).net(us.len(), vs.len(), |a, b| {
                    let pick = |c: &[f32], t: f32| c[(t * (c.len() - 1) as f32).round() as usize] - 0.5;
                    let q = out * half + u * lu * pick(&us, a) + v * lv * pick(&vs, b);
                    let core = q.clamp(-half + r, half - r);
                    let n = if r > 0.0 { (q - core).normalize_or(out) } else { out };
                    let uv = if lu >= lv { Vec2::new(q.dot(u), q.dot(v)) } else { Vec2::new(q.dot(v), q.dot(u)) };
                    (at + turn * (core + n * if r > 0.0 { r } else { 0.0 }), turn * n, (uv + shift) / repeat)
                });
            }
        }
    }

    fn make(&mut self) {
        let Vec3 { x: w, y: h, z: d } = self.prop.size;
        let r = 0.5 * w;
        let v = Vec3::new;
        let one = Quat::IDENTITY;
        match self.prop.kind {
            PropKind::Shade => {
                // Cloth on a frame: a shoulder, a long slope, and a rim that turns in a little.
                let line =
                    [(0.93, 0.0), (1.0, 0.05), (0.97, 0.16), (0.72, 0.62), (0.52, 0.86), (0.34, 1.0), (0.05, 1.0)];
                let outer: Vec<(f32, f32)> = line.iter().map(|(a, b)| (a * r, b * h)).collect();
                self.lathe(Finish::Shade, Vec3::ZERO, &outer, 20);
                let inner: Vec<(f32, f32)> =
                    line.iter().rev().map(|(a, b)| ((a * r - 0.006).max(0.01), b * h - 0.004)).collect();
                self.lathe(Finish::Shade, Vec3::ZERO, &inner, 20);
                let bulb: Vec<(f32, f32)> = (0..=8)
                    .map(|k| (k as f32 / 8.0 * PI).sin_cos())
                    .map(|(s, c)| (0.055 * s + 1e-4, 0.17 - 0.055 * c))
                    .collect();
                self.lathe(Finish::Lit, Vec3::ZERO, &bulb, 12);
            }
            PropKind::Cushion(f) => {
                let size = skins::repeat(f);
                let turn = self.own(1);
                for s in [-1.0f32, 1.0] {
                    let at = |a: f32, b: f32| {
                        // Its seams draw in between the corners.
                        let (x, y) = (2.0 * a - 1.0, 2.0 * b - 1.0);
                        let (px, py) = (x * (1.0 - 0.09 * (1.0 - y * y)), y * (1.0 - 0.09 * (1.0 - x * x)));
                        let fat = ((1.0 - x.powi(4)) * (1.0 - y.powi(4))).max(0.0).powf(0.55);
                        let crease = 1.0 + 0.10 * (fbm(a * 5.0 + turn * 9.0, b * 5.0 + s, 3) - 0.5);
                        v(0.5 * w * px, 0.5 * h * (py + 1.0), 0.5 * d * fat * crease * s)
                    };
                    const N: usize = 15;
                    self.of(f).net(N, N, |a, b| {
                        let e = 0.02;
                        let (a, b) = (0.5 - 0.5 * (a * PI).cos(), 0.5 - 0.5 * (b * PI).cos());
                        let (du, dv) = (
                            at((a + e).min(1.0), b) - at((a - e).max(0.0), b),
                            at(a, (b + e).min(1.0)) - at(a, (b - e).max(0.0)),
                        );
                        (
                            at(a, b),
                            (du.cross(dv) * s).normalize_or(Vec3::Z * s),
                            (Vec2::new(a * w, b * h) + turn) / size,
                        )
                    });
                }
            }
            PropKind::Basket => {
                let line = [
                    (0.80, 0.0),
                    (0.92, 0.25),
                    (1.0, 0.62),
                    (0.97, 0.94),
                    (1.0, 1.0),
                    (0.93, 1.0),
                    (0.90, 0.92),
                    (0.90, 0.45),
                    (0.0, 0.40),
                ];
                let high = 0.80 * h;
                let line: Vec<(f32, f32)> = line.iter().map(|(a, b)| (a * r, b * high)).collect();
                self.lathe(Finish::Wicker, Vec3::ZERO, &line, 26);
                for s in [-1.0f32, 1.0] {
                    let arc: Vec<Vec3> = (0..=9)
                        .map(|k| k as f32 / 9.0 * PI)
                        .map(|a| v(s * r * 0.96, high + 0.16 * r * a.sin() * 2.0, 0.42 * r * a.cos()))
                        .collect();
                    self.bar(Finish::Wicker, &arc, 0.022, 0.022);
                }
                for k in 0..9 {
                    let (a, tilt) = (self.own(20 + k) * PI, 0.35 * (self.own(40 + k) - 0.5));
                    let side = 0.52 * r * (k as f32 / 4.0 - 1.0);
                    let way = v(a.cos() * 0.4 + 0.8, tilt, a.sin() * 0.4).normalize();
                    let at = v(
                        0.0,
                        high * (0.72 + 0.16 * (k / 4) as f32) + 0.02 * self.own(60 + k),
                        side * if k > 4 { 0.6 } else { 1.0 },
                    );
                    let long = (0.80 * r * r - at.z * at.z).max(0.01).sqrt() * 0.98;
                    let thick = 0.055 + 0.03 * self.own(80 + k);
                    self.bar(Finish::Barn, &[at - way * long, at, at + way * long], thick, thick * 0.94);
                }
            }
            PropKind::Logs => {
                for (k, (y, z, turn, long)) in [
                    (0.055, -0.30, 0.08, 1.0),
                    (0.055, 0.05, -0.05, 0.94),
                    (0.05, 0.36, 0.12, 0.85),
                    (0.155, -0.14, 0.30, 0.82),
                    (0.16, 0.20, -0.26, 0.78),
                ]
                .into_iter()
                .enumerate()
                {
                    let way = v(f32::cos(turn), 0.02, f32::sin(turn));
                    let at = v(0.03 * self.own(k as i32), y, z * d);
                    let bend = Vec3::Y * 0.012 * (self.own(9 + k as i32) - 0.3);
                    self.bar(
                        Finish::Barn,
                        &[at - way * 0.5 * w * long, at + bend, at + way * 0.5 * w * long],
                        0.105,
                        0.085,
                    );
                }
            }
            PropKind::Lantern => {
                let bar = 0.07 * w;
                let body = 0.72 * h;
                self.block(Finish::Iron, v(0.0, 0.5 * bar + 0.004, 0.0), v(w, bar, w), one, 0.0);
                self.block(Finish::Iron, v(0.0, body, 0.0), v(w, bar, w), one, 0.0);
                for (sx, sz) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
                    let at = v(sx, 0.0, sz) * 0.5 * (w - bar);
                    self.block(Finish::Iron, at + Vec3::Y * 0.5 * body, v(bar, body, bar), one, 0.0);
                    self.bar(Finish::Iron, &[at + Vec3::Y * body, v(0.05 * sx * w, 0.88 * h, 0.05 * sz * w)], bar, bar);
                }
                self.lathe(
                    Finish::Iron,
                    Vec3::ZERO,
                    &[(0.50 * w, body + bar), (0.16 * w, 0.87 * h), (0.10 * w, 0.90 * h), (0.0, 0.90 * h)],
                    4,
                );
                let ring: Vec<Vec3> = (0..=14)
                    .map(|k| k as f32 / 14.0 * TAU)
                    .map(|a| v(0.05 * h * a.cos(), 0.945 * h + 0.05 * h * a.sin(), 0.0))
                    .collect();
                self.bar(Finish::Iron, &ring, 0.005, 0.005);
                let wax = 0.30 * h;
                self.lathe(
                    Finish::Plaster,
                    Vec3::Y * bar,
                    &[(0.23 * w, 0.0), (0.23 * w, wax), (0.20 * w, wax + 0.004), (0.0, wax - 0.004)],
                    14,
                );
                self.lathe(
                    Finish::Lit,
                    Vec3::Y * (bar + wax + 0.004),
                    &[(0.001, 0.0), (0.007, 0.010), (0.005, 0.022), (0.0005, 0.038)],
                    7,
                );
            }
            PropKind::Bowl(f) => {
                let line = [
                    (0.40, 0.0),
                    (0.42, 0.05),
                    (0.66, 0.22),
                    (0.88, 0.55),
                    (0.98, 0.92),
                    (1.0, 1.0),
                    (0.95, 1.0),
                    (0.90, 0.88),
                    (0.78, 0.50),
                    (0.50, 0.20),
                    (0.0, 0.14),
                ];
                let line: Vec<(f32, f32)> = line.iter().map(|(a, b)| (a * r, b * h)).collect();
                self.lathe(f, Vec3::ZERO, &line, 28);
            }
            PropKind::Mug => {
                let c = 0.40 * w;
                let line = [
                    (0.86, 0.0),
                    (0.98, 0.06),
                    (1.0, 0.5),
                    (1.0, 1.0),
                    (0.92, 1.0),
                    (0.92, 0.5),
                    (0.90, 0.12),
                    (0.0, 0.10),
                ];
                let line: Vec<(f32, f32)> = line.iter().map(|(a, b)| (a * c, b * h)).collect();
                let f = [Finish::Plaster, Finish::Marble, Finish::Red][(self.own(2) * 2.99) as usize];
                self.lathe(f, Vec3::ZERO, &line, 18);
                let ear: Vec<Vec3> = (0..=8)
                    .map(|k| (k as f32 / 8.0 - 0.5) * PI)
                    .map(|a| v(c * 0.95 + 0.026 * a.cos(), h * 0.52 + 0.028 * a.sin(), 0.0))
                    .collect();
                self.bar(f, &ear, 0.009, 0.009);
            }
            PropKind::BookPile => {
                let n = (h / 0.032).round().max(2.0) as i32;
                let each = h / n as f32;
                for k in 0..n {
                    let cloth = [Finish::Red, Finish::Blue, Finish::Paint, Finish::Linen, Finish::Grey, Finish::Wool]
                        [((self.own(k) + 0.17 * k as f32).fract() * 5.99) as usize];
                    let size = v(w, 0.0, d) * (1.0 - 0.07 * k as f32 - 0.06 * self.own(30 + k));
                    let turn = Quat::from_rotation_y(0.5 * (self.own(50 + k) - 0.5));
                    let at = Vec3::Y * each * (k as f32 + 0.5);
                    self.block(Finish::Plaster, at, v(size.x - 0.012, each - 0.008, size.z - 0.012), turn, 0.0);
                    for s in [-0.5f32, 0.5] {
                        self.block(cloth, at + Vec3::Y * s * (each - 0.005), v(size.x, 0.004, size.z), turn, 0.0);
                    }
                    self.block(
                        cloth,
                        at + turn * v(0.0, 0.0, 0.5 * size.z - 0.002),
                        v(size.x, each - 0.001, 0.004),
                        turn,
                        0.0,
                    );
                }
            }
            PropKind::Vase => {
                let jug = 0.44 * h;
                let line = [
                    (0.50, 0.0),
                    (0.70, 0.12),
                    (0.80, 0.38),
                    (0.66, 0.66),
                    (0.44, 0.84),
                    (0.50, 1.0),
                    (0.42, 1.0),
                    (0.36, 0.84),
                    (0.0, 0.70),
                ];
                let line: Vec<(f32, f32)> = line.iter().map(|(a, b)| (a * 0.55 * r, b * jug)).collect();
                self.lathe(Finish::Hearth, Vec3::ZERO, &line, 22);
                for k in 0..11 {
                    let a = k as f32 * 2.4 + self.own(k);
                    let lean = 0.30 + 0.70 * self.own(20 + k);
                    let tip = v(
                        a.cos() * r * lean,
                        h * (0.78 + 0.24 * self.own(40 + k)) - 0.10 * h * lean,
                        a.sin() * r * lean,
                    );
                    let foot = v(0.0, 0.8 * jug, 0.0);
                    let stem = |t: f32| foot.lerp(tip, t) + Vec3::Y * 0.10 * h * (t * PI).sin();
                    let path: Vec<Vec3> = (0..=5).map(|j| stem(j as f32 / 5.0)).collect();
                    self.bar(Finish::Leaf, &path, 0.004, 0.002);
                    for j in 0..11 {
                        let t = 0.30 + 0.70 * j as f32 / 10.0;
                        let turn = j as f32 * 2.4 + self.own(60 + k);
                        let way = (v(turn.cos(), 0.35, turn.sin()) + (tip - foot).normalize() * 0.5).normalize();
                        let long = (0.12 * h * (1.15 - 0.6 * t)).clamp(0.016, 0.055);
                        let side = way.cross(Vec3::Y).normalize_or(Vec3::X) * long * 0.30;
                        let n = side.cross(way).normalize();
                        let at = stem(t);
                        let leaf = self.of(Finish::Leaf);
                        let first = leaf.verts.len();
                        let droop = n * 0.12 * long;
                        for (p, u) in [
                            (at, 0.0),
                            (at + way * 0.5 * long + side - droop, 0.3),
                            (at + way * long, 0.6),
                            (at + way * 0.5 * long - side - droop, 0.9),
                        ] {
                            leaf.verts.push((p, n * if n.y < 0.0 { -1.0 } else { 1.0 }, Vec2::new(u, t)));
                        }
                        leaf.tris.extend([[first, first + 1, first + 2], [first, first + 2, first + 3]]);
                    }
                }
            }
            PropKind::Stool => {
                let seat = h - 0.05;
                for (sx, sz) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
                    let (foot, head) =
                        (v(sx * 0.44 * w, 0.0, sz * 0.44 * d), v(sx * 0.24 * w, seat - 0.02, sz * 0.24 * d));
                    self.bar(Finish::Wood, &[foot, foot.lerp(head, 0.5), head], 0.026, 0.036);
                }
                for (y, s) in [(0.24, 0.80), (0.30, 0.76)] {
                    let far = 0.5 * w * s * (1.0 - 0.45 * y / seat);
                    for turn in [0.0, PI] {
                        let q = Quat::from_rotation_y(turn + if y > 0.27 { FRAC_PI_2 } else { 0.0 });
                        self.bar(
                            Finish::Wood,
                            &[q * v(-far, y, far), q * v(0.0, y, far), q * v(far, y, far)],
                            0.018,
                            0.018,
                        );
                    }
                }
                self.lathe(
                    Finish::Wood,
                    Vec3::Y * (seat - 0.035),
                    &[
                        (0.0, 0.0),
                        (0.36 * w, 0.0),
                        (0.41 * w, 0.014),
                        (0.41 * w, 0.032),
                        (0.38 * w, 0.038),
                        (0.0, 0.034),
                    ],
                    24,
                );
                self.lathe(
                    Finish::Gingham,
                    Vec3::Y * seat,
                    &[(0.35 * w, 0.0), (0.405 * w, 0.016), (0.385 * w, 0.036), (0.28 * w, 0.049), (0.0, 0.052)],
                    24,
                );
            }
            PropKind::Tap => {
                // It stands at the back, and reaches over the sink.
                let foot = -0.38 * d;
                self.lathe(
                    Finish::Steel,
                    Vec3::Z * foot,
                    &[(0.028, 0.0), (0.028, 0.012), (0.016, 0.022), (0.013, 0.07), (0.0, 0.07)],
                    14,
                );
                let bend = 0.40 * d;
                let mut path = vec![v(0.0, 0.03, foot), v(0.0, h - bend - 0.01, foot)];
                path.extend(
                    (1..=10)
                        .map(|k| k as f32 / 10.0 * PI)
                        .map(|a| v(0.0, h - bend - 0.01 + bend * a.sin(), foot + bend - bend * a.cos())),
                );
                path.push(v(0.0, h - bend - 0.09, foot + 2.0 * bend));
                self.bar(Finish::Steel, &path, 0.020, 0.018);
                self.bar(Finish::Steel, &[v(0.0, 0.05, foot), v(0.07, 0.075, foot)], 0.010, 0.008);
            }
            PropKind::Board => {
                let body = 0.80 * h;
                self.block(Finish::Wood, v(0.0, 0.5 * body, 0.0), v(w, body, d), one, 0.45 * d);
                self.block(Finish::Wood, v(0.0, body + 0.10 * h - 0.01, 0.0), v(0.26 * w, 0.22 * h, d), one, 0.45 * d);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::bounce;
    use super::*;
    use crate::clubhouse;
    use bevy::mesh::VertexAttributeValues;

    /// Everything is drawn about where a drone hits it: no point of a mesh is far out of its part or thing.
    #[test]
    fn things_fill_the_space_they_have() {
        for (k, p) in clubhouse::clubhouse().unwrap().props.iter().enumerate() {
            let mut m = Maker { prop: p, seed: k as i32, made: BTreeMap::new() };
            m.make();
            let all: Vec<Vec3> = m.made.values().flat_map(|s| s.verts.iter().map(|v| v.0)).collect();
            assert!(all.iter().all(|q| q.is_finite()), "{p:?}");
            let (lo, hi) =
                (all.iter().copied().reduce(Vec3::min).unwrap(), all.iter().copied().reduce(Vec3::max).unwrap());
            let room = 0.05;
            assert!(lo.y > -room && hi.y < p.size.y + room, "{p:?} is from {lo} to {hi}");
            assert!(
                (lo.abs().max(hi.abs()) - 0.5 * p.size).with_y(0.0).max_element() < room,
                "{p:?} is from {lo} to {hi}"
            );
            assert!((hi.y - lo.y) > 0.7 * p.size.y, "{p:?} is {} high", hi.y - lo.y);
        }
    }

    /// A rounded box stays in its box, and its normals look out of it.
    #[test]
    fn a_cushioned_box_has_round_edges() {
        let p = Part { lo: Vec3::ZERO, hi: Vec3::new(1.0, 0.4, 0.6), finish: Finish::Wool, solid: true, pitch: 0.0 };
        let mut shell = Shell::default();
        for f in bounce::faces(0, &p) {
            face(&mut shell, &p, &f, UVec2::splat(64));
        }
        let corner = shell.pos.iter().map(|q| q.length()).fold(f32::MAX, f32::min);
        assert!((0.03..0.06).contains(&corner), "{corner} from the corner");
        for (q, n) in shell.pos.iter().zip(&shell.normal) {
            assert!(p.contains(*q, 1e-4) && (n.length() - 1.0).abs() < 1e-3 && n.dot(*q - p.middle()) > 0.0);
        }
        let mesh = shell.mesh(true);
        let Some(VertexAttributeValues::Float32x4(t)) = mesh.attribute(Mesh::ATTRIBUTE_TANGENT) else { panic!() };
        assert!(t.iter().flatten().all(|x| x.is_finite()));
    }
}
