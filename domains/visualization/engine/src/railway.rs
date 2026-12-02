//! The railway (the world's `railway`): the track, the overhead wire, the level crossings, the
//! station, the tunnels' portals and the train. The world lays out the line and shapes the ground
//! to it; the girder bridge over the stream is drawn with the other bridges (`stream`).
//!
//! The track is ballast on the formation with sleepers and two rails. From any distance the
//! sleepers are a texture on the ballast; near the camera (and in summer) they are blocks. In
//! winter the line is ploughed: snow lies between the rails up to just under their heads, the
//! sleepers and the ballast are under it, and the plough's banks lie either side. Steel masts
//! every [`MAST_EVERY`] metres carry the contact wire and its catenary over the track.
//!
//! A short red train of three cars shuttles along the line: out of the west tunnel, stopping at
//! the station, into the east tunnel and back, a pure function of the time ([`train_at`]). The
//! level crossings' barriers come down as it nears them and their lights flash ([`closed`]).
//! It is only drawn: the drone flies through it.

use crate::mesh_util::{GeoBuilder, texture};
use crate::model::{rt, spawn_tiled};
use crate::terrain::{fbm, hash_pub, smoothstep};
use bevy::camera::visibility::VisibilityRange;
use bevy::light::NotShadowCaster;
use bevy::prelude::*;
use std::f32::consts::{PI, TAU};
use visualization_world::railway::{
    self as line, BALLAST_DEPTH, BALLAST_FOOT_HALF, BALLAST_TOP_HALF, GAUGE, LevelCrossing, PLATFORM_EDGE,
    PLATFORM_HEIGHT, PLATFORM_LENGTH, PLATFORM_WIDTH, PORTAL_LENGTH, RAIL_TOP, Railway, SHELTER_ALONG, SHELTER_SIZE,
    SLEEPER_DEPTH, TUNNEL_HEIGHT, TUNNEL_WIDTH,
};

/// The sleepers: one every this many metres, this long and wide (m).
pub const SLEEPER_EVERY: f32 = 0.65;
const SLEEPER_LENGTH: f32 = 1.8;
const SLEEPER_WIDTH: f32 = 0.24;
/// The ballast lies this high over the formation between the sleepers (m), a little under their
/// tops.
const BALLAST_TOP: f32 = BALLAST_DEPTH + SLEEPER_DEPTH - 0.06;
/// The sleepers' tops over the formation (m), and a rail's head: its width (m), and its middle
/// this far from the middle of the track.
const SLEEPER_TOP: f32 = BALLAST_DEPTH + SLEEPER_DEPTH;
const HEAD: f32 = 0.065;
pub const RAIL_AT: f32 = GAUGE / 2.0 + HEAD / 2.0;
/// The blocks of the sleepers are drawn this far from the eye (m), in pieces this long (m).
const SLEEPERS_SEEN_TO: f32 = 160.0;
const SLEEPER_PIECE: f32 = 60.0;
/// The track runs this far into each tunnel's mouth (m), where the dark closes over it.
pub const INTO_TUNNEL: f32 = 4.0;
/// The masts: one every this many metres, this far out from the middle of the track on the side
/// away from the platform (m), this tall over the rails (m).
pub const MAST_EVERY: f32 = 50.0;
pub const MAST_OUT: f32 = 3.1;
const MAST_HEIGHT: f32 = 7.6;
/// The contact wire hangs this high over the rails (m), zig-zagging this far either side of the
/// track's middle from mast to mast; the catenary wire this high, sagging this much mid-span.
pub const CONTACT: f32 = 5.3;
const STAGGER: f32 = 0.2;
const CATENARY: f32 = 6.6;
const SAG: f32 = 0.5;
/// How thick the wires are drawn (m): thicker than they are, so that they do not flicker away.
const WIRE: f32 = 0.025;
/// The plough's banks either side of the track in winter: from the ballast's foot, their crest
/// this far out and this high over the formation (m).
const BANK_CREST: f32 = 2.7;
const BANK_HIGH: f32 = 0.55;

/// The train: three cars this long over their ends (m), this far apart, this wide and high over
/// the rails (m), their bogies' middles this far apart (m).
pub const CARS: usize = 3;
pub const CAR_LENGTH: f32 = 17.0;
const CAR_GAP: f32 = 0.7;
pub const CAR_WIDTH: f32 = 2.65;
pub const CAR_HEIGHT: f32 = 3.75;
pub const BOGIES_APART: f32 = 12.0;
/// The floor over the rails (m).
const FLOOR: f32 = 1.0;
/// Its top speed (m/s), how hard it speeds up and slows down (m/s²), how long it stands at the
/// station (s), and how long it waits in each tunnel before coming back (s).
pub const TOP_SPEED: f32 = 16.0;
pub const ACCEL: f32 = 0.55;
pub const DWELL: f32 = 60.0;
pub const TURN_ROUND: f32 = 45.0;
/// It turns round this far into each tunnel (m).
const TURN_IN: f32 = 150.0;
/// Past this distance (m) the train is not drawn.
const TRAIN_SEEN_TO: f32 = 2500.0;

/// A level crossing's barriers start down this long before the train reaches it (s) and take this
/// long to come down or go up (s); the booms are this high over the road (m).
pub const WARNING: f32 = 25.0;
pub const LOWERING: f32 = 6.0;
const BOOM_HIGH: f32 = 1.0;

/// A frame on the ground: `o`, its own x along `x` (level), z along `z`, y up.
#[derive(Clone, Copy, Debug)]
struct Frame {
    o: Vec3,
    x: Vec3,
    z: Vec3,
}

impl Frame {
    /// At `along` the line and `across` it, `up` over the formation, its x along the line and z to
    /// its right (south, going east).
    fn on_line(r: &Railway, along: f32, across: f32, up: f32) -> Frame {
        let p = r.point(along, across);
        let d = r.dir(along);
        Frame {
            o: Vec3::new(p.x, r.level_at(along) + up, p.y),
            x: Vec3::new(d.x, 0.0, d.y),
            z: Vec3::new(-d.y, 0.0, d.x),
        }
    }

    fn at(&self, p: Vec3) -> Vec3 {
        self.o + self.x * p.x + Vec3::Y * p.y + self.z * p.z
    }

    fn dir(&self, d: Vec3) -> Vec3 {
        self.x * d.x + Vec3::Y * d.y + self.z * d.z
    }
}

/// A box in frame `f` from `lo` to `hi`, its texture laid in metres times `uv` on each face.
fn block(g: &mut GeoBuilder, f: &Frame, lo: Vec3, hi: Vec3, uv: f32) {
    let c = |i: usize| {
        Vec3::new(
            if i & 1 == 0 { lo.x } else { hi.x },
            if i & 2 == 0 { lo.y } else { hi.y },
            if i & 4 == 0 { lo.z } else { hi.z },
        )
    };
    hexa(g, f, std::array::from_fn(c), uv);
}

/// A six-sided solid from its corners (corner i has x from bit 0, y from bit 1, z from bit 2).
fn hexa(g: &mut GeoBuilder, f: &Frame, c: [Vec3; 8], uv: f32) {
    const FACES: [[usize; 4]; 6] = [[0, 4, 6, 2], [1, 3, 7, 5], [0, 1, 5, 4], [2, 6, 7, 3], [0, 2, 3, 1], [4, 5, 7, 6]];
    let centre = c.iter().copied().sum::<Vec3>() / 8.0;
    for face in FACES {
        let q = face.map(|i| c[i]);
        let mid = (q[0] + q[1] + q[2] + q[3]) / 4.0;
        let n = (mid - centre).abs();
        let proj = |p: Vec3| {
            if n.x >= n.y && n.x >= n.z {
                Vec2::new(p.z, -p.y)
            } else if n.y >= n.z {
                Vec2::new(p.x, p.z)
            } else {
                Vec2::new(p.x, -p.y)
            }
        };
        let ids = q.map(|p| g.vert(f.at(p), proj(p) * uv));
        g.quad(ids[0], ids[1], ids[2], ids[3], f.dir(mid - centre));
    }
}

/// A rod in frame `f` from `a` to `b`, `w` thick.
fn rod(g: &mut GeoBuilder, f: &Frame, a: Vec3, b: Vec3, w: f32) {
    let d = (b - a).normalize_or(Vec3::Y);
    let u = if d.cross(Vec3::Y).length() > 0.1 { d.cross(Vec3::Y) } else { d.cross(Vec3::X) }.normalize() * (w / 2.0);
    let v = u.cross(d).normalize() * (w / 2.0);
    let c = std::array::from_fn(|i| {
        let end = if i & 4 == 0 { a } else { b };
        end + if i & 1 == 0 { -u } else { u } + if i & 2 == 0 { -v } else { v }
    });
    hexa(g, f, c, 1.0);
}

// ---- the track ----

/// The line's points from just inside one tunnel's mouth to just inside the other's (along).
fn drawn(r: &Railway, every: f32) -> Vec<f32> {
    let (a, b) = (r.portals[0] - INTO_TUNNEL, r.portals[1] + INTO_TUNNEL);
    let n = ((b - a) / every).ceil() as usize;
    (0..=n).map(|k| a + (b - a) * k as f32 / n as f32).collect()
}

/// A strip along the line through the cross-section `section` (across, up over the formation,
/// and the texture's u), from `a` to `b` along it, its texture's v along it every `v_every` metres.
fn strip(g: &mut GeoBuilder, r: &Railway, a: f32, b: f32, section: &[(f32, f32, f32)], v_every: f32) {
    let steps: Vec<f32> = drawn(r, line::STEP).into_iter().filter(|u| (a..=b).contains(u)).collect();
    let mut last: Option<Vec<u32>> = None;
    for &u in &steps {
        let level = r.level_at(u);
        let row: Vec<u32> = section
            .iter()
            .map(|&(v, up, tu)| {
                let p = r.point(u, v);
                g.vert(Vec3::new(p.x, level + up, p.y), Vec2::new(tu, u / v_every))
            })
            .collect();
        if let Some(prev) = &last {
            for k in 0..row.len() - 1 {
                // Out of the section, which runs from left to right over its top.
                let outward = {
                    let (p, q) = (g.pos[row[k] as usize], g.pos[row[k + 1] as usize]);
                    let d = r.dir(u);
                    (q - p).cross(Vec3::new(d.x, 0.0, d.y))
                };
                g.quad(prev[k], prev[k + 1], row[k + 1], row[k], outward);
            }
        }
        last = Some(row);
    }
}

/// The ballast's cross-section in summer (across, up, texture u): its skirt under the formation
/// (to hide where the ground's mesh is coarse), its sides, and its top with the sleepers in it.
pub fn ballast_section() -> Vec<(f32, f32, f32)> {
    let u = |v: f32| (v + BALLAST_TOP_HALF) / (2.0 * BALLAST_TOP_HALF);
    let side = BALLAST_TOP_HALF - 0.2;
    vec![
        (-BALLAST_FOOT_HALF - 0.35, -0.5, 0.0),
        (-BALLAST_FOOT_HALF, 0.03, 0.02),
        (-BALLAST_TOP_HALF, BALLAST_DEPTH, 0.04),
        (-side, BALLAST_TOP, u(-side)),
        (side, BALLAST_TOP, u(side)),
        (BALLAST_TOP_HALF, BALLAST_DEPTH, 0.96),
        (BALLAST_FOOT_HALF, 0.03, 0.98),
        (BALLAST_FOOT_HALF + 0.35, -0.5, 1.0),
    ]
}

/// The snow over the track in winter (across, up, texture u): up to just under the rails' heads
/// between them, a little lower outside them, and down the ballast's sides.
pub fn snow_section() -> Vec<(f32, f32, f32)> {
    let between = RAIL_AT - HEAD / 2.0 - 0.01;
    let outside = RAIL_AT + HEAD / 2.0 + 0.01;
    vec![
        (-BALLAST_FOOT_HALF - 0.35, -0.5, 0.0),
        (-BALLAST_FOOT_HALF - 0.05, 0.06, 0.1),
        (-BALLAST_TOP_HALF - 0.05, BALLAST_DEPTH + 0.1, 0.2),
        (-outside, RAIL_TOP - 0.09, 0.3),
        (-between, RAIL_TOP - 0.035, 0.4),
        (between, RAIL_TOP - 0.035, 0.6),
        (outside, RAIL_TOP - 0.09, 0.7),
        (BALLAST_TOP_HALF + 0.05, BALLAST_DEPTH + 0.1, 0.8),
        (BALLAST_FOOT_HALF + 0.05, 0.06, 0.9),
        (BALLAST_FOOT_HALF + 0.35, -0.5, 1.0),
    ]
}

/// The ballast (or in winter, the snow on it) along the whole line.
pub fn ballast(r: &Railway, winter: bool) -> Mesh {
    let mut g = GeoBuilder::default();
    let (a, b) = (r.portals[0] - INTO_TUNNEL, r.portals[1] + INTO_TUNNEL);
    let section = if winter { snow_section() } else { ballast_section() };
    // Not under the roads at the level crossings, where the road is laid up to the rails' top.
    let mut cuts: Vec<f32> = r.at_ground.clone();
    cuts.sort_by(f32::total_cmp);
    let mut from = a;
    for c in cuts {
        strip(&mut g, r, from, c - UNDER_ROAD, &section, if winter { 4.0 } else { SLEEPER_EVERY });
        from = c + UNDER_ROAD;
    }
    strip(&mut g, r, from, b, &section, if winter { 4.0 } else { SLEEPER_EVERY });
    g.build()
}

/// The ballast stops this far either side of a level crossing's middle, under the road (m).
const UNDER_ROAD: f32 = 4.5;

/// The rails: their heads (polished) and their sides (rusty), the whole length of the line.
pub fn rails(r: &Railway) -> (Mesh, Mesh) {
    let (mut heads, mut sides) = (GeoBuilder::default(), GeoBuilder::default());
    let (a, b) = (r.portals[0] - INTO_TUNNEL, r.portals[1] + INTO_TUNNEL);
    for side in [-1.0f32, 1.0] {
        let c = side * RAIL_AT;
        let (l, rr) = (c - HEAD / 2.0, c + HEAD / 2.0);
        // At the level crossings the road comes up to the heads: they stand a hair over it.
        strip(&mut heads, r, a, b, &[(l, RAIL_TOP + 0.004, 0.0), (rr, RAIL_TOP + 0.004, 1.0)], 1.0);
        strip(&mut sides, r, a, b, &[(l, SLEEPER_TOP, 0.0), (l, RAIL_TOP, 0.5)], 1.0);
        strip(&mut sides, r, a, b, &[(rr, RAIL_TOP, 0.5), (rr, SLEEPER_TOP, 1.0)], 1.0);
    }
    (heads.build(), sides.build())
}

/// The sleepers as blocks, in pieces of about `SLEEPER_PIECE` metres (each piece's middle, and
/// its vertices about it): the tops and sides of each over the ballast. None under a level
/// crossing's road.
pub fn sleeper_pieces(r: &Railway) -> Vec<(Vec3, Mesh)> {
    let (a, b) = (r.portals[0] - INTO_TUNNEL, r.portals[1] + INTO_TUNNEL);
    let mut out = vec![];
    let mut start = a;
    while start < b {
        let end = (start + SLEEPER_PIECE).min(b);
        let mid = r.point((start + end) / 2.0, 0.0);
        let origin = Vec3::new(mid.x, r.level_at((start + end) / 2.0), mid.y);
        let mut g = GeoBuilder::default();
        let mut u = (start / SLEEPER_EVERY).ceil() * SLEEPER_EVERY;
        while u < end {
            if r.hump(u, 0.0) == 0.0 {
                let mut f = Frame::on_line(r, u, 0.0, 0.0);
                f.o -= origin;
                let (hl, hw) = (SLEEPER_LENGTH / 2.0, SLEEPER_WIDTH / 2.0);
                block(&mut g, &f, Vec3::new(-hw, BALLAST_TOP - 0.03, -hl), Vec3::new(hw, SLEEPER_TOP, hl), 1.0);
            }
            u += SLEEPER_EVERY;
        }
        if !g.idx.is_empty() {
            out.push((origin, g.build()));
        }
        start = end;
    }
    out
}

/// The plough's banks either side of the track in winter: low ridges of thrown snow, broken where
/// the roads cross, on the bridge and along the platform.
pub fn banks(r: &Railway) -> Mesh {
    let mut g = GeoBuilder::default();
    let (a, b) = (r.portals[0] + 15.0, r.portals[1] - 15.0);
    let clear = |u: f32, side: f32| {
        let road = r.hump(u, 0.0) > 0.0 || r.at_ground.iter().any(|&c| (c - u).abs() < 9.0);
        let bridge = (u - r.bridge.along).abs() < r.bridge.span / 2.0 + 2.0;
        let platform = side * r.station.side > 0.0 && (u - r.station.along).abs() < PLATFORM_LENGTH / 2.0 + 3.0;
        !(road || bridge || platform)
    };
    for side in [-1.0f32, 1.0] {
        let mut run: Vec<f32> = vec![];
        let mut u = a;
        while u <= b {
            if clear(u, side) {
                run.push(u);
            } else if !run.is_empty() {
                bank_run(&mut g, r, &run, side);
                run.clear();
            }
            u += 3.0;
        }
        if !run.is_empty() {
            bank_run(&mut g, r, &run, side);
        }
    }
    g.build()
}

fn bank_run(g: &mut GeoBuilder, r: &Railway, along: &[f32], side: f32) {
    if along.len() < 3 {
        return;
    }
    let n = along.len();
    let mut last: Option<[u32; 4]> = None;
    for (k, &u) in along.iter().enumerate() {
        // Tapered at the ends of a run, and lumpy along it.
        let taper = smoothstep(0.0, 4.0, k as f32).min(smoothstep(0.0, 4.0, (n - 1 - k) as f32));
        let high = BANK_HIGH * taper * (0.75 + 0.5 * fbm(u / 9.0, side * 3.0, 2));
        let level = r.level_at(u);
        let at = |v: f32, up: f32| {
            let p = r.point(u, side * v);
            Vec3::new(p.x, level + up, p.y)
        };
        let row = [
            g.vert(at(BALLAST_FOOT_HALF + 0.1, -0.1), Vec2::new(0.0, u / 4.0)),
            g.vert(at(BANK_CREST - 0.3, high), Vec2::new(0.3, u / 4.0)),
            g.vert(at(BANK_CREST + 0.4, high * 0.85), Vec2::new(0.6, u / 4.0)),
            g.vert(at(BANK_CREST + 1.6, -0.2), Vec2::new(1.0, u / 4.0)),
        ];
        if let Some(prev) = last {
            for j in 0..3 {
                g.quad(prev[j], prev[j + 1], row[j + 1], row[j], Vec3::Y);
            }
        }
        last = Some(row);
    }
}

/// The ballast's texture, one sleeper's spacing along the track (v) and the ballast's top across
/// it (u): grey stones, dark timber sleepers across the middle, rust between the rails.
fn ballast_texture(u: f32, v: f32) -> [f32; 3] {
    let across = (u - 0.5) * 2.0 * BALLAST_TOP_HALF;
    let along = v * SLEEPER_EVERY;
    // Stones: a cell noise of pebbles a few centimetres across, each a little lighter or darker.
    let (cx, cy) = ((across / 0.035).floor() as i32, (along / 0.035).floor() as i32);
    let stone = 0.75 + 0.5 * hash_pub(cx * 7 + 3, cy * 13 - 5);
    let shade = 0.9 + 0.2 * fbm(across * 3.0, along * 3.0 + 7.0, 2);
    let k = stone * shade;
    let mut c = [0.20 * k, 0.19 * k, 0.17 * k];
    // Rust and oil between and beside the rails.
    let rusty = 1.0 - smoothstep(0.35, 0.75, across.abs());
    c = [c[0] * (1.0 - 0.25 * rusty) + 0.03 * rusty, c[1] * (1.0 - 0.35 * rusty), c[2] * (1.0 - 0.45 * rusty)];
    // The sleeper: creosoted timber, its ends a little weathered.
    let in_sleeper = (along - SLEEPER_EVERY / 2.0).abs() < SLEEPER_WIDTH / 2.0 && across.abs() < SLEEPER_LENGTH / 2.0;
    if in_sleeper {
        let grain = 0.85 + 0.3 * fbm(across * 8.0, along * 40.0, 2);
        c = [0.075 * grain, 0.055 * grain, 0.04 * grain];
    }
    c
}

/// The snow on the track in winter, across it (u) and along it (v, every 4 m): packed and greyed
/// by the trains between and beside the rails (brake dust, the plough's grit), cleaner on the
/// ballast's shoulders.
fn track_snow(u: f32, v: f32) -> [f32; 3] {
    let k = 0.93 + 0.1 * fbm(u * 6.0, v * 6.0, 2);
    let worn = 1.0 - smoothstep(0.12, 0.3, (u - 0.5).abs());
    let streak = 0.9 + 0.2 * fbm(u * 40.0, v * 2.0, 2);
    let clean = [0.80 * k, 0.82 * k, 0.87 * k];
    let dirty = [0.50 * k * streak, 0.48 * k * streak, 0.47 * k * streak];
    std::array::from_fn(|i| clean[i] + (dirty[i] - clean[i]) * worn)
}

// ---- the overhead wire ----

/// Where the masts stand, along the line: about every `MAST_EVERY` metres, closer on curves, not
/// on the bridge or a road, and one just outside each tunnel's mouth.
pub fn masts(r: &Railway) -> Vec<f32> {
    let (a, b) = (r.portals[0] + 6.0, r.portals[1] - 6.0);
    let n = ((b - a) / MAST_EVERY).ceil() as usize;
    let mut out: Vec<f32> = (0..=n).map(|k| a + (b - a) * k as f32 / n as f32).collect();
    for u in out.iter_mut() {
        // Off the bridge and the roads.
        let b = r.bridge;
        if (*u - b.along).abs() < b.span / 2.0 + 2.0 {
            *u = b.along + (b.span / 2.0 + 2.0) * (*u - b.along).signum();
        }
        for &c in &r.at_ground {
            if (*u - c).abs() < 10.0 {
                *u = c + 10.0 * if *u >= c { 1.0 } else { -1.0 };
            }
        }
    }
    out
}

/// Which side of the track the masts stand on: away from the platform.
pub fn mast_side(r: &Railway) -> f32 {
    -r.station.side
}

/// The masts and their arms (steel), and the wires (bronze): the contact wire zig-zagging from
/// mast to mast, the catenary over it sagging between them, and droppers between the two.
pub fn overhead(r: &Railway) -> (Mesh, Mesh) {
    let (mut steel, mut wire) = (GeoBuilder::default(), GeoBuilder::default());
    let side = mast_side(r);
    let at = masts(r);
    let contact = |k: usize| {
        let u = at[k];
        let stagger = if k.is_multiple_of(2) { STAGGER } else { -STAGGER };
        let p = r.point(u, stagger);
        Vec3::new(p.x, r.rail_top(u) + CONTACT, p.y)
    };
    let carrier = |k: usize| {
        let u = at[k];
        let p = r.point(u, 0.0);
        Vec3::new(p.x, r.rail_top(u) + CATENARY, p.y)
    };
    let world = Frame { o: Vec3::ZERO, x: Vec3::X, z: Vec3::Z };
    for (k, &u) in at.iter().enumerate() {
        let f = Frame::on_line(r, u, side * MAST_OUT, RAIL_TOP);
        let top = MAST_HEIGHT;
        // A steel H-beam on a concrete foot.
        block(&mut steel, &f, Vec3::new(-0.12, -RAIL_TOP - 0.2, -0.12), Vec3::new(0.12, top, 0.12), 1.0);
        block(&mut steel, &f, Vec3::new(-0.3, -RAIL_TOP - 0.3, -0.3), Vec3::new(0.3, -RAIL_TOP + 0.25, 0.3), 1.0);
        // The arm out over the track and its stay, holding the catenary and the contact wire's
        // registration arm.
        let over = Vec3::new(0.0, 0.0, -side * MAST_OUT);
        let (c, h) = (carrier(k), contact(k));
        let local = |p: Vec3| {
            let d = p - f.o;
            Vec3::new(d.dot(f.x), d.y, d.dot(f.z))
        };
        let (c, h) = (local(c), local(h));
        rod(
            &mut steel,
            &f,
            Vec3::new(0.0, CATENARY + 0.25, 0.0),
            Vec3::new(over.x, CATENARY + 0.25, over.z - side * 0.6),
            0.07,
        );
        rod(&mut steel, &f, Vec3::new(0.0, CONTACT + 0.4, 0.0), Vec3::new(c.x, c.y, c.z), 0.06);
        rod(&mut steel, &f, Vec3::new(0.0, CONTACT + 0.2, 0.0), Vec3::new(h.x, CONTACT + 0.2, h.z), 0.05);
        rod(&mut steel, &f, Vec3::new(h.x, CONTACT + 0.2, h.z), h, 0.03);
        if k + 1 < at.len() {
            // Pulled taut from mast to mast, each wire at its height over the rails along the span
            // (the masts' fittings set it there, over the line's rises and falls).
            let span = at[k + 1] - at[k];
            let n = (span / 8.0).ceil() as usize;
            let s0 = if k.is_multiple_of(2) { STAGGER } else { -STAGGER };
            let point = |t: f32, up: f32, across: f32| {
                let u = at[k] + span * t;
                let p = r.point(u, across);
                Vec3::new(p.x, r.rail_top(u) + up, p.y)
            };
            let (mut pc, mut ph) = (carrier(k), contact(k));
            for j in 1..=n {
                let t = j as f32 / n as f32;
                let q = point(t, CATENARY - SAG * 4.0 * t * (1.0 - t), 0.0);
                let h = point(t, CONTACT, s0 * (1.0 - 2.0 * t));
                rod(&mut wire, &world, pc, q, WIRE);
                rod(&mut wire, &world, ph, h, WIRE);
                if j < n {
                    rod(&mut wire, &world, q, h, WIRE * 0.6);
                }
                (pc, ph) = (q, h);
            }
        }
    }
    // Into the tunnels: the wires run on to the portals' faces.
    for (k, &p) in r.portals.iter().enumerate() {
        let end = if k == 0 { 0 } else { at.len() - 1 };
        let q = r.point(p, 0.0);
        let face = Vec3::new(q.x, r.rail_top(p) + CONTACT, q.y);
        rod(&mut wire, &world, contact(end), face, WIRE);
        let face = Vec3::new(q.x, r.rail_top(p) + CATENARY - 0.6, q.y);
        rod(&mut wire, &world, carrier(end), face, WIRE);
    }
    (steel.build(), wire.build())
}

// ---- the level crossings ----

/// The level crossings' parts (in the world's frame): the panels between and beside the rails
/// where the road crosses, the posts and the cross signs.
pub struct CrossingParts {
    pub panels: GeoBuilder,
    pub posts: GeoBuilder,
    /// The cross signs: the red-and-white boards.
    pub crosses: GeoBuilder,
}

/// A barrier's pivot, which way its boom points when down (unit, level) and how long it is.
#[derive(Clone, Copy, Debug)]
pub struct Barrier {
    pub pivot: Vec3,
    pub across: Vec2,
    pub length: f32,
    /// Its crossing's index.
    pub crossing: usize,
}

/// How far either side of the line's middle a crossing's barriers stand, measured across the
/// line (m): between them is where the road must be clear when the train comes.
pub const BARRIER_OUT: f32 = BALLAST_FOOT_HALF + 2.2;

/// Where a crossing's barriers stand: one on each side of the line, on the right of the road as
/// one comes to it, its boom across the whole road.
pub fn barriers(r: &Railway, c: &LevelCrossing, index: usize) -> [Barrier; 2] {
    let d = r.dir(c.along);
    let sin = c.road.perp_dot(d).abs().max(0.3);
    let back = BARRIER_OUT / sin;
    [1.0f32, -1.0].map(|k| {
        // Coming from the `k` side of the line, toward it.
        let coming = -c.road * k;
        let stop = c.at + c.road * k * back;
        let right = coming.perp();
        let foot = stop + right * (c.width / 2.0 + 0.7);
        let h = crate::terrain::ground_height(foot.x, foot.y);
        Barrier {
            pivot: Vec3::new(foot.x, h + BOOM_HIGH, foot.y),
            across: -right,
            length: c.width + 0.6,
            crossing: index,
        }
    })
}

/// The panels, posts and cross signs of every crossing.
pub fn crossing_parts(r: &Railway, crossings: &[LevelCrossing]) -> CrossingParts {
    let mut p =
        CrossingParts { panels: GeoBuilder::default(), posts: GeoBuilder::default(), crosses: GeoBuilder::default() };
    for (i, c) in crossings.iter().enumerate() {
        let d = r.dir(c.along);
        let sin = c.road.perp_dot(d).abs().max(0.3);
        let half = c.width / 2.0 / sin + 0.5;
        // The panels: between the rails, and beside them out to the road's edge of the hump.
        for (v0, v1) in [(-RAIL_AT + HEAD, RAIL_AT - HEAD), (-1.6, -RAIL_AT - HEAD), (RAIL_AT + HEAD, 1.6)] {
            let f = Frame::on_line(r, c.along, 0.0, RAIL_TOP);
            block(&mut p.panels, &f, Vec3::new(-half, -0.08, v0), Vec3::new(half, 0.003, v1), 0.5);
        }
        for b in barriers(r, c, i) {
            let foot = b.pivot - Vec3::Y * BOOM_HIGH;
            let f = Frame {
                o: foot,
                x: Vec3::new(b.across.x, 0.0, b.across.y),
                z: Vec3::new(-b.across.y, 0.0, b.across.x),
            };
            // The barrier's housing, and behind it toward the road's edge the cross sign's post.
            block(&mut p.posts, &f, Vec3::new(-0.25, 0.0, -0.2), Vec3::new(0.15, BOOM_HIGH + 0.15, 0.2), 1.0);
            let post = Vec3::new(-0.45, 0.0, 0.0);
            block(&mut p.posts, &f, post - Vec3::new(0.05, 0.0, 0.05), post + Vec3::new(0.05, 2.75, 0.05), 1.0);
            // The lights' black board under the cross, facing the road coming to it (-z here).
            block(&mut p.posts, &f, post + Vec3::new(-0.32, 1.75, -0.09), post + Vec3::new(0.32, 2.05, -0.05), 1.0);
            // The St Andrew's cross: two boards crossed, facing the same way.
            let facing = Frame { o: f.at(post + Vec3::new(0.0, 2.45, -0.1)), x: f.x, z: -f.z };
            for turn in [PI / 4.0, -PI / 4.0] {
                let (s, co) = turn.sin_cos();
                let (a, bb) = (Vec3::new(co, s, 0.0) * 0.6, Vec3::new(-co, -s, 0.0) * 0.6);
                let n = Vec3::new(-s, co, 0.0) * 0.1;
                let c8 = std::array::from_fn(|k| {
                    let end = if k & 1 == 0 { a } else { bb };
                    end + if k & 2 == 0 { -n } else { n } + Vec3::Z * if k & 4 == 0 { -0.015 } else { 0.015 }
                });
                hexa(&mut p.crosses, &facing, c8, 1.0 / 1.2);
            }
        }
    }
    p
}

/// The cross signs' boards: white with a red border, along the board's length (u in 0..1).
fn cross_board(u: f32, v: f32) -> [f32; 3] {
    let edge = (u.fract() - 0.5).abs().max((v.fract() - 0.5).abs() * 0.4);
    if edge > 0.36 { [0.55, 0.02, 0.02] } else { [0.85, 0.85, 0.83] }
}

/// A barrier's boom: red and white stripes along it.
fn boom_stripes(u: f32, _v: f32) -> [f32; 3] {
    if (u * 8.0).floor() as i32 % 2 == 0 { [0.6, 0.02, 0.02] } else { [0.85, 0.85, 0.82] }
}

// ---- the train ----

/// Where the train is: the middle of the train along the line (m), which way it faces (+1 east,
/// -1 west), and how fast it goes (m/s).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Train {
    pub along: f32,
    pub facing: f32,
    pub speed: f32,
}

/// How far along a run of `d` metres the train is `t` seconds after starting it (m), its speed
/// then, and how long the run takes (s): speeding up to its top speed, running at it, and slowing
/// to a stop.
fn run(d: f32, t: f32) -> (f32, f32, f32) {
    let ramp = TOP_SPEED * TOP_SPEED / (2.0 * ACCEL);
    let (top, ta) =
        if d >= 2.0 * ramp { (TOP_SPEED, TOP_SPEED / ACCEL) } else { ((ACCEL * d).sqrt(), (d / ACCEL).sqrt()) };
    let da = 0.5 * ACCEL * ta * ta;
    let total = 2.0 * ta + (d - 2.0 * da) / top;
    let t = t.clamp(0.0, total);
    if t < ta {
        (0.5 * ACCEL * t * t, ACCEL * t, total)
    } else if t < total - ta {
        (da + top * (t - ta), top, total)
    } else {
        let left = total - t;
        (d - 0.5 * ACCEL * left * left, ACCEL * left, total)
    }
}

/// Where the train is `t` seconds after the start: it starts standing at the station facing
/// east, runs into the east tunnel, waits, comes back to the station, stands, runs into the west
/// tunnel, waits and comes back, round and round.
pub fn train_at(r: &Railway, t: f32) -> Train {
    let s = r.station.along;
    let (w, e) = (r.portals[0] - TURN_IN, r.portals[1] + TURN_IN);
    let (east, west) = (e - s, s - w);
    let (_, _, te) = run(east, 0.0);
    let (_, _, tw) = run(west, 0.0);
    let legs = [DWELL, te, TURN_ROUND, te, DWELL, tw, TURN_ROUND, tw];
    let cycle: f32 = legs.iter().sum();
    let mut u = t.rem_euclid(cycle);
    for (k, &len) in legs.iter().enumerate() {
        if u < len || k == legs.len() - 1 {
            return match k {
                0 => Train { along: s, facing: 1.0, speed: 0.0 },
                1 => {
                    let (x, v, _) = run(east, u);
                    Train { along: s + x, facing: 1.0, speed: v }
                }
                2 => Train { along: e, facing: -1.0, speed: 0.0 },
                3 => {
                    let (x, v, _) = run(east, u);
                    Train { along: e - x, facing: -1.0, speed: v }
                }
                4 => Train { along: s, facing: -1.0, speed: 0.0 },
                5 => {
                    let (x, v, _) = run(west, u);
                    Train { along: s - x, facing: -1.0, speed: v }
                }
                6 => Train { along: w, facing: 1.0, speed: 0.0 },
                _ => {
                    let (x, v, _) = run(west, u);
                    Train { along: w + x, facing: 1.0, speed: v }
                }
            };
        }
        u -= len;
    }
    unreachable!()
}

/// Car `k`'s middle along the line (m), the train's middle at `along`: the cars in a row along it.
pub fn car_along(along: f32, k: usize) -> f32 {
    along + (k as f32 - (CARS - 1) as f32 / 2.0) * (CAR_LENGTH + CAR_GAP)
}

/// Where a car stands with its middle `along` the line: on its two bogies on the rails, its own
/// +x along the line (east), y up from the rails' top.
pub fn car_pose(r: &Railway, along: f32) -> Transform {
    let (a, b) = (along - BOGIES_APART / 2.0, along + BOGIES_APART / 2.0);
    let (pa, pb) = (r.at(a), r.at(b));
    let (ha, hb) = (r.rail_top(a), r.rail_top(b));
    let mid = (pa + pb) / 2.0;
    let d = Vec3::new(pb.x - pa.x, hb - ha, pb.y - pa.y).normalize();
    let flat = Vec2::new(d.x, d.z).normalize_or(Vec2::X);
    let yaw = Quat::from_rotation_y((-flat.y).atan2(flat.x));
    let pitch = Quat::from_rotation_z(d.y.asin());
    Transform::from_xyz(mid.x, (ha + hb) / 2.0, mid.y).with_rotation(yaw * pitch)
}

/// Whether a crossing at `along` is closed at time `t`: the train is on it, or will be within
/// `WARNING` seconds.
pub fn closed(r: &Railway, along: f32, t: f32) -> bool {
    let reach = (CARS as f32 * (CAR_LENGTH + CAR_GAP)) / 2.0 + 6.0;
    (0..=(WARNING as i32)).any(|k| (train_at(r, t + k as f32).along - along).abs() < reach)
}

/// How long ahead (s) a road vehicle looks at a level crossing: it does not go over the line if
/// the lights will start flashing within this long, time enough to be across before the booms
/// come down.
pub const CLEAR_CROSSING: f32 = 5.0;

/// Whether the road over the crossing at `along` is shut at time `t` to a vehicle that would take
/// `ahead` seconds to get across: the lights are flashing or will be by then, or the booms are not
/// yet all the way up. The booms ([`boom_down`]) and the traffic (`traffic`) both go by it.
pub fn road_shut(r: &Railway, along: f32, t: f32, ahead: f32) -> bool {
    closed(r, along, t + ahead) || boom_down(r, along, t) > 0.0
}

/// How far a crossing's booms are down at time `t`, 0 (up) to 1 (down): they come down and go up
/// over `LOWERING` seconds.
pub fn boom_down(r: &Railway, along: f32, t: f32) -> f32 {
    let n = 12;
    let down = (0..n).filter(|&k| closed(r, along, t - LOWERING * k as f32 / n as f32)).count();
    down as f32 / n as f32
}

/// The train's body (in a car's frame: x along, y up from the rails' top, z across), with a cab
/// at its +x end if `cab`: the red sides and roof, and the dark glass of the windows.
pub fn car_body(cab: bool) -> (Mesh, Mesh, Mesh) {
    let (mut paint, mut glass, mut under) = (GeoBuilder::default(), GeoBuilder::default(), GeoBuilder::default());
    let half = CAR_LENGTH / 2.0;
    let w = CAR_WIDTH / 2.0;
    // The body's section (across, up), from the bottom of one side over the roof to the other.
    let section: Vec<(f32, f32)> = vec![
        (-w + 0.05, FLOOR - 0.35),
        (-w, FLOOR + 0.1),
        (-w, FLOOR + 1.9),
        (-w + 0.1, CAR_HEIGHT - 0.35),
        (-w + 0.45, CAR_HEIGHT - 0.08),
        (-0.4, CAR_HEIGHT),
        (0.4, CAR_HEIGHT),
        (w - 0.45, CAR_HEIGHT - 0.08),
        (w - 0.1, CAR_HEIGHT - 0.35),
        (w, FLOOR + 1.9),
        (w, FLOOR + 0.1),
        (w - 0.05, FLOOR - 0.35),
    ];
    // The stations along it: (x, width scale, top over the rails), the cab's nose narrowing and
    // its windscreen raked back.
    let mut stations = vec![(-half, 1.0, 1.0)];
    if cab {
        stations.extend([
            (half - 1.8, 1.0, 1.0),
            (half - 0.7, 0.97, 0.96),
            (half - 0.15, 0.9, 0.84),
            (half, 0.86, 0.8),
        ]);
    } else {
        stations.push((half, 1.0, 1.0));
    }
    let mut rows: Vec<Vec<u32>> = vec![];
    for &(x, ws, hs) in &stations {
        rows.push(
            section
                .iter()
                .map(|&(z, y)| {
                    let y = FLOOR - 0.35 + (y - FLOOR + 0.35) * if y > FLOOR + 1.0 { hs } else { 1.0 };
                    paint.vert(Vec3::new(x, y, z * ws), Vec2::new(x / 4.0, y / 4.0))
                })
                .collect(),
        );
    }
    for k in 0..rows.len() - 1 {
        for j in 0..section.len() - 1 {
            let (a, b) = (rows[k][j], rows[k][j + 1]);
            let (c, d) = (rows[k + 1][j + 1], rows[k + 1][j]);
            let mid = (paint.pos[a as usize] + paint.pos[c as usize]) / 2.0;
            paint.quad(a, b, c, d, mid - Vec3::new(mid.x, FLOOR + 1.4, 0.0));
        }
    }
    // The ends: capped.
    for (k, out) in [(0, -1.0f32), (rows.len() - 1, 1.0)] {
        let ring = &rows[k];
        let centre = paint.pos[ring[0] as usize].lerp(paint.pos[ring[ring.len() - 1] as usize], 0.5) + Vec3::Y * 1.6;
        let c = paint.vert(centre, Vec2::ZERO);
        for j in 0..ring.len() - 1 {
            paint.tri(c, ring[j], ring[j + 1], Vec3::X * out);
        }
        paint.tri(c, ring[ring.len() - 1], ring[0], Vec3::X * out);
    }
    // The windows: a band along each side, broken by the doors, and the cab's windscreen.
    let end = if cab { half - 2.2 } else { half - 0.6 };
    let doors = [-half + 2.2, half - 3.2];
    for side in [-1.0f32, 1.0] {
        let z = side * (w + 0.012);
        let mut x0 = -half + 0.6;
        let mut cut: Vec<(f32, f32)> = vec![];
        for &d in &doors {
            cut.push((x0, d - 0.7));
            x0 = d + 0.7;
        }
        cut.push((x0, end));
        // Each run of the band in windows a pace wide, with the body's pillars between them.
        let panes: Vec<(f32, f32)> = cut
            .into_iter()
            .filter(|(a, b)| b - a >= 0.5)
            .flat_map(|(a, b)| {
                let n = ((b - a) / 1.5).round().max(1.0) as usize;
                let w = (b - a) / n as f32;
                (0..n).map(move |k| (a + w * k as f32 + 0.1, a + w * (k + 1) as f32 - 0.1))
            })
            .collect();
        for (n, (a, b)) in panes.into_iter().enumerate() {
            // Seats and passengers, some kind of each by turns.
            let uv = pane_uv((n * 3 + if side > 0.0 { 1 } else { 0 } + (n * n) % 5) % (PANE_KINDS - 1));
            let q = [
                glass.vert(Vec3::new(a, FLOOR + 0.85, z), uv[0]),
                glass.vert(Vec3::new(b, FLOOR + 0.85, z), uv[1]),
                glass.vert(Vec3::new(b, FLOOR + 1.85, z), uv[2]),
                glass.vert(Vec3::new(a, FLOOR + 1.85, z), uv[3]),
            ];
            glass.quad(q[0], q[1], q[2], q[3], Vec3::Z * side);
        }
        // The doors: glass panes in them.
        let uv = pane_uv(PANE_KINDS - 1);
        for &d in &doors {
            let q = [
                glass.vert(Vec3::new(d - 0.55, FLOOR + 0.3, z), uv[0]),
                glass.vert(Vec3::new(d + 0.55, FLOOR + 0.3, z), uv[1]),
                glass.vert(Vec3::new(d + 0.55, FLOOR + 1.9, z), uv[2]),
                glass.vert(Vec3::new(d - 0.55, FLOOR + 1.9, z), uv[3]),
            ];
            glass.quad(q[0], q[1], q[2], q[3], Vec3::Z * side);
        }
    }
    if cab {
        // The windscreen across the cab's front, under the top lamp.
        let x = half + 0.012;
        let (y0, y1, z) = (FLOOR + 0.95, 2.85, w * 0.8);
        let uv = pane_uv(PANE_KINDS - 1);
        let q = [
            glass.vert(Vec3::new(x, y0, -z), uv[0]),
            glass.vert(Vec3::new(x, y0, z), uv[1]),
            glass.vert(Vec3::new(x, y1, z), uv[2]),
            glass.vert(Vec3::new(x, y1, -z), uv[3]),
        ];
        glass.quad(q[0], q[1], q[2], q[3], Vec3::X);
    }
    // Under the floor: the frame, the bogies and their wheels, and the couplings.
    let f = Frame { o: Vec3::ZERO, x: Vec3::X, z: Vec3::Z };
    block(&mut under, &f, Vec3::new(-half + 1.0, 0.55, -w + 0.25), Vec3::new(half - 1.0, FLOOR - 0.3, w - 0.25), 1.0);
    for b in [-BOGIES_APART / 2.0, BOGIES_APART / 2.0] {
        block(&mut under, &f, Vec3::new(b - 1.3, 0.25, -0.75), Vec3::new(b + 1.3, 0.7, 0.75), 1.0);
        for x in [b - 0.9, b + 0.9] {
            for z in [-RAIL_AT, RAIL_AT] {
                // A wheel: an octagon on its axle.
                let c = Vec3::new(x, 0.35, z);
                let n = 8;
                let ring: Vec<u32> = (0..n)
                    .flat_map(|j| {
                        let a = TAU * j as f32 / n as f32;
                        let p = c + Vec3::new(a.cos() * 0.35, a.sin() * 0.35, 0.0);
                        [under.vert(p - Vec3::Z * 0.06, Vec2::ZERO), under.vert(p + Vec3::Z * 0.06, Vec2::ZERO)]
                    })
                    .collect();
                for j in 0..n {
                    let k = (j + 1) % n;
                    let mid = (under.pos[ring[2 * j] as usize] + under.pos[ring[2 * k] as usize]) / 2.0;
                    under.quad(ring[2 * j], ring[2 * k], ring[2 * k + 1], ring[2 * j + 1], mid - c);
                }
                for (face, s) in [(0usize, -1.0f32), (1, 1.0)] {
                    let mid = under.vert(c + Vec3::Z * 0.06 * s, Vec2::ZERO);
                    for j in 0..n {
                        under.tri(mid, ring[2 * j + face], ring[2 * ((j + 1) % n) + face], Vec3::Z * s);
                    }
                }
            }
        }
    }
    for end in [-1.0f32, 1.0] {
        block(&mut under, &f, Vec3::new(end * half - 0.15, 0.75, -0.15), Vec3::new(end * (half + 0.3), 1.0, 0.15), 1.0);
    }
    (paint.build(), glass.build(), under.build())
}

/// How many kinds of pane the carriage's window texture has side by side: seats with and without
/// passengers, and (the last) a door's or the cab's.
pub const PANE_KINDS: usize = 5;

/// A window of kind `kind` at `x` across it and `y` up it (0 to 1): its colour (linear) and how
/// brightly the carriage's lights show through it (0 to 1). A dark rubber-and-aluminium frame
/// round the pane; inside, the light strip along the ceiling, the walls lit less toward the floor,
/// two blue seat backs in the lower part, and in kinds 1 and 2 passengers' heads and shoulders
/// over them, in silhouette. The last kind (a door's or the cab's) has no seats.
pub fn window_inside(x: f32, y: f32, kind: usize) -> ([f32; 3], f32) {
    if !(0.06..0.94).contains(&x) || !(0.07..0.93).contains(&y) {
        return ([0.035, 0.037, 0.04], 0.0);
    }
    let seats = kind + 1 < PANE_KINDS;
    // Who sits where: (seat, how tall).
    let people: &[(usize, f32)] = match kind {
        1 => &[(0, 0.0)],
        2 => &[(0, 0.03), (1, -0.02)],
        _ => &[],
    };
    for (k, cx) in [0.3f32, 0.72].into_iter().enumerate() {
        let dx = x - cx;
        if let Some(&(_, tall)) = people.iter().find(|p| p.0 == k) {
            let head = (dx / 0.075).powi(2) + ((y - 0.6 - tall) / 0.1).powi(2) < 1.0;
            let shoulders = dx.abs() < 0.16 - 0.4 * (y - 0.42 - tall).max(0.0) && y < 0.52 + tall;
            if head || shoulders {
                return ([0.02, 0.018, 0.017], 0.04);
            }
        }
        if seats && dx.abs() < 0.17 && y < 0.42 - 0.08 * (dx / 0.17).powi(4) {
            // The seat back's fabric, its top catching the light.
            let lit = 0.06 + 0.1 * crate::terrain::smoothstep(0.34, 0.41, y);
            return ([0.03, 0.04, 0.09], lit);
        }
    }
    if y > 0.86 {
        return ([0.8, 0.78, 0.7], 1.0);
    }
    let glow = 0.3 + 0.6 * crate::terrain::smoothstep(0.3, 0.95, y);
    ([0.32 * glow, 0.3 * glow, 0.26 * glow], glow)
}

/// The window texture: the kinds side by side, colour (`glow` false) or light.
fn window_texture(glow: bool) -> Image {
    texture(320, |u, v| {
        let k = ((u * PANE_KINDS as f32) as usize).min(PANE_KINDS - 1);
        let (c, g) = window_inside((u * PANE_KINDS as f32).fract(), 1.0 - v, k);
        if glow { [g; 3] } else { c }
    })
}

/// A pane's corners' texture coordinates, for kind `kind`: bottom left, bottom right, top right,
/// top left.
fn pane_uv(kind: usize) -> [Vec2; 4] {
    let (a, b) = (kind as f32 / PANE_KINDS as f32, (kind + 1) as f32 / PANE_KINDS as f32);
    [Vec2::new(a, 1.0), Vec2::new(b, 1.0), Vec2::new(b, 0.0), Vec2::new(a, 0.0)]
}

/// A pantograph on a car's roof (in the car's frame), its head pressed up against the contact wire
/// `CONTACT` over the rails: a single arm, its frame on insulators.
pub fn pantograph() -> Mesh {
    let mut g = GeoBuilder::default();
    let f = Frame { o: Vec3::ZERO, x: Vec3::X, z: Vec3::Z };
    let roof = CAR_HEIGHT;
    for z in [-0.5f32, 0.5] {
        for x in [-0.9f32, 0.9] {
            rod(&mut g, &f, Vec3::new(x, roof - 0.02, z), Vec3::new(x, roof + 0.25, z), 0.12);
        }
    }
    block(&mut g, &f, Vec3::new(-1.0, roof + 0.25, -0.55), Vec3::new(1.0, roof + 0.33, 0.55), 1.0);
    let knee = Vec3::new(-1.1, roof + 1.05, 0.0);
    let head = Vec3::new(0.15, CONTACT - 0.06, 0.0);
    for z in [-0.25f32, 0.25] {
        rod(&mut g, &f, Vec3::new(0.7, roof + 0.33, z), knee + Vec3::Z * z * 0.4, 0.06);
    }
    rod(&mut g, &f, knee, head, 0.05);
    rod(&mut g, &f, Vec3::new(0.1, roof + 0.35, 0.0), knee + Vec3::new(0.25, -0.1, 0.0), 0.03);
    // The head: a bow across, sliding under the wire.
    rod(&mut g, &f, head + Vec3::new(0.0, 0.0, -0.85), head + Vec3::new(0.0, 0.0, 0.85), 0.05);
    for z in [-0.85f32, 0.85] {
        rod(&mut g, &f, head + Vec3::new(0.0, 0.0, z), head + Vec3::new(0.0, -0.18, z * 1.15), 0.04);
    }
    g.build()
}

/// A car of the train, placed every frame by [`move_train`].
#[derive(Component, Clone, Copy, Debug)]
pub struct Car {
    pub index: usize,
}

/// A lamp on a cab's end: white (headlights, at the end the train runs toward) or red (tail
/// lights, at the end it leaves behind). `end` is +1 at the car's +x end.
#[derive(Component, Clone, Copy, Debug)]
pub struct TrainLamp {
    pub end: f32,
    pub white: bool,
}

/// A level crossing's boom, pivoting at its post.
#[derive(Component, Clone, Copy, Debug)]
pub struct Boom {
    pub along: f32,
    pub across: Vec2,
}

/// A crossing's warning light: one of the pair flashes, then the other.
#[derive(Component, Clone, Copy, Debug)]
pub struct Flasher {
    pub along: f32,
    pub phase: f32,
}

/// The line, for the systems.
#[derive(Resource, Clone, Debug)]
pub struct Line(pub &'static Railway);

/// Puts the train's cars where they are now, its lamps on at the right ends; brings the
/// crossings' booms down as it nears, and flashes their lights.
pub fn move_train(
    time: Res<Time>,
    line: Option<Res<Line>>,
    mut cars: Query<(&Car, &mut Transform), (Without<Boom>, Without<TrainLamp>)>,
    mut lamps: Query<(&TrainLamp, &ChildOf, &mut Visibility), Without<Flasher>>,
    parents: Query<&Car>,
    mut booms: Query<(&Boom, &mut Transform), Without<Car>>,
    mut flashers: Query<(&Flasher, &mut Visibility), Without<TrainLamp>>,
) {
    let Some(line) = line else { return };
    let r = line.0;
    let t = time.elapsed_secs();
    let train = train_at(r, t);
    for (car, mut at) in &mut cars {
        *at = car_pose(r, car_along(train.along, car.index));
    }
    for (lamp, parent, mut vis) in &mut lamps {
        let Ok(car) = parents.get(parent.parent()) else { continue };
        // A cab is at the train's ends: the lamp is lit if it is at the end the train runs toward
        // (white) or leaves behind (red).
        let leading = lamp.end * train.facing > 0.0;
        let outer = (car.index == 0 && lamp.end < 0.0) || (car.index == CARS - 1 && lamp.end > 0.0);
        let on = outer && (leading == lamp.white);
        *vis = if on { Visibility::Inherited } else { Visibility::Hidden };
    }
    for (boom, mut at) in &mut booms {
        let down = boom_down(r, boom.along, t);
        // Up is the boom standing upright; down, level across the road.
        let swing = (1.0 - down) * PI / 2.0 * 0.97;
        let yaw = (-boom.across.y).atan2(boom.across.x);
        at.rotation = Quat::from_rotation_y(yaw) * Quat::from_rotation_z(swing);
    }
    for (f, mut vis) in &mut flashers {
        let on = closed(r, f.along, t) && ((t + f.phase) * 1.2).fract() < 0.5;
        *vis = if on { Visibility::Inherited } else { Visibility::Hidden };
    }
}

// ---- the station and the portals ----

/// The station's parts, in the world's frame: the platform (concrete), its top, the shelter
/// (timber and its roof), the name boards and the lamp posts (iron).
pub struct StationParts {
    pub concrete: GeoBuilder,
    pub top: GeoBuilder,
    pub timber: GeoBuilder,
    pub roof: GeoBuilder,
    pub iron: GeoBuilder,
    pub boards: GeoBuilder,
    pub lamps: GeoBuilder,
}

/// Where the station's lamps hang (the posts along the platform, and the lantern by the
/// building's door).
pub fn station_lamps(r: &Railway) -> Vec<Vec3> {
    let top = r.level_at(r.station.along) + RAIL_TOP + PLATFORM_HEIGHT;
    let mut out: Vec<Vec3> = [-28.0f32, -10.0, 8.0, 26.0]
        .iter()
        .map(|&a| {
            let p = r.at_station(a, PLATFORM_EDGE + PLATFORM_WIDTH - 0.5);
            Vec3::new(p.x, top + 4.0, p.y)
        })
        .collect();
    let door = r.at_station(line::BUILDING_AT.x + 2.0, line::BUILDING_AT.y - line::BUILDING_SIZE.z / 2.0 - 0.25);
    out.push(Vec3::new(door.x, top + 2.2, door.y));
    out
}

pub fn station_parts(r: &Railway, winter: bool) -> StationParts {
    let mut p = StationParts {
        concrete: GeoBuilder::default(),
        top: GeoBuilder::default(),
        timber: GeoBuilder::default(),
        roof: GeoBuilder::default(),
        iron: GeoBuilder::default(),
        boards: GeoBuilder::default(),
        lamps: GeoBuilder::default(),
    };
    let s = r.station.along;
    let side = r.station.side;
    let f = Frame::on_line(r, s, 0.0, 0.0);
    // In the station's own frame: x along the line, z out to the platform's side.
    let f = Frame { z: f.z * side, ..f };
    let top = RAIL_TOP + PLATFORM_HEIGHT;
    let (e0, e1) = (PLATFORM_EDGE, PLATFORM_EDGE + PLATFORM_WIDTH);
    let half = PLATFORM_LENGTH / 2.0;
    // The platform: a concrete edge and wall, its top asphalt, ramps down at its ends.
    block(&mut p.concrete, &f, Vec3::new(-half, -0.3, e0), Vec3::new(half, top - 0.02, e1), 0.5);
    block(&mut p.concrete, &f, Vec3::new(-half, top - 0.02, e0), Vec3::new(half, top + 0.01, e0 + 0.35), 0.5);
    let ids = [
        p.top.vert(f.at(Vec3::new(-half, top, e0 + 0.35)), Vec2::new(0.0, 0.0)),
        p.top.vert(f.at(Vec3::new(half, top, e0 + 0.35)), Vec2::new(PLATFORM_LENGTH / 4.0, 0.0)),
        p.top.vert(f.at(Vec3::new(half, top, e1)), Vec2::new(PLATFORM_LENGTH / 4.0, 1.0)),
        p.top.vert(f.at(Vec3::new(-half, top, e1)), Vec2::new(0.0, 1.0)),
    ];
    p.top.quad(ids[0], ids[1], ids[2], ids[3], Vec3::Y);
    for end in [-1.0f32, 1.0] {
        let x0 = end * half;
        let x1 = end * (half + 6.0);
        let c = [
            Vec3::new(x0, -0.3, e0),
            Vec3::new(x1, -0.3, e0),
            Vec3::new(x0, top, e0),
            Vec3::new(x1, 0.0, e0),
            Vec3::new(x0, -0.3, e1),
            Vec3::new(x1, -0.3, e1),
            Vec3::new(x0, top, e1),
            Vec3::new(x1, 0.0, e1),
        ];
        hexa(&mut p.concrete, &f, c, 0.5);
    }
    // The shelter: a timber frame, a back wall, a bench and a roof sloping back, on the platform.
    let sx = SHELTER_ALONG;
    let (hl, d) = (SHELTER_SIZE.x / 2.0, SHELTER_SIZE.z);
    let (z0, z1) = (e1 - d - 0.4, e1 - 0.4);
    for x in [sx - hl, sx + hl] {
        for z in [z0, z1] {
            block(
                &mut p.timber,
                &f,
                Vec3::new(x - 0.07, top, z - 0.07),
                Vec3::new(x + 0.07, top + SHELTER_SIZE.y, z + 0.07),
                1.0,
            );
        }
    }
    block(
        &mut p.timber,
        &f,
        Vec3::new(sx - hl, top + 0.3, z1 - 0.05),
        Vec3::new(sx + hl, top + SHELTER_SIZE.y - 0.1, z1 + 0.02),
        1.0,
    );
    for x in [sx - hl, sx + hl] {
        block(
            &mut p.timber,
            &f,
            Vec3::new(x - 0.03, top + 0.3, z0 + 0.3),
            Vec3::new(x + 0.03, top + SHELTER_SIZE.y - 0.1, z1),
            1.0,
        );
    }
    block(
        &mut p.timber,
        &f,
        Vec3::new(sx - hl + 0.3, top + 0.42, z1 - 0.5),
        Vec3::new(sx + hl - 0.3, top + 0.47, z1 - 0.08),
        1.0,
    );
    let roof = [
        Vec3::new(sx - hl - 0.4, top + SHELTER_SIZE.y + 0.35, z0 - 0.6),
        Vec3::new(sx + hl + 0.4, top + SHELTER_SIZE.y + 0.35, z0 - 0.6),
        Vec3::new(sx + hl + 0.4, top + SHELTER_SIZE.y - 0.05, z1 + 0.4),
        Vec3::new(sx - hl - 0.4, top + SHELTER_SIZE.y - 0.05, z1 + 0.4),
    ];
    let thick = Vec3::Y * if winter { 0.22 } else { 0.1 };
    // Corners as `hexa` wants them: x from bit 0, y from bit 1, z from bit 2.
    let c8 = [roof[0], roof[1], roof[0] + thick, roof[1] + thick, roof[3], roof[2], roof[3] + thick, roof[2] + thick];
    hexa(&mut p.roof, &f, c8, 1.0);
    // Benches on the platform.
    for x in [-20.0f32, 2.0] {
        let z = e1 - 0.8;
        block(
            &mut p.timber,
            &f,
            Vec3::new(x - 1.0, top + 0.42, z - 0.22),
            Vec3::new(x + 1.0, top + 0.47, z + 0.22),
            1.0,
        );
        block(&mut p.timber, &f, Vec3::new(x - 1.0, top + 0.5, z + 0.2), Vec3::new(x + 1.0, top + 0.9, z + 0.24), 1.0);
        for xx in [x - 0.8, x + 0.8] {
            block(&mut p.iron, &f, Vec3::new(xx - 0.03, top, z - 0.2), Vec3::new(xx + 0.03, top + 0.45, z + 0.2), 1.0);
        }
    }
    // The name boards: on two posts near each end of the platform, and on the building's wall,
    // facing the track.
    let board = |p: &mut StationParts, x: f32, z: f32, y: f32| {
        let (bw, bh) = (3.4, 0.6);
        block(
            &mut p.iron,
            &f,
            Vec3::new(x - bw / 2.0 - 0.05, y - 0.05, z),
            Vec3::new(x + bw / 2.0 + 0.05, y + bh + 0.05, z + 0.05),
            1.0,
        );
        let (v0, v1) = (0.0, 0.25);
        let q = [
            p.boards.vert(f.at(Vec3::new(x + bw / 2.0, y, z - 0.005)), Vec2::new(0.0, v1)),
            p.boards.vert(f.at(Vec3::new(x - bw / 2.0, y, z - 0.005)), Vec2::new(1.0, v1)),
            p.boards.vert(f.at(Vec3::new(x - bw / 2.0, y + bh, z - 0.005)), Vec2::new(1.0, v0)),
            p.boards.vert(f.at(Vec3::new(x + bw / 2.0, y + bh, z - 0.005)), Vec2::new(0.0, v0)),
        ];
        p.boards.quad(q[0], q[1], q[2], q[3], f.dir(-Vec3::Z));
    };
    for x in [-half + 6.0, half - 6.0] {
        let z = e1 - 1.2;
        for px in [x - 1.4, x + 1.4] {
            block(&mut p.iron, &f, Vec3::new(px - 0.04, top, z + 0.05), Vec3::new(px + 0.04, top + 2.9, z + 0.13), 1.0);
        }
        board(&mut p, x, z, top + 2.2);
    }
    let wall = line::BUILDING_AT.y - line::BUILDING_SIZE.z / 2.0 - 0.06;
    board(&mut p, line::BUILDING_AT.x, wall, top + 2.6);
    // The lamp posts along the back of the platform, and a lantern by the door.
    for (k, l) in station_lamps(r).iter().enumerate() {
        let local = {
            let d = *l - f.o;
            Vec3::new(d.dot(f.x), d.y, d.dot(f.z))
        };
        if k < 4 {
            block(
                &mut p.iron,
                &f,
                Vec3::new(local.x - 0.05, top, local.z - 0.05),
                Vec3::new(local.x + 0.05, local.y, local.z + 0.05),
                1.0,
            );
            block(&mut p.iron, &f, local + Vec3::new(-0.05, 0.0, -0.05), local + Vec3::new(0.05, 0.05, -0.9), 1.0);
            let head = local + Vec3::new(0.0, -0.12, -0.85);
            block(&mut p.lamps, &f, head - Vec3::new(0.18, 0.08, 0.12), head + Vec3::new(0.18, 0.06, 0.12), 1.0);
        } else {
            block(&mut p.iron, &f, local - Vec3::new(0.12, 0.25, 0.0), local + Vec3::new(0.12, 0.2, 0.2), 1.0);
            block(&mut p.lamps, &f, local - Vec3::new(0.1, 0.18, -0.2), local + Vec3::new(0.1, 0.12, 0.38), 1.0);
        }
    }
    p
}

/// A tunnel's portal: its masonry face with the arch, the cornice and the top over its length
/// (stone), and the lining just inside the arch with the dark beyond it (soot).
pub fn portal_meshes(r: &Railway) -> (Mesh, Mesh) {
    let (mut stone, mut soot) = (GeoBuilder::default(), GeoBuilder::default());
    let blocks = line::buildings();
    for (k, &p) in r.portals.iter().enumerate() {
        let into = if k == 0 { -1.0f32 } else { 1.0 };
        let f = Frame::on_line(r, p, 0.0, 0.0);
        // The portal's frame: x into the hill, z across.
        let f = Frame { x: f.x * into, z: f.z * into, ..f };
        let b = &blocks[k + 1];
        let base = r.level_at(p);
        let top = b.center.y + b.size.y / 2.0 - base;
        let w = b.size.z / 2.0;
        let springing = RAIL_TOP + TUNNEL_HEIGHT - TUNNEL_WIDTH / 2.0;
        let arch = |a: f32| -> Vec3 {
            // The opening's outline, round from the right foot (a = 0) over the crown to the left
            // foot (a = 1).
            let r0 = TUNNEL_WIDTH / 2.0;
            let len_side = springing;
            let len_arc = PI * r0;
            let total = 2.0 * len_side + len_arc;
            let s = a * total;
            if s < len_side {
                Vec3::new(0.0, s, r0)
            } else if s < len_side + len_arc {
                let t = (s - len_side) / r0;
                Vec3::new(0.0, springing + t.sin() * r0, t.cos() * r0)
            } else {
                Vec3::new(0.0, springing - (s - len_side - len_arc), -r0)
            }
        };
        let n = 32;
        // The face: from the opening's outline out to the face's edge, square round it.
        let outer = |a: f32| -> Vec3 {
            let q = arch(a);
            let c = Vec3::new(0.0, springing * 0.6, 0.0);
            let d = (q - c).normalize_or(Vec3::Y);
            let ty = if d.y > 0.0 { (top - c.y) / d.y } else { f32::MAX };
            let tz = if d.z.abs() > 1e-4 { w / d.z.abs() } else { f32::MAX };
            let ty2 = if d.y < 0.0 { (-0.4 - c.y) / d.y } else { f32::MAX };
            c + d * ty.min(tz).min(ty2)
        };
        let mut prev: Option<(u32, u32)> = None;
        for j in 0..=n {
            let a = j as f32 / n as f32;
            let (i, o) = (arch(a), outer(a));
            let uv = |p: Vec3| Vec2::new(p.z, -p.y) / 2.0;
            let (vi, vo) = (stone.vert(f.at(i), uv(i)), stone.vert(f.at(o), uv(o)));
            if let Some((pi, po)) = prev {
                stone.quad(pi, po, vo, vi, f.dir(-Vec3::X));
            }
            prev = Some((vi, vo));
        }
        // The bottom corners of the face, under the outline's feet.
        for s in [-1.0f32, 1.0] {
            let q = [
                Vec3::new(0.0, -0.4, s * w),
                Vec3::new(0.0, -0.4, s * TUNNEL_WIDTH / 2.0),
                Vec3::new(0.0, 0.0, s * TUNNEL_WIDTH / 2.0),
                outer(if s > 0.0 { 0.0 } else { 1.0 }),
            ];
            let ids = q.map(|p| stone.vert(f.at(p), Vec2::new(p.z, -p.y) / 2.0));
            stone.quad(ids[0], ids[1], ids[2], ids[3], f.dir(-Vec3::X));
        }
        // A cornice along the top, and the top itself over the portal's length.
        block(&mut stone, &f, Vec3::new(-0.35, top - 0.5, -w - 0.3), Vec3::new(0.3, top, w + 0.3), 0.5);
        block(&mut stone, &f, Vec3::new(0.0, top - 1.5, -w), Vec3::new(PORTAL_LENGTH, top - 0.3, w), 0.5);
        // The sides of the portal, buried in the cutting's slopes.
        for s in [-1.0f32, 1.0] {
            block(
                &mut stone,
                &f,
                Vec3::new(0.0, -0.4, s * w - 0.4),
                Vec3::new(PORTAL_LENGTH, top - 0.3, s * w + 0.4),
                0.5,
            );
        }
        // The lining inside: the outline swept a little way in, facing in, and dark at its end.
        let deep = INTO_TUNNEL + 0.5;
        let mut prev: Option<(u32, u32)> = None;
        for j in 0..=n {
            let a = j as f32 / n as f32;
            let q = arch(a);
            let (v0, v1) = (soot.vert(f.at(q), Vec2::ZERO), soot.vert(f.at(q + Vec3::X * deep), Vec2::ZERO));
            if let Some((p0, p1)) = prev {
                let inward = f.dir(Vec3::new(0.0, springing * 0.6 - q.y, -q.z));
                soot.quad(p0, p1, v1, v0, inward);
            }
            prev = Some((v0, v1));
        }
        let c = soot.vert(f.at(Vec3::new(deep, springing * 0.6, 0.0)), Vec2::ZERO);
        for j in 0..n {
            let (a, b2) = (arch(j as f32 / n as f32), arch((j + 1) as f32 / n as f32));
            let (ia, ib) =
                (soot.vert(f.at(a + Vec3::X * deep), Vec2::ZERO), soot.vert(f.at(b2 + Vec3::X * deep), Vec2::ZERO));
            soot.tri(c, ia, ib, f.dir(-Vec3::X));
        }
        let floor = [Vec3::new(0.0, -0.01, -TUNNEL_WIDTH / 2.0), Vec3::new(0.0, -0.01, TUNNEL_WIDTH / 2.0)];
        let ids = [
            soot.vert(f.at(floor[0] + Vec3::X * deep), Vec2::ZERO),
            soot.vert(f.at(floor[1] + Vec3::X * deep), Vec2::ZERO),
            soot.vert(f.at(floor[1] + Vec3::new(deep, springing * 0.6, 0.0)), Vec2::ZERO),
        ];
        soot.tri(ids[0], ids[1], ids[2], f.dir(-Vec3::X));
    }
    (stone.build(), soot.build())
}

// ---- in the world ----

fn plain(materials: &mut Assets<StandardMaterial>, c: [f32; 3], rough: f32, metal: f32) -> Handle<StandardMaterial> {
    materials.add(StandardMaterial {
        base_color: Color::srgb(c[0], c[1], c[2]),
        perceptual_roughness: rough,
        metallic: metal,
        ..default()
    })
}

fn glowing(materials: &mut Assets<StandardMaterial>, c: [f32; 3], glow: f32) -> Handle<StandardMaterial> {
    materials.add(StandardMaterial {
        base_color: Color::srgb(c[0] * 0.3, c[1] * 0.3, c[2] * 0.3),
        emissive: LinearRgba::rgb(c[0] * glow, c[1] * glow, c[2] * glow),
        perceptual_roughness: 0.4,
        ..default()
    })
}

/// The railway: track, wire, crossings, station, portals and train (none if the place has no
/// town).
pub fn spawn_railway(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    images: &mut Assets<Image>,
) {
    let Some(r) = line::railway() else { return };
    let winter = crate::environment::winter();
    let festive = crate::festive::festive();
    let quiet = |name: &str| (Name::new(format!("railway {name}")), NotShadowCaster);

    // The track.
    let bed = if winter {
        let snow = images.add(texture(128, track_snow));
        materials.add(StandardMaterial { base_color_texture: Some(snow), perceptual_roughness: 0.8, ..default() })
    } else {
        let stones = images.add(texture(512, ballast_texture));
        materials.add(StandardMaterial { base_color_texture: Some(stones), perceptual_roughness: 0.95, ..default() })
    };
    spawn_tiled(commands, meshes, ballast(r, winter), &bed, quiet("ballast"));
    let (heads, sides) = rails(r);
    let polished = plain(materials, [0.55, 0.55, 0.56], 0.25, 0.9);
    let rust = plain(materials, [0.16, 0.08, 0.05], 0.8, 0.3);
    spawn_tiled(commands, meshes, heads, &polished, quiet("rail heads"));
    spawn_tiled(commands, meshes, sides, &rust, quiet("rails"));
    if winter {
        let snow = plain(materials, [0.86, 0.88, 0.92], 0.75, 0.0);
        spawn_tiled(commands, meshes, banks(r), &snow, quiet("banks"));
    } else {
        let timber = plain(materials, [0.10, 0.075, 0.055], 0.9, 0.0);
        for (origin, mesh) in sleeper_pieces(r) {
            commands.spawn((
                rt(meshes.add(mesh), timber.clone(), Transform::from_translation(origin)),
                VisibilityRange::abrupt(0.0, SLEEPERS_SEEN_TO),
                NotShadowCaster,
            ));
        }
    }

    // The masts and the wire.
    let (steel, wire) = overhead(r);
    let grey = plain(materials, [0.32, 0.34, 0.33], 0.6, 0.7);
    let bronze = plain(materials, [0.18, 0.12, 0.07], 0.45, 0.8);
    spawn_tiled(commands, meshes, steel, &grey, quiet("masts"));
    spawn_tiled(commands, meshes, wire, &bronze, quiet("wire"));

    // The level crossings.
    let crossings = line::crossings();
    let parts = crossing_parts(r, crossings);
    let panel = plain(materials, [0.09, 0.09, 0.09], 0.9, 0.0);
    let white = plain(materials, [0.85, 0.85, 0.83], 0.6, 0.0);
    let crosses = images.add(texture(64, cross_board));
    let cross_mat =
        materials.add(StandardMaterial { base_color_texture: Some(crosses), perceptual_roughness: 0.5, ..default() });
    for (g, m) in [(parts.panels, &panel), (parts.posts, &white), (parts.crosses, &cross_mat)] {
        if !g.idx.is_empty() {
            commands.spawn((rt(meshes.add(g.build()), m.clone(), Transform::IDENTITY), NotShadowCaster));
        }
    }
    let stripes = images.add(texture(64, boom_stripes));
    let boom_mat =
        materials.add(StandardMaterial { base_color_texture: Some(stripes), perceptual_roughness: 0.5, ..default() });
    let red_light = glowing(materials, [1.0, 0.05, 0.02], 600.0);
    for (i, c) in crossings.iter().enumerate() {
        for b in barriers(r, c, i) {
            let mut g = GeoBuilder::default();
            let f = Frame { o: Vec3::ZERO, x: Vec3::X, z: Vec3::Z };
            // Along its own +x from the pivot, to its tip.
            block(&mut g, &f, Vec3::new(0.0, -0.05, -0.04), Vec3::new(b.length, 0.05, 0.04), 1.0 / b.length);
            let boom = Boom { along: c.along, across: b.across };
            let yaw = (-b.across.y).atan2(b.across.x);
            let at = Transform::from_translation(b.pivot)
                .with_rotation(Quat::from_rotation_y(yaw) * Quat::from_rotation_z(PI / 2.0));
            commands.spawn((rt(meshes.add(g.build()), boom_mat.clone(), at), boom, NotShadowCaster));
            // The two warning lights under the cross, facing the road.
            let toward = Vec3::new(b.across.y, 0.0, -b.across.x);
            let post = b.pivot - Vec3::Y * BOOM_HIGH + Vec3::new(-b.across.x, 0.0, -b.across.y) * 0.45;
            let face = post + Vec3::Y * 1.9;
            for (k, s) in [-1.0f32, 1.0].iter().enumerate() {
                let side = Vec3::new(b.across.x, 0.0, b.across.y) * 0.17 * *s;
                let mut lg = GeoBuilder::default();
                let lf = Frame { o: face + side, x: Vec3::new(b.across.x, 0.0, b.across.y), z: toward };
                block(&mut lg, &lf, Vec3::new(-0.08, -0.08, 0.09), Vec3::new(0.08, 0.08, 0.14), 1.0);
                commands.spawn((
                    rt(meshes.add(lg.build()), red_light.clone(), Transform::IDENTITY),
                    Flasher { along: c.along, phase: k as f32 * 0.42 },
                    Visibility::Hidden,
                    NotShadowCaster,
                ));
            }
        }
    }

    // The station: the platform, the shelter, the boards and the lamps. The building is a house
    // (`terrain::buildings`), drawn with the others.
    let sp = station_parts(r, winter);
    let concrete = plain(materials, [0.45, 0.44, 0.41], 0.9, 0.0);
    let asphalt = if winter {
        plain(materials, [0.62, 0.63, 0.66], 0.8, 0.0)
    } else {
        plain(materials, [0.09, 0.09, 0.09], 0.9, 0.0)
    };
    let wood = plain(materials, [0.30, 0.18, 0.09], 0.85, 0.0);
    let roof = if winter {
        plain(materials, [0.88, 0.9, 0.94], 0.75, 0.0)
    } else {
        plain(materials, [0.20, 0.10, 0.07], 0.8, 0.0)
    };
    let iron = plain(materials, [0.05, 0.06, 0.06], 0.5, 0.6);
    let letters = images.add(crate::furniture::lettering(
        &["SONNENALM", "", "", ""],
        1,
        5.5,
        1024,
        [0.95, 0.95, 0.92],
        [0.02, 0.07, 0.28],
    ));
    let board = materials.add(StandardMaterial {
        base_color_texture: Some(letters.clone()),
        perceptual_roughness: 0.5,
        emissive: if festive { LinearRgba::rgb(3.0, 3.0, 3.0) } else { LinearRgba::BLACK },
        emissive_texture: festive.then_some(letters),
        ..default()
    });
    let lamp = if festive {
        glowing(materials, [1.0, 0.72, 0.42], 800.0)
    } else {
        plain(materials, [0.9, 0.88, 0.8], 0.3, 0.0)
    };
    for (g, m) in [
        (sp.concrete, &concrete),
        (sp.top, &asphalt),
        (sp.timber, &wood),
        (sp.roof, &roof),
        (sp.iron, &iron),
        (sp.boards, &board),
        (sp.lamps, &lamp),
    ] {
        if !g.idx.is_empty() {
            commands.spawn((rt(meshes.add(g.build()), m.clone(), Transform::IDENTITY), NotShadowCaster));
        }
    }

    // The portals.
    let (stone, soot) = portal_meshes(r);
    let stone_tex = images.add(texture(256, |u, v| crate::building::stone_albedo(u * 2.0, (1.0 - v) * 2.0)));
    let stone_mat =
        materials.add(StandardMaterial { base_color_texture: Some(stone_tex), perceptual_roughness: 0.9, ..default() });
    commands.spawn(rt(meshes.add(stone), stone_mat, Transform::IDENTITY));
    let dark = materials.add(StandardMaterial { base_color: Color::BLACK, perceptual_roughness: 1.0, ..default() });
    commands.spawn((rt(meshes.add(soot), dark, Transform::IDENTITY), NotShadowCaster));

    // The train.
    let red = plain(materials, [0.62, 0.04, 0.03], 0.35, 0.1);
    // The windows: the carriage inside behind the glass, its seats and passengers, lit at dusk.
    let glass = materials.add(StandardMaterial {
        base_color: Color::srgb(0.5, 0.5, 0.52),
        base_color_texture: Some(images.add(window_texture(false))),
        perceptual_roughness: 0.08,
        reflectance: 0.6,
        emissive: if festive {
            // Lit inside, but dimmer than a room: a carriage's lights behind tinted glass.
            let [r_, g, b] = crate::festive::WINDOW_LIGHT.map(|c| c * crate::festive::WINDOW_GLOW * 0.07);
            LinearRgba::rgb(r_, g, b)
        } else {
            LinearRgba::BLACK
        },
        emissive_texture: festive.then(|| images.add(window_texture(true))),
        ..default()
    });
    let dark_grey = plain(materials, [0.06, 0.06, 0.06], 0.7, 0.3);
    let headlight = glowing(materials, [1.0, 0.95, 0.85], 1500.0);
    let taillight = glowing(materials, [1.0, 0.03, 0.02], 500.0);
    let (cab_body, cab_glass, cab_under) = car_body(true);
    let (mid_body, mid_glass, mid_under) = car_body(false);
    let cab = (meshes.add(cab_body), meshes.add(cab_glass), meshes.add(cab_under));
    let mid = (meshes.add(mid_body), meshes.add(mid_glass), meshes.add(mid_under));
    let panto = meshes.add(pantograph());
    let lamp_mesh = {
        let mut g = GeoBuilder::default();
        let f = Frame { o: Vec3::ZERO, x: Vec3::X, z: Vec3::Z };
        block(&mut g, &f, Vec3::new(-0.02, -0.09, -0.09), Vec3::new(0.03, 0.09, 0.09), 1.0);
        meshes.add(g.build())
    };
    let seen = || VisibilityRange::abrupt(0.0, TRAIN_SEEN_TO);
    let train = train_at(r, 0.0);
    for k in 0..CARS {
        let at = car_pose(r, car_along(train.along, k));
        // The end cars have their cab at the train's ends: the first car's turned round.
        let (parts, turn) = match k {
            0 => (&cab, Quat::from_rotation_y(PI)),
            _ if k == CARS - 1 => (&cab, Quat::IDENTITY),
            _ => (&mid, Quat::IDENTITY),
        };
        let is_cab = k == 0 || k == CARS - 1;
        commands.spawn((Car { index: k }, at, Visibility::default())).with_children(|c| {
            let local = Transform::from_rotation(turn);
            c.spawn((rt(parts.0.clone(), red.clone(), local), seen()));
            c.spawn((rt(parts.1.clone(), glass.clone(), local), seen(), NotShadowCaster));
            c.spawn((rt(parts.2.clone(), dark_grey.clone(), local), seen(), NotShadowCaster));
            if k == CARS - 1 {
                c.spawn((
                    rt(panto.clone(), dark_grey.clone(), Transform::from_xyz(-3.0, 0.0, 0.0)),
                    seen(),
                    NotShadowCaster,
                ));
            }
            if is_cab {
                let end = if k == 0 { -1.0f32 } else { 1.0 };
                let x = end * (CAR_LENGTH / 2.0 + 0.01);
                let lamps = [(Vec3::new(x, FLOOR + 0.35, -0.85), true), (Vec3::new(x, FLOOR + 0.35, 0.85), true)];
                for (p, _) in lamps {
                    c.spawn((
                        rt(lamp_mesh.clone(), headlight.clone(), Transform::from_translation(p)),
                        TrainLamp { end, white: true },
                        seen(),
                        NotShadowCaster,
                    ));
                    c.spawn((
                        rt(
                            lamp_mesh.clone(),
                            taillight.clone(),
                            Transform::from_translation(p + Vec3::Z * p.z.signum() * -0.25),
                        ),
                        TrainLamp { end, white: false },
                        seen(),
                        NotShadowCaster,
                    ));
                }
                let top = Vec3::new(end * (CAR_LENGTH / 2.0 + 0.01), 2.98, 0.0);
                c.spawn((
                    rt(lamp_mesh.clone(), headlight.clone(), Transform::from_translation(top)),
                    TrainLamp { end, white: true },
                    seen(),
                    NotShadowCaster,
                ));
            }
        });
    }
    commands.insert_resource(Line(r));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terrain::ground_height;
    use bevy::mesh::VertexAttributeValues;

    fn r() -> &'static Railway {
        line::railway().expect("the valley has its railway")
    }

    fn points(m: &Mesh) -> Vec<Vec3> {
        match m.attribute(Mesh::ATTRIBUTE_POSITION) {
            Some(VertexAttributeValues::Float32x3(p)) => p.iter().map(|v| Vec3::from_array(*v)).collect(),
            _ => vec![],
        }
    }

    fn triangles(m: &Mesh) -> usize {
        m.indices().map_or(0, |i| i.len() / 3)
    }

    /// The ballast lies on the formation along the whole line, under the rails, its top a little
    /// under the sleepers' tops; the rails' heads are the gauge apart at the rails' top.
    #[test]
    fn the_track_lies_on_its_formation() {
        let r = r();
        let m = ballast(r, false);
        for p in points(&m).iter().step_by(37) {
            let (v, u) = line::across(p.x, p.z).expect("ballast off the line");
            assert!(v.abs() < BALLAST_FOOT_HALF + 0.4, "ballast {v:.2} m out");
            assert!(p.y - r.level_at(u) < BALLAST_TOP + 0.01 && p.y - r.level_at(u) > -0.55);
        }
        let (heads, sides) = rails(r);
        for p in points(&heads).iter().step_by(13) {
            let (v, u) = line::across(p.x, p.z).unwrap();
            assert!((v.abs() - RAIL_AT).abs() < HEAD, "a rail {v:.3} m out");
            assert!((p.y - r.rail_top(u) - 0.004).abs() < 0.01);
        }
        const { assert!(BALLAST_TOP < SLEEPER_TOP && SLEEPER_TOP < RAIL_TOP) };
        // A modest count of triangles for 3 km of track.
        let all = triangles(&m) + triangles(&heads) + triangles(&sides);
        assert!(all < 60_000, "{all} triangles of track");
        let sleepers: usize = sleeper_pieces(r).iter().map(|(_, m)| triangles(m)).sum();
        assert!(sleepers < 120_000, "{sleepers} triangles of sleepers");
    }

    /// In winter snow lies between the rails up to just under their heads, and the plough's banks
    /// lie either side, but not over a road, on the bridge or along the platform.
    #[test]
    fn in_winter_the_line_is_ploughed() {
        let r = r();
        let between = snow_section().iter().filter(|s| s.0.abs() < RAIL_AT).map(|s| s.1).fold(f32::MIN, f32::max);
        assert!(between < RAIL_TOP && between > RAIL_TOP - 0.06, "snow {between:.2} between the rails");
        let b = banks(r);
        let pts = points(&b);
        assert!(pts.len() > 1000);
        for p in &pts {
            let (v, u) = line::across(p.x, p.z).unwrap();
            assert!(v.abs() > BALLAST_FOOT_HALF, "a bank on the track");
            assert!(r.hump(u, 0.0) == 0.0, "a bank over a road");
            assert!((u - r.bridge.along).abs() > r.bridge.span / 2.0, "a bank on the bridge");
            assert!(p.y - r.level_at(u) < BANK_HIGH * 1.3);
        }
    }

    /// Masts stand along the whole line on the side away from the platform, off the bridge and the
    /// roads, about every 50 m; the contact wire hangs over the track at the pantograph's height.
    #[test]
    fn masts_carry_the_wire_over_the_track() {
        let r = r();
        let m = masts(r);
        for w in m.windows(2) {
            assert!(w[1] - w[0] < MAST_EVERY + 12.0 && w[1] - w[0] > 25.0, "masts {:.0} m apart", w[1] - w[0]);
        }
        for &u in &m {
            assert!((u - r.bridge.along).abs() > r.bridge.span / 2.0, "a mast on the bridge");
            assert!(line::crossings().iter().all(|c| (c.along - u).abs() > 6.0), "a mast in a road");
            let p = r.point(u, mast_side(r) * MAST_OUT);
            assert!(!visualization_world::village::indoors(p.x, p.y));
        }
        let (steel, wire) = overhead(r);
        assert!(triangles(&steel) + triangles(&wire) < 60_000);
        let wire_points = points(&wire);
        let top = wire_points.iter().map(|p| {
            let (_, u) = line::across(p.x, p.z).unwrap();
            p.y - r.rail_top(u)
        });
        let low = top.fold(f32::MAX, f32::min);
        assert!((low - CONTACT).abs() < 0.1, "the wire's lowest {low:.2} m over the rails");
        // The pantograph reaches it.
        let head = points(&pantograph()).iter().map(|p| p.y).fold(f32::MIN, f32::max);
        assert!((head - CONTACT).abs() < 0.05, "the pantograph's head at {head:.2}");
    }

    /// The train starts standing at the station, runs into each tunnel and back, stopping at the
    /// station each way, never faster than its top speed, and stays on the line.
    #[test]
    fn the_train_shuttles_and_stops_at_the_station() {
        let r = r();
        let start = train_at(r, 0.0);
        assert_eq!(start.speed, 0.0);
        assert!((start.along - r.station.along).abs() < 0.01);
        let (mut east, mut west, mut stops) = (false, false, 0);
        let mut was_moving = false;
        let mut t = 0.0;
        while t < 1500.0 {
            let a = train_at(r, t);
            let b = train_at(r, t + 0.5);
            let v = (b.along - a.along).abs() / 0.5;
            assert!(v <= TOP_SPEED + 0.01, "{v:.1} m/s");
            assert!((v - a.speed).abs() < ACCEL + 0.1, "speed {} vs {v}", a.speed);
            east |= a.along > r.portals[1] + 50.0;
            west |= a.along < r.portals[0] - 50.0;
            if was_moving && a.speed == 0.0 && (a.along - r.station.along).abs() < 0.5 {
                stops += 1;
            }
            was_moving = a.speed > 0.0;
            t += 0.5;
        }
        assert!(east && west, "it does not reach both tunnels");
        assert!(stops >= 2, "{stops} stops at the station");
        // Its cars stand on the rails, along it, the train no longer than the platform.
        let length = CARS as f32 * CAR_LENGTH + (CARS - 1) as f32 * CAR_GAP;
        assert!(length < PLATFORM_LENGTH);
        for k in 0..CARS {
            let at = car_pose(r, car_along(r.station.along, k));
            let (v, u) = line::across(at.translation.x, at.translation.z).unwrap();
            assert!(v.abs() < 0.2, "a car {v:.2} m off the track");
            assert!((at.translation.y - r.rail_top(u)).abs() < 0.05);
        }
    }

    /// The barriers come down before the train reaches a crossing and stay down while it is on it;
    /// they are up when it is far away.
    #[test]
    fn the_barriers_close_for_the_train() {
        let r = r();
        let xings = line::crossings();
        assert!(!xings.is_empty());
        for c in xings {
            let mut t = 0.0;
            let (mut saw_down, mut saw_up) = (false, false);
            while t < 1500.0 {
                let train = train_at(r, t);
                let on = (train.along - c.along).abs() < CARS as f32 * (CAR_LENGTH + CAR_GAP) / 2.0;
                let down = boom_down(r, c.along, t);
                if on {
                    assert!(down > 0.99, "the train on an open crossing at {} ({down})", c.at);
                    saw_down = true;
                }
                if (train.along - c.along).abs() > 600.0 {
                    assert!(down == 0.0, "the barriers down with the train far away");
                    saw_up = true;
                }
                t += 1.0;
            }
            assert!(saw_down && saw_up);
            for b in barriers(r, c, 0) {
                assert!(!visualization_world::village::indoors(b.pivot.x, b.pivot.z));
                let (v, _) = line::across(b.pivot.x, b.pivot.z).unwrap();
                assert!(v.abs() > BALLAST_FOOT_HALF + 0.5, "a barrier on the track");
                assert!((b.pivot.y - BOOM_HIGH - ground_height(b.pivot.x, b.pivot.z)).abs() < 0.01);
            }
        }
    }

    /// The train's lit windows show the carriage inside: a dark frame round each pane, the light
    /// brighter under the ceiling than down by the seats, dark seat backs in the lower part, and
    /// passengers sitting in some of them; each pane of the glass is one kind of window.
    #[test]
    fn the_windows_show_the_carriage_inside() {
        let mut with_people = 0;
        for k in 0..PANE_KINDS {
            let glow = |x: f32, y: f32| window_inside(x, y, k).1;
            for t in [0.02f32, 0.3, 0.6, 0.98] {
                for (x, y) in [(0.01, t), (0.99, t), (t, 0.01), (t, 0.99)] {
                    assert!(glow(x, y) < 0.05, "kind {k}: no frame at ({x}, {y})");
                }
            }
            let row = |y: f32| (1..20).map(|i| glow(i as f32 / 20.0, y)).sum::<f32>() / 19.0;
            assert!(row(0.85) > 1.2 * row(0.55), "kind {k}: no brighter ceiling");
            if k + 1 < PANE_KINDS {
                assert!(row(0.2) < 0.6 * row(0.85), "kind {k}: no seats below");
            }
            // A head and shoulders: a dark patch over the seat backs.
            let head = (1..20).any(|i| {
                let x = i as f32 / 20.0;
                glow(x, 0.58) < 0.25 * glow(x, 0.85) && glow(x, 0.85) > 0.5
            });
            with_people += head as usize;
        }
        assert!((2..PANE_KINDS).contains(&with_people), "{with_people} kinds with people");
        // Every pane of the glass shows one kind, whole.
        for cab in [false, true] {
            let (_, glass, _) = car_body(cab);
            let uv = match glass.attribute(Mesh::ATTRIBUTE_UV_0) {
                Some(VertexAttributeValues::Float32x2(u)) => u.clone(),
                _ => panic!("no uvs"),
            };
            for q in uv.chunks(4) {
                let lo = q.iter().map(|u| u[0]).fold(f32::MAX, f32::min);
                let hi = q.iter().map(|u| u[0]).fold(f32::MIN, f32::max);
                let k = (lo * PANE_KINDS as f32 + 0.01).floor();
                assert!((lo - k / PANE_KINDS as f32).abs() < 0.01 && (hi - (k + 1.0) / PANE_KINDS as f32).abs() < 0.01);
                let (vlo, vhi) =
                    (q.iter().map(|u| u[1]).fold(f32::MAX, f32::min), q.iter().map(|u| u[1]).fold(f32::MIN, f32::max));
                assert!(vlo.abs() < 0.01 && (vhi - 1.0).abs() < 0.01);
            }
        }
    }

    /// The platform stands beside the track on the station's side, its edge clear of the train,
    /// its top a little over the rails; the station's lamps stand on it.
    #[test]
    fn the_platform_stands_beside_the_track() {
        let r = r();
        let sp = station_parts(r, true);
        assert!(!sp.boards.idx.is_empty() && !sp.lamps.idx.is_empty() && !sp.roof.idx.is_empty());
        for p in &sp.top.pos {
            let (v, u) = line::across(p.x, p.z).unwrap();
            assert!(v * r.station.side > CAR_WIDTH / 2.0, "the platform in the train's way");
            assert!((p.y - r.rail_top(u) - PLATFORM_HEIGHT).abs() < 0.05);
        }
        assert_eq!(station_lamps(r).len(), 5);
    }

    /// The portals' faces stand across the line at the tunnels' mouths, their openings over the
    /// track and higher than the train with its pantograph.
    #[test]
    fn the_portals_open_over_the_track() {
        let r = r();
        let (stone, soot) = portal_meshes(r);
        assert!(triangles(&stone) > 50 && triangles(&soot) > 20);
        const { assert!(RAIL_TOP + TUNNEL_HEIGHT > RAIL_TOP + CONTACT + 0.3) };
        const { assert!(TUNNEL_WIDTH > CAR_WIDTH + 1.0) };
    }
}
