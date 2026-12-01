//! The lift's two stations, as real fixed-grip chairlift terminals: at each end the haul rope comes
//! down to a bullwheel under an open steel-framed roof, low enough that the chairs come round with
//! their seats at knee height over the deck, and sheaves on a portal at the front of the deck hold
//! it level there.
//!
//! At the bottom: a loading carpet up to a yellow line, four gates behind it, and a queue that
//! snakes between posts and belts back from the gates, with people waiting in it; the lift's name
//! over the terminal, the operator's glazed booth, the ticket hut ("KASSE") with a lit window by
//! the queue, a piste map and ski racks. At the top: the deck on a stone plinth (the slope there
//! is steep), an unloading ramp off to the side, and the restaurant's sun terrace on stilts with
//! deck chairs and umbrellas.

use super::{CableLoop, Parts, colour};
use crate::model::rt;
use crate::terrain;
use bevy::light::NotShadowCaster;
use bevy::prelude::*;
use std::f32::consts::{FRAC_PI_2, TAU};
use visualization_world::village::{
    self, DECK_ACROSS, DECK_OUT, Kind, Lift, QUEUE_ACROSS, QUEUE_FIRST, QUEUE_LANE, QUEUE_ROWS, Structure,
    TERMINAL_ACROSS, TERMINAL_HEIGHT, TERMINAL_OUT,
};

/// The gates stand in a row across the lane the chairs come up, this far behind the bullwheel
/// (clear of the chairs swinging round it), from `GATES.1` to `GATES.2` across (m).
const GATES: (f32, f32, f32) = (-4.6, 0.2, 4.8);
const GATE_LANES: usize = 4;
/// The loading carpet, from `CARPET.0` to `CARPET.1` along, `CARPET.2` to `.3` across, with the
/// loading line at its far end; at the top the riders stand up at about the same place.
const CARPET: (f32, f32, f32, f32) = (-3.9, 4.6, 1.2, 3.8);
/// The sheaves at the front of the deck hang from a portal this far out.
const PORTAL_OUT: f32 = 8.2;
/// The eaves of the terminal's roof, and its ridge, over the deck (m).
const EAVES: f32 = 4.9;
/// The restaurant's terrace reaches this far out from its wall (m).
const TERRACE_DEPTH: f32 = 7.5;
/// The words on the signs, one a row of the lettering's texture: the lift's name, the ticket hut,
/// the piste map's title.
const WORDS: [&str; 4] = ["SONNENALM", "KASSE", "PISTENPLAN", "4ER SESSELBAHN"];

fn rnd(i: u32, k: u32) -> f32 {
    terrain::hash_pub(i as i32 * 4421 + 7, k as i32 * 77_017 - 3)
}

/// A station's own frame: from its bullwheel's foot, `out` toward the other station and `right`
/// looking up the lift (the side the chairs go up), its deck's height.
#[derive(Clone, Copy, Debug)]
pub struct Station {
    pub end: usize,
    pub wheel: Vec2,
    pub out: Vec2,
    pub right: Vec2,
    pub deck: f32,
}

impl Station {
    pub fn of(l: &Lift, end: usize) -> Station {
        let dir = l.dir();
        Station {
            end,
            wheel: [l.bottom.xz(), l.top.xz()][end],
            out: if end == 0 { dir } else { -dir },
            right: l.side(),
            deck: l.decks[end],
        }
    }

    pub fn xz(&self, out: f32, across: f32) -> Vec2 {
        self.wheel + self.out * out + self.right * across
    }

    /// `up` over the deck.
    pub fn at(&self, out: f32, across: f32, up: f32) -> Vec3 {
        let p = self.xz(out, across);
        Vec3::new(p.x, self.deck + up, p.y)
    }

    /// `up` over the ground.
    pub fn ground(&self, out: f32, across: f32, up: f32) -> Vec3 {
        let p = self.xz(out, across);
        Vec3::new(p.x, terrain::ground_height(p.x, p.y) + up, p.y)
    }

    /// A horizontal direction in the station's frame.
    pub fn v(&self, out: f32, across: f32) -> Vec3 {
        let d = self.out * out + self.right * across;
        Vec3::new(d.x, 0.0, d.y)
    }

    /// Turns a box's x along `out`.
    pub fn rot(&self) -> Quat {
        Quat::from_rotation_y((-self.out.y).atan2(self.out.x))
    }

    /// Where a point (x, z) is in the frame: (out, across).
    pub fn local(&self, p: Vec2) -> (f32, f32) {
        let d = p - self.wheel;
        (d.dot(self.out), d.dot(self.right))
    }
}

/// The yaw (about +Y) that turns a body facing +x to face `f` (x, z).
fn facing(f: Vec2) -> f32 {
    (-f.y).atan2(f.x)
}

/// The people waiting for the lift: their feet and which way they face (x, z). In the queue's
/// lanes, a few to a lane and fewer toward its end, facing the way the queue goes; and one at each
/// of the gates but one. In summer only a few, walkers.
pub fn queuers(l: &Lift, winter: bool) -> Vec<(Vec3, Vec2)> {
    let st = Station::of(l, 0);
    let (a, b) = QUEUE_ACROSS;
    let mut out = vec![];
    let per_lane: [usize; 4] = if winter { [4, 3, 2, 1] } else { [1, 1, 0, 0] };
    let mut n = 0;
    for (k, &count) in per_lane.iter().enumerate().take(QUEUE_ROWS - 1) {
        let lane = QUEUE_FIRST - QUEUE_LANE * (k as f32 + 0.5);
        // Lane k leaves through the gap in row k: at the far end (b) if k is even.
        let toward = if k % 2 == 0 { 1.0 } else { -1.0 };
        let head = if toward > 0.0 { b - 1.0 } else { a + 1.0 };
        for j in 0..count {
            n += 1;
            let across = head - toward * (j as f32 * 1.35 + 0.3 * rnd(n, 1));
            let off = (rnd(n, 2) - 0.5) * 0.4;
            let f = st.right * toward + st.out * (rnd(n, 3) - 0.5) * 0.4;
            out.push((st.ground(lane + off, across, 0.0), f.normalize()));
        }
    }
    let gaps = (GATES.2 - GATES.1) / GATE_LANES as f32;
    let at_gates = if winter { GATE_LANES - 1 } else { 1 };
    for g in 0..at_gates {
        let across = GATES.1 + gaps * (g as f32 + 0.5);
        out.push((st.at(GATES.0 - 0.7, across, 0.0), st.out));
    }
    out
}

/// The ski racks by the bottom station, beside the front of its deck: their middles on the ground
/// and which way they run (x, z).
pub fn ski_racks(l: &Lift) -> Vec<(Vec3, Vec2)> {
    let st = Station::of(l, 0);
    [3.0, 6.6].iter().map(|&o| (st.ground(o, -(DECK_ACROSS + 2.4), 0.0), st.out)).collect()
}

/// The piste map, beside the ticket hut, facing the people coming to the queue: its foot (on the
/// ground, between its legs) and which way it faces (x, z).
pub fn piste_map(l: &Lift) -> (Vec3, Vec2) {
    let st = Station::of(l, 0);
    (st.ground(-17.0, -2.0, 0.0), -st.out)
}

/// The restaurant at the top station, and its terrace on the side away from the top of the lift:
/// (the restaurant, the terrace's frame, from `out.0` to `out.1` and `across.0` to `.1`, and its
/// floor's height).
pub struct Terrace {
    pub st: Station,
    pub out: (f32, f32),
    pub across: (f32, f32),
    pub floor: f32,
}

pub fn terrace(l: &Lift) -> Option<Terrace> {
    let v = village::village()?;
    terrace_of(l, &v.structures)
}

fn terrace_of(l: &Lift, structures: &[Structure]) -> Option<Terrace> {
    let st = Station::of(l, 1);
    let r = structures
        .iter()
        .filter(|s| s.kind == Kind::LiftStation)
        .min_by(|a, b| a.center.xz().distance(l.top.xz()).total_cmp(&b.center.xz().distance(l.top.xz())))?;
    let (o, c) = st.local(r.center.xz());
    let wall = o + r.size.x / 2.0;
    let (out, across) = ((wall, wall + TERRACE_DEPTH), (c - r.size.z / 2.0, c + r.size.z / 2.0));
    // Out from the restaurant's floor, or (where the slope rises across it) a little over the
    // highest ground under it: a step up from the floor inside.
    let high = (0..=6)
        .flat_map(|i| (0..=6).map(move |j| (i, j)))
        .map(|(i, j)| {
            let p = st.xz(out.0 + (out.1 - out.0) * i as f32 / 6.0, across.0 + (across.1 - across.0) * j as f32 / 6.0);
            terrain::ground_height(p.x, p.y)
        })
        .fold(f32::MIN, f32::max);
    Some(Terrace { st, out, across, floor: (r.center.y - r.size.y / 2.0 + 0.6).max(high + 0.3) })
}

impl Terrace {
    pub fn at(&self, out: f32, across: f32, up: f32) -> Vec3 {
        let p = self.st.xz(out, across);
        Vec3::new(p.x, self.floor + up, p.y)
    }

    /// The deck chairs on it, in two rows facing out over the valley: their feet and yaws.
    pub fn deck_chairs(&self) -> Vec<(Vec3, f32)> {
        let yaw = facing(self.st.out);
        let mut out = vec![];
        for row in [0.45, 0.8] {
            let o = self.out.0 + TERRACE_DEPTH * row;
            let n = ((self.across.1 - self.across.0) / 1.6) as usize;
            for k in 0..n {
                let c = self.across.0 + 1.0 + k as f32 * 1.6 + if row > 0.5 { 0.6 } else { 0.0 };
                if c < self.across.1 - 0.8 {
                    out.push((self.at(o, c, 0.0), yaw));
                }
            }
        }
        out
    }

    /// The umbrellas, along the terrace by the wall.
    pub fn umbrellas(&self) -> Vec<Vec3> {
        let n = 3;
        (0..n)
            .map(|k| {
                let c = self.across.0 + (self.across.1 - self.across.0) * (k as f32 + 0.5) / n as f32;
                self.at(self.out.0 + 1.6, c, 0.0)
            })
            .collect()
    }
}

/// A quad textured with the `row`th row of the words, on the front of a board: its middle, the way
/// it faces, its width and height.
fn lettered(g: &mut Parts, c: Vec3, face: Vec3, w: f32, h: f32, row: usize) {
    picture(g, c, face, w, h, (row as f32 / 4.0 + 0.03, (row + 1) as f32 / 4.0 - 0.03));
}

/// A quad showing the band `v` (top to bottom) of a texture, on the front of a board.
fn picture(g: &mut Parts, c: Vec3, face: Vec3, w: f32, h: f32, v: (f32, f32)) {
    let right = Vec3::Y.cross(face).normalize() * (w / 2.0);
    let up = Vec3::Y * (h / 2.0);
    let c = c + face * 0.012;
    let (v0, v1) = v;
    let b = &mut g.0;
    let q = [
        b.vert(c - right + up, Vec2::new(0.0, v0)),
        b.vert(c + right + up, Vec2::new(1.0, v0)),
        b.vert(c + right - up, Vec2::new(1.0, v1)),
        b.vert(c - right - up, Vec2::new(0.0, v1)),
    ];
    b.quad(q[0], q[1], q[2], q[3], face);
}

impl Parts {
    /// A solid between four top corners and the four below them (each in the same order round).
    fn prism(&mut self, top: [Vec3; 4], bottom: [Vec3; 4]) {
        let centre = (top.iter().sum::<Vec3>() + bottom.iter().sum::<Vec3>()) / 8.0;
        let g = &mut self.0;
        let mut face = |p: [Vec3; 4]| {
            let mid = (p[0] + p[1] + p[2] + p[3]) / 4.0;
            let uv = [Vec2::ZERO, Vec2::X, Vec2::ONE, Vec2::Y];
            let v: Vec<u32> = p.iter().zip(uv).map(|(&q, t)| g.vert(q, t)).collect();
            g.quad(v[0], v[1], v[2], v[3], mid - centre);
        };
        face(top);
        face(bottom);
        for i in 0..4 {
            let j = (i + 1) % 4;
            face([top[i], top[j], bottom[j], bottom[i]]);
        }
    }

    /// A plate `thick` under its four top corners.
    fn plate(&mut self, top: [Vec3; 4], thick: f32) {
        self.prism(top, top.map(|p| p - Vec3::Y * thick));
    }
}

/// Everything at both stations.
pub fn spawn_stations(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    images: &mut Assets<Image>,
    l: &Lift,
    lp: &CableLoop,
) {
    let Some(v) = village::village() else { return };
    let winter = crate::environment::winter();
    let festive = crate::festive::festive();
    let steel = colour(materials, [0.55, 0.57, 0.60], 0.45, 0.8);
    let frame = colour(materials, [0.62, 0.06, 0.05], 0.5, 0.3);
    let roof = colour(materials, [0.16, 0.17, 0.18], 0.6, 0.4);
    let concrete = colour(materials, [0.50, 0.49, 0.46], 0.9, 0.0);
    let stone = colour(materials, [0.42, 0.40, 0.37], 0.95, 0.0);
    let snow = colour(materials, [0.86, 0.88, 0.92], 0.85, 0.0);
    let planks = colour(materials, [0.40, 0.29, 0.18], 0.8, 0.0);
    let timber = colour(materials, [0.30, 0.18, 0.09], 0.8, 0.0);
    let rubber = colour(materials, [0.03, 0.03, 0.035], 0.7, 0.0);
    let yellow = colour(materials, [0.95, 0.70, 0.05], 0.5, 0.0);
    let belt = colour(materials, [0.05, 0.16, 0.55], 0.6, 0.0);
    let chrome = colour(materials, [0.80, 0.81, 0.83], 0.25, 1.0);
    let white = colour(materials, [0.88, 0.88, 0.86], 0.6, 0.0);
    let red = colour(materials, [0.72, 0.06, 0.05], 0.6, 0.0);
    let deck_top = if winter { snow.clone() } else { planks.clone() };
    let glass = materials.add(StandardMaterial {
        base_color: Color::srgb(0.10, 0.12, 0.14),
        perceptual_roughness: 0.1,
        metallic: 0.2,
        emissive: if festive {
            let [r, g, b] = crate::festive::WINDOW_LIGHT.map(|c| c * crate::festive::WINDOW_GLOW);
            LinearRgba::rgb(r, g, b)
        } else {
            LinearRgba::BLACK
        },
        ..default()
    });
    let lamp = materials.add(StandardMaterial {
        base_color: Color::srgb(0.95, 0.9, 0.8),
        emissive: if festive { LinearRgba::rgb(300.0, 260.0, 200.0) } else { LinearRgba::rgb(0.5, 0.45, 0.4) },
        ..default()
    });
    let letters = images.add(crate::furniture::lettering(&WORDS, 7.0, [0.95, 0.95, 0.92], [0.02, 0.07, 0.28]));
    let sign = materials.add(StandardMaterial {
        base_color: Color::WHITE,
        base_color_texture: Some(letters.clone()),
        perceptual_roughness: 0.5,
        emissive: if festive { LinearRgba::rgb(4.0, 4.0, 4.0) } else { LinearRgba::BLACK },
        emissive_texture: festive.then_some(letters),
        ..default()
    });
    let map = images.add(crate::mesh_util::texture(256, piste_map_picture));
    let map_mat = materials.add(StandardMaterial {
        base_color: Color::WHITE,
        base_color_texture: Some(map.clone()),
        perceptual_roughness: 0.6,
        emissive: if festive { LinearRgba::rgb(2.0, 2.0, 2.0) } else { LinearRgba::BLACK },
        emissive_texture: festive.then_some(map),
        ..default()
    });

    // Every part of one material goes into one mesh.
    let mut by: Vec<(Handle<StandardMaterial>, Parts, bool)> = vec![];
    let mut put = |m: &Handle<StandardMaterial>, shadow: bool| -> usize {
        if let Some(i) = by.iter().position(|(h, _, s)| h == m && *s == shadow) {
            return i;
        }
        by.push((m.clone(), Parts::default(), shadow));
        by.len() - 1
    };
    let [i_steel, i_frame, i_roof, i_concrete, i_stone, i_snow, i_deck, i_timber, i_rubber, i_yellow] =
        [&steel, &frame, &roof, &concrete, &stone, &snow, &deck_top, &timber, &rubber, &yellow].map(|m| put(m, true));
    let [i_belt, i_chrome, i_white, i_red, i_glass, i_sign, i_map, i_planks] =
        [&belt, &chrome, &white, &red, &glass, &sign, &map_mat, &planks].map(|m| put(m, true));
    let i_lamp = put(&lamp, false);

    for end in 0..2 {
        let st = Station::of(l, end);
        let rot = st.rot();
        let d = st.deck;

        // The deck: a slab level with the highest ground under it, on a footing (a stone plinth
        // where the slope falls away), its top packed snow in winter and planks in summer.
        let corners = |o: (f32, f32), a: (f32, f32), up: f32| {
            [st.at(o.0, a.0, up), st.at(o.1, a.0, up), st.at(o.1, a.1, up), st.at(o.0, a.1, up)]
        };
        let footprint = ((DECK_OUT.0, DECK_OUT.1), (-DECK_ACROSS, DECK_ACROSS));
        let low = (0..=8)
            .flat_map(|i| (0..=8).map(move |j| (i, j)))
            .map(|(i, j)| {
                let o = DECK_OUT.0 + (DECK_OUT.1 - DECK_OUT.0) * i as f32 / 8.0;
                let c = DECK_ACROSS * (j as f32 / 4.0 - 1.0);
                st.ground(o, c, 0.0).y
            })
            .fold(f32::MAX, f32::min)
            - 0.5;
        let top = corners(footprint.0, footprint.1, -0.08);
        let body = if end == 1 { i_stone } else { i_concrete };
        by[body].1.prism(top, top.map(|q| q.with_y(low)));
        by[i_deck].1.plate(corners(footprint.0, footprint.1, 0.0), 0.08);
        // Where the plinth stands storeys tall (at the top, on the steep slope) it is the station's
        // building: the drive's machine room and the staff's rooms, rows of windows in its walls.
        let faces = [
            ((DECK_OUT.0, -DECK_ACROSS), (DECK_OUT.1, -DECK_ACROSS), st.v(0.0, -1.0), Vec3::new(1.3, 1.2, 0.1)),
            ((DECK_OUT.0, DECK_ACROSS), (DECK_OUT.1, DECK_ACROSS), st.v(0.0, 1.0), Vec3::new(1.3, 1.2, 0.1)),
            ((DECK_OUT.0, -DECK_ACROSS), (DECK_OUT.0, DECK_ACROSS), st.v(-1.0, 0.0), Vec3::new(0.1, 1.2, 1.3)),
            ((DECK_OUT.1, -DECK_ACROSS), (DECK_OUT.1, DECK_ACROSS), st.v(1.0, 0.0), Vec3::new(0.1, 1.2, 1.3)),
        ];
        for (a, b, n, size) in faces {
            let len = Vec2::new(b.0 - a.0, b.1 - a.1).length();
            let count = (len / 2.6).floor() as usize;
            for k in 0..count {
                let f = (k as f32 + 0.5) / count as f32;
                let (o, c) = (a.0 + (b.0 - a.0) * f, a.1 + (b.1 - a.1) * f);
                let g = st.ground(o, c, 0.0).y;
                let mut up = -2.2;
                while d + up - 0.7 > g + 0.6 {
                    by[i_glass].1.cube(st.at(o, c, up) + n * 0.03, size, rot);
                    up -= 3.2;
                }
            }
        }

        // The terminal: four steel columns and a frame at the eaves, a low gabled roof over the
        // bullwheel, the drive under its ridge and the wheel hung from it.
        let (o0, o1) = TERMINAL_OUT;
        let w = TERMINAL_ACROSS;
        for (o, c) in [(o0 + 0.3, -w + 0.3), (o0 + 0.3, w - 0.3), (o1 - 0.3, -w + 0.3), (o1 - 0.3, w - 0.3)] {
            by[i_frame].1.cube(st.at(o, c, EAVES / 2.0), Vec3::new(0.3, EAVES, 0.3), rot);
        }
        for c in [-w + 0.3, w - 0.3] {
            by[i_frame].1.bar(st.at(o0 + 0.3, c, EAVES - 0.2), st.at(o1 - 0.3, c, EAVES - 0.2), 0.3);
            // Bracing in the back bay.
            by[i_frame].1.bar(st.at(o0 + 0.3, c, 0.3), st.at(o0 + 2.6, c, EAVES - 0.4), 0.14);
        }
        for o in [o0 + 0.3, o1 - 0.3] {
            by[i_frame].1.bar(st.at(o, -w + 0.3, EAVES - 0.2), st.at(o, w - 0.3, EAVES - 0.2), 0.3);
        }
        let ridge = TERMINAL_HEIGHT - 0.15;
        for s in [-1.0f32, 1.0] {
            let plane = [
                st.at(o0 - 0.5, 0.0, ridge),
                st.at(o1 + 0.5, 0.0, ridge),
                st.at(o1 + 0.5, s * (w + 0.6), EAVES - 0.15),
                st.at(o0 - 0.5, s * (w + 0.6), EAVES - 0.15),
            ];
            by[i_roof].1.plate(plane, 0.18);
            if winter {
                by[i_snow].1.plate(plane.map(|q| q + Vec3::Y * 0.16), 0.15);
            }
        }
        let wheel = lp.wheels[end];
        by[i_steel].1.cube(st.at(0.0, 0.0, EAVES - 0.1), Vec3::new(2.0, 0.8, 1.6), rot);
        by[i_steel].1.bar(wheel - Vec3::Y * 0.2, st.at(0.0, 0.0, EAVES - 0.4), 0.32);
        by[i_steel].1.cube(wheel, Vec3::new(0.7, 0.45, 0.7), rot);
        for k in 0..8 {
            let a = TAU * k as f32 / 8.0;
            let rim = wheel + Vec3::new(a.cos(), 0.0, a.sin()) * (super::CABLE_GAP / 2.0 - 0.1);
            by[i_steel].1.bar(wheel, rim, 0.1);
        }
        // Lamps under the roof, over the deck.
        for c in [-2.0, 2.0] {
            by[i_lamp].1.cube(st.at(-1.0, c, EAVES - 0.45), Vec3::new(1.2, 0.08, 0.25), rot);
        }

        // The portal at the front of the deck, its sheaves holding the rope down level.
        for c in [-w + 0.3, w - 0.3] {
            by[i_frame].1.cube(st.at(PORTAL_OUT, c, 2.15), Vec3::new(0.26, 4.3, 0.26), rot);
        }
        by[i_frame].1.bar(st.at(PORTAL_OUT, -w + 0.3, 4.2), st.at(PORTAL_OUT, w - 0.3, 4.2), 0.26);
        let rope = wheel.y - d;
        for c in [-super::CABLE_GAP / 2.0, super::CABLE_GAP / 2.0] {
            by[i_steel].1.bar(st.at(PORTAL_OUT, c, 4.1), st.at(PORTAL_OUT, c, rope + 0.45), 0.12);
            by[i_steel].1.cube(st.at(PORTAL_OUT, c, rope + 0.3), Vec3::new(1.8, 0.22, 0.2), rot);
        }

        // The lift's name over the end of the terminal the people come to.
        let (sign_out, face) = if end == 0 { (o0 - 0.35, -1.0) } else { (o1 + 0.35, 1.0) };
        let face3 = st.v(face, 0.0);
        let c = st.at(sign_out, 0.0, EAVES - 0.75);
        by[i_white].1.cube(c - face3 * 0.05, Vec3::new(0.1, 0.8, 5.4), rot);
        lettered(&mut by[i_sign].1, c, face3, 5.2, 0.7, 0);

        // The operator's glazed booth by the front of the deck, on the side the chairs come down.
        let (bo, bc) = (6.4, -DECK_ACROSS + 0.8);
        by[i_white].1.cube(st.at(bo, bc, 0.55), Vec3::new(3.0, 1.1, 1.4), rot);
        by[i_glass].1.cube(st.at(bo, bc, 1.55), Vec3::new(2.9, 0.9, 1.3), rot);
        by[i_red].1.cube(st.at(bo, bc, 2.15), Vec3::new(3.2, 0.3, 1.6), rot);

        if end == 0 {
            // The loading carpet up to the loading line, and the gates behind it.
            let (a0, a1, c0, c1) = CARPET;
            by[i_rubber].1.plate(corners((a0, a1), (c0, c1), 0.04), 0.06);
            by[i_yellow].1.plate(corners((a1, a1 + 0.25), (c0 - 0.3, c1 + 0.3), 0.05), 0.06);
            let gaps = (GATES.2 - GATES.1) / GATE_LANES as f32;
            for g in 0..=GATE_LANES {
                let c = GATES.1 + gaps * g as f32;
                by[i_chrome].1.cube(st.at(GATES.0, c, 0.5), Vec3::new(0.5, 1.0, 0.16), rot);
                if g < GATE_LANES {
                    // The gate's wand across its lane, shut.
                    by[i_yellow].1.bar(st.at(GATES.0, c + 0.08, 0.75), st.at(GATES.0, c + gaps - 0.12, 0.75), 0.05);
                }
            }
            // A ramp down from the back of the deck to the queue.
            let ramp_low = |c: f32| st.ground(DECK_OUT.0 - 1.6, c, 0.0).y;
            let ramp = [
                st.at(DECK_OUT.0, QUEUE_ACROSS.0, 0.0),
                st.at(DECK_OUT.0, QUEUE_ACROSS.1, 0.0),
                st.ground(DECK_OUT.0 - 1.6, QUEUE_ACROSS.1, 0.0).with_y(ramp_low(QUEUE_ACROSS.1).min(d)),
                st.ground(DECK_OUT.0 - 1.6, QUEUE_ACROSS.0, 0.0).with_y(ramp_low(QUEUE_ACROSS.0).min(d)),
            ];
            by[i_deck].1.prism(ramp, ramp.map(|q| q.with_y(low)));

            // The queue: chrome posts on weighted feet, blue belts between them.
            for row in l.queue_rows() {
                let feet: Vec<Vec3> =
                    row.iter().map(|q| Vec3::new(q.x, terrain::ground_height(q.x, q.y), q.y)).collect();
                for f in &feet {
                    by[i_chrome].1.bar(*f, *f + Vec3::Y * 1.0, 0.06);
                    by[i_chrome].1.cube(*f + Vec3::Y * 0.02, Vec3::new(0.34, 0.04, 0.34), rot);
                }
                for w in feet.windows(2) {
                    by[i_belt].1.bar(w[0] + Vec3::Y * 0.93, w[1] + Vec3::Y * 0.93, 0.05);
                }
            }

            // The ticket hut: boarded walls, a roof over them, its lit window toward the queue, the
            // word over it, a counter under it.
            if let Some(k) = v.structures.iter().find(|s| s.kind == Kind::Kiosk) {
                let (ko, kc) = st.local(k.center.xz());
                let base = k.center.y - k.size.y / 2.0;
                let hut = |o: f32, c: f32, up: f32| {
                    let p = st.xz(ko + o, kc + c);
                    Vec3::new(p.x, base + up, p.y)
                };
                let (hx, hz, h) = (k.size.x / 2.0, k.size.z / 2.0, k.size.y);
                by[i_timber].1.cube(hut(0.0, 0.0, (h - 0.5) / 2.0), Vec3::new(2.0 * hx, h - 0.5, 2.0 * hz), rot);
                for s in [-1.0f32, 1.0] {
                    let plane = [
                        hut(-hx - 0.4, 0.0, h + 0.3),
                        hut(hx + 0.4, 0.0, h + 0.3),
                        hut(hx + 0.4, s * (hz + 0.5), h - 0.55),
                        hut(-hx - 0.4, s * (hz + 0.5), h - 0.55),
                    ];
                    by[i_red].1.plate(plane, 0.12);
                    if winter {
                        by[i_snow].1.plate(plane.map(|q| q + Vec3::Y * 0.12), 0.1);
                    }
                }
                let front = st.v(0.0, 1.0);
                by[i_glass].1.cube(hut(0.0, hz, 1.55), Vec3::new(1.6, 1.0, 0.06), rot);
                by[i_planks].1.cube(hut(0.0, hz + 0.2, 1.0), Vec3::new(1.9, 0.06, 0.45), rot);
                by[i_white].1.cube(hut(0.0, hz + 0.02, h - 0.8), Vec3::new(2.0, 0.34, 0.04), rot);
                lettered(&mut by[i_sign].1, hut(0.0, hz + 0.04, h - 0.8), front, 1.9, 0.3, 1);
            }

            // The piste map on its two legs, a title board over it.
            let (foot, f) = piste_map(l);
            let f3 = Vec3::new(f.x, 0.0, f.y);
            let along = Vec3::Y.cross(f3);
            let r2 = Quat::from_rotation_y(facing(f) + FRAC_PI_2);
            for s in [-1.25, 1.25] {
                by[i_timber].1.bar(foot + along * s - Vec3::Y * 0.3, foot + along * s + Vec3::Y * 2.75, 0.12);
            }
            by[i_timber].1.cube(foot + Vec3::Y * 1.75 - f3 * 0.06, Vec3::new(2.7, 1.9, 0.08), r2);
            picture(&mut by[i_map].1, foot + Vec3::Y * 1.65, f3, 2.4, 1.5, (0.0, 1.0));
            lettered(&mut by[i_sign].1, foot + Vec3::Y * 2.55, f3, 2.4, 0.32, 2);
            by[i_white].1.cube(foot + Vec3::Y * 2.55 - f3 * 0.04, Vec3::new(2.5, 0.38, 0.06), r2);

            // The ski racks, with a few pairs of skis leaning on them.
            for (k, (mid, run)) in ski_racks(l).into_iter().enumerate() {
                let r3 = Vec3::new(run.x, 0.0, run.y);
                let lean = Vec3::new(-run.y, 0.0, run.x);
                for s in [-1.1, 1.1] {
                    by[i_steel].1.bar(mid + r3 * s, mid + r3 * s + Vec3::Y * 1.1, 0.06);
                }
                by[i_steel].1.bar(mid + r3 * -1.1 + Vec3::Y * 1.1, mid + r3 * 1.1 + Vec3::Y * 1.1, 0.06);
                for j in 0..6 {
                    let n = (k * 10 + j) as u32;
                    if rnd(n, 9) < 0.3 {
                        continue;
                    }
                    let at = mid + r3 * (-0.9 + 0.36 * j as f32);
                    let m = [i_red, i_yellow, i_belt, i_white, i_rubber][(rnd(n, 10) * 5.0) as usize % 5];
                    for pair in [-0.05, 0.05] {
                        let foot = at + r3 * pair + lean * 0.45;
                        by[m].1.bar(foot, at + r3 * pair + lean * 0.05 + Vec3::Y * 1.65, 0.07);
                    }
                }
            }
        } else {
            // The unloading ramp, from the side of the deck the chairs come up down to the snow.
            let far = DECK_ACROSS + 6.0;
            let g = |o: f32| st.ground(o, far, 0.0).y;
            let ramp = [
                st.at(0.5, DECK_ACROSS, 0.0),
                st.at(6.5, DECK_ACROSS, 0.0),
                st.ground(6.5, far, 0.0).with_y(g(6.5)),
                st.ground(0.5, far, 0.0).with_y(g(0.5)),
            ];
            let under = ramp.iter().map(|q| q.y).fold(f32::MAX, f32::min).min(st.ground(3.5, DECK_ACROSS + 3.0, 0.0).y);
            by[i_concrete].1.prism(ramp.map(|q| q - Vec3::Y * 0.1), ramp.map(|q| q.with_y(under - 0.5)));
            by[i_deck].1.plate(ramp, 0.1);
            // Where the riders stand up: a yellow line on the deck.
            let (_, _, c0, c1) = CARPET;
            by[i_yellow].1.plate(corners((4.4, 4.65), (c0 - 0.3, c1 + 0.3), 0.03), 0.04);

            // The restaurant's terrace on stilts, a railing round it, deck chairs and umbrellas.
            if let Some(t) = terrace_of(l, &v.structures) {
                let (o0, o1) = t.out;
                let (c0, c1) = t.across;
                let floor = [t.at(o0, c0, 0.0), t.at(o1, c0, 0.0), t.at(o1, c1, 0.0), t.at(o0, c1, 0.0)];
                by[i_planks].1.plate(floor, 0.25);
                if winter {
                    // Swept, but snow along the railing.
                    for (a, b) in [((o1 - 0.6, o1), (c0, c1)), ((o0, o1), (c0, c0 + 0.6)), ((o0, o1), (c1 - 0.6, c1))] {
                        let q =
                            [t.at(a.0, b.0, 0.08), t.at(a.1, b.0, 0.08), t.at(a.1, b.1, 0.08), t.at(a.0, b.1, 0.08)];
                        by[i_snow].1.plate(q, 0.1);
                    }
                }
                let mut o = o0 + 0.3;
                while o <= o1 {
                    for c in [c0 + 0.2, (c0 + c1) / 2.0, c1 - 0.2] {
                        let top = t.at(o, c, -0.25);
                        let p = st.xz(o, c);
                        let g = terrain::ground_height(p.x, p.y);
                        if g < top.y {
                            by[i_timber].1.bar(top.with_y(g - 0.3), top, 0.25);
                        }
                    }
                    o += 2.4;
                }
                // The railing: posts, a top rail and a lower one, open to the wall.
                let edge = [t.at(o0, c0, 0.0), t.at(o1, c0, 0.0), t.at(o1, c1, 0.0), t.at(o0, c1, 0.0)];
                for w in edge.windows(2) {
                    let n = (w[0].distance(w[1]) / 1.5).ceil() as usize;
                    for k in 0..=n {
                        let q = w[0].lerp(w[1], k as f32 / n as f32);
                        by[i_timber].1.bar(q, q + Vec3::Y * 1.0, 0.09);
                    }
                    for h in [0.5, 1.0] {
                        by[i_timber].1.bar(w[0] + Vec3::Y * h, w[1] + Vec3::Y * h, 0.07);
                    }
                }
                for (foot, yaw) in t.deck_chairs() {
                    let r = Quat::from_rotation_y(yaw);
                    // A lounger: a frame low over the floor, the seat, the back raised behind.
                    by[i_white].1.cube(foot + r * Vec3::new(0.1, 0.3, 0.0), Vec3::new(1.2, 0.06, 0.62), r);
                    by[i_white].1.cube(
                        foot + r * Vec3::new(-0.68, 0.55, 0.0),
                        Vec3::new(0.65, 0.06, 0.62),
                        r * Quat::from_rotation_z(-0.9),
                    );
                    for (x, z) in [(-0.45, -0.28), (-0.45, 0.28), (0.6, -0.28), (0.6, 0.28)] {
                        by[i_steel].1.bar(foot + r * Vec3::new(x, 0.0, z), foot + r * Vec3::new(x, 0.3, z), 0.04);
                    }
                    by[i_red].1.cube(foot + r * Vec3::new(0.1, 0.34, 0.0), Vec3::new(1.1, 0.04, 0.56), r);
                }
                for (k, foot) in t.umbrellas().into_iter().enumerate() {
                    by[i_timber].1.bar(foot, foot + Vec3::Y * 2.6, 0.07);
                    let m = if k % 2 == 0 { i_red } else { i_white };
                    let rim = 1.5;
                    for j in 0..8 {
                        let (a, b) = (TAU * j as f32 / 8.0, TAU * (j + 1) as f32 / 8.0);
                        let apex = foot + Vec3::Y * 2.75;
                        let p = |a: f32| foot + Vec3::new(a.cos() * rim, 2.25, a.sin() * rim);
                        let g = &mut by[m].1.0;
                        let (i0, i1, i2) = (g.vert(apex, Vec2::ZERO), g.vert(p(a), Vec2::X), g.vert(p(b), Vec2::Y));
                        g.tri(i0, i1, i2, Vec3::Y);
                        let (i3, i4, i5) =
                            (g.vert(apex - Vec3::Y * 0.01, Vec2::ZERO), g.vert(p(a), Vec2::X), g.vert(p(b), Vec2::Y));
                        g.tri(i3, i4, i5, -Vec3::Y);
                    }
                }
            }
        }
    }
    for (m, parts, shadow) in by {
        if parts.0.idx.is_empty() {
            continue;
        }
        let mesh = parts.mesh(meshes);
        if shadow {
            commands.spawn(rt(mesh, m, Transform::IDENTITY));
        } else {
            commands.spawn((rt(mesh, m, Transform::IDENTITY), NotShadowCaster));
        }
    }

    spawn_queuers(commands, meshes, materials, l, winter);
}

/// The people in the queue: standing, in ski jackets and on skis in winter.
fn spawn_queuers(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    l: &Lift,
    winter: bool,
) {
    let b = crate::people::body();
    let (leg, jacket, head, hat) = (meshes.add(b.leg), meshes.add(b.jacket), meshes.add(b.head), meshes.add(b.hat));
    let mut skis = Parts::default();
    for z in [-0.1, 0.1] {
        skis.cube(Vec3::new(0.05, 0.02, z), Vec3::new(1.7, 0.03, 0.08), Quat::IDENTITY);
        // Poles planted beside them.
        skis.bar(Vec3::new(0.25, 0.0, z * 4.2), Vec3::new(0.08, 0.95, z * 3.0), 0.02);
    }
    let skis = meshes.add(skis.0.build());
    let cloth = |m: &mut Assets<StandardMaterial>, c: [f32; 3]| colour(m, c, 0.6, 0.0);
    let jackets = [[0.80, 0.08, 0.06], [0.05, 0.25, 0.75], [0.95, 0.75, 0.05], [0.02, 0.55, 0.55], [0.75, 0.10, 0.45]]
        .map(|c| cloth(materials, c));
    let trousers = [[0.04, 0.04, 0.05], [0.06, 0.08, 0.18], [0.25, 0.25, 0.27]].map(|c| cloth(materials, c));
    let skin = cloth(materials, [0.80, 0.60, 0.48]);
    let hats = [[0.9, 0.9, 0.9], [0.85, 0.05, 0.05], [0.05, 0.10, 0.35]].map(|c| cloth(materials, c));
    let dark = cloth(materials, [0.04, 0.04, 0.05]);
    for (k, (foot, f)) in queuers(l, winter).into_iter().enumerate() {
        let n = k as u32 + 300;
        let at = Transform::from_translation(foot).with_rotation(Quat::from_rotation_y(facing(f)));
        let coat = jackets[(rnd(n, 20) * 5.0) as usize % 5].clone();
        let legs = trousers[(rnd(n, 21) * 3.0) as usize % 3].clone();
        let cap = hats[(rnd(n, 22) * 3.0) as usize % 3].clone();
        commands.spawn((at, Visibility::default())).with_children(|c| {
            for side in [-1.0f32, 1.0] {
                c.spawn(rt(leg.clone(), legs.clone(), Transform::from_xyz(0.0, 0.9, side * 0.095)));
            }
            c.spawn(rt(jacket.clone(), coat, Transform::IDENTITY));
            c.spawn((rt(head.clone(), skin.clone(), Transform::IDENTITY), NotShadowCaster));
            if winter {
                c.spawn((rt(hat.clone(), cap, Transform::IDENTITY), NotShadowCaster));
                c.spawn((rt(skis.clone(), dark.clone(), Transform::IDENTITY), NotShadowCaster));
            }
        });
    }
}

/// The piste map: the mountain in snow under a blue sky, forest at its foot, the run marked red
/// down it beside the lift's black line, a blue run winding off to one side, a dark frame.
fn piste_map_picture(u: f32, v: f32) -> [f32; 3] {
    if !(0.025..0.975).contains(&u) || !(0.04..0.96).contains(&v) {
        return [0.02, 0.03, 0.08];
    }
    let ridge = 0.22 + 0.10 * (u * 7.0).sin().abs() + 0.05 * (u * 19.0 + 1.0).sin();
    let mut c = if v < ridge {
        let t = v / ridge;
        [0.12 + 0.2 * t, 0.30 + 0.25 * t, 0.75]
    } else if v > 0.78 + 0.04 * (u * 23.0).sin() {
        [0.03, 0.12, 0.04]
    } else {
        let rock = ((u * 31.0 + v * 9.0).sin() * (u * 13.0 - v * 21.0).cos()).max(0.0);
        let k = 0.85 - 0.35 * rock * (1.0 - (v - ridge) * 2.0).max(0.0);
        [k, k, k * 1.04]
    };
    let line = |x0: f32, y0: f32, x1: f32, y1: f32, w: f32| {
        let (dx, dy) = (x1 - x0, y1 - y0);
        let t = (((u - x0) * dx + (v - y0) * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0);
        ((u - x0 - dx * t).powi(2) + (v - y0 - dy * t).powi(2)).sqrt() < w
    };
    if line(0.42, 0.9, 0.55, 0.3, 0.006) {
        c = [0.01, 0.01, 0.01];
    }
    let red_x = 0.6 + 0.03 * (v * 20.0).sin();
    if (u - red_x - (0.9 - v) * 0.2).abs() < 0.012 && (0.3..0.88).contains(&v) {
        c = [0.75, 0.03, 0.02];
    }
    let blue_x = 0.35 + 0.08 * (v * 9.0).sin();
    if (u - blue_x).abs() < 0.01 && (0.35..0.85).contains(&v) {
        c = [0.02, 0.10, 0.65];
    }
    c
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terrain::ground_height;
    use visualization_world::village::{CHAIR_HANG, SEAT_ABOVE_DECK};

    fn lift() -> &'static Lift {
        &village::village().expect("the valley has its village").lift
    }

    fn seg_dist(p: Vec2, a: Vec2, b: Vec2) -> f32 {
        let ab = b - a;
        let t = ((p - a).dot(ab) / ab.length_squared().max(1e-6)).clamp(0.0, 1.0);
        p.distance(a + ab * t)
    }

    /// Over the deck of each station, the chairs come round the bullwheel and through the loading
    /// (or unloading) area with their seats at knee height over it: 0.3 to 0.9 m.
    #[test]
    fn chairs_come_round_the_stations_at_boarding_height() {
        let l = lift();
        let c = CableLoop::of(l);
        let mut over = [0, 0];
        let mut t = 0.0;
        while t < 900.0 {
            for i in 0..c.chairs() {
                let (grip, _) = c.chair_grip(i, t);
                for (end, seen) in over.iter_mut().enumerate() {
                    let st = Station::of(l, end);
                    let (o, a) = st.local(grip.xz());
                    if (DECK_OUT.0..DECK_OUT.1).contains(&o) && a.abs() < DECK_ACROSS {
                        *seen += 1;
                        let seat = grip.y - CHAIR_HANG - st.deck;
                        assert!(
                            (0.3..0.9).contains(&seat),
                            "station {end}: a seat {seat:.2} m over the deck at {o:.1}, {a:.1}"
                        );
                    }
                }
            }
            t += 1.7;
        }
        assert!(over[0] > 50 && over[1] > 50, "chairs seen over the decks: {over:?}");
        assert!((SEAT_ABOVE_DECK - 0.55).abs() < 0.2);
    }

    /// Between the stations the rope holds the chairs well clear of the ground: off the decks a seat
    /// is never under half a metre over the snow, and away from the stations never under two.
    #[test]
    fn between_the_stations_the_chairs_clear_the_ground() {
        let l = lift();
        let c = CableLoop::of(l);
        let len = l.bottom.xz().distance(l.top.xz());
        for p in c.points() {
            let s = (p.xz() - l.bottom.xz()).dot(l.dir());
            let seat = p.y - CHAIR_HANG;
            let g = ground_height(p.x, p.z);
            assert!(seat > g + 0.5, "a seat {:.2} m over the ground {s:.0} m up", seat - g);
            if s > 40.0 && s < len - 40.0 {
                assert!(seat > g + 2.0, "a seat {:.2} m over the ground {s:.0} m up", seat - g);
            }
        }
    }

    /// People wait in the queue's lanes, between its belts, and at the gates; none on the piste or
    /// in a house. The racks, the map and the restaurant's terrace keep off the piste and out of
    /// the houses too, and the terrace has its deck chairs and umbrellas.
    #[test]
    fn people_queue_in_the_lanes_and_the_furniture_stands_clear() {
        let l = lift();
        let v = village::village().unwrap();
        let st = Station::of(l, 0);
        let off_piste = |p: Vec2| seg_dist(p, v.piste.0, v.piste.1) > village::PISTE_HALF_WIDTH + 1.0;
        let q = queuers(l, true);
        assert!(q.len() >= 10, "{} waiting", q.len());
        let belts: Vec<(Vec2, Vec2)> =
            l.queue_rows().iter().flat_map(|r| r.windows(2).map(|w| (w[0], w[1])).collect::<Vec<_>>()).collect();
        for (foot, f) in &q {
            let p = foot.xz();
            assert!(off_piste(p) && !village::indoors(p.x, p.y) || st.local(p).0 > DECK_OUT.0, "someone at {p}");
            let belt = belts.iter().map(|&(a, b)| seg_dist(p, a, b)).fold(f32::MAX, f32::min);
            assert!(belt > 0.35, "someone {belt:.2} m from a belt");
            assert!((f.length() - 1.0).abs() < 1e-3);
            assert!(foot.y >= ground_height(p.x, p.y) - 0.01, "someone in the snow");
        }
        assert!(queuers(l, false).len() < q.len(), "fewer in summer");
        let (map, _) = piste_map(l);
        let racks = ski_racks(l);
        assert_eq!(racks.len(), 2);
        for p in racks.iter().map(|r| r.0).chain([map]) {
            assert!(off_piste(p.xz()) && !village::indoors(p.x, p.z), "{p} is on the piste or in a house");
            let belt = belts.iter().map(|&(a, b)| seg_dist(p.xz(), a, b)).fold(f32::MAX, f32::min);
            assert!(belt > 1.5, "{p} is in the queue");
        }
        let t = terrace(l).expect("the restaurant has a terrace");
        assert!(t.deck_chairs().len() >= 6 && t.umbrellas().len() == 3);
        for (o, c) in [
            (t.out.0 + 0.5, t.across.0),
            (t.out.1, t.across.1),
            ((t.out.0 + t.out.1) / 2.0, (t.across.0 + t.across.1) / 2.0),
        ] {
            let p = t.st.xz(o, c);
            assert!(off_piste(p), "the terrace on the piste at {p}");
            assert!(seg_dist(p, l.bottom.xz(), l.top.xz()) > 4.0, "the terrace on the lift's line");
            assert!(t.floor > ground_height(p.x, p.y) - 0.7, "the terrace is under the ground at {p}");
        }
    }
}
