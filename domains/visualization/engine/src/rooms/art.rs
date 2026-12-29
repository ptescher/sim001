//! The pictures on the clubhouse's walls, painted as the world loads: the valley's mountains, posters
//! of the slopes, a map, plants, a stag, and a drawing of the whoop.

use crate::clubhouse::{ASPECT, PICTURES};
use crate::mesh_util::texture_rgba;
use crate::terrain::{fbm, hash_pub};
use bevy::prelude::*;

/// The pictures are side by side in one texture, each in a square of this many texels, in rows of four.
const CELL: u32 = 1024;
const COLUMNS: u32 = 4;
const ROWS: u32 = (PICTURES as u32).div_ceil(COLUMNS);

/// Where point (s, t) of picture `n` is in the texture: s to the right, t down.
pub fn uv(n: u8, s: f32, t: f32) -> Vec2 {
    let cell = Vec2::new((n as u32 % COLUMNS) as f32, (n as u32 / COLUMNS) as f32);
    // Half a texel inside, so that none shows its neighbour.
    let inside = Vec2::new(s, t).clamp(Vec2::splat(0.002), Vec2::splat(0.998));
    (cell + inside) / Vec2::new(COLUMNS as f32, ROWS as f32)
}

pub fn atlas() -> Image {
    texture_rgba(COLUMNS * CELL, ROWS * CELL, false, |x, y| {
        let n = (y / CELL * COLUMNS + x / CELL) as usize;
        // The colour in the middle of the texel, a little softened: four points in it.
        let mut sum = Vec3::ZERO;
        for (dx, dy) in [(0.25, 0.25), (0.75, 0.25), (0.25, 0.75), (0.75, 0.75)] {
            let q = Vec2::new((x % CELL) as f32 + dx, (y % CELL) as f32 + dy) / CELL as f32;
            sum += paint(n, q);
        }
        let c = sum / 4.0;
        [c.x, c.y, c.z, 1.0]
    })
}

/// A colour as it is picked: sRGB, as 0xRRGGBB.
fn rgb(hex: u32) -> Vec3 {
    let c = Color::srgb_u8((hex >> 16) as u8, (hex >> 8) as u8, hex as u8).to_linear();
    Vec3::new(c.red, c.green, c.blue)
}

fn step(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// How far `p` is from the line from `a` to `b`.
fn line(p: Vec2, a: Vec2, b: Vec2) -> f32 {
    let (d, q) = (b - a, p - a);
    (q - d * (q.dot(d) / d.length_squared()).clamp(0.0, 1.0)).length()
}

/// The colour of picture `n` at `q` (0 to 1, to the right and down).
fn paint(n: usize, q: Vec2) -> Vec3 {
    // From here on x goes to the aspect, and y is up from the foot of the picture.
    let p = Vec2::new(q.x * ASPECT[n], 1.0 - q.y);
    match n {
        0 => range(p, false),
        1 => range(p, true),
        2 => poster(p, ASPECT[n]),
        3 => fern(p, ASPECT[n]),
        4 => stag(p, ASPECT[n]),
        5 => chart(p, ASPECT[n]),
        6 => plan(p, ASPECT[n]),
        _ => lift(p, ASPECT[n]),
    }
}

/// How high a skyline is at `x`.
fn ridge(x: f32, seed: f32, base: f32, high: f32, rough: f32) -> f32 {
    let peaks = 1.0 - (2.0 * fbm(x * 1.7 + seed, seed * 3.1, 2) - 1.0).abs();
    base + high * (peaks * peaks) + rough * (fbm(x * 9.0 + seed, seed, 5) - 0.5)
}

/// Oils: rows of mountains, by day over a lake, or in the last light over woods.
fn range(p: Vec2, dusk: bool) -> Vec3 {
    // The knife's strokes push the paint about.
    let stroke = Vec2::new(fbm(p.x * 26.0, p.y * 60.0, 3) - 0.5, fbm(p.x * 34.0 + 9.0, p.y * 30.0, 3) - 0.5);
    let canvas = 1.0 + 0.05 * ((p.x * 1500.0).sin() * (p.y * 1500.0).sin());
    let p = p + stroke * 0.018;
    let pick = |day: u32, late: u32| rgb(if dusk { late } else { day });
    let up = p.y;
    let mut c = pick(0xE8D9BE, 0xF0A860).lerp(pick(0x7FA6BF, 0x3C4A78), step(0.45, 1.0, up));
    let cloud = step(0.52, 0.72, fbm(p.x * 2.2 + 3.0, up * 7.0, 5)) * step(0.55, 0.8, up);
    c = c.lerp(pick(0xF6EFE2, 0xE98B6B), 0.75 * cloud);
    if dusk {
        let sun = (p - Vec2::new(1.18, 0.60)).length();
        c = c.lerp(rgb(0xFFE2A0), (1.0 - step(0.045, 0.055, sun)) + 0.55 * (1.0 - step(0.05, 0.32, sun)));
    }
    let seed = if dusk { 31.0 } else { 7.0 };
    // Three rows, each darker and nearer.
    for (k, (base, high, rough)) in [(0.40, 0.46, 0.12), (0.34, 0.27, 0.10), (0.27, 0.14, 0.05)].into_iter().enumerate()
    {
        let s = seed + 13.0 * k as f32;
        let top = ridge(p.x, s, base, high, rough);
        if up > top {
            continue;
        }
        let slope = ridge(p.x + 0.012, s, base, high, rough) - ridge(p.x - 0.012, s, base, high, rough);
        let below = (top - up) / high;
        let broken = fbm(p.x * 16.0 + s, up * 22.0 + p.x * 11.0, 4) - 0.5;
        let lit = step(-0.015, 0.02, slope + 0.05 * broken);
        let rock = [pick(0x8B96A6, 0x6B5A78), pick(0x5E6E7C, 0x4A3F62), pick(0x3E5148, 0x2A2C46)][k];
        let snow = pick(0xF4F1EA, 0xF7B48C).lerp(pick(0xA9BCD0, 0x7F76A2), 1.0 - lit);
        let covered = (1.0 - step(0.25, 0.75, below + 0.9 * broken)) * [1.0, 0.75, 0.0][k];
        c = (rock * (0.75 + 0.5 * lit + 0.8 * broken)).lerp(snow, covered);
        c = c.lerp(pick(0xC9D3D6, 0xC98A78), 0.30 * step(0.3, 1.4, below) * (2 - k) as f32 / 2.0);
    }
    // The near woods, and in front of them the lake or a meadow of snow.
    let shore = 0.20 + 0.012 * (fbm(p.x * 5.0, seed, 3) - 0.5);
    let firs = {
        let x = p.x * 38.0;
        let own = hash_pub(x.floor() as i32, 71);
        shore
            + (0.045 + 0.075 * own)
                * (1.0 - (2.0 * x.fract() - 1.0).abs()).powf(0.8)
                * step(0.25, 0.6, fbm(p.x * 2.6 + seed, 1.0, 2))
    };
    if up < firs && up > shore {
        c = pick(0x1F3A2E, 0x14182C) * (0.7 + 0.9 * fbm(p.x * 60.0, up * 50.0, 2));
    }
    if up <= shore {
        let deep = up / shore;
        let ripple = fbm(p.x * 7.0, up * 160.0, 3);
        c = if dusk {
            rgb(0x4A4A78).lerp(rgb(0xD98A72), step(0.35, 0.75, ripple * 0.7 + 0.4 * deep))
        } else {
            rgb(0x3F6F7E).lerp(rgb(0xBFD0CE), step(0.45, 0.72, ripple * 0.8 + 0.25 * deep))
        };
    }
    c * canvas * (0.92 + 0.5 * (stroke.x + 0.2))
}

/// Letters as strokes on a grid 4 wide and 6 high.
fn strokes(c: char) -> &'static [[f32; 4]] {
    match c {
        'A' => &[[0.0, 0.0, 2.0, 6.0], [2.0, 6.0, 4.0, 0.0], [0.8, 2.2, 3.2, 2.2]],
        'E' => &[[0.0, 0.0, 0.0, 6.0], [0.0, 0.0, 3.6, 0.0], [0.0, 3.0, 3.0, 3.0], [0.0, 6.0, 3.6, 6.0]],
        'F' => &[[0.0, 0.0, 0.0, 6.0], [0.0, 3.0, 3.0, 3.0], [0.0, 6.0, 3.6, 6.0]],
        'I' => &[[2.0, 0.0, 2.0, 6.0]],
        'K' => &[[0.0, 0.0, 0.0, 6.0], [0.0, 2.4, 3.8, 6.0], [1.3, 3.5, 4.0, 0.0]],
        'L' => &[[0.0, 0.0, 0.0, 6.0], [0.0, 0.0, 3.6, 0.0]],
        'N' => &[[0.0, 0.0, 0.0, 6.0], [0.0, 6.0, 4.0, 0.0], [4.0, 0.0, 4.0, 6.0]],
        'P' => &[
            [0.0, 0.0, 0.0, 6.0],
            [0.0, 6.0, 2.8, 6.0],
            [2.8, 6.0, 3.9, 4.5],
            [3.9, 4.5, 2.8, 3.0],
            [2.8, 3.0, 0.0, 3.0],
        ],
        'S' => &[
            [3.8, 5.2, 2.6, 6.0],
            [2.6, 6.0, 1.0, 6.0],
            [1.0, 6.0, 0.2, 4.6],
            [0.2, 4.6, 3.8, 1.5],
            [3.8, 1.5, 3.0, 0.0],
            [3.0, 0.0, 1.2, 0.0],
            [1.2, 0.0, 0.1, 0.9],
        ],
        'T' => &[[2.0, 0.0, 2.0, 6.0], [0.0, 6.0, 4.0, 6.0]],
        'V' => &[[0.0, 6.0, 2.0, 0.0], [2.0, 0.0, 4.0, 6.0]],
        'X' => &[[0.0, 0.0, 4.0, 6.0], [0.0, 6.0, 4.0, 0.0]],
        'Y' => &[[0.0, 6.0, 2.0, 3.0], [4.0, 6.0, 2.0, 3.0], [2.0, 3.0, 2.0, 0.0]],
        _ => &[],
    }
}

/// Whether `p` is in a letter of `text`, whose middle is at `middle` and which is `high`.
fn written(p: Vec2, text: &str, middle: Vec2, high: f32) -> bool {
    let unit = high / 6.0;
    const PITCH: f32 = 5.7;
    let wide = PITCH * text.len() as f32 - 1.7;
    let q = (p - middle) / unit + Vec2::new(0.5 * wide, 3.0);
    let k = ((q.x + 0.85) / PITCH).floor();
    if !(-0.7..6.7).contains(&q.y) || k < 0.0 {
        return false;
    }
    let Some(c) = text.chars().nth(k as usize) else { return false };
    let q = q - Vec2::new(k * PITCH, 0.0);
    strokes(c).iter().any(|s| line(q, Vec2::new(s[0], s[1]), Vec2::new(s[2], s[3])) < 0.52)
}

/// A pale edge round a print.
fn margin(p: Vec2, wide: f32, edge: f32) -> bool {
    p.x < edge || p.x > wide - edge || p.y < edge || p.y > 1.0 - edge
}

fn paper(p: Vec2) -> Vec3 {
    rgb(0xEFE6D2) * (0.96 + 0.08 * fbm(p.x * 90.0, p.y * 90.0, 3))
}

/// A travel poster in flat inks: one peak, the sun, and a skier's track down to the foot.
fn poster(p: Vec2, wide: f32) -> Vec3 {
    let ink = 0.93 + 0.12 * fbm(p.x * 130.0, p.y * 130.0, 2);
    if margin(p, wide, 0.035) {
        return paper(p);
    }
    if p.y < 0.20 {
        let on = written(p, "ALPINE", Vec2::new(0.5 * wide, 0.143), 0.062)
            || written(p, "VALLEY", Vec2::new(0.5 * wide, 0.068), 0.034);
        return if on { rgb(0xF3E7CB) } else { rgb(0xB3402C) } * ink;
    }
    let mut c = rgb(0x2F6C7D).lerp(rgb(0xEBC98A), 1.0 - step(0.42, 1.0, p.y));
    if (p - Vec2::new(0.52, 0.80)).length() < 0.075 {
        c = rgb(0xF4E3B5);
    }
    // The peak: a light side and a shaded one.
    let top = Vec2::new(0.30, 0.86);
    let jag = 0.018 * ((p.y * 34.0).sin() + (p.y * 57.0).sin());
    let (left, right) = (top.x - (top.y - p.y) * 0.62 + jag, top.x + (top.y - p.y) * 0.80 + jag);
    if p.y < top.y && p.x > left && p.x < right {
        let edge = top.x + 0.10 * (top.y - p.y) + 0.045 * ((p.y * 21.0).sin() + 0.6 * (p.y * 47.0).sin());
        c = if p.x < edge { rgb(0xF5EFE0) } else { rgb(0x6E93A6) };
        let rock = fbm(p.x * 11.0 + 2.0, p.y * 6.0, 3);
        if rock > 0.60 && p.y < 0.74 {
            c = if p.x < edge { rgb(0x9DB1B4) } else { rgb(0x34566A) };
        }
    }
    // A slope of snow in front, firs on it, and the track.
    let hill = 0.40 - 0.16 * (p.x / wide) + 0.02 * (p.x * 14.0).sin();
    if p.y < hill {
        c = rgb(0xF5EFE0);
        let track = wide * 0.52 + 0.13 * ((hill - p.y) * 34.0).sin() * (0.3 + 3.0 * (hill - p.y));
        if (p.x - track).abs() < 0.0035 + 0.012 * (hill - p.y) {
            c = rgb(0x9FB6C2);
        }
    }
    for (x, foot, high) in [(0.09, 0.335, 0.17), (0.155, 0.31, 0.13), (0.60, 0.235, 0.20), (0.53, 0.225, 0.13)] {
        let t = (p.y - foot) / high;
        if (0.0..1.0).contains(&t)
            && (p.x - x).abs() < 0.24 * high * (1.0 - t) * (0.62 + 0.38 * (1.0 - (t * 5.0).fract()))
        {
            c = rgb(0x1E4038);
        }
    }
    c * ink
}

/// A chairlift against a slope, in three inks.
fn lift(p: Vec2, wide: f32) -> Vec3 {
    let ink = 0.93 + 0.12 * fbm(p.x * 130.0 + 5.0, p.y * 130.0, 2);
    if margin(p, wide, 0.035) {
        return paper(p);
    }
    if p.y > 0.80 {
        let on = written(p, "SKI", Vec2::new(0.5 * wide, 0.885), 0.095);
        return if on { rgb(0xB3402C) } else { rgb(0xEFD9A8) } * ink;
    }
    let mut c = rgb(0xEFD9A8).lerp(rgb(0xE59A62), 1.0 - step(0.45, 0.80, p.y));
    for (k, col) in [0xC9705A, 0x7E4A5E, 0x35405E].into_iter().enumerate() {
        let k = k as f32;
        if p.y < ridge(p.x * 1.4, 51.0 + 9.0 * k, 0.44 - 0.12 * k, 0.24, 0.05) {
            c = rgb(col);
        }
    }
    if p.y < 0.15 + 0.10 * p.x {
        c = rgb(0xF5EFE0);
    }
    // The rope, a tower and the chairs.
    let rope = |x: f32| 0.40 + 0.52 * x - 0.10 * (x * 5.2).sin();
    let dark = rgb(0x1C2233);
    if (p.y - rope(p.x)).abs() < 0.0030 || line(p, Vec2::new(0.565, 0.16), Vec2::new(0.565, rope(0.565))) < 0.007 {
        c = dark;
    }
    if line(p, Vec2::new(0.52, rope(0.565) + 0.004), Vec2::new(0.61, rope(0.565) + 0.004)) < 0.006 {
        c = dark;
    }
    for x in [0.14, 0.32, 0.47] {
        let y = rope(x);
        let seat = Vec2::new(x, y - 0.105);
        let frame = line(p, Vec2::new(x, y), Vec2::new(x, y - 0.045)) < 0.0028
            || line(p, Vec2::new(x, y - 0.045), seat + Vec2::new(-0.030, 0.012)) < 0.0028
            || line(p, seat + Vec2::new(-0.030, 0.012), seat + Vec2::new(-0.026, -0.018)) < 0.0035
            || line(p, seat + Vec2::new(-0.026, -0.018), seat + Vec2::new(0.022, -0.018)) < 0.0042;
        let rider = (p - seat - Vec2::new(-0.006, 0.040)).length() < 0.0105;
        let body = line(p, seat + Vec2::new(-0.010, 0.024), seat + Vec2::new(-0.010, -0.006)) < 0.0115
            || line(p, seat + Vec2::new(-0.010, -0.008), seat + Vec2::new(0.022, -0.010)) < 0.0070
            || line(p, seat + Vec2::new(0.022, -0.010), seat + Vec2::new(0.024, -0.040)) < 0.0055;
        let ski = line(p, seat + Vec2::new(0.000, -0.046), seat + Vec2::new(0.052, -0.040)) < 0.0026;
        if frame || ski {
            c = dark;
        }
        if body || rider {
            c = rgb(0xB3402C);
        }
    }
    c * ink
}

/// A pressed fern on paper, with a pale mount.
fn fern(p: Vec2, wide: f32) -> Vec3 {
    let mut c = paper(p);
    if !margin(p, wide, 0.11) {
        c = rgb(0xE3D9BF) * (0.93 + 0.12 * fbm(p.x * 40.0, p.y * 40.0, 4));
    } else if !margin(p, wide, 0.104) {
        return rgb(0x8F8468);
    }
    let green = |s: f32| rgb(0x3D5B39).lerp(rgb(0x71824C), s) * (0.8 + 0.5 * fbm(p.x * 120.0, p.y * 120.0, 2));
    let stem = |t: f32| Vec2::new(0.5 * wide - 0.03 + 0.10 * (t * 1.9).sin() * t, 0.16 + 0.68 * t);
    for k in 0..40 {
        if line(p, stem(k as f32 / 40.0), stem((k + 1) as f32 / 40.0)) < 0.0032 {
            return green(0.0) * 0.7;
        }
    }
    for k in 0..24 {
        let t = 0.10 + 0.88 * k as f32 / 24.0;
        let foot = stem(t);
        for s in [-1.0f32, 1.0] {
            let long = 0.205 * (t * 3.0).min(1.0) * (1.0 - t).powf(0.75) + 0.012;
            let way = Vec2::new(s, 0.42 + 0.5 * t).normalize();
            let q = p - foot;
            let (a, b) = (q.dot(way) / long, q.dot(way.perp()) / long);
            // Each frond has small leaves of its own.
            if (0.0..1.0).contains(&a) {
                let leaf = 0.17 * (1.0 - a).powf(0.6) * (0.35 + 0.65 * (a * 27.0).sin().abs());
                if b.abs() < leaf {
                    c = green(a) * if b.abs() < 0.012 { 0.75 } else { 1.0 };
                }
            }
        }
    }
    c
}

/// A stag's head, black on old paper.
fn stag(p: Vec2, wide: f32) -> Vec3 {
    let c = rgb(0xE6DCC4) * (0.90 + 0.16 * fbm(p.x * 14.0, p.y * 14.0, 5));
    // The same on both sides.
    let q = Vec2::new((p.x - 0.5 * wide).abs(), p.y);
    let v = Vec2::new;
    let rough = 0.004 * (fbm(p.x * 70.0, p.y * 70.0, 3) - 0.5);
    let limb = |a: Vec2, b: Vec2, from: f32, to: f32| {
        let t = ((q - a).dot(b - a) / (b - a).length_squared()).clamp(0.0, 1.0);
        line(q, a, b) < from.lerp(to, t) + rough
    };
    let head = limb(v(0.0, 0.42), v(0.0, 0.20), 0.074, 0.036) || limb(v(0.0, 0.44), v(0.0, 0.46), 0.066, 0.055);
    let neck = q.y < 0.32
        && q.y > 0.05
        && q.x < 0.075 + 0.35 * (0.32 - q.y)
        && q.x < 0.17 - 0.2 * (0.12 - q.y).max(0.0) + rough;
    let ear =
        limb(v(0.060, 0.445), v(0.165, 0.475), 0.020, 0.006) || limb(v(0.09, 0.458), v(0.13, 0.468), 0.026, 0.016);
    let antler = limb(v(0.032, 0.49), v(0.085, 0.58), 0.0125, 0.011)
        || limb(v(0.085, 0.58), v(0.190, 0.68), 0.011, 0.0095)
        || limb(v(0.190, 0.68), v(0.225, 0.80), 0.0095, 0.0075)
        || limb(v(0.225, 0.80), v(0.195, 0.91), 0.0075, 0.0025)
        || limb(v(0.050, 0.52), v(0.045, 0.635), 0.0085, 0.0025)
        || limb(v(0.110, 0.605), v(0.100, 0.735), 0.0085, 0.0025)
        || limb(v(0.190, 0.68), v(0.150, 0.805), 0.0085, 0.0025)
        || limb(v(0.215, 0.755), v(0.290, 0.850), 0.0080, 0.0025);
    // A pale line goes round the jaw, over the neck.
    let jaw = limb(v(0.0, 0.42), v(0.0, 0.20), 0.082, 0.044) && !head;
    if jaw && q.y < 0.40 || !(head || neck || ear || antler) {
        return c;
    }
    let ink = rgb(0x23201D);
    let eye = (q - v(0.050, 0.385)).length() < 0.0075;
    let nose = limb(v(0.012, 0.187), v(0.022, 0.196), 0.006, 0.006);
    let hair = fbm(p.x * 160.0, p.y * 22.0, 3) > 0.70 && q.y < 0.32;
    if eye || nose || hair { ink.lerp(c, 0.55) } else { ink * (0.8 + 0.5 * fbm(p.x * 50.0, p.y * 50.0, 2)) }
}

/// A map of the slopes: heights in fine brown lines, woods, a lake, and the runs.
fn chart(p: Vec2, wide: f32) -> Vec3 {
    if margin(p, wide, 0.05) {
        return paper(p);
    }
    if margin(p, wide, 0.054) {
        return rgb(0x4B3F35);
    }
    let high = |p: Vec2| {
        let far = (p - Vec2::new(0.46, 0.66)).length();
        0.95 - 1.15 * far + 0.75 * (fbm(p.x * 3.4 + 4.0, p.y * 3.4, 5) - 0.5)
    };
    let h = high(p);
    let e = 0.002;
    let slope = Vec2::new(high(p + Vec2::X * e) - high(p - Vec2::X * e), high(p + Vec2::Y * e) - high(p - Vec2::Y * e))
        / (2.0 * e);
    let shade = (0.5 + 0.16 * (slope.x - slope.y)).clamp(0.0, 1.0);
    let woods = step(0.46, 0.50, fbm(p.x * 6.0 + 20.0, p.y * 6.0, 4)) * (1.0 - step(0.52, 0.60, h));
    let mut c = rgb(0xEFE7D0).lerp(rgb(0xB9C79A), 0.85 * woods).lerp(rgb(0xF7F5EF), step(0.62, 0.80, h));
    c *= 0.72 + 0.42 * shade;
    if h < 0.13 {
        c = rgb(0x9CC0CF);
        if h > 0.122 {
            c = rgb(0x4E7F96);
        }
        return c;
    }
    // A line every so many metres, and each fifth heavier.
    let steep = slope.length().max(0.2);
    let each = 0.020;
    let k = (h / each).round();
    let far = (h - k * each).abs() / steep;
    let heavy = k as i32 % 5 == 0;
    if far < if heavy { 0.0014 } else { 0.0007 } {
        c = c.lerp(rgb(0x8A5A34), if heavy { 0.9 } else { 0.65 });
    }
    // The runs from the top, and the lift.
    let top = Vec2::new(0.46, 0.70);
    for (s, ink) in [(0.0, 0xB3402C), (1.0, 0x2A5CA0), (2.0, 0x23201D)] {
        let t = (top.y - p.y) / 0.48;
        let x = top.x + (s - 0.9) * 0.23 * t + 0.030 * (t * 11.0 + 2.0 * s).sin();
        if (0.0..1.0).contains(&t) && (p.x - x).abs() < 0.0042 {
            c = rgb(ink);
        }
    }
    if line(p, top, Vec2::new(0.29, 0.22)) < 0.0016 {
        c = rgb(0x23201D);
    }
    c
}

/// A drawing of the whoop in white on blue: from above, with its measures.
fn plan(p: Vec2, wide: f32) -> Vec3 {
    let blue = rgb(0x1F4E79) * (0.88 + 0.24 * fbm(p.x * 6.0, p.y * 6.0, 5));
    let white = rgb(0xE6EEF2);
    let grid = |each: f32, thin: f32| {
        let f = |x: f32| (x / each - (x / each).round()).abs() * each < thin;
        f(p.x) || f(p.y)
    };
    let mut c = blue;
    if grid(0.02, 0.0004) {
        c = blue.lerp(white, 0.10);
    }
    if grid(0.10, 0.0006) {
        c = blue.lerp(white, 0.22);
    }
    let border = margin(p, wide, 0.04) && !margin(p, wide, 0.037);
    let q = p - Vec2::new(0.52, 0.54);
    let mut ink = border;
    let ring = |far: f32, r: f32, thin: f32| (far - r).abs() < thin;
    for (sx, sy) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
        let m = q - Vec2::new(0.172 * sx, 0.172 * sy);
        let far = m.length();
        // The duct, the motor, and four blades that curve.
        ink |= ring(far, 0.152, 0.0020) || ring(far, 0.143, 0.0010) || ring(far, 0.022, 0.0014) || far < 0.006;
        let turn = m.y.atan2(m.x) + sx * sy * 7.0 * far;
        let blade = (turn / std::f32::consts::FRAC_PI_2).rem_euclid(1.0) - 0.5;
        ink |= (0.024..0.134).contains(&far) && (blade.abs() * far - 0.013).abs() < 0.0010;
        // The middle lines, in dashes.
        let dash = |x: f32| (x * 55.0).rem_euclid(1.0) < 0.6 && x.abs() < 0.172;
        ink |= (m.x.abs() < 0.0006 && dash(m.y)) || (m.y.abs() < 0.0006 && dash(m.x));
        let arm = line(q, Vec2::new(0.04 * sx, 0.04 * sy), Vec2::new(0.152 * sx, 0.152 * sy));
        ink |= (arm - 0.010).abs() < 0.0012 && far > 0.024;
    }
    let board = (q.x.abs() - 0.055).max(q.y.abs() - 0.055);
    ink |= board.abs() < 0.0016 || ((q.x.abs() - 0.026).max((q.y - 0.10).abs() - 0.030)).abs() < 0.0016;
    ink |= ring((q - Vec2::new(0.0, 0.128)).length(), 0.015, 0.0014) || ring(q.length(), 0.018, 0.0010);
    // A measure under it, and its name.
    let y = -0.372;
    ink |= q.x.abs() < 0.324 && (q.y - y).abs() < 0.0008;
    for s in [-1.0, 1.0] {
        ink |= (q.x - 0.324 * s).abs() < 0.0008 && (y - 0.012..-0.17).contains(&q.y);
        let tip = (0.324 - q.x * s) * 0.32;
        ink |= (0.0..0.0075).contains(&tip) && (q.y - y).abs() < tip;
    }
    ink |= written(p, "SIXTY FIVE", Vec2::new(0.52, 0.10), 0.024);
    ink |= written(p, "PLAN", Vec2::new(1.10, 0.13), 0.040);
    // From the side.
    let s = p - Vec2::new(1.10, 0.62);
    for x in [-0.075, 0.075] {
        ink |= (((s.x - x).abs() - 0.062).max(s.y.abs() - 0.020)).abs() < 0.0014;
        ink |= line(s, Vec2::new(x, -0.020), Vec2::new(x, 0.026)) < 0.0022;
    }
    ink |= ((s.x.abs() - 0.030).max((s.y - 0.040).abs() - 0.018)).abs() < 0.0014;
    if ink { c.lerp(white, 0.92) } else { c }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every picture has something in it, and each is another.
    #[test]
    fn no_picture_is_plain_or_a_copy() {
        let look = |n: usize| -> Vec<Vec3> {
            (0..1600).map(|k| paint(n, Vec2::new((k % 40) as f32 + 0.5, (k / 40) as f32 + 0.5) / 40.0)).collect()
        };
        let all: Vec<Vec<Vec3>> = (0..PICTURES as usize).map(look).collect();
        for (n, a) in all.iter().enumerate() {
            let mean = a.iter().sum::<Vec3>() / a.len() as f32;
            let spread = a.iter().map(|c| (*c - mean).length()).sum::<f32>() / a.len() as f32;
            assert!(a.iter().all(|c| c.is_finite() && c.min_element() >= 0.0) && spread > 0.02, "{n}: {spread}");
            for (m, b) in all.iter().enumerate().skip(n + 1) {
                let apart = a.iter().zip(b).map(|(c, d)| (*c - *d).length()).sum::<f32>() / a.len() as f32;
                assert!(apart > 0.05, "{n} and {m} are {apart} apart");
            }
        }
    }

    /// Pictures of them, to look at: `SKINS_TO=dir cargo test -p visualization_engine a_picture_of_the_pictures`.
    #[test]
    fn a_picture_of_the_pictures() {
        let Ok(dir) = std::env::var("SKINS_TO") else { return };
        let i = atlas();
        let data = i.data.as_ref().unwrap()[..(i.width() * i.height() * 4) as usize].to_vec();
        image::RgbaImage::from_raw(i.width(), i.height(), data).unwrap().save(format!("{dir}/art.png")).unwrap();
    }
}
