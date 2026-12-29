//! What the clubhouse's surfaces look like close up: a whoop flies a hand's breadth from them. Each
//! finish has a colour and a height at every point, worked out as the world loads: old boards with
//! their grain, knots and cracks, stone, marble, wool and cloth. The height becomes a normal map, so
//! the lamps catch the grain.

use crate::clubhouse::Finish;
use crate::mesh_util::{normal_map, texture_rgba};
use bevy::prelude::*;
use std::f32::consts::TAU;

/// A finish's textures, and how much of a surface they cover (m, along the boards and across).
pub struct Skin {
    pub colour: Image,
    pub relief: Image,
}

/// How much of a surface a texture covers (m): along its boards, and across.
pub fn repeat(f: Finish) -> Vec2 {
    match f {
        Finish::Barn | Finish::Pine | Finish::Floor | Finish::Timber => Vec2::new(4.0, 2.0),
        Finish::Wood | Finish::Stone | Finish::Hearth | Finish::Marble => Vec2::splat(2.0),
        Finish::Books => Vec2::new(1.05, 2.1),
        _ => Vec2::splat(1.0),
    }
}

/// The finishes that have textures.
pub const SKINNED: [Finish; 18] = [
    Finish::Barn,
    Finish::Pine,
    Finish::Floor,
    Finish::Timber,
    Finish::Wood,
    Finish::Stone,
    Finish::Hearth,
    Finish::Marble,
    Finish::Plaster,
    Finish::Paint,
    Finish::Books,
    Finish::Wool,
    Finish::Linen,
    Finish::Red,
    Finish::Grey,
    Finish::Blue,
    Finish::Gingham,
    Finish::Wicker,
];

/// How many texels a side: as fine as a millimetre.
fn texels(f: Finish) -> usize {
    if repeat(f).y > 1.0 && f != Finish::Books { 2048 } else { 1024 }
}

pub fn skin(f: Finish) -> Skin {
    let n = texels(f);
    let at = surface(f);
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get());
    let size = repeat(f);
    let mut all = vec![(Vec3::ZERO, 0.0f32); n * n];
    std::thread::scope(|scope| {
        for (k, rows) in all.chunks_mut(n * n.div_ceil(threads)).enumerate() {
            let at = &at;
            scope.spawn(move || {
                for (i, out) in rows.iter_mut().enumerate() {
                    let (x, y) = (i % n, k * n.div_ceil(threads) + i / n);
                    *out = at((Vec2::new(x as f32, y as f32) + 0.5) / n as f32 * size);
                }
            });
        }
    });
    let colour = texture_rgba(n as u32, n as u32, true, |x, y| {
        let c = all[y as usize * n + x as usize].0;
        [c.x, c.y, c.z, 1.0]
    });
    // Heights are in metres, and the slope is taken over two texels.
    let steep = n as f32 / (2.0 * size.y);
    let near = |v: f32| ((v * n as f32).round() as usize).min(n - 1);
    let relief = normal_map(n as u32, steep, |u, v| all[near(v) * n + near(u)].1);
    Skin { colour, relief }
}

/// How much light a finish throws back on the whole (linear).
pub fn colour(f: Finish) -> Vec3 {
    let c = match f {
        Finish::Plaster => [0.72, 0.68, 0.61],
        Finish::Barn => [0.080, 0.047, 0.029],
        Finish::Pine => [0.20, 0.122, 0.068],
        Finish::Floor => [0.29, 0.190, 0.115],
        Finish::Timber => [0.140, 0.103, 0.071],
        Finish::Wood => [0.19, 0.112, 0.060],
        Finish::Stone => [0.30, 0.28, 0.25],
        Finish::Hearth => [0.46, 0.41, 0.34],
        Finish::Marble => [0.70, 0.70, 0.69],
        Finish::Paint => [0.165, 0.210, 0.175],
        Finish::Steel => [0.40, 0.41, 0.42],
        Finish::Iron => [0.005, 0.005, 0.0055],
        Finish::Brass => [0.42, 0.25, 0.10],
        Finish::Red => [0.33, 0.040, 0.030],
        Finish::Grey => [0.40, 0.36, 0.31],
        Finish::Blue => [0.045, 0.095, 0.19],
        Finish::Wool => [0.66, 0.61, 0.52],
        Finish::Linen => [0.60, 0.53, 0.43],
        Finish::Gingham => [0.50, 0.25, 0.21],
        Finish::Books => [0.22, 0.13, 0.09],
        Finish::Art(_) => [0.30, 0.30, 0.28],
        Finish::Wicker => [0.30, 0.18, 0.085],
        Finish::Leaf => [0.055, 0.105, 0.050],
        Finish::Shade => [0.60, 0.53, 0.43],
        Finish::Glass | Finish::Lit | Finish::Fire => [0.02, 0.02, 0.02],
    };
    Vec3::from(c)
}

fn hash(x: i32, y: i32, seed: u32) -> f32 {
    let mut h =
        (x as u32).wrapping_mul(0x9E37_79B1) ^ (y as u32).wrapping_mul(0x85EB_CA77) ^ seed.wrapping_mul(0xC2B2_AE3D);
    h = (h ^ (h >> 15)).wrapping_mul(0x2C1B_3C6D);
    h = (h ^ (h >> 12)).wrapping_mul(0x297A_2D39);
    (h ^ (h >> 15)) as f32 / u32::MAX as f32
}

/// Smooth noise, 0 to 1, that repeats after `period` cells each way.
fn noise(p: Vec2, period: IVec2, seed: u32) -> f32 {
    let cell = p.floor();
    let f = p - cell;
    let s = f * f * (3.0 - 2.0 * f);
    let c = cell.as_ivec2();
    let h = |dx: i32, dy: i32| hash((c.x + dx).rem_euclid(period.x), (c.y + dy).rem_euclid(period.y), seed);
    let (a, b) = (h(0, 0).lerp(h(1, 0), s.x), h(0, 1).lerp(h(1, 1), s.x));
    a.lerp(b, s.y)
}

/// Noise of `octaves` sizes, the largest of `cells` across the unit square, which it repeats after.
fn cloud(p: Vec2, cells: IVec2, octaves: u32, seed: u32) -> f32 {
    let (mut sum, mut total, mut amp, mut n) = (0.0, 0.0, 1.0, cells);
    for k in 0..octaves {
        sum += amp * noise(p * n.as_vec2(), n, seed + 101 * k);
        total += amp;
        amp *= 0.5;
        n *= 2;
    }
    sum / total
}

fn smooth(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// How a kind of board looks.
#[derive(Clone, Copy)]
struct Boards {
    /// How many are side by side in the texture, and the gap between two (m).
    rows: i32,
    gap: f32,
    /// What the light and the dark ones are like.
    light: Vec3,
    dark: Vec3,
    /// How strong the grain's lines are, how deep they lie (m), how many knots a metre there are, how
    /// cracked they are and how much the saw and the weather left on them (0 to 1).
    grain: f32,
    depth: f32,
    knots: f32,
    cracks: f32,
    worn: f32,
    /// One piece from end to end of the texture.
    whole: bool,
    seed: u32,
}

impl Boards {
    /// The colour and the height at `p` (m) of a texture of `size`.
    fn at(&self, p: Vec2, size: Vec2) -> (Vec3, f32) {
        let wide = size.y / self.rows as f32;
        let row = ((p.y / wide) as i32).min(self.rows - 1);
        let own = |k: i32| hash(row, k, self.seed);
        // Each board starts at a place of its own, and every row has two, or they are one piece.
        let from = if self.whole { 0.0 } else { own(0) * size.x };
        let shifted = (p.x + from).rem_euclid(size.x);
        let cut = if self.whole { size.x } else { size.x * (0.35 + 0.3 * own(1)) };
        let (board, along, long) = if shifted < cut { (0, shifted, cut) } else { (1, shifted - cut, size.x - cut) };
        let mine = |k: i32| hash(row * 2 + board, k + 50, self.seed);
        let across = p.y - row as f32 * wide;
        let seed = self.seed + 977 * (row * 2 + board) as u32;
        let free = IVec2::splat(1 << 20);
        let n = |x: f32, y: f32, s: u32| noise(Vec2::new(x + 40.0, y + 40.0), free, seed + s);

        // The knots, and how they push the grain round them.
        let (mut push, mut knot, mut heart) = (0.0f32, 0.0f32, 0.0f32);
        for k in 0..(long * self.knots).ceil() as i32 {
            let r = |j: i32| hash(k, j + 10 * (row * 2 + board), self.seed + 7);
            if r(0) > 0.75 {
                continue;
            }
            let size = 0.006 + 0.014 * r(1) * r(1);
            let d = Vec2::new(along - r(2) * long, across - (0.12 + 0.76 * r(3)) * wide) / Vec2::new(1.35, 1.0);
            let far = d.length() / size;
            push += (-far * 0.42).exp()
                * (1.0 + 0.5 * n(along * 20.0, across * 20.0, 5))
                * 2.6
                * if d.y > 0.0 { 1.0 } else { -1.0 };
            knot = knot.max(1.0 - smooth(0.85, 1.15, far));
            heart = heart.max((1.0 - far * 0.8).max(0.0));
        }
        // The rings of the tree, cut lengthways: wide at the middle of a board and close at its edges.
        let centre = (0.2 + 0.6 * mine(1)) * wide + 0.022 * (n(along * 1.1, 0.0, 1) - 0.5);
        let from = (across - centre) / wide;
        let bend = 1.6 * (n(along * 0.8, from * 1.5, 2) - 0.5) + 0.35 * (n(along * 5.0, across * 30.0, 3) - 0.5);
        let ring =
            from.abs().powf(0.8) * (9.0 + 7.0 * mine(2)) + bend + push.abs() * 0.9 + along * (mine(3) - 0.5) * 0.8;
        let saw = ring.fract();
        // Pale early wood, then a dark line where it ends.
        let line = smooth(0.35, 0.88, saw) * (1.0 - smooth(0.90, 1.0, saw));
        let fibre = n(along * 14.0, across * 430.0, 4) - 0.5;
        let strand = n(along * 3.0, across * 260.0, 6) - 0.5;
        let blotch = n(along * 1.6, across * 7.0, 8) - 0.5;
        let weather = n(along * 0.9, across * 24.0, 9);

        let mut tone = 0.5 + 1.15 * (mine(4) - 0.5) * (0.4 + self.worn) + 0.5 * blotch;
        tone += self.worn * 0.9 * (weather - 0.5);
        let mut c = self.dark.lerp(self.light, tone.clamp(0.0, 1.0));
        // Some boards are redder, some greyer.
        let hue = mine(5) - 0.5;
        c *= Vec3::new(1.0 + 0.12 * hue, 1.0 + 0.03 * hue, 1.0 - 0.16 * hue);
        c *= 1.0 - self.grain * line + 0.30 * self.grain * (0.5 - line);
        c *= 1.0 + 0.30 * fibre + 0.26 * strand;
        c = c.lerp(self.dark * (0.42 + 0.35 * (heart * 30.0).sin().abs()), 0.85 * knot);
        let mut h =
            -self.depth * line + 0.25 * self.depth * strand + 0.15 * self.depth * fibre + 0.6 * self.depth * knot;

        // Cracks along the grain, that open and close.
        if self.cracks > 0.0 {
            let way = across + 0.010 * (n(along * 2.3, 3.0, 12) - 0.5) + 0.002 * (n(along * 25.0, 5.0, 13) - 0.5);
            for k in 0..3 {
                let r = |j: i32| mine(60 + 10 * k + j);
                if r(0) > self.cracks {
                    continue;
                }
                let (mid, half) = (r(1) * long, (0.12 + 0.35 * r(2)) * long);
                let open = (1.0 - ((along - mid) / half).powi(2)).max(0.0) * (0.0008 + 0.0022 * r(3) * self.cracks);
                let far = (way - (0.12 + 0.76 * r(4)) * wide).abs();
                let deep = (1.0 - smooth(0.4 * open, open + 0.0006, far)) * smooth(0.0, 0.0006, open);
                c *= 1.0 - 0.86 * deep;
                h -= 0.0025 * deep;
            }
        }
        // What the saw left across old boards, and their dents.
        let marks = (TAU * (along * 95.0 + 3.0 * n(across * 9.0, along, 15))).sin()
            * smooth(0.55, 0.8, n(along * 1.3, across * 3.0, 14));
        c *= 1.0 + 0.07 * self.worn * marks;
        h += 0.00012 * self.worn * marks;

        // The gaps: rounded edges, and dark between.
        let edge = across.min(wide - across).min(along.min(long - along) * 1.5);
        let ragged = self.gap * (0.7 + 0.6 * n(along * 18.0, 9.0, 16));
        let shut = smooth(0.5 * ragged, 0.5 * ragged + 0.0018, edge);
        c *= 0.10 + 0.90 * shut;
        h -= 0.003 * (1.0 - smooth(0.0, 0.5 * ragged + 0.005, edge));
        (c, h)
    }
}

/// The colour and the height (m) of a finish at a point of its texture (m).
fn surface(f: Finish) -> Box<dyn Fn(Vec2) -> (Vec3, f32) + Sync> {
    let base = colour(f);
    let size = repeat(f);
    let boards = |b: Boards| -> Box<dyn Fn(Vec2) -> (Vec3, f32) + Sync> { Box::new(move |p| b.at(p, size)) };
    let v = Vec3::new;
    let plain = Boards {
        rows: 12,
        gap: 0.003,
        light: base * 1.3,
        dark: base * 0.7,
        grain: 0.3,
        depth: 0.0002,
        knots: 0.6,
        cracks: 0.0,
        worn: 0.2,
        whole: false,
        seed: 1,
    };
    match f {
        // Old boards off a barn: every one another brown, cracked and sawn.
        Finish::Barn => boards(Boards {
            rows: 11,
            gap: 0.005,
            light: v(0.135, 0.078, 0.046),
            dark: v(0.034, 0.020, 0.013),
            grain: 0.55,
            depth: 0.0007,
            knots: 1.6,
            cracks: 0.75,
            worn: 1.0,
            whole: false,
            seed: 11,
        }),
        Finish::Pine => boards(Boards {
            rows: 12,
            light: base * 1.35,
            dark: base * 0.62,
            grain: 0.42,
            depth: 0.0004,
            knots: 1.5,
            cracks: 0.2,
            worn: 0.45,
            seed: 23,
            ..plain
        }),
        Finish::Floor => boards(Boards {
            rows: 9,
            gap: 0.0025,
            light: base * 1.18,
            dark: base * 0.72,
            grain: 0.30,
            depth: 0.00022,
            knots: 0.7,
            cracks: 0.15,
            worn: 0.30,
            seed: 31,
            ..plain
        }),
        // Hewn beams, silvered by the weather.
        Finish::Timber => boards(Boards {
            rows: 5,
            gap: 0.0,
            light: v(0.215, 0.165, 0.118),
            dark: v(0.080, 0.054, 0.035),
            grain: 0.50,
            depth: 0.0010,
            knots: 1.3,
            cracks: 1.0,
            worn: 0.6,
            whole: true,
            seed: 43,
        }),
        Finish::Wood => boards(Boards {
            rows: 9,
            gap: 0.0015,
            light: base * 1.35,
            dark: base * 0.60,
            grain: 0.42,
            depth: 0.0003,
            knots: 0.8,
            cracks: 0.25,
            worn: 0.35,
            seed: 57,
            ..plain
        }),
        // Paint, put on with a brush.
        Finish::Paint => Box::new(move |p| {
            let q = p / size;
            let bristle = cloud(q, IVec2::new(5, 420), 2, 60) - 0.5;
            let stroke = cloud(q, IVec2::new(3, 40), 3, 61) - 0.5;
            (base * (1.0 + 0.10 * bristle + 0.09 * stroke), 0.00016 * bristle + 0.0002 * stroke)
        }),
        Finish::Stone => Box::new(move |p| rubble(p / size, base)),
        // Travertine: pits in lines, in pale bands.
        Finish::Hearth => Box::new(move |p| {
            let q = p / size;
            let warp = 0.05 * cloud(q, IVec2::new(3, 4), 3, 70);
            let band = cloud(Vec2::new(q.x, q.y + warp), IVec2::new(2, 26), 3, 71);
            let pits = cloud(Vec2::new(q.x, q.y + warp), IVec2::new(60, 170), 2, 72) * (0.6 + 0.7 * band);
            let pit = smooth(0.70, 0.80, pits);
            let fine = cloud(q, IVec2::splat(300), 2, 73) - 0.5;
            (base * (0.78 + 0.44 * band + 0.14 * fine) * (1.0 - 0.5 * pit), -0.0012 * pit + 0.0001 * fine)
        }),
        // White marble with grey veins that branch.
        Finish::Marble => Box::new(move |p| {
            let q = p / size;
            let warp = Vec2::new(cloud(q, IVec2::splat(3), 5, 80), cloud(q, IVec2::splat(3), 5, 81)) - 0.5;
            let vein = |cells: IVec2, seed: u32, thin: f32| {
                let n = cloud(q + 0.32 * warp, cells, 4, seed);
                1.0 - smooth(0.0, thin, (n - 0.5).abs())
            };
            let cloudy = cloud(q + 0.2 * warp, IVec2::new(3, 5), 4, 82);
            let veins = 0.50 * vein(IVec2::new(2, 4), 83, 0.035) * cloudy
                + 0.30 * vein(IVec2::new(5, 9), 84, 0.022) * (1.0 - cloudy);
            let c = base * (0.80 + 0.34 * cloudy) * (1.0 - veins);
            (c * Vec3::new(1.0, 1.0, 1.0 + 0.10 * veins), 0.0)
        }),
        // Lime plaster, put on by hand.
        Finish::Plaster => Box::new(move |p| {
            let q = p / size;
            let trowel = cloud(q + 0.03 * cloud(q, IVec2::splat(6), 2, 90), IVec2::new(5, 9), 4, 91) - 0.5;
            let grit = cloud(q, IVec2::splat(260), 2, 92) - 0.5;
            (base * (1.0 + 0.11 * trowel + 0.05 * grit), 0.0035 * trowel + 0.00018 * grit)
        }),
        Finish::Books => Box::new(move |p| books(p / size)),
        // Knobbly wool.
        Finish::Wool => Box::new(move |p| {
            let q = p / size;
            let warp =
                0.012 * (Vec2::new(cloud(q, IVec2::splat(30), 2, 100), cloud(q, IVec2::splat(30), 2, 101)) - 0.5);
            let curl = cloud(q + warp, IVec2::splat(85), 3, 102);
            let loops = 1.0 - (2.0 * cloud(q + warp, IVec2::splat(120), 2, 103) - 1.0).abs();
            let h = 0.6 * curl + 0.4 * loops;
            (base * (0.52 + 0.72 * h) * (0.94 + 0.12 * cloud(q, IVec2::splat(5), 2, 104)), 0.0045 * h)
        }),
        // A check of two colours, woven.
        Finish::Gingham => Box::new(move |p| {
            let (h, thread) = weave(p, 0.0016);
            let stripe = |x: f32| if (x / 0.0125).rem_euclid(2.0) < 1.0 { 0.5 } else { 0.0 };
            let c = Vec3::new(0.74, 0.70, 0.62).lerp(Vec3::new(0.38, 0.035, 0.030), stripe(p.x) + stripe(p.y));
            (c * (0.80 + 0.30 * h) * thread, 0.0003 * h)
        }),
        // Blankets of a red plaid.
        Finish::Red => Box::new(move |p| {
            let (h, thread) = weave(p, 0.0026);
            let band = |x: f32| {
                let t = (x / 0.25).fract();
                let dark = if (0.10..0.38).contains(&t) { 0.62 } else { 0.0 };
                let pale = if (0.66..0.685).contains(&t) || (0.74..0.765).contains(&t) { 0.5 } else { 0.0 };
                (dark, pale)
            };
            let ((d1, w1), (d2, w2)) = (band(p.x), band(p.y));
            let c = (base * 1.15)
                .lerp(Vec3::new(0.030, 0.034, 0.045), 0.5 * (d1 + d2))
                .lerp(Vec3::new(0.62, 0.55, 0.42), 0.6 * (w1 + w2));
            (c * (0.74 + 0.40 * h) * thread, 0.0006 * h)
        }),
        // Willow, over and under its stakes.
        Finish::Wicker => Box::new(move |p| {
            let (h, thread) = weave(p * Vec2::new(0.55, 1.0), 0.0125);
            let strand = cloud(p / size, IVec2::new(60, 400), 2, 112) - 0.5;
            (base * (0.42 + 0.95 * h) * (thread + 0.8 * strand), 0.004 * h)
        }),
        // Plain cloth.
        _ => Box::new(move |p| {
            let (h, thread) = weave(p, if f == Finish::Linen { 0.0020 } else { 0.0032 });
            let q = p / size;
            let slub = cloud(q, IVec2::new(14, 220), 2, 110) + cloud(q, IVec2::new(220, 14), 2, 111) - 1.0;
            (base * (0.74 + 0.38 * h + 0.45 * slub) * thread, 0.0005 * h)
        }),
    }
}

/// Threads `pitch` m apart, over and under each other: how high the cloth is (0 to 1), and how light its
/// threads are.
fn weave(p: Vec2, pitch: f32) -> (f32, f32) {
    // A whole number of pairs of threads to a texture of 1 m.
    let n = (0.5 / pitch).round() * 2.0;
    let q = p * n;
    let cell = q.floor().as_ivec2();
    let f = q - q.floor() - 0.5;
    let over = (cell.x + cell.y).rem_euclid(2) == 0;
    let (a, b) = if over { (f.x, f.y) } else { (f.y, f.x) };
    let h = (1.0 - 3.2 * a * a).max(0.0) * (1.0 - 1.6 * b * b).max(0.0);
    let thread = if over { hash(cell.x, 0, 120) } else { hash(0, cell.y, 121) };
    (h, 0.90 + 0.20 * thread)
}

/// A wall of field stones in courses, no two alike, with deep joints.
fn rubble(q: Vec2, base: Vec3) -> (Vec3, f32) {
    let wobble = 0.018 * (Vec2::new(cloud(q, IVec2::splat(9), 3, 130), cloud(q, IVec2::splat(9), 3, 131)) - 0.5);
    let p = (q + wobble).rem_euclid(Vec2::ONE);
    const COURSES: i32 = 10;
    let v = p.y * COURSES as f32;
    let (row, up) = ((v as i32).min(COURSES - 1), v.fract());
    let n = 5 + (hash(row, 0, 132) * 3.0) as i32;
    let along = p.x * n as f32 + hash(row, 1, 132);
    // Each joint stands a little off its place.
    let joint = |k: i32| k as f32 + 0.45 * (hash(row, k.rem_euclid(n) + 9, 133) - 0.5);
    let k = along.floor() as i32;
    let stone = if along < joint(k) {
        k - 1
    } else if along >= joint(k + 1) {
        k + 1
    } else {
        k
    };
    let (a, b) = (joint(stone), joint(stone + 1));
    let id = stone.rem_euclid(n);
    // How far it is to the edge (m), round the corners.
    let to = |x: f32, r: f32| (r - x).max(0.0);
    let (dx, dy) = ((along - a).min(b - along) * 2.0 / n as f32, up.min(1.0 - up) * 2.0 / COURSES as f32);
    const ROUND: f32 = 0.035;
    let edge = ROUND - Vec2::new(to(dx, ROUND), to(dy, ROUND)).length();
    let own = |j: i32| hash(id + 31 * row, j, 134);
    let rough = cloud(q, IVec2::splat(24), 5, 135) - 0.5;
    let grit = cloud(q, IVec2::splat(230), 2, 136) - 0.5;
    let face = smooth(0.004, 0.016, edge + 0.006 * rough);
    let warm = own(0) - 0.5;
    let c = base * (0.62 + 0.75 * own(1)) * Vec3::new(1.0 + 0.14 * warm, 1.0 + 0.03 * warm, 1.0 - 0.16 * warm);
    let c = c * (1.0 + 0.75 * rough + 0.35 * grit);
    let mortar = base * Vec3::new(0.62, 0.58, 0.52) * (1.0 + 0.5 * grit);
    let h = face * (0.012 + 0.006 * own(2)) + 0.010 * rough * face + 0.0009 * grit;
    (mortar.lerp(c, face), h)
}

/// A bookcase: six shelves of books of many heights, widths and colours, some that lean on none.
fn books(q: Vec2) -> (Vec3, f32) {
    const SHELVES: f32 = 6.0;
    let v = (1.0 - q.y) * SHELVES;
    let (shelf, up) = (v.floor() as i32, v.fract());
    let wood = colour(Finish::Wood);
    let grain = cloud(q, IVec2::new(6, 240), 3, 140) - 0.5;
    if up < 0.075 || !(0.022..0.978).contains(&q.x) {
        return (wood * (0.9 + 0.7 * grain), 0.012);
    }
    // Along the shelf, a book at a time.
    let mut x = 0.022;
    let mut k = 0;
    let own = |k: i32, j: i32| hash(k, j + 40 * shelf, 141);
    while x < 0.978 {
        let wide = 0.014 + 0.034 * own(k, 0) * own(k, 0);
        if q.x < x + wide {
            break;
        }
        x += wide;
        k += 1;
    }
    let wide = 0.014 + 0.034 * own(k, 0) * own(k, 0);
    let t = (q.x - x) / wide;
    let high = 0.075 + 0.58 + 0.24 * own(k, 1);
    let empty = own(k / 5, 2) > 0.86;
    if up > high || empty || x + wide > 0.975 {
        return (Vec3::splat(0.010) + wood * 0.05, 0.0);
    }
    let cloths = [
        [0.30, 0.040, 0.032],
        [0.045, 0.085, 0.17],
        [0.055, 0.12, 0.07],
        [0.50, 0.42, 0.30],
        [0.70, 0.66, 0.58],
        [0.075, 0.050, 0.035],
        [0.36, 0.17, 0.045],
        [0.16, 0.19, 0.20],
    ];
    let c = Vec3::from(cloths[(own(k, 3) * 7.99) as usize]);
    // A round back, a title, and a band or two.
    let round = 1.0 - (2.0 * t - 1.0).powi(2);
    let s = (up - 0.075) / (high - 0.075);
    let ink = if c.element_sum() > 0.9 { Vec3::splat(0.06) } else { Vec3::new(0.58, 0.46, 0.24) };
    let letters = noise(Vec2::new(s * 60.0, t * 2.0), IVec2::splat(4096), 150 + k as u32) > 0.48;
    let title = (0.38..0.80).contains(&s) && (0.32..0.68).contains(&t) && letters && own(k, 4) > 0.2;
    let band = [0.12, 0.16, 0.90].iter().any(|b| (s - b).abs() < 0.006) && own(k, 5) > 0.45;
    let c = if title || band { ink } else { c };
    let rub = cloud(q, IVec2::new(90, 180), 2, 142) - 0.5;
    (c * (0.45 + 0.60 * round) * (1.0 + 0.25 * rub), 0.010 + 0.006 * round)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A finish's texture is on the whole as light as the bounced light takes it to be.
    #[test]
    fn the_textures_are_as_light_as_their_finishes() {
        for f in SKINNED {
            let (at, size) = (surface(f), repeat(f));
            const N: i32 = 90;
            let mut sum = Vec3::ZERO;
            for i in 0..N * N {
                let q = Vec2::new((i % N) as f32 + 0.37, (i / N) as f32 + 0.61) / N as f32;
                let (c, h) = at(q * size);
                assert!(
                    c.is_finite() && h.is_finite() && c.min_element() >= 0.0 && c.max_element() <= 1.0,
                    "{f:?} at {q}: {c}"
                );
                sum += c;
            }
            let (mean, base) = (sum.element_sum() / (3 * N * N) as f32, colour(f).element_sum() / 3.0);
            assert!((0.72..1.35).contains(&(mean / base)), "{f:?} is {mean:.3}, not {base:.3}");
        }
    }

    /// Pictures of them, to look at: `SKINS_TO=dir cargo test -p visualization_engine pictures_of_the_skins`.
    #[test]
    fn pictures_of_the_skins() {
        let Ok(dir) = std::env::var("SKINS_TO") else { return };
        for f in SKINNED {
            let s = skin(f);
            for (name, i) in [("colour", &s.colour), ("relief", &s.relief)] {
                let n = i.width();
                let data = i.data.as_ref().unwrap()[..(n * n * 4) as usize].to_vec();
                image::RgbaImage::from_raw(n, n, data).unwrap().save(format!("{dir}/{f:?}-{name}.png")).unwrap();
            }
        }
    }
}
