//! The lakeside (`visualization_world::lakeside`): the jetties and the boathouse on stilts, the
//! restaurant's terrace, the path and its benches, and the people and the boats; in summer a beach
//! with people sunbathing and swimming, boats moored and drifting; in winter the lake frozen, with a
//! rink swept on the ice, ice-fishing huts, sledge tracks and the boats pulled up under snow.
//!
//! What does not move is a few meshes in the world's frame, one for each material. A boat, a
//! skater, someone walking or swimming is an entity whose place is a pure function of the time
//! ([`pose`]); [`move_lakeside`] puts them there every frame. Nothing here is solid for the drone
//! but the restaurant (a building like any other).

use crate::mesh_util::{GeoBuilder, texture};
use crate::model::rt;
use crate::people::{self, HIP, HIP_SIDE, Route, Skate, Stride};
use bevy::camera::visibility::VisibilityRange;
use bevy::light::NotShadowCaster;
use bevy::prelude::*;
use std::f32::consts::{PI, TAU};
use visualization_world::lakeside::{self, BEACH_DEPTH, Boat, BoatKind, DECK_ABOVE_WATER, JETTY_WIDTH, Lakeside, Spot};
use visualization_world::terrain::{WATER_LEVEL, ground_height};
use visualization_world::village::CarPark;

/// How far the boats bob (m) and how far a drifting one wanders round its spot (m) and how fast
/// (rad/s round it).
const BOB: f32 = 0.035;
const DRIFT: f32 = 6.0;
const DRIFT_RATE: f32 = 0.025;
/// The swept ice and the snow and decals on the ice are this far above the water's level (m).
const ICE: f32 = 0.03;
/// Past this distance (m) a person or a boat is not drawn.
const SEEN_TO: f32 = 800.0;
/// The terrace's deck stands this far above the ground (m), its rail this high above the deck.
const TERRACE_UP: f32 = 0.45;
const RAIL: f32 = 1.0;
/// The boathouse: its walls' height from its deck, and its roof's pitch (degrees).
const BOATHOUSE_WALL: f32 = 3.0;
const BOATHOUSE_PITCH: f32 = 36.0;
/// How many skate on the lake's rink, and walk the path along the shore.
const SKATERS: u32 = 12;
const STROLLERS: u32 = 7;

fn rnd(i: u32, k: u32) -> f32 {
    visualization_world::terrain::hash_pub(i as i32 * 7919 + 13, k as i32 * 104_729 + 3)
}

fn facing(d: Vec2) -> Quat {
    Quat::from_rotation_y(lakeside::yaw_along(d))
}

/// A thing's own +x, for `yaw`, in (x, z).
fn ahead(yaw: f32) -> Vec2 {
    Vec2::new(yaw.cos(), -yaw.sin())
}

// ---- what moves ----

/// How something by the lake moves.
#[derive(Component, Clone, Copy, Debug)]
pub enum Mover {
    /// A boat on the water, moored or drifting.
    Boat(Boat),
    /// A skater on the lake's rink.
    Skater(CarPark, Skate),
    /// Someone walking the path along the shore, `speed` m/s from `offset` m along it.
    Stroller { speed: f32, offset: f32 },
    /// Someone swimming (only their head out of the water), slowly round `at`.
    Swimmer { at: Vec2, phase: f32 },
}

/// The path along the shore, for the people who walk it.
#[derive(Resource, Clone, Debug)]
pub struct ShorePath(pub Route);

/// Where something by the lake is at time `t`.
/// Where a walker's feet are at `p`: on the ground, or on the stream's footbridge.
pub fn walk_height(p: Vec2) -> f32 {
    visualization_world::stream::deck(p.x, p.y, 0.0)
        .map_or_else(|| ground_height(p.x, p.y), |d| d + crate::stream::DECK_UP)
}

pub fn pose(m: &Mover, t: f32, path: &Route) -> Transform {
    match *m {
        Mover::Boat(b) => {
            let seed = b.look as f32 * 1.7 + b.at.x * 0.13;
            let (at, yaw) = if b.drifting {
                // Slowly round a circle, turning with it, as a boat left to the wind does.
                let a = seed + DRIFT_RATE * t;
                (b.at + Vec2::new(a.cos(), a.sin()) * DRIFT, b.yaw + 0.4 * (a - seed))
            } else {
                // Tugging a little at its line.
                (b.at + ahead(b.yaw) * 0.15 * (0.31 * t + seed).sin(), b.yaw + 0.03 * (0.23 * t + seed).sin())
            };
            let y = WATER_LEVEL + BOB * (1.4 * t + seed).sin();
            let roll = 0.025 * (1.1 * t + seed * 2.0).sin();
            let pitch = 0.015 * (0.9 * t + seed * 3.0).sin();
            Transform::from_xyz(at.x, y, at.y)
                .with_rotation(Quat::from_rotation_y(yaw) * Quat::from_rotation_x(roll) * Quat::from_rotation_z(pitch))
        }
        Mover::Skater(rink, k) => {
            let (p, d) = people::skater_at(&rink, &k, t);
            let sway = 0.1 * (2.2 * t + k.phase).sin();
            Transform::from_xyz(p.x, WATER_LEVEL + ICE, p.y).with_rotation(facing(d) * Quat::from_rotation_x(sway))
        }
        Mover::Stroller { speed, offset } => {
            let (p, d) = path.at(offset + speed * t);
            Transform::from_xyz(p.x, walk_height(p), p.y).with_rotation(facing(d))
        }
        Mover::Swimmer { at, phase } => {
            // Breast stroke round a small circle: the head rises and dips with each stroke.
            let a = phase + 0.12 * t;
            let p = at + Vec2::new(a.cos(), a.sin()) * 2.5;
            let d = Vec2::new(-a.sin(), a.cos());
            let y = WATER_LEVEL - 1.6 + 0.05 * (2.4 * t + phase).sin();
            Transform::from_xyz(p.x, y, p.y).with_rotation(facing(d))
        }
    }
}

/// Puts the boats, the skaters, the walkers and the swimmers where they are now. (Their legs swing
/// with the town's people's: `people::move_people`.)
pub fn move_lakeside(time: Res<Time>, path: Option<Res<ShorePath>>, mut movers: Query<(&Mover, &mut Transform)>) {
    let Some(path) = path else { return };
    let t = time.elapsed_secs();
    for (m, mut at) in &mut movers {
        let scale = at.scale;
        *at = pose(m, t, &path.0).with_scale(scale);
    }
}

// ---- meshes ----

/// A box from `lo` to `hi` in a frame placed by `at` (flat faces; UVs in metres across each face).
fn block(g: &mut GeoBuilder, at: &Transform, lo: Vec3, hi: Vec3) {
    let corner = |m: u32| {
        at.transform_point(Vec3::new(
            if m & 1 != 0 { hi.x } else { lo.x },
            if m & 2 != 0 { hi.y } else { lo.y },
            if m & 4 != 0 { hi.z } else { lo.z },
        ))
    };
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
            // Across the face: along x (or z on an x face), and up (or z on a y face).
            let uv = match uv {
                0 => Vec2::new(l.x, l.y),
                1 => Vec2::new(l.x, l.z),
                _ => Vec2::new(l.z, l.y),
            };
            g.vert(corner(m), uv)
        });
        g.quad(ids[0], ids[1], ids[2], ids[3], at.rotation * n);
    }
}

/// A box in the world's frame, from `a` to `b` (x, z) at heights `lo` to `hi`, `w` wide.
fn beam(g: &mut GeoBuilder, a: Vec2, b: Vec2, w: f32, lo: f32, hi: f32) {
    let d = b - a;
    let at = Transform::from_xyz(a.x, 0.0, a.y).with_rotation(facing(d));
    block(g, &at, Vec3::new(0.0, lo, -w / 2.0), Vec3::new(d.length(), hi, w / 2.0));
}

/// A rounded bank of snow from `a` to `b` (x, z) on the ice, `w` across and up to `h` high, lumpy
/// along its crest and running out to nothing at its ends.
fn mound(g: &mut GeoBuilder, a: Vec2, b: Vec2, w: f32, h: f32) {
    const ACROSS: usize = 8;
    let len = a.distance(b);
    let along = (b - a) / len;
    let side = along.perp();
    let steps = (len / 0.8).ceil().max(2.0) as usize;
    let rows: Vec<Vec<u32>> = (0..=steps)
        .map(|i| {
            let t = i as f32 / steps as f32;
            let d = t * len;
            let end = crate::terrain::smoothstep(0.0, 1.6, d.min(len - d));
            let lump = 0.8 + 0.2 * (d * 1.3 + a.x).sin() + 0.1 * (d * 3.1 + a.y).sin();
            let centre = a + along * d;
            (0..=ACROSS)
                .map(|j| {
                    let s = j as f32 / ACROSS as f32 * 2.0 - 1.0;
                    let q = centre + side * s * w / 2.0 * (0.85 + 0.15 * lump);
                    let y = h * end * lump * (1.0 - s * s).powf(0.7);
                    g.vert(Vec3::new(q.x, WATER_LEVEL + ICE + y, q.y), q / 4.0)
                })
                .collect()
        })
        .collect();
    for i in 0..steps {
        for j in 0..ACROSS {
            let s = (j as f32 + 0.5) / ACROSS as f32 * 2.0 - 1.0;
            let up = Vec3::Y + Vec3::new(side.x, 0.0, side.y) * s;
            g.quad(rows[i][j], rows[i][j + 1], rows[i + 1][j + 1], rows[i + 1][j], up);
        }
    }
}

/// A square post at (x, z) from `lo` to `hi`, `w` across.
fn post(g: &mut GeoBuilder, p: Vec2, w: f32, lo: f32, hi: f32) {
    let at = Transform::from_xyz(p.x, 0.0, p.y);
    block(g, &at, Vec3::new(-w / 2.0, lo, -w / 2.0), Vec3::new(w / 2.0, hi, w / 2.0));
}

/// A low-poly ellipsoid about `centre`, `radii` along its axes.
fn ellipsoid(g: &mut GeoBuilder, centre: Vec3, radii: Vec3) {
    const RINGS: usize = 5;
    const SEGS: usize = 8;
    let rows: Vec<Vec<u32>> = (0..=RINGS)
        .map(|i| {
            let lat = PI * i as f32 / RINGS as f32 - PI / 2.0;
            (0..SEGS)
                .map(|j| {
                    let lon = TAU * j as f32 / SEGS as f32;
                    let unit = Vec3::new(lat.cos() * lon.cos(), lat.sin(), lat.cos() * lon.sin());
                    g.vert(centre + unit * radii, Vec2::ZERO)
                })
                .collect()
        })
        .collect();
    for i in 0..RINGS {
        for j in 0..SEGS {
            let k = (j + 1) % SEGS;
            let (a, b, c, d) = (rows[i][j], rows[i][k], rows[i + 1][k], rows[i + 1][j]);
            let mid = (g.pos[a as usize] + g.pos[c as usize]) / 2.0;
            g.quad(a, b, c, d, mid - centre);
        }
    }
}

/// A flat patch laid on the ground (or the ice, `on_ice`): points `up` metres above it.
fn drape(g: &mut GeoBuilder, quad: [Vec2; 4], up: f32, on_ice: bool, steps: usize) {
    let h = |p: Vec2| if on_ice { WATER_LEVEL + up } else { ground_height(p.x, p.y) + up };
    let mut ids = vec![];
    for j in 0..=steps {
        for i in 0..=steps {
            let (u, v) = (i as f32 / steps as f32, j as f32 / steps as f32);
            let p = quad[0].lerp(quad[1], u).lerp(quad[3].lerp(quad[2], u), v);
            ids.push(g.vert(Vec3::new(p.x, h(p), p.y), p / 4.0));
        }
    }
    let n = steps + 1;
    for j in 0..steps {
        for i in 0..steps {
            g.quad(ids[j * n + i], ids[j * n + i + 1], ids[(j + 1) * n + i + 1], ids[(j + 1) * n + i], Vec3::Y);
        }
    }
}

/// A ribbon `w` wide along `line`, laid on the ground (or the ice) `up` metres above it.
fn ribbon(g: &mut GeoBuilder, line: &[Vec2], w: f32, up: f32, on_ice: bool) {
    let h = |p: Vec2| if on_ice { WATER_LEVEL + up } else { ground_height(p.x, p.y) + up };
    let mut last: Option<(u32, u32)> = None;
    let mut s = 0.0;
    for (i, &p) in line.iter().enumerate() {
        // Over the stream the way goes on over its footbridge (`stream`).
        if !on_ice && visualization_world::stream::deck(p.x, p.y, 0.5).is_some() {
            last = None;
            continue;
        }
        let d = line[(i + 1).min(line.len() - 1)] - line[i.saturating_sub(1)];
        let side = d.perp().normalize_or_zero() * w / 2.0;
        if i > 0 {
            s += p.distance(line[i - 1]);
        }
        let (l, r) = (p + side, p - side);
        let a = g.vert(Vec3::new(l.x, h(l), l.y), Vec2::new(0.0, s / 4.0));
        let b = g.vert(Vec3::new(r.x, h(r), r.y), Vec2::new(w / 4.0, s / 4.0));
        if let Some((pa, pb)) = last {
            g.quad(pa, pb, b, a, Vec3::Y);
        }
        last = Some((a, b));
    }
}

/// A rowing boat's hull, in its own frame (bow to +x, the water line at y = 0): about 4 m long and
/// 1.4 m across, open (draw it two-sided), with two thwarts.
pub fn rowing_hull() -> (Mesh, Mesh) {
    const STATIONS: usize = 12;
    const ACROSS: usize = 7;
    let mut g = GeoBuilder::default();
    let half_width = |s: f32| if s >= 0.0 { 0.68 * (1.0 - s.powf(2.2)) } else { 0.68 * (1.0 - 0.45 * s * s) };
    let top = |s: f32| 0.36 + 0.14 * s.max(0.0).powi(2) + 0.04 * s.min(0.0).powi(2);
    let keel = |s: f32| -0.2 + 0.12 * s.max(0.0).powi(3);
    let mut rows: Vec<Vec<u32>> = vec![];
    for i in 0..=STATIONS {
        let s = 2.0 * i as f32 / STATIONS as f32 - 1.0;
        let x = s * 2.0;
        let (w, t, k) = (half_width(s).max(0.01), top(s), keel(s));
        rows.push(
            (0..ACROSS)
                .map(|j| {
                    let c = 2.0 * j as f32 / (ACROSS - 1) as f32 - 1.0;
                    g.vert(Vec3::new(x, k + (t - k) * c.abs().powf(1.6), w * c), Vec2::new(x, c))
                })
                .collect(),
        );
    }
    for i in 0..STATIONS {
        for j in 0..ACROSS - 1 {
            let (a, b, c, d) = (rows[i][j], rows[i + 1][j], rows[i + 1][j + 1], rows[i][j + 1]);
            let mid = (g.pos[a as usize] + g.pos[c as usize]) / 2.0;
            g.quad(a, b, c, d, Vec3::new(0.0, mid.y - 0.5, mid.z));
        }
    }
    // The transom across the stern.
    let stern = &rows[0];
    for j in 1..ACROSS - 1 {
        g.tri(stern[0], stern[j], stern[j + 1], -Vec3::X);
    }
    let mut wood = GeoBuilder::default();
    for (x, s) in [(-0.7, -0.35), (0.5, 0.25)] {
        let w = half_width(s) - 0.04;
        block(&mut wood, &Transform::IDENTITY, Vec3::new(x - 0.13, 0.16, -w), Vec3::new(x + 0.13, 0.2, w));
    }
    // The oars, shipped along the thwarts.
    for z in [-0.3, 0.3] {
        block(&mut wood, &Transform::IDENTITY, Vec3::new(-1.3, 0.21, z - 0.04), Vec3::new(1.2, 0.25, z + 0.04));
    }
    (g.build(), wood.build())
}

/// A pedal boat, in its own frame (bow to +x, the water line at y = 0): two floats, a deck, a seat
/// for two and a cover over the paddle wheel. Its floats are one mesh, the rest another.
pub fn pedal_boat() -> (Mesh, Mesh) {
    let mut floats = GeoBuilder::default();
    for z in [-0.62, 0.62] {
        ellipsoid(&mut floats, Vec3::new(0.0, 0.05, z), Vec3::new(1.35, 0.3, 0.3));
    }
    let mut body = GeoBuilder::default();
    let id = Transform::IDENTITY;
    block(&mut body, &id, Vec3::new(-1.0, 0.28, -0.8), Vec3::new(0.95, 0.38, 0.8));
    block(&mut body, &id, Vec3::new(-0.55, 0.38, -0.7), Vec3::new(0.0, 0.62, 0.7));
    block(&mut body, &id, Vec3::new(-0.7, 0.38, -0.7), Vec3::new(-0.55, 1.05, 0.7));
    block(&mut body, &id, Vec3::new(0.45, 0.38, -0.55), Vec3::new(0.95, 0.72, 0.55));
    // The wheel's cover, at the stern.
    block(&mut body, &id, Vec3::new(-1.25, 0.2, -0.3), Vec3::new(-0.75, 0.62, 0.3));
    (floats.build(), body.build())
}

/// An ice-fishing hut, in its own frame (its door at +x, its runners on y = 0): 2.4 m by 1.8 m on
/// two runners, with a lean-to roof and a stovepipe. Walls, roof (its snow), the door and window
/// (dark, or lit), the runners.
pub struct Hut {
    pub walls: Mesh,
    pub roof: Mesh,
    pub window: Mesh,
    pub trim: Mesh,
}

pub fn hut() -> Hut {
    let id = Transform::IDENTITY;
    let mut walls = GeoBuilder::default();
    block(&mut walls, &id, Vec3::new(-1.2, 0.14, -0.9), Vec3::new(1.2, 2.0, 0.9));
    let mut trim = GeoBuilder::default();
    for z in [-0.75, 0.75] {
        block(&mut trim, &id, Vec3::new(-1.45, 0.0, z - 0.06), Vec3::new(1.45, 0.14, z + 0.06));
    }
    // The stovepipe.
    block(&mut trim, &id, Vec3::new(-0.7, 2.0, 0.3), Vec3::new(-0.55, 2.9, 0.45));
    // The door: dark boards on the +x end.
    block(&mut trim, &id, Vec3::new(1.2, 0.2, -0.38), Vec3::new(1.24, 1.85, 0.38));
    // The roof, sloping down to the back, and over it the snow.
    let mut roof = GeoBuilder::default();
    let tilt = Transform::from_xyz(0.0, 2.15, 0.0).with_rotation(Quat::from_rotation_z(0.18));
    block(&mut roof, &tilt, Vec3::new(-1.45, -0.1, -1.1), Vec3::new(1.45, 0.12, 1.1));
    let mut window = GeoBuilder::default();
    block(&mut window, &id, Vec3::new(-0.35, 1.05, 0.9), Vec3::new(0.35, 1.55, 0.94));
    Hut { walls: walls.build(), roof: roof.build(), window: window.build(), trim: trim.build() }
}

/// Planks: weathered boards, `w` (of the tile) wide, with dark gaps between them, running along u.
fn plank_texture() -> Image {
    texture(256, |u, v| {
        let board = (v * 16.0).floor();
        let f = (v * 16.0).fract();
        let grain = 0.06 * ((u * 90.0 + board * 7.3).sin() * (u * 13.0 + board).cos());
        let shade = 0.85 + 0.15 * visualization_world::terrain::hash_pub(board as i32, 77);
        if !(0.08..=0.92).contains(&f) {
            [0.03, 0.025, 0.02]
        } else {
            [0.22 * shade + grain * 0.3, 0.16 * shade + grain * 0.2, 0.11 * shade + grain * 0.1]
        }
    })
}

/// The static parts, each a mesh in the world's frame, by what they are made of.
#[derive(Default)]
pub struct Parts {
    /// Decks and boards (planks).
    pub deck: GeoBuilder,
    /// Dark timber: posts, the boathouse's walls, rails, benches' frames.
    pub timber: GeoBuilder,
    pub roof: GeoBuilder,
    pub snow: GeoBuilder,
    pub sand: GeoBuilder,
    pub path: GeoBuilder,
    pub towels: [GeoBuilder; 3],
    pub canvas: GeoBuilder,
    /// The swept ice of the rink, and the holes in the ice.
    pub swept: GeoBuilder,
    pub holes: GeoBuilder,
}

/// A jetty's deck height: above the water, and above the shore where it starts.
pub fn deck_height(from: Vec2) -> f32 {
    (WATER_LEVEL + DECK_ABOVE_WATER).max(ground_height(from.x, from.y) + 0.25)
}

/// The jetties: decks on pairs of posts down to the bed, a T-shaped head on the first; in winter
/// under snow.
fn jetties(p: &mut Parts, l: &Lakeside, winter: bool) {
    for j in &l.jetties {
        let y = deck_height(j.from);
        let d = (j.to - j.from).normalize();
        let side = d.perp();
        beam(&mut p.deck, j.from, j.to, JETTY_WIDTH, y - 0.15, y);
        let len = j.from.distance(j.to);
        let n = (len / 3.0).ceil() as usize;
        for k in 0..=n {
            let c = j.from.lerp(j.to, k as f32 / n as f32);
            for s in [-1.0, 1.0] {
                let q = c + side * s * (JETTY_WIDTH / 2.0 - 0.1);
                post(&mut p.timber, q, 0.2, ground_height(q.x, q.y) - 0.3, y - 0.15);
                // Bollards along the outer half.
                if k > n / 2 && k % 2 == 0 {
                    post(&mut p.timber, q, 0.22, y, y + 0.45);
                }
            }
        }
        if winter {
            beam(&mut p.snow, j.from, j.to, JETTY_WIDTH - 0.15, y, y + 0.12);
        }
        if j.head > 0.0 {
            let (a, b) = (j.to + side * j.head / 2.0 - d * 1.2, j.to - side * j.head / 2.0 - d * 1.2);
            beam(&mut p.deck, a, b, 2.4, y - 0.15, y);
            for q in [a, b, (a + b) / 2.0] {
                for e in [-1.0, 1.0] {
                    let q = q + d * e * 1.05 - (q - (a + b) / 2.0).normalize_or_zero() * 0.1;
                    post(&mut p.timber, q, 0.2, ground_height(q.x, q.y) - 0.3, y - 0.15);
                }
            }
            if winter {
                beam(&mut p.snow, a, b, 2.25, y, y + 0.12);
            }
        }
    }
}

/// The boathouse: walkways down its sides on stilts, timber walls on three sides (open to the
/// lake), a gable roof.
fn boathouse(p: &mut Parts, l: &Lakeside) {
    let b = l.boathouse;
    let y = WATER_LEVEL + DECK_ABOVE_WATER;
    let at = Transform::from_xyz(b.centre.x, y, b.centre.y).with_rotation(Quat::from_rotation_y(b.yaw));
    let (hx, hz) = (b.half.x, b.half.y);
    // Stilts under its sides and its back.
    let n = 6;
    for k in 0..=n {
        let x = -hx + 2.0 * hx * k as f32 / n as f32;
        for z in [-hz + 0.1, hz - 0.1] {
            let w = at.transform_point(Vec3::new(x, 0.0, z));
            post(&mut p.timber, w.xz(), 0.22, ground_height(w.x, w.z) - 0.3, y - 0.15);
        }
    }
    // Walkways down its sides and across its back; the slip between them is open water.
    for s in [-1.0, 1.0] {
        block(&mut p.deck, &at, Vec3::new(-hx, -0.15, s * (hz - 1.1)), Vec3::new(hx, 0.0, s * hz));
    }
    block(&mut p.deck, &at, Vec3::new(-hx, -0.15, -hz), Vec3::new(-hx + 1.6, 0.0, hz));
    // The walls: down the sides and across the back.
    let wall = BOATHOUSE_WALL;
    for s in [-1.0f32, 1.0] {
        let (z0, z1) = if s < 0.0 { (-hz, -hz + 0.12) } else { (hz - 0.12, hz) };
        block(&mut p.timber, &at, Vec3::new(-hx, 0.0, z0), Vec3::new(hx, wall, z1));
    }
    block(&mut p.timber, &at, Vec3::new(-hx, 0.0, -hz), Vec3::new(-hx + 0.12, wall, hz));
    // Over the open end, a beam.
    block(&mut p.timber, &at, Vec3::new(hx - 0.12, wall - 0.5, -hz), Vec3::new(hx, wall, hz));
    // The gables: boards up to the ridge at each end.
    let rise = hz * BOATHOUSE_PITCH.to_radians().tan();
    for x in [-hx, hx - 0.12] {
        let steps = 6;
        for k in 0..steps {
            let f = k as f32 / steps as f32;
            let w = hz * (1.0 - f);
            let (lo, hi) = (wall + rise * f, wall + rise * (k as f32 + 1.0) / steps as f32);
            block(&mut p.timber, &at, Vec3::new(x, lo, -w), Vec3::new(x + 0.12, hi, w));
        }
    }
    // The roof: two slabs from the eaves to the ridge, a little over the walls.
    let over = 0.45;
    for s in [-1.0f32, 1.0] {
        let len = (hz + over) / BOATHOUSE_PITCH.to_radians().cos();
        let tilt = Quat::from_rotation_x(s * BOATHOUSE_PITCH.to_radians());
        let ridge = Vec3::new(0.0, wall + rise + 0.1, 0.0);
        let slab = Transform::from_translation(at.transform_point(ridge)).with_rotation(at.rotation * tilt);
        let (z0, z1) = if s < 0.0 { (-len, 0.0) } else { (0.0, len) };
        block(&mut p.roof, &slab, Vec3::new(-hx - over, -0.12, z0), Vec3::new(hx + over, 0.0, z1));
    }
}

/// The terrace: a deck in front of the restaurant, a rail round it on three sides, tables and
/// benches, and in summer a parasol at each table.
fn terrace(p: &mut Parts, l: &Lakeside, winter: bool, bulbs: Option<&mut crate::festive::Bulbs>) {
    let t = l.terrace;
    let y = t.corners().iter().map(|c| ground_height(c.x, c.y)).fold(f32::MIN, f32::max) + TERRACE_UP;
    let at = Transform::from_xyz(t.centre.x, y, t.centre.y).with_rotation(Quat::from_rotation_y(t.yaw));
    let (hx, hz) = (t.half.x, t.half.y);
    block(&mut p.deck, &at, Vec3::new(-hx, -0.15, -hz), Vec3::new(hx, 0.0, hz));
    // Posts under it down to the ground.
    for i in 0..=4 {
        for j in 0..=2 {
            let q = at.transform_point(Vec3::new(-hx + hx * i as f32 / 2.0, 0.0, -hz + hz * j as f32));
            post(&mut p.timber, q.xz(), 0.18, ground_height(q.x, q.z) - 0.2, y - 0.15);
        }
    }
    // Which way is the water: the restaurant is behind.
    let behind = (l.restaurant.centre - t.centre).normalize();
    let local_back = Vec2::new(behind.dot(ahead(t.yaw)), behind.dot(ahead(t.yaw + PI / 2.0)));
    let back_z = if local_back.y > 0.0 { -hz } else { hz };
    let front = -back_z;
    // The rail: along the front and down the two ends.
    let rail_line = [
        Vec3::new(-hx, 0.0, back_z),
        Vec3::new(-hx, 0.0, front),
        Vec3::new(hx, 0.0, front),
        Vec3::new(hx, 0.0, back_z),
    ];
    for w in rail_line.windows(2) {
        let (a, b) = (w[0], w[1]);
        let n = (a.distance(b) / 1.75).ceil() as usize;
        for k in 0..=n {
            let q = a.lerp(b, k as f32 / n as f32);
            block(&mut p.timber, &at, q + Vec3::new(-0.06, 0.0, -0.06), q + Vec3::new(0.06, RAIL, 0.06));
        }
        let (lo, hi) = (a.min(b) - Vec3::new(0.05, 0.0, 0.05), a.max(b) + Vec3::new(0.05, 0.0, 0.05));
        block(&mut p.timber, &at, lo + Vec3::Y * (RAIL - 0.08), hi + Vec3::Y * RAIL);
        block(&mut p.timber, &at, lo + Vec3::Y * 0.45, hi + Vec3::Y * 0.5);
    }
    if let Some(bulbs) = bulbs {
        for w in rail_line.windows(2) {
            let (a, b) = (at.transform_point(w[0]), at.transform_point(w[1]));
            bulbs.string(a + Vec3::Y * (RAIL + 0.9), b + Vec3::Y * (RAIL + 0.9), 0.25, crate::festive::Palette::Warm);
        }
    }
    // Four tables with a bench either side, along the terrace.
    for k in 0..4 {
        let x = -hx + hx * (2.0 * k as f32 + 1.0) / 4.0;
        let z = front * 0.2;
        block(&mut p.deck, &at, Vec3::new(x - 0.6, 0.72, z - 0.4), Vec3::new(x + 0.6, 0.78, z + 0.4));
        block(&mut p.timber, &at, Vec3::new(x - 0.06, 0.0, z - 0.06), Vec3::new(x + 0.06, 0.72, z + 0.06));
        for s in [-1.0, 1.0] {
            let bz = z + s * 0.75;
            block(&mut p.deck, &at, Vec3::new(x - 0.6, 0.42, bz - 0.15), Vec3::new(x + 0.6, 0.47, bz + 0.15));
            for e in [-0.5, 0.5] {
                block(
                    &mut p.timber,
                    &at,
                    Vec3::new(x + e - 0.04, 0.0, bz - 0.1),
                    Vec3::new(x + e + 0.04, 0.42, bz + 0.1),
                );
            }
        }
        if winter {
            block(&mut p.snow, &at, Vec3::new(x - 0.58, 0.78, z - 0.38), Vec3::new(x + 0.58, 0.86, z + 0.38));
        } else {
            parasol(p, at.transform_point(Vec3::new(x, 0.0, z)), 1.5);
        }
    }
    if winter {
        // Snow swept to the ends of the deck.
        for s in [-1.0, 1.0] {
            let x0 = if s > 0.0 { hx - 0.6 } else { -hx };
            block(&mut p.snow, &at, Vec3::new(x0, 0.0, -hz + 0.1), Vec3::new(x0 + 0.6, 0.18, hz - 0.1));
        }
    }
}

/// A parasol standing at `foot`, `r` across: a pole and an eight-sided canopy.
fn parasol(p: &mut Parts, foot: Vec3, r: f32) {
    post(&mut p.timber, foot.xz(), 0.05, foot.y, foot.y + 2.4);
    let top = foot + Vec3::Y * 2.5;
    let rim: Vec<u32> = (0..8)
        .map(|k| {
            let a = TAU * k as f32 / 8.0;
            p.canvas.vert(foot + Vec3::new(a.cos() * r, 2.05, a.sin() * r), Vec2::new(a.cos(), a.sin()))
        })
        .collect();
    let apex = p.canvas.vert(top, Vec2::ZERO);
    for k in 0..8 {
        p.canvas.tri(apex, rim[k], rim[(k + 1) % 8], Vec3::Y);
    }
}

/// A bench by the path: a seat and a back on two frames; in winter snow on its seat.
fn bench(p: &mut Parts, s: &Spot, winter: bool) {
    let y = ground_height(s.at.x, s.at.y);
    // Its own +x faces the water: the seat runs along z.
    let at = Transform::from_xyz(s.at.x, y, s.at.y).with_rotation(Quat::from_rotation_y(s.yaw));
    block(&mut p.deck, &at, Vec3::new(-0.2, 0.42, -0.85), Vec3::new(0.2, 0.47, 0.85));
    block(&mut p.deck, &at, Vec3::new(-0.26, 0.55, -0.85), Vec3::new(-0.21, 0.9, 0.85));
    for z in [-0.7, 0.7] {
        block(&mut p.timber, &at, Vec3::new(-0.22, 0.0, z - 0.04), Vec3::new(0.18, 0.42, z + 0.04));
        block(&mut p.timber, &at, Vec3::new(-0.27, 0.0, z - 0.04), Vec3::new(-0.21, 0.9, z + 0.04));
    }
    if winter {
        block(&mut p.snow, &at, Vec3::new(-0.2, 0.47, -0.85), Vec3::new(0.2, 0.58, 0.85));
    }
}

/// The static parts of the lakeside, for the season.
pub fn parts(l: &Lakeside, winter: bool, bulbs: Option<&mut crate::festive::Bulbs>) -> Parts {
    let mut p = Parts::default();
    jetties(&mut p, l, winter);
    boathouse(&mut p, l);
    terrace(&mut p, l, winter, bulbs);
    for b in &l.benches {
        bench(&mut p, b, winter);
    }
    ribbon(&mut p.path, &l.path, 1.8, 0.05, false);
    if winter {
        // The rink: swept ice with the snow banked round it.
        let r = l.rink;
        drape(&mut p.swept, r.corners(), ICE, true, 1);
        let c = r.corners();
        for k in 0..4 {
            let (a, b) = (c[k], c[(k + 1) % 4]);
            let along = (b - a).normalize();
            let out = ((a + b) / 2.0 - r.centre).normalize() * 1.0;
            // Past the corners, so the banks meet there.
            mound(&mut p.snow, a + out - along * 1.0, b + out + along * 1.0, 1.8, 0.4);
        }
        for h in &l.holes {
            let ring: Vec<Vec2> = (0..=8).map(|k| *h + Vec2::from_angle(TAU * k as f32 / 8.0) * 0.32).collect();
            let centre = p.holes.vert(Vec3::new(h.x, WATER_LEVEL + ICE + 0.01, h.y), Vec2::ZERO);
            let ids: Vec<u32> =
                ring.iter().map(|q| p.holes.vert(Vec3::new(q.x, WATER_LEVEL + ICE + 0.01, q.y), Vec2::ZERO)).collect();
            for k in 0..8 {
                p.holes.tri(centre, ids[k], ids[k + 1], Vec3::Y);
            }
            // The slush and the ice dug out, heaped round it.
            for k in 0..3 {
                let a = TAU * k as f32 / 3.0 + h.x;
                let q = *h + Vec2::from_angle(a) * 0.7;
                ellipsoid(&mut p.snow, Vec3::new(q.x, WATER_LEVEL, q.y), Vec3::new(0.35, 0.12, 0.3));
            }
        }
        // The sledges' tracks and the footpaths out on the ice are trodden into the lake's snow
        // (see `frozen`).
    } else {
        // The beach: sand from the water's edge up the shore.
        for w in l.beach.windows(2) {
            let ((a, oa), (b, ob)) = (w[0], w[1]);
            drape(
                &mut p.sand,
                [a - oa * 1.5, b - ob * 1.5, b + ob * BEACH_DEPTH, a + oa * BEACH_DEPTH],
                0.04,
                false,
                3,
            );
        }
        for (i, s) in l.sunbathers.iter().enumerate() {
            let d = ahead(s.yaw);
            let side = d.perp();
            let c = s.at - d * 0.25;
            let q = [
                c - d * 1.0 - side * 0.45,
                c + d * 1.0 - side * 0.45,
                c + d * 1.0 + side * 0.45,
                c - d * 1.0 + side * 0.45,
            ];
            drape(&mut p.towels[i % 3], q, 0.07, false, 2);
        }
        for k in [1, 4] {
            let s = l.sunbathers[k];
            let q = s.at + ahead(s.yaw).perp() * 1.6 - ahead(s.yaw) * 0.6;
            parasol(&mut p, Vec3::new(q.x, ground_height(q.x, q.y), q.y), 1.3);
        }
    }
    p
}

// ---- people ----

/// How someone by the lake is placed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Posture {
    Standing,
    Walking(f32),
    Skating,
    /// On their back, head up the shore.
    Lying,
    /// Sitting on the ground, legs out in front.
    Sitting,
    /// Only the head out of the water.
    Swimming,
}

/// Where someone lies or sits on the beach: on the ground, `facing` the water.
pub fn on_the_beach(s: &Spot, posture: Posture) -> Transform {
    let y = ground_height(s.at.x, s.at.y);
    let turn = Quat::from_rotation_y(s.yaw);
    match posture {
        // Lying on their back: the body's up (+y) to its back (-x, up the shore), its front up.
        Posture::Lying => {
            Transform::from_xyz(s.at.x, y + 0.2, s.at.y).with_rotation(turn * Quat::from_rotation_z(PI / 2.0))
        }
        // Sitting: hips just off the ground, the legs (below) swung out in front.
        _ => Transform::from_xyz(s.at.x, y - HIP + 0.12, s.at.y).with_rotation(turn),
    }
}

struct Wardrobe {
    tops: Vec<Handle<StandardMaterial>>,
    legs: Vec<Handle<StandardMaterial>>,
    skin: Vec<Handle<StandardMaterial>>,
    hats: Vec<Handle<StandardMaterial>>,
}

struct Figure {
    leg: Handle<Mesh>,
    jacket: Handle<Mesh>,
    head: Handle<Mesh>,
    hat: Handle<Mesh>,
}

fn spawn_person(
    commands: &mut Commands,
    fig: &Figure,
    wear: &Wardrobe,
    i: u32,
    at: Transform,
    posture: Posture,
    mover: Option<Mover>,
    winter: bool,
) {
    let pick = |v: &Vec<Handle<StandardMaterial>>, k: u32| v[(rnd(i, k) * v.len() as f32) as usize % v.len()].clone();
    let skin = pick(&wear.skin, 1);
    // In summer on the beach and in the water, bare shoulders.
    let bare = !winter && matches!(posture, Posture::Lying | Posture::Sitting | Posture::Swimming);
    let top = if bare { skin.clone() } else { pick(&wear.tops, 2) };
    let legs = pick(&wear.legs, 3);
    let hat = pick(&wear.hats, 4);
    let scale = 0.9 + 0.15 * rnd(i, 5);
    let seen = || VisibilityRange::abrupt(0.0, SEEN_TO);
    let mut e = commands.spawn((at.with_scale(Vec3::splat(scale)), Visibility::default()));
    if let Some(m) = mover {
        e.insert(m);
    }
    let phase = rnd(i, 6) * TAU;
    e.with_children(|c| {
        c.spawn((rt(fig.head.clone(), skin.clone(), Transform::IDENTITY), seen(), NotShadowCaster));
        if winter || rnd(i, 7) < 0.4 || posture == Posture::Swimming {
            c.spawn((rt(fig.hat.clone(), hat, Transform::IDENTITY), seen(), NotShadowCaster));
        }
        if posture == Posture::Swimming {
            return;
        }
        c.spawn((rt(fig.jacket.clone(), top, Transform::IDENTITY), seen()));
        for side in [-1.0f32, 1.0] {
            let hip = Transform::from_xyz(0.0, HIP, side * HIP_SIDE);
            let other = if side > 0.0 { 0.0 } else { PI };
            match posture {
                Posture::Walking(speed) => {
                    let stride =
                        Stride { axis: Vec3::Z, bias: 0.0, amp: 0.38, rate: TAU * speed / 1.4, phase: phase + other };
                    c.spawn((rt(fig.leg.clone(), legs.clone(), hip), stride, seen()));
                }
                Posture::Skating => {
                    let stride = Stride {
                        axis: Vec3::new(-side, 0.0, -0.6).normalize(),
                        bias: 0.14,
                        amp: 0.14,
                        rate: 2.2,
                        phase: phase + other,
                    };
                    c.spawn((rt(fig.leg.clone(), legs.clone(), hip), stride, seen()));
                }
                Posture::Sitting => {
                    let out = hip.with_rotation(Quat::from_rotation_z(PI / 2.0 - 0.1));
                    c.spawn((rt(fig.leg.clone(), legs.clone(), out), seen()));
                }
                _ => {
                    c.spawn((rt(fig.leg.clone(), legs.clone(), hip), seen()));
                }
            }
        }
    });
}

// ---- in the world ----

fn mat(materials: &mut Assets<StandardMaterial>, srgb: [f32; 3], rough: f32) -> Handle<StandardMaterial> {
    materials.add(StandardMaterial {
        base_color: Color::srgb(srgb[0], srgb[1], srgb[2]),
        perceptual_roughness: rough,
        ..default()
    })
}

/// The lakeside (none if the place has none).
pub fn spawn_lakeside(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    images: &mut Assets<Image>,
    bulbs: &mut crate::festive::Bulbs,
) {
    let Some(l) = lakeside::lakeside() else { return };
    let winter = crate::environment::winter();
    let festive = crate::festive::festive();
    let p = parts(l, winter, festive.then_some(bulbs));
    let planks = images.add(plank_texture());
    let deck = materials.add(StandardMaterial {
        base_color_texture: Some(planks),
        base_color: Color::srgb(0.95, 0.9, 0.85),
        perceptual_roughness: 0.9,
        ..default()
    });
    let timber = mat(materials, [0.13, 0.09, 0.06], 0.85);
    let roof = if winter { mat(materials, [0.90, 0.92, 0.95], 0.7) } else { mat(materials, [0.20, 0.17, 0.15], 0.8) };
    let snow = mat(materials, [0.90, 0.92, 0.95], 0.7);
    let sand = mat(materials, [0.62, 0.55, 0.42], 0.95);
    let gravel =
        if winter { mat(materials, [0.70, 0.72, 0.76], 0.8) } else { mat(materials, [0.45, 0.41, 0.35], 0.95) };
    let canvas = materials.add(StandardMaterial {
        base_color: Color::srgb(0.85, 0.22, 0.12),
        perceptual_roughness: 0.8,
        double_sided: true,
        cull_mode: None,
        ..default()
    });
    // Black ice, scratched by skates: darker than the snow round it, and glossy.
    let swept = materials.add(StandardMaterial {
        base_color_texture: Some(images.add(crate::frozen::rink_texture(512))),
        perceptual_roughness: 0.3,
        reflectance: 0.2,
        ..default()
    });
    let hole = mat(materials, [0.02, 0.03, 0.04], 0.1);
    let towels: Vec<_> = [[0.10, 0.35, 0.75], [0.90, 0.75, 0.10], [0.85, 0.20, 0.35]]
        .into_iter()
        .map(|c| mat(materials, c, 0.95))
        .collect();
    let mut put = |g: GeoBuilder, m: &Handle<StandardMaterial>, shadow: bool| {
        if g.idx.is_empty() {
            return;
        }
        if shadow {
            crate::model::spawn_tiled(commands, meshes, g.build(), m, Name::new("lakeside"));
        } else {
            crate::model::spawn_tiled(commands, meshes, g.build(), m, (Name::new("lakeside"), NotShadowCaster));
        }
    };
    let Parts {
        deck: pd,
        timber: pt,
        roof: pr,
        snow: ps,
        sand: psa,
        path: pp,
        towels: ptw,
        canvas: pc,
        swept: psw,
        holes: ph,
    } = p;
    put(pd, &deck, true);
    put(pt, &timber, true);
    put(pr, &roof, true);
    put(ps, &snow, true);
    put(psa, &sand, false);
    put(pp, &gravel, false);
    for (g, m) in ptw.into_iter().zip(&towels) {
        put(g, m, false);
    }
    put(pc, &canvas, true);
    put(psw, &swept, false);
    put(ph, &hole, false);

    // The boats: on the water in summer, upside down on the shore under snow in winter.
    let hull_colours = [[0.92, 0.92, 0.90], [0.10, 0.30, 0.22], [0.55, 0.10, 0.08], [0.45, 0.28, 0.15]];
    let hulls: Vec<_> = hull_colours
        .iter()
        .map(|c| {
            materials.add(StandardMaterial {
                base_color: Color::srgb(c[0], c[1], c[2]),
                perceptual_roughness: 0.6,
                double_sided: true,
                cull_mode: None,
                ..default()
            })
        })
        .collect();
    let pedal_colours = [[0.95, 0.75, 0.05], [0.10, 0.45, 0.80], [0.85, 0.15, 0.10], [0.95, 0.95, 0.95]];
    let pedals: Vec<_> = pedal_colours.iter().map(|c| mat(materials, *c, 0.45)).collect();
    let white = mat(materials, [0.92, 0.93, 0.94], 0.4);
    let wood = mat(materials, [0.42, 0.28, 0.16], 0.7);
    let (hull, thwarts) = rowing_hull();
    let (hull, thwarts) = (meshes.add(hull), meshes.add(thwarts));
    let (floats, body) = pedal_boat();
    let (floats, body) = (meshes.add(floats), meshes.add(body));
    let seen = || VisibilityRange::abrupt(0.0, SEEN_TO);
    if winter {
        let mut cap = GeoBuilder::default();
        ellipsoid(&mut cap, Vec3::new(0.0, 0.5, 0.0), Vec3::new(1.7, 0.16, 0.5));
        let cap = meshes.add(cap.build());
        for (i, s) in l.beached.iter().enumerate() {
            let y = ground_height(s.at.x, s.at.y) + 0.36;
            let at = Transform::from_xyz(s.at.x, y, s.at.y)
                .with_rotation(Quat::from_rotation_y(s.yaw + 0.3 * (i as f32 - 1.0)) * Quat::from_rotation_x(PI));
            commands.spawn((at, Visibility::default())).with_children(|c| {
                c.spawn((rt(hull.clone(), hulls[i % hulls.len()].clone(), Transform::IDENTITY), seen()));
                // Snow on the upturned keel: in the hull's frame, upside down.
                c.spawn((
                    rt(
                        cap.clone(),
                        snow.clone(),
                        Transform::from_xyz(0.0, 0.25, 0.0).with_rotation(Quat::from_rotation_x(PI)),
                    ),
                    seen(),
                ));
            });
        }
    } else {
        for b in &l.boats {
            let at = pose(&Mover::Boat(*b), 0.0, &Route::new(&l.path, false));
            let mut e = commands.spawn((Mover::Boat(*b), at, Visibility::default()));
            match b.kind {
                BoatKind::Rowing => {
                    let paint = hulls[b.look as usize % hulls.len()].clone();
                    e.with_children(|c| {
                        c.spawn((rt(hull.clone(), paint, Transform::IDENTITY), seen()));
                        c.spawn((rt(thwarts.clone(), wood.clone(), Transform::IDENTITY), seen()));
                    });
                }
                BoatKind::Pedal => {
                    let paint = pedals[b.look as usize % pedals.len()].clone();
                    e.with_children(|c| {
                        c.spawn((rt(floats.clone(), white.clone(), Transform::IDENTITY), seen()));
                        c.spawn((rt(body.clone(), paint, Transform::IDENTITY), seen()));
                    });
                }
            }
        }
    }

    // The fishing huts on the ice, one lit inside at dusk.
    if winter {
        let h = hut();
        let (walls, roof_m, window, trim) =
            (meshes.add(h.walls), meshes.add(h.roof), meshes.add(h.window), meshes.add(h.trim));
        let paints: Vec<_> = [[0.62, 0.10, 0.07], [0.10, 0.25, 0.55], [0.15, 0.40, 0.18], [0.85, 0.60, 0.10]]
            .into_iter()
            .map(|c| mat(materials, c, 0.85))
            .collect();
        let dark = mat(materials, [0.05, 0.04, 0.035], 0.6);
        let room = crate::festive::WINDOW_LIGHT.map(|c| c * crate::festive::WINDOW_GLOW);
        let lit = materials.add(StandardMaterial {
            base_color: Color::srgb(0.1, 0.08, 0.06),
            emissive: if festive { LinearRgba::rgb(room[0], room[1], room[2]) } else { LinearRgba::BLACK },
            ..default()
        });
        for (i, s) in l.huts.iter().enumerate() {
            let at = hut_transform(s);
            commands.spawn((at, Visibility::default())).with_children(|c| {
                c.spawn((rt(walls.clone(), paints[i % paints.len()].clone(), Transform::IDENTITY), seen()));
                c.spawn((rt(roof_m.clone(), snow.clone(), Transform::IDENTITY), seen()));
                c.spawn((rt(trim.clone(), dark.clone(), Transform::IDENTITY), seen()));
                let w = if i == 0 { lit.clone() } else { dark.clone() };
                c.spawn((rt(window.clone(), w, Transform::IDENTITY), seen(), NotShadowCaster));
            });
        }
    }

    // The people.
    let b = people::body();
    let fig = Figure {
        leg: meshes.add(b.leg),
        jacket: meshes.add(b.jacket),
        head: meshes.add(b.head),
        hat: meshes.add(b.hat),
    };
    let tops: &[[f32; 3]] = if winter {
        &[
            [0.80, 0.08, 0.06],
            [0.05, 0.25, 0.75],
            [0.95, 0.75, 0.05],
            [0.02, 0.55, 0.55],
            [0.10, 0.55, 0.15],
            [0.08, 0.08, 0.10],
        ]
    } else {
        &[[0.85, 0.85, 0.85], [0.15, 0.30, 0.60], [0.70, 0.20, 0.15], [0.85, 0.65, 0.20], [0.40, 0.60, 0.75]]
    };
    let wear = Wardrobe {
        tops: tops.iter().map(|c| mat(materials, *c, 0.7)).collect(),
        legs: [[0.04, 0.04, 0.05], [0.06, 0.08, 0.18], [0.25, 0.25, 0.27], [0.10, 0.35, 0.60], [0.60, 0.12, 0.10]]
            .iter()
            .map(|c| mat(materials, *c, 0.8))
            .collect(),
        skin: [[0.87, 0.68, 0.56], [0.76, 0.56, 0.42], [0.55, 0.38, 0.26], [0.35, 0.22, 0.15]]
            .iter()
            .map(|c| mat(materials, *c, 0.6))
            .collect(),
        hats: [[0.85, 0.05, 0.05], [0.92, 0.92, 0.92], [0.05, 0.10, 0.35], [0.95, 0.70, 0.05]]
            .iter()
            .map(|c| mat(materials, *c, 0.9))
            .collect(),
    };
    let path = Route::new(&l.path, false);
    let mut n = 0u32;
    let mut next = || {
        n += 1;
        n
    };
    for i in 0..STROLLERS {
        let m = Mover::Stroller { speed: 1.1 + 0.3 * rnd(i, 30), offset: rnd(i, 31) * 2.0 * path.length() };
        spawn_person(commands, &fig, &wear, next(), pose(&m, 0.0, &path), Posture::Walking(1.2), Some(m), winter);
    }
    if winter {
        for k in people::skaters(&l.rink, SKATERS, 3.6) {
            let m = Mover::Skater(l.rink, k);
            spawn_person(commands, &fig, &wear, next(), pose(&m, 0.0, &path), Posture::Skating, Some(m), winter);
        }
        // A fisher at each hole, looking down into it; one sits on a box beside it.
        for (k, (h, hut)) in l.holes.iter().zip(&l.huts).enumerate() {
            let side = ahead(hut.yaw).perp() * 0.6;
            let at = *h + side;
            let t = Transform::from_xyz(at.x, WATER_LEVEL + ICE, at.y).with_rotation(facing(-side));
            spawn_person(commands, &fig, &wear, next(), t, Posture::Standing, None, winter);
            if k % 2 == 1 {
                let other = *h - side * 1.4;
                let t =
                    Transform::from_xyz(other.x, WATER_LEVEL + ICE - HIP + 0.12, other.y).with_rotation(facing(side));
                spawn_person(commands, &fig, &wear, next(), t, Posture::Sitting, None, winter);
            }
        }
    } else {
        for (k, s) in l.sunbathers.iter().enumerate() {
            let posture = if k % 3 == 2 { Posture::Sitting } else { Posture::Lying };
            spawn_person(commands, &fig, &wear, next(), on_the_beach(s, posture), posture, None, winter);
        }
        for (k, at) in l.swimmers.iter().enumerate() {
            let m = Mover::Swimmer { at: *at, phase: k as f32 * 1.9 };
            spawn_person(commands, &fig, &wear, next(), pose(&m, 0.0, &path), Posture::Swimming, Some(m), winter);
        }
        // Someone sitting on the end of the first jetty.
        let j = l.jetties[0];
        let d = (j.to - j.from).normalize();
        let at = j.to - d * 4.0 + d.perp() * (JETTY_WIDTH / 2.0 - 0.3);
        let t = Transform::from_xyz(at.x, deck_height(j.from) - HIP + 0.12, at.y).with_rotation(facing(d.perp()));
        spawn_person(commands, &fig, &wear, next(), t, Posture::Sitting, None, winter);
    }
    // People on the terrace.
    let t = l.terrace;
    let ty = t.corners().iter().map(|c| ground_height(c.x, c.y)).fold(f32::MIN, f32::max) + TERRACE_UP;
    for k in 0..4 {
        let local = Vec2::new(-t.half.x + 1.0 + 3.1 * k as f32, if k % 2 == 0 { 1.6 } else { -1.6 });
        let at = t.to_world(local);
        let look = (t.centre - at).normalize_or(Vec2::X);
        let tr = Transform::from_xyz(at.x, ty, at.y).with_rotation(facing(look));
        spawn_person(commands, &fig, &wear, next(), tr, Posture::Standing, None, winter);
    }
    commands.insert_resource(ShorePath(path));
}

/// Where a fishing hut stands: on the ice, its door to its own +x.
pub fn hut_transform(s: &Spot) -> Transform {
    Transform::from_xyz(s.at.x, WATER_LEVEL + ICE, s.at.y).with_rotation(Quat::from_rotation_y(s.yaw))
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::mesh::VertexAttributeValues;
    use visualization_world::terrain::{is_water, lake_factor};

    fn points(m: &Mesh) -> Vec<Vec3> {
        match m.attribute(Mesh::ATTRIBUTE_POSITION) {
            Some(VertexAttributeValues::Float32x3(p)) => p.iter().map(|v| Vec3::from_array(*v)).collect(),
            _ => vec![],
        }
    }

    fn span(all: &[Vec3], f: fn(&Vec3) -> f32) -> (f32, f32) {
        (all.iter().map(f).fold(f32::MAX, f32::min), all.iter().map(f).fold(f32::MIN, f32::max))
    }

    fn l() -> &'static Lakeside {
        lakeside::lakeside().unwrap()
    }

    #[test]
    fn the_boats_float_at_the_water_line_and_stay_on_the_water() {
        let path = Route::new(&l().path, false);
        for b in &l().boats {
            for k in 0..200 {
                let t = k as f32 * 9.7;
                let at = pose(&Mover::Boat(*b), t, &path).translation;
                assert!((at.y - WATER_LEVEL).abs() <= BOB + 1e-4, "a boat {} m off the water", at.y - WATER_LEVEL);
                assert!(at.xz().distance(b.at) <= DRIFT + 0.01, "a boat drifted off");
                assert!(
                    is_water(at.x, at.z) && WATER_LEVEL - ground_height(at.x, at.z) > 0.3,
                    "a boat aground at {at}"
                );
                assert!(at.x < -150.0, "a boat on the approach at {at}");
            }
        }
    }

    #[test]
    fn a_rowing_boat_sits_in_the_water_and_is_the_size_of_one() {
        let (hull, _) = rowing_hull();
        let p = points(&hull);
        let (back, front) = span(&p, |v| v.x);
        let (l, r) = span(&p, |v| v.z);
        let (lo, hi) = span(&p, |v| v.y);
        assert!((3.6..4.4).contains(&(front - back)), "{} m long", front - back);
        assert!((1.2..1.6).contains(&(r - l)), "{} m across", r - l);
        assert!(lo < -0.1 && hi > 0.3, "its keel under the water and its gunwale above ({lo}, {hi})");
        let (floats, _) = pedal_boat();
        let (lo, hi) = span(&points(&floats), |v| v.y);
        assert!(lo < 0.0 && hi > 0.0, "a pedal boat's floats in the water");
    }

    #[test]
    fn the_huts_stand_on_the_ice_on_their_runners() {
        let h = hut();
        let (lo, _) = span(&points(&h.trim), |v| v.y);
        assert!(lo.abs() < 1e-4, "runners at {lo}");
        for s in &l().huts {
            let at = hut_transform(s).translation;
            assert!((at.y - WATER_LEVEL - ICE).abs() < 1e-4);
            assert!(lake_factor(at.x, at.z) < 0.9, "a hut by the shore at {at}");
        }
    }

    #[test]
    fn skaters_stay_on_the_lakes_rink() {
        let path = Route::new(&l().path, false);
        for k in people::skaters(&l().rink, SKATERS, 3.6) {
            for i in 0..100 {
                let at = pose(&Mover::Skater(l().rink, k), i as f32 * 1.3, &path).translation;
                assert!(l().rink.contains(at.xz(), -0.5), "a skater off the swept ice at {at}");
                assert!((at.y - WATER_LEVEL - ICE).abs() < 1e-4, "a skater not on the ice");
            }
        }
    }

    #[test]
    fn strollers_keep_to_the_path_and_swimmers_to_the_water() {
        let path = Route::new(&l().path, false);
        for i in 0..50 {
            let t = i as f32 * 11.0;
            let at = pose(&Mover::Stroller { speed: 1.2, offset: 5.0 }, t, &path).translation;
            let bridged = visualization_world::stream::deck(at.x, at.z, 0.0).is_some();
            assert!(bridged || !is_water(at.x, at.z), "a walker in the lake at {at}");
            assert!((at.y - walk_height(Vec2::new(at.x, at.z))).abs() < 1e-4);
            assert!(at.y >= ground_height(at.x, at.z) - 1e-4, "a walker under the ground at {at}");
            for (k, s) in l().swimmers.iter().enumerate() {
                let at = pose(&Mover::Swimmer { at: *s, phase: k as f32 }, t, &path).translation;
                assert!(is_water(at.x, at.z), "a swimmer ashore at {at}");
                // Only the head is out: the top of the head (1.75 m up) above the water, the chin under.
                assert!(at.y + 1.75 > WATER_LEVEL && at.y + 1.5 < WATER_LEVEL, "a swimmer at {}", at.y);
            }
        }
    }

    #[test]
    fn sunbathers_lie_on_the_beach() {
        for s in &l().sunbathers {
            let t = on_the_beach(s, Posture::Lying);
            let g = ground_height(s.at.x, s.at.y);
            assert!((t.translation.y - g - 0.2).abs() < 1e-4);
            // On their back: the body's up lies along the ground.
            assert!((t.rotation * Vec3::Y).y.abs() < 1e-3, "standing on the beach");
            assert!(!is_water(s.at.x, s.at.y));
        }
    }

    #[test]
    fn the_jetties_stand_over_the_water_on_posts_to_the_bed() {
        let p = parts(l(), false, None);
        let deck = p.deck.pos.clone();
        let timber = p.timber.pos.clone();
        for j in &l().jetties {
            let y = deck_height(j.from);
            assert!(y > WATER_LEVEL + 0.5, "a deck awash");
            let bed = ground_height(j.to.x, j.to.y);
            let near_end = |v: &&Vec3| v.xz().distance(j.to) < 2.0;
            assert!(deck.iter().filter(near_end).any(|v| (v.y - y).abs() < 1e-3), "no deck at the end");
            assert!(timber.iter().filter(near_end).any(|v| v.y < bed), "the posts stop short of the bed");
        }
        // Nothing of it on the runway's approach.
        for v in deck.iter().chain(&timber) {
            assert!(v.x < -150.0, "on the approach at {v}");
        }
    }

    #[test]
    fn winter_has_a_swept_rink_and_holes_on_the_ice_and_no_beach() {
        let p = parts(l(), true, None);
        assert!(p.sand.idx.is_empty() && p.canvas.idx.is_empty(), "a beach and parasols in winter");
        for g in [&p.swept, &p.holes] {
            assert!(!g.idx.is_empty());
            for v in &g.pos {
                assert!((v.y - WATER_LEVEL).abs() < 0.1, "on the ice at {v}");
            }
        }
        let summer = parts(l(), false, None);
        assert!(summer.swept.idx.is_empty() && !summer.sand.idx.is_empty());
    }

    #[test]
    fn the_terrace_is_strung_with_lights_at_dusk() {
        let mut bulbs = crate::festive::Bulbs::default();
        parts(l(), true, Some(&mut bulbs));
        assert!(bulbs.count() > 40, "{} bulbs", bulbs.count());
    }
}
