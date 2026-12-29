//! The light that walls, floors and furniture throw on each other in the clubhouse. The lamps are
//! real lights with shadows (a drone's shadow under it tells the pilot how high it is), and what
//! they do not reach would be black. So the bounced light, and the sky's through the windows, is
//! worked out once as the world loads, and kept in a texture that every face has its part of.

use crate::clubhouse::{Lamp, Part};
use bevy::math::{Mat3A, Vec3A};
use bevy::prelude::*;

/// The spacing of the light's samples on a face (m).
const SPACING: f32 = 0.15;
/// How many ways each sample looks for light.
const RAYS: u32 = 256;
/// The width of the texture (samples).
const WIDTH: u32 = 1024;

/// A face of a part: a rectangle from `corner` along `u` and `v` (its whole sides).
#[derive(Clone, Copy, Debug)]
pub struct Face {
    pub part: usize,
    pub corner: Vec3,
    pub u: Vec3,
    pub v: Vec3,
    pub out: Vec3,
    /// Its place in the texture, and its samples along `u` and `v`: the first and the last are on
    /// its edges, so the texture's filter never reads another face's light.
    pub at: UVec2,
    pub samples: UVec2,
}

impl Face {
    fn new(part: usize, corner: Vec3, u: Vec3, v: Vec3, out: Vec3) -> Face {
        let n = |side: Vec3| ((side.length() / SPACING).ceil() as u32 + 1).clamp(2, WIDTH);
        Face { part, corner, u, v, out, at: UVec2::ZERO, samples: UVec2::new(n(u), n(v)) }
    }

    /// Where (s, t) of the face (0 to 1 along `u` and `v`) is in the texture (0 to 1).
    pub fn uv(&self, s: f32, t: f32, size: UVec2) -> Vec2 {
        let at = self.at.as_vec2() + 0.5 + Vec2::new(s, t) * (self.samples - 1).as_vec2();
        at / size.as_vec2()
    }

    /// Where sample (i, j) is: those on an edge stand a little inside it.
    fn point(&self, i: u32, j: u32) -> Vec3 {
        let along = |k: u32, n: u32, side: Vec3| {
            let inside = (0.01 / side.length()).min(0.5);
            side * (k as f32 / (n - 1) as f32).clamp(inside, 1.0 - inside)
        };
        self.corner + along(i, self.samples.x, self.u) + along(j, self.samples.y, self.v)
    }
}

/// The six faces of a part.
pub fn faces(k: usize, p: &Part) -> [Face; 6] {
    let (size, turn) = (p.hi - p.lo, p.turn());
    let (x, y, z) = (turn * Vec3::X * size.x, turn * Vec3::Y * size.y, turn * Vec3::Z * size.z);
    let lo = p.middle() - 0.5 * (x + y + z);
    [
        Face::new(k, lo, z, y, turn * Vec3::NEG_X),
        Face::new(k, lo + x, z, y, turn * Vec3::X),
        Face::new(k, lo, x, z, turn * Vec3::NEG_Y),
        Face::new(k, lo + y, x, z, turn * Vec3::Y),
        Face::new(k, lo, x, y, turn * Vec3::NEG_Z),
        Face::new(k, lo + z, x, y, turn * Vec3::Z),
    ]
}

/// The light where a thing is, from every side: it has no flat faces to keep it on. It is two small
/// squares of the texture, for what looks up and what looks down, by how far it looks along x and z.
#[derive(Clone, Copy, Debug)]
pub struct Probe {
    pub from: Vec3,
    pub at: UVec2,
}

impl Probe {
    const SIDE: u32 = 5;
    const SAMPLES: UVec2 = UVec2::new(2 * Self::SIDE, Self::SIDE);

    pub fn new(from: Vec3) -> Probe {
        Probe { from, at: UVec2::ZERO }
    }

    /// Where the light on what looks along `n` is in the texture (0 to 1), in the upper square or in the
    /// lower one.
    pub fn uv(&self, n: Vec3, up: bool, size: UVec2) -> Vec2 {
        let flat = Vec2::new(n.x, n.z);
        let flat = if (n.y >= 0.0) == up { flat } else { flat.normalize_or_zero() };
        let edge = (Self::SIDE - 1) as f32;
        let at = (flat * 0.5 + 0.5).clamp(Vec2::ZERO, Vec2::ONE) * edge;
        let square = if up { 0.0 } else { Self::SIDE as f32 };
        (self.at.as_vec2() + 0.5 + at + Vec2::X * square) / size.as_vec2()
    }

    /// Its samples: the texel, and the way it looks.
    fn samples(&self) -> impl Iterator<Item = (UVec2, Vec3)> + use<> {
        let at = self.at;
        (0..Self::SAMPLES.y).flat_map(move |j| (0..Self::SAMPLES.x).map(move |i| (i, j))).map(move |(i, j)| {
            let q = Vec2::new((i % Self::SIDE) as f32, j as f32) / (Self::SIDE - 1) as f32 * 2.0 - 1.0;
            let q = q.clamp_length_max(0.999);
            let y = (1.0 - q.length_squared()).sqrt() * if i < Self::SIDE { 1.0 } else { -1.0 };
            (at + UVec2::new(i, j), Vec3::new(q.x, y, q.y))
        })
    }
}

/// Which of a part's six faces ([`faces`]) looks along `out`, in the part's own frame.
fn side(out: Vec3) -> usize {
    let axis = out.abs().max_position();
    2 * axis + usize::from(out[axis] > 0.0)
}

/// Gives each face and each probe its place in the texture, tallest first in rows. Returns the
/// texture's size.
pub fn pack(faces: &mut [Face], probes: &mut [Probe]) -> UVec2 {
    let mut all: Vec<(UVec2, &mut UVec2)> = faces.iter_mut().map(|f| (f.samples, &mut f.at)).collect();
    all.extend(probes.iter_mut().map(|p| (Probe::SAMPLES, &mut p.at)));
    all.sort_by_key(|(n, _)| std::cmp::Reverse(n.y));
    let (mut at, mut row) = (UVec2::ZERO, 0);
    for (n, place) in all {
        if at.x + n.x > WIDTH {
            at = UVec2::new(0, at.y + row);
            row = 0;
        }
        *place = at;
        at.x += n.x;
        row = row.max(n.y);
    }
    UVec2::new(WIDTH, (at.y + row).max(1))
}

/// What light there is.
pub struct Light<'a> {
    pub lamps: &'a [Lamp],
    /// The light of a lamp of power 1 (candela), and its colour; the fire's colour.
    pub candela: f32,
    pub lamp: Vec3,
    pub fire: Vec3,
    /// How far a lamp reaches (m).
    pub range: f32,
    /// Toward the sun, and its light (lux).
    pub sun: (Vec3, Vec3),
    /// What the sky and the ground outside look like through a window (cd/m²).
    pub sky: Vec3,
    pub ground: Vec3,
}

/// The parts that stop light, quick to look through: neighbours are in groups, each with a box round it.
struct Solids {
    boxes: Vec<Solid>,
    groups: Vec<(Vec3A, Vec3A)>,
}

struct Solid {
    middle: Vec3A,
    half: Vec3A,
    /// To its own frame, if it is not square to the house.
    turn: Option<Mat3A>,
    part: usize,
}

/// How many boxes are in a group.
const GROUP: usize = 6;

impl Solid {
    fn new(part: usize, p: &Part) -> Solid {
        let turn = (p.pitch != 0.0).then(|| Mat3A::from_quat(p.turn().inverse()));
        Solid { middle: p.middle().into(), half: (0.5 * (p.hi - p.lo)).into(), turn, part }
    }

    fn own(&self, v: Vec3A) -> Vec3A {
        self.turn.map_or(v, |t| t * v)
    }

    /// The box round it, square to the house.
    fn around(&self) -> (Vec3A, Vec3A) {
        let reach = self.turn.map_or(self.half, |t| {
            let t = t.transpose();
            t.x_axis.abs() * self.half.x + t.y_axis.abs() * self.half.y + t.z_axis.abs() * self.half.z
        });
        (self.middle - reach, self.middle + reach)
    }

    /// How far along `dir` a line from `from` goes in, and by which side ([`side`]).
    fn enter(&self, from: Vec3A, dir: Vec3A, near: f32) -> Option<(f32, usize)> {
        let (from, dir) = (self.own(from - self.middle), self.own(dir));
        let inv = dir.recip();
        let (a, b) = ((-self.half - from) * inv, (self.half - from) * inv);
        let into = a.min(b);
        let t = into.max_element();
        (t >= 0.0 && t < near && t <= a.max(b).min_element()).then(|| {
            let axis = into.max_position();
            (t, 2 * axis + usize::from(dir[axis] < 0.0))
        })
    }
}

impl Solids {
    fn new<'a>(parts: impl Iterator<Item = (usize, &'a Part)>) -> Solids {
        let mut boxes: Vec<Solid> = parts.map(|(k, p)| Solid::new(k, p)).collect();
        // Near each other in the list as they are in the house: by cells of 2 m, there and back.
        boxes.sort_by_key(|s| {
            let c = ((s.middle + 20.0) / 2.0).as_ivec3();
            let z = if c.x % 2 == 0 { c.z } else { -c.z };
            (c.y / 2, c.x, z)
        });
        let around = |g: &[Solid]| {
            g.iter().map(Solid::around).reduce(|(a, b), (c, d)| (a.min(c), b.max(d))).expect("a group has a box")
        };
        let groups = boxes.chunks(GROUP).map(around).collect();
        Solids { boxes, groups }
    }

    /// The first part along `dir` from `from` nearer than `far`: how far, which, and which of its sides.
    fn first(&self, from: Vec3, dir: Vec3, far: f32) -> Option<(f32, usize, usize)> {
        let (from, dir) = (Vec3A::from(from), Vec3A::from(dir));
        let inv = dir.recip();
        let (mut near, mut met) = (far, None);
        for (g, (lo, hi)) in self.groups.iter().enumerate() {
            let (a, b) = ((*lo - from) * inv, (*hi - from) * inv);
            let into = a.min(b).max_element();
            if into >= near || a.max(b).min_element() < into.max(0.0) {
                continue;
            }
            for s in self.boxes.iter().skip(g * GROUP).take(GROUP) {
                if let Some((t, side)) = s.enter(from, dir, near) {
                    near = t;
                    met = Some((s.part, side));
                }
            }
        }
        met.map(|(part, side)| (near, part, side))
    }

    fn holds(&self, p: Vec3) -> bool {
        let p = Vec3A::from(p);
        self.boxes.iter().any(|s| s.own(p - s.middle).abs().cmplt(s.half).all())
    }
}

/// The bounced light on every face, a value a sample, row by row of a texture of `size`: the light
/// (lux) over pi, so that times a face's colour it is how bright the face looks (cd/m²). `opaque`
/// says which parts stop light, and `colour` how much of it a part throws back.
pub fn bake(
    parts: &[Part],
    faces: &[Face],
    probes: &[Probe],
    size: UVec2,
    light: &Light,
    opaque: impl Fn(&Part) -> bool,
    colour: impl Fn(&Part) -> Vec3,
) -> Vec<Vec3> {
    let solids = Solids::new(parts.iter().enumerate().filter(|(_, p)| opaque(p)));
    let colours: Vec<Vec3> = parts.iter().map(colour).collect();
    let mut face_of = vec![[usize::MAX; 6]; parts.len()];
    for (k, f) in faces.iter().enumerate() {
        face_of[f.part][side(parts[f.part].turn().inverse() * f.out)] = k;
    }
    // Every sample that is in the open: one under a cupboard sees nothing, and takes its light from
    // the samples next to it.
    let samples: Vec<(usize, Vec3, Vec3)> = faces
        .iter()
        .flat_map(|f| (0..f.samples.y).flat_map(move |j| (0..f.samples.x).map(move |i| (f, i, j))))
        .map(|(f, i, j)| (((f.at.y + j) * size.x + f.at.x + i) as usize, f.point(i, j) + f.out * 0.012, f.out))
        .collect();
    let open: Vec<_> = samples.into_iter().filter(|s| !solids.holds(s.1)).collect();
    let direct = every(&open, size, |_, p, out| direct_light(&solids, light, p, out));
    // What comes back at `p` on a face that looks along `out`, when the faces have the light `lit`.
    let gather = |seed: u32, p: Vec3, out: Vec3, lit: &[Vec3]| {
        let mut sum = Vec3::ZERO;
        for dir in ways(seed, out) {
            sum += match solids.first(p, dir, f32::INFINITY) {
                Some((t, part, way)) => match face_of[part][way] {
                    // An outer face, seen through a window.
                    usize::MAX => light.ground * std::f32::consts::PI * colours[part],
                    k => colours[part] * lit[texel(&faces[k], p + dir * t, size)],
                },
                None => std::f32::consts::PI * if dir.y > 0.0 { light.sky } else { light.ground },
            };
        }
        sum / RAYS as f32
    };
    // Twice round: the second time the light that has bounced once bounces again.
    let mut bounced = vec![Vec3::ZERO; direct.len()];
    let mut lit = direct.clone();
    for _ in 0..2 {
        bounced = every(&open, size, |seed, p, out| gather(seed, p, out, &lit));
        lit = direct.iter().zip(&bounced).map(|(d, b)| *d + *b).collect();
    }
    let mut seen = vec![false; bounced.len()];
    for (k, ..) in &open {
        seen[*k] = true;
    }
    for f in faces {
        smooth(f, size, &mut bounced, &mut seen);
    }
    let round: Vec<(usize, Vec3, Vec3)> = probes
        .iter()
        .flat_map(|p| p.samples().map(|(at, way)| ((at.y * size.x + at.x) as usize, p.from, way)))
        .collect();
    let there = every(&round, size, |seed, p, out| gather(seed, p, out, &lit));
    for (k, ..) in &round {
        bounced[*k] = there[*k];
    }
    bounced.iter().map(|e| *e / std::f32::consts::PI).collect()
}

/// `value` of every sample, on every core.
fn every(open: &[(usize, Vec3, Vec3)], size: UVec2, value: impl Fn(u32, Vec3, Vec3) -> Vec3 + Sync) -> Vec<Vec3> {
    let mut all = vec![Vec3::ZERO; size.element_product() as usize];
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get());
    let done: Vec<Vec<Vec3>> = std::thread::scope(|scope| {
        let work: Vec<_> = open
            .chunks(open.len().div_ceil(threads).max(1))
            .map(|chunk| {
                let value = &value;
                scope.spawn(move || chunk.iter().map(|(k, p, out)| value(*k as u32, *p, *out)).collect())
            })
            .collect();
        work.into_iter().map(|w| w.join().expect("the light of the rooms")).collect()
    });
    for ((k, ..), v) in open.iter().zip(done.into_iter().flatten()) {
        all[*k] = v;
    }
    all
}

/// The sample of `f` nearest to `p`, in the texture.
fn texel(f: &Face, p: Vec3, size: UVec2) -> usize {
    let d = p - f.corner;
    let along =
        |side: Vec3, n: u32| ((d.dot(side) / side.length_squared()).clamp(0.0, 1.0) * (n - 1) as f32).round() as u32;
    ((f.at.y + along(f.v, f.samples.y)) * size.x + f.at.x + along(f.u, f.samples.x)) as usize
}

/// The light (lux) straight from the lamps and the sun at `p` on a face that looks along `out`.
fn direct_light(solids: &Solids, light: &Light, p: Vec3, out: Vec3) -> Vec3 {
    let mut sum = Vec3::ZERO;
    for l in light.lamps {
        let (dir, d) = (l.at - p).normalize_and_length();
        let cos = dir.dot(out);
        if cos <= 0.0 || d >= light.range || solids.first(p, dir, d).is_some() {
            continue;
        }
        // As the renderer's point lights fall off.
        let edge = (1.0 - (d / light.range).powi(4)).powi(2);
        sum +=
            if l.fire { light.fire } else { light.lamp } * (light.candela * l.power * cos * edge / (d * d).max(0.01));
    }
    let (dir, lux) = light.sun;
    let cos = dir.dot(out);
    if cos > 0.0 && lux != Vec3::ZERO && solids.first(p, dir, f32::INFINITY).is_none() {
        sum += lux * cos;
    }
    sum
}

/// The ways a sample looks: more of them straight out than along the face, as light counts there,
/// spread evenly, and turned differently at each sample.
fn ways(seed: u32, out: Vec3) -> impl Iterator<Item = Vec3> {
    let mut h = seed.wrapping_mul(0x9E37_79B9) ^ 0x5bd1_e995;
    h = (h ^ (h >> 15)).wrapping_mul(0x85EB_CA6B);
    h ^= h >> 13;
    let (turn, shift) = ((h & 0xffff) as f32 / 65536.0, (h >> 16) as f32 / 65536.0);
    let (a, b) = out.any_orthonormal_pair();
    (0..RAYS).map(move |k| {
        let r2 = ((k as f32 + 0.5) / RAYS as f32 + turn).fract();
        let phi = std::f32::consts::TAU * (k.reverse_bits() as f32 / 4_294_967_296.0 + shift).fract();
        let r = r2.sqrt();
        a * (r * phi.cos()) + b * (r * phi.sin()) + out * (1.0 - r2).max(1e-4).sqrt()
    })
}

/// Evens out the light over a face, and gives the samples that saw nothing their neighbours' light.
fn smooth(f: &Face, size: UVec2, light: &mut [Vec3], seen: &mut [bool]) {
    let n = f.samples.as_ivec2();
    let at = |i: i32, j: i32| ((f.at.y as i32 + j) * size.x as i32 + f.at.x as i32 + i) as usize;
    // Each time round evens out all of it for the first few, then fills in what is still missing.
    const EVENED: i32 = 3;
    for round in 0..EVENED + n.x.max(n.y) {
        let mut next = vec![];
        for (i, j) in (0..n.y).flat_map(|j| (0..n.x).map(move |i| (i, j))) {
            if round >= EVENED && seen[at(i, j)] {
                continue;
            }
            let near = (-1..=1).flat_map(|b| (-1..=1).map(move |a| (i + a, j + b)));
            let (mut sum, mut count) = (Vec3::ZERO, 0.0);
            for (a, b) in near.filter(|(a, b)| (0..n.x).contains(a) && (0..n.y).contains(b)) {
                if seen[at(a, b)] {
                    sum += light[at(a, b)];
                    count += 1.0;
                }
            }
            if count > 0.0 {
                next.push((at(i, j), sum / count));
            }
        }
        if next.is_empty() {
            break;
        }
        for (k, v) in next {
            light[k] = v;
            seen[k] = true;
        }
    }
}

/// A number as a half-precision float, for the texture: not negative, and not past the largest.
pub fn half(x: f32) -> u16 {
    let x = x.clamp(0.0, 65504.0);
    if x < 6.103_515_6e-5 {
        return (x * 16_777_216.0).round() as u16;
    }
    let bits = x.to_bits() + 0x1000;
    ((bits >> 13) - (112 << 10)) as u16
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clubhouse::Finish;

    fn part(lo: [f32; 3], hi: [f32; 3]) -> Part {
        Part { lo: lo.into(), hi: hi.into(), finish: Finish::Plaster, solid: true, pitch: 0.0 }
    }

    /// A room 4 m wide and 2.5 m high with a low table in it.
    fn room() -> Vec<Part> {
        vec![
            part([-2.2, -0.2, -2.2], [2.2, 0.0, 2.2]),
            part([-2.2, 2.5, -2.2], [2.2, 2.7, 2.2]),
            part([-2.2, 0.0, -2.2], [-2.0, 2.5, 2.2]),
            part([2.0, 0.0, -2.2], [2.2, 2.5, 2.2]),
            part([-2.0, 0.0, -2.2], [2.0, 2.5, -2.0]),
            part([-2.0, 0.0, 2.0], [2.0, 2.5, 2.2]),
            part([0.5, 0.3, -0.5], [1.5, 0.35, 0.5]),
        ]
    }

    fn baked(parts: &[Part], lamps: &[Lamp], sky: Vec3) -> impl Fn(usize, Vec3, Vec3) -> f32 + use<> {
        let mut all: Vec<Face> = parts.iter().enumerate().flat_map(|(k, p)| faces(k, p)).collect();
        let size = pack(&mut all, &mut []);
        let light = Light {
            lamps,
            candela: 1000.0,
            lamp: Vec3::ONE,
            fire: Vec3::ONE,
            range: 12.0,
            sun: (Vec3::Y, Vec3::ZERO),
            sky,
            ground: Vec3::ZERO,
        };
        let map = bake(parts, &all, &[], size, &light, |_| true, |_| Vec3::splat(0.6));
        move |part, out, p| {
            let f = all.iter().find(|f| f.part == part && f.out == out).unwrap();
            map[texel(f, p, size)].x
        }
    }

    #[test]
    fn a_lamp_lights_the_ceiling_over_it_by_way_of_the_floor() {
        let lamp = Lamp { at: Vec3::new(-0.5, 2.3, 0.0), power: 1.0, fire: false };
        let at = baked(&room(), &[lamp], Vec3::ZERO);
        let ceiling = at(1, Vec3::NEG_Y, Vec3::new(-1.0, 2.5, 1.0));
        // About 1000 cd at 2.3 m: 190 lux on the floor, of which some tens come back.
        assert!((5.0..80.0).contains(&ceiling), "{ceiling}");
        let (under, beside) = (at(0, Vec3::Y, Vec3::new(1.0, 0.0, 0.0)), at(0, Vec3::Y, Vec3::new(-1.0, 0.0, 0.0)));
        assert!(under < 0.7 * beside, "{under} under the table, {beside} beside it");
    }

    #[test]
    fn a_closed_room_is_dark_without_a_lamp_and_the_sky_comes_in_by_an_opening() {
        let sky = Vec3::splat(1000.0);
        let floor = |parts: &[Part]| baked(parts, &[], sky)(0, Vec3::Y, Vec3::new(-1.0, 0.0, 0.0));
        let mut parts = room();
        assert_eq!(floor(&parts), 0.0);
        parts[2].hi.y = 1.0;
        assert!((10.0..500.0).contains(&floor(&parts)), "{}", floor(&parts));
    }

    #[test]
    fn faces_do_not_share_samples() {
        let mut all: Vec<Face> = room().iter().enumerate().flat_map(|(k, p)| faces(k, p)).collect();
        let size = pack(&mut all, &mut []);
        let mut used = vec![false; size.element_product() as usize];
        for f in &all {
            for (i, j) in (0..f.samples.y).flat_map(|j| (0..f.samples.x).map(move |i| (i, j))) {
                let k = ((f.at.y + j) * size.x + f.at.x + i) as usize;
                assert!(!std::mem::replace(&mut used[k], true), "{f:?}");
            }
            for (s, t) in [(0.0, 0.0), (1.0, 1.0)] {
                let uv = f.uv(s, t, size);
                assert!(uv.cmpge(Vec2::ZERO).all() && uv.cmple(Vec2::ONE).all(), "{uv}");
            }
        }
    }

    /// Over a lamp that stands low the underside of a thing sees the bright floor, and its top the dim
    /// ceiling; and what looks up and down keep to their squares.
    #[test]
    fn a_probe_knows_which_side_is_lit() {
        let parts = room();
        let mut all: Vec<Face> = parts.iter().enumerate().flat_map(|(k, p)| faces(k, p)).collect();
        let mut probes = [Probe::new(Vec3::new(-0.5, 1.2, 0.0)), Probe::new(Vec3::new(-1.0, 1.0, 1.0))];
        let size = pack(&mut all, &mut probes);
        let lamp = Lamp { at: Vec3::new(-0.5, 0.4, 0.0), power: 1.0, fire: false };
        let light = Light {
            lamps: &[lamp],
            candela: 1000.0,
            lamp: Vec3::ONE,
            fire: Vec3::ONE,
            range: 12.0,
            sun: (Vec3::Y, Vec3::ZERO),
            sky: Vec3::ZERO,
            ground: Vec3::ZERO,
        };
        let map = bake(&parts, &all, &probes, size, &light, |_| true, |_| Vec3::splat(0.6));
        let at = |n: Vec3| {
            let uv = probes[0].uv(n, n.y >= 0.0, size) * size.as_vec2();
            map[(uv.y as u32 * size.x + uv.x as u32) as usize].x
        };
        assert!(
            at(Vec3::NEG_Y) > 1.3 * at(Vec3::Y) && at(Vec3::Y) > 0.0,
            "{} below, {} above",
            at(Vec3::NEG_Y),
            at(Vec3::Y)
        );
        // At the rim the two agree.
        let (a, b) = (probes[0].uv(Vec3::X, true, size), probes[0].uv(Vec3::X, false, size));
        assert_eq!(((b - a) * size.as_vec2()).round(), Vec2::new(5.0, 0.0));
    }

    /// The slope of a roof is hit where it is, and gets its light.
    #[test]
    fn a_sloped_part_is_met_on_its_own_side() {
        let mut p = part([-1.0, -0.1, -2.0], [1.0, 0.1, 2.0]);
        p.pitch = 0.5;
        let solids = Solids::new([(0, &p)].into_iter());
        let (t, _, side) = solids.first(Vec3::new(0.0, -5.0, 1.0), Vec3::Y, 100.0).unwrap();
        let (far, out) = p.met_by(Vec3::new(0.0, -5.0, 1.0), Vec3::Y).unwrap();
        assert!((t - far).abs() < 1e-4 && side == 2 && out.y < -0.8, "{t} {far} {side} {out}");
        assert!(faces(0, &p)[2].out.distance(out) < 1e-5);
        assert!(solids.first(Vec3::new(0.0, -5.0, 1.95), Vec3::Y, 100.0).is_none(), "it is shorter on the slope");
    }

    #[test]
    fn halves_are_right() {
        for (x, bits) in [(0.0, 0), (1.0, 0x3c00), (0.5, 0x3800), (65504.0, 0x7bff), (1e9, 0x7bff), (1000.0, 0x63d0)] {
            assert_eq!(half(x), bits, "{x}");
        }
    }
}
