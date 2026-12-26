//! The valley's animals and birds (`visualization_world::wildlife`): deer, chamois, marmots, a fox,
//! hares, ducks, eagles, choughs and small birds. Where each is and what it is doing is a function of
//! the time there; [`move_wildlife`] puts it there, swings its legs, lowers its head to graze and
//! beats its wings.
//!
//! They are few and small, so each is a handful of low-poly parts, shared by all of its kind, in one
//! material: a palette, with each part's colour picked by its texture coordinates. Past a distance
//! that goes by its size it is not drawn. The drone flies through them.

use crate::mesh_util::{GeoBuilder, texture};
use crate::model::rt;
use crate::people::{ellipsoid, limb};
use crate::terrain;
use bevy::camera::visibility::VisibilityRange;
use bevy::light::NotShadowCaster;
use bevy::prelude::*;
use visualization_world::wildlife::{self as wild, Doing, Kind, Pose};

/// The colours (linear), by [`Hue`].
const PALETTE: [[f32; 3]; 16] = [
    [0.235, 0.092, 0.036],
    [0.125, 0.088, 0.060],
    [0.400, 0.280, 0.170],
    [0.180, 0.105, 0.052],
    [0.052, 0.036, 0.026],
    [0.012, 0.012, 0.014],
    [0.760, 0.740, 0.690],
    [0.400, 0.130, 0.028],
    [0.170, 0.125, 0.080],
    [0.800, 0.480, 0.030],
    [0.110, 0.060, 0.028],
    [0.330, 0.200, 0.085],
    [0.014, 0.085, 0.045],
    [0.230, 0.215, 0.195],
    [0.330, 0.250, 0.150],
    [0.220, 0.180, 0.070],
];

#[derive(Clone, Copy)]
enum Hue {
    RedCoat,
    GreyCoat,
    Pale,
    Chamois,
    DarkBrown,
    Black,
    White,
    Fox,
    Marmot,
    Yellow,
    EagleBrown,
    Golden,
    DrakeGreen,
    Grey,
    Bone,
    Olive,
}

/// Builds a part in several colours.
#[derive(Default)]
struct Paint(GeoBuilder);

impl Paint {
    /// Everything added since `from` is of this colour.
    fn colour(&mut self, from: usize, hue: Hue) {
        let i = hue as usize;
        let uv = Vec2::new((i % 4) as f32 + 0.5, (i / 4) as f32 + 0.5) / 4.0;
        self.0.uv[from..].fill(uv);
    }

    fn ball(&mut self, hue: Hue, at: [f32; 3], radii: [f32; 3], pitch: f32) {
        let from = self.0.pos.len();
        ellipsoid(&mut self.0, at.into(), radii.into(), Quat::from_rotation_z(pitch));
        self.colour(from, hue);
    }

    fn limb(&mut self, hue: Hue, a: [f32; 3], b: [f32; 3], r: f32) {
        let from = self.0.pos.len();
        limb(&mut self.0, a.into(), b.into(), Vec2::splat(r));
        self.colour(from, hue);
    }

    /// A flat piece (a wing, a tail) through `outline`, seen from above and below.
    fn sheet(&mut self, hue: Hue, outline: &[[f32; 3]]) {
        let from = self.0.pos.len();
        for up in [1.0f32, -1.0] {
            let ids: Vec<u32> =
                outline.iter().map(|p| self.0.vert(Vec3::from(*p) + Vec3::Y * 0.002 * up, Vec2::ZERO)).collect();
            for k in 1..ids.len() - 1 {
                self.0.tri(ids[0], ids[k], ids[k + 1], Vec3::Y * up);
            }
        }
        self.colour(from, hue);
    }
}

/// How a part moves.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub enum Part {
    Body,
    /// The neck and head: they go down to graze by this much (rad).
    Head {
        graze: f32,
    },
    /// A leg swings `swing` rad either way, `phase` rad behind the step.
    Leg {
        swing: f32,
        phase: f32,
    },
    /// The left wing (-1) or the right one (1).
    Wing(f32),
}

/// One part of a kind: how it moves, the joint it moves about, and its shape round that joint.
struct Piece {
    part: Part,
    joint: Vec3,
    shape: Paint,
}

fn piece(part: Part, joint: [f32; 3], build: impl FnOnce(&mut Paint)) -> Piece {
    let mut shape = Paint::default();
    build(&mut shape);
    Piece { part, joint: joint.into(), shape }
}

/// Four legs at `x` fore and aft and `z` out, `long` from the hip, each pair of opposite legs in step.
fn legs(out: &mut Vec<Piece>, hue: Hue, hoof: Hue, x: [f32; 2], z: f32, long: f32, thick: f32) {
    use std::f32::consts::PI;
    for (fore, x) in x.into_iter().enumerate() {
        for (side, z) in [-z, z].into_iter().enumerate() {
            let part = Part::Leg { swing: 0.38, phase: if fore == side { 0.0 } else { PI } };
            out.push(piece(part, [x, long, z], |p| {
                p.limb(hue, [0.0, 0.05 * long, 0.0], [0.0, -0.5 * long, 0.0], thick * 1.5);
                p.limb(hue, [0.0, -0.45 * long, 0.0], [0.0, -0.93 * long, 0.0], thick * 0.8);
                p.ball(hoof, [0.01, -0.96 * long, 0.0], [thick * 1.3, 0.04 * long, thick], 0.0);
            }));
        }
    }
}

/// A bird's two wings: the outline of the right one (ahead +x, out +z), its colour and the colour of
/// its tip (from `tip` of the way out).
fn wings(out: &mut Vec<Piece>, hue: Hue, tip: Hue, root: [f32; 3], outline: &[[f32; 2]], tips: &[[f32; 2]]) {
    for side in [-1.0f32, 1.0] {
        out.push(piece(Part::Wing(side), [root[0], root[1], root[2] * side], |p| {
            let at = |o: &[[f32; 2]]| o.iter().map(|q| [q[0], 0.0, q[1] * side]).collect::<Vec<_>>();
            p.sheet(hue, &at(outline));
            p.sheet(tip, &at(tips));
        }));
    }
}

/// The parts of an animal, facing +x, its feet on y = 0; of a bird, about its middle.
fn pieces(kind: Kind, winter: bool) -> Vec<Piece> {
    let mut out = vec![];
    match kind {
        Kind::Stag | Kind::Hind => {
            let coat = if winter { Hue::GreyCoat } else { Hue::RedCoat };
            let k = if kind == Kind::Stag { 1.15 } else { 1.0 };
            let s = |v: [f32; 3]| v.map(|c| c * k);
            out.push(piece(Part::Body, [0.0; 3], |p| {
                p.ball(coat, s([-0.05, 0.92, 0.0]), s([0.68, 0.25, 0.2]), 0.0);
                p.ball(coat, s([0.38, 0.94, 0.0]), s([0.28, 0.27, 0.19]), 0.0);
                p.ball(coat, s([-0.45, 0.95, 0.0]), s([0.28, 0.25, 0.2]), 0.0);
                p.ball(Hue::Pale, s([-0.68, 0.98, 0.0]), s([0.08, 0.15, 0.13]), 0.0);
            }));
            out.push(piece(Part::Head { graze: 2.15 }, s([0.52, 0.98, 0.0]), |p| {
                p.limb(coat, s([-0.12, -0.08, 0.0]), s([0.2, 0.24, 0.0]), 0.15 * k);
                p.limb(coat, s([0.02, 0.06, 0.0]), s([0.36, 0.46, 0.0]), 0.095 * k);
                p.ball(coat, s([0.46, 0.47, 0.0]), s([0.21, 0.095, 0.085]), -0.35);
                p.ball(Hue::Black, s([0.66, 0.4, 0.0]), s([0.03, 0.03, 0.035]), 0.0);
                for z in [-1.0f32, 1.0] {
                    p.ball(coat, s([0.33, 0.57, 0.12 * z]), s([0.03, 0.09, 0.035]), 0.4);
                    if kind == Kind::Stag {
                        // The beam of the antler, and its tines.
                        let beam = [[0.29, 0.54, 0.05], [0.16, 0.85, 0.25], [0.22, 1.15, 0.33]]
                            .map(|q| s([q[0] + 0.07, q[1] + 0.01, q[2] * z]));
                        p.limb(Hue::Bone, beam[0], beam[1], 0.02);
                        p.limb(Hue::Bone, beam[1], beam[2], 0.017);
                        for (q, r) in [
                            ([0.27, 0.6, 0.09], [0.46, 0.72, 0.13]),
                            ([0.17, 0.83, 0.24], [0.36, 0.95, 0.28]),
                            ([0.2, 1.02, 0.3], [0.06, 1.2, 0.4]),
                        ] {
                            p.limb(
                                Hue::Bone,
                                s([q[0] + 0.07, q[1] + 0.01, q[2] * z]),
                                s([r[0] + 0.07, r[1] + 0.01, r[2] * z]),
                                0.013,
                            );
                        }
                    }
                }
            }));
            legs(&mut out, coat, Hue::Black, [0.42 * k, -0.48 * k], 0.12 * k, 0.8 * k, 0.045 * k);
        }
        Kind::Chamois => {
            let coat = if winter { Hue::DarkBrown } else { Hue::Chamois };
            out.push(piece(Part::Body, [0.0; 3], |p| {
                p.ball(coat, [0.0, 0.62, 0.0], [0.5, 0.2, 0.16], 0.0);
                p.ball(coat, [0.27, 0.64, 0.0], [0.22, 0.21, 0.15], 0.0);
                p.ball(Hue::Pale, [-0.46, 0.66, 0.0], [0.07, 0.1, 0.09], 0.0);
                p.ball(Hue::DarkBrown, [-0.02, 0.8, 0.0], [0.42, 0.035, 0.03], 0.0);
            }));
            out.push(piece(Part::Head { graze: 2.0 }, [0.38, 0.7, 0.0], |p| {
                p.limb(coat, [-0.03, -0.04, 0.0], [0.23, 0.32, 0.0], 0.075);
                p.ball(Hue::White, [0.31, 0.34, 0.0], [0.14, 0.065, 0.055], -0.45);
                for z in [-1.0f32, 1.0] {
                    // The dark stripe down the cheek, the ear, and the horn, hooked back.
                    p.ball(Hue::Black, [0.31, 0.35, 0.045 * z], [0.11, 0.022, 0.016], -0.45);
                    p.ball(coat, [0.2, 0.44, 0.075 * z], [0.02, 0.06, 0.022], 0.4);
                    p.limb(Hue::Black, [0.25, 0.4, 0.03 * z], [0.26, 0.58, 0.045 * z], 0.012);
                    p.limb(Hue::Black, [0.26, 0.58, 0.045 * z], [0.2, 0.56, 0.05 * z], 0.01);
                }
            }));
            legs(&mut out, Hue::DarkBrown, Hue::Black, [0.3, -0.34], 0.09, 0.52, 0.034);
        }
        Kind::Fox => {
            out.push(piece(Part::Body, [0.0; 3], |p| {
                p.ball(Hue::Fox, [0.0, 0.33, 0.0], [0.33, 0.1, 0.085], 0.0);
                p.ball(Hue::White, [0.24, 0.29, 0.0], [0.1, 0.07, 0.06], 0.0);
                p.ball(Hue::Fox, [-0.47, 0.29, 0.0], [0.21, 0.065, 0.065], 0.25);
                p.ball(Hue::White, [-0.66, 0.24, 0.0], [0.07, 0.045, 0.045], 0.25);
            }));
            out.push(piece(Part::Head { graze: 0.9 }, [0.28, 0.37, 0.0], |p| {
                p.limb(Hue::Fox, [-0.04, -0.02, 0.0], [0.08, 0.07, 0.0], 0.06);
                p.ball(Hue::Fox, [0.13, 0.09, 0.0], [0.085, 0.06, 0.06], 0.0);
                p.ball(Hue::White, [0.2, 0.06, 0.0], [0.075, 0.025, 0.027], -0.15);
                p.ball(Hue::Black, [0.27, 0.055, 0.0], [0.014, 0.014, 0.014], 0.0);
                for z in [-1.0f32, 1.0] {
                    p.ball(Hue::Black, [0.09, 0.17, 0.04 * z], [0.015, 0.05, 0.024], 0.1);
                }
            }));
            legs(&mut out, Hue::Black, Hue::Black, [0.2, -0.22], 0.05, 0.29, 0.02);
        }
        Kind::Hare => {
            let (coat, chest) = if winter { (Hue::White, Hue::White) } else { (Hue::Marmot, Hue::Pale) };
            out.push(piece(Part::Body, [0.0; 3], |p| {
                p.ball(coat, [-0.03, 0.17, 0.0], [0.2, 0.11, 0.085], 0.15);
                p.ball(coat, [-0.13, 0.13, 0.0], [0.12, 0.12, 0.1], 0.0);
                p.ball(chest, [-0.25, 0.14, 0.0], [0.035, 0.035, 0.03], 0.0);
                for z in [-0.06f32, 0.06] {
                    p.ball(coat, [-0.08, 0.025, z], [0.11, 0.025, 0.025], 0.0);
                    p.limb(coat, [0.12, 0.14, z * 0.7], [0.14, 0.02, z * 0.7], 0.02);
                }
            }));
            out.push(piece(Part::Head { graze: 0.8 }, [0.14, 0.23, 0.0], |p| {
                p.ball(coat, [0.05, 0.05, 0.0], [0.075, 0.055, 0.05], -0.1);
                for z in [-0.025f32, 0.025] {
                    p.ball(coat, [0.0, 0.16, z], [0.018, 0.085, 0.02], 0.2);
                    p.ball(Hue::Black, [-0.015, 0.235, z], [0.012, 0.02, 0.014], 0.2);
                }
            }));
        }
        Kind::Marmot => out.push(piece(Part::Body, [0.0; 3], |p| {
            p.ball(Hue::Marmot, [0.0, 0.13, 0.0], [0.25, 0.115, 0.115], 0.0);
            p.ball(Hue::Marmot, [0.24, 0.19, 0.0], [0.09, 0.07, 0.065], 0.0);
            p.ball(Hue::Pale, [0.32, 0.17, 0.0], [0.03, 0.035, 0.04], 0.0);
            p.ball(Hue::DarkBrown, [-0.31, 0.1, 0.0], [0.11, 0.035, 0.035], 0.1);
            for (x, z) in [(0.13, 0.08), (0.13, -0.08), (-0.14, 0.09), (-0.14, -0.09)] {
                p.ball(Hue::DarkBrown, [x, 0.035, z], [0.05, 0.035, 0.028], 0.0);
            }
        })),
        Kind::Duck => out.push(piece(Part::Body, [0.0; 3], |p| {
            p.ball(Hue::Grey, [0.0, 0.05, 0.0], [0.22, 0.09, 0.1], 0.0);
            p.ball(Hue::DarkBrown, [0.15, 0.06, 0.0], [0.09, 0.08, 0.085], 0.0);
            p.ball(Hue::Black, [-0.21, 0.09, 0.0], [0.08, 0.03, 0.045], -0.3);
            p.limb(Hue::DrakeGreen, [0.17, 0.09, 0.0], [0.2, 0.21, 0.0], 0.032);
            p.ball(Hue::DrakeGreen, [0.22, 0.235, 0.0], [0.055, 0.042, 0.038], 0.0);
            p.ball(Hue::Yellow, [0.295, 0.222, 0.0], [0.04, 0.01, 0.02], -0.1);
        })),
        Kind::Eagle => {
            out.push(piece(Part::Body, [0.0; 3], |p| {
                p.ball(Hue::EagleBrown, [0.0, 0.0, 0.0], [0.33, 0.1, 0.1], 0.0);
                p.ball(Hue::Golden, [0.33, 0.03, 0.0], [0.1, 0.06, 0.055], 0.0);
                p.ball(Hue::Yellow, [0.44, 0.02, 0.0], [0.035, 0.022, 0.016], -0.4);
                p.sheet(
                    Hue::EagleBrown,
                    &[
                        [-0.22, 0.0, 0.06],
                        [-0.6, 0.0, 0.18],
                        [-0.64, 0.0, 0.0],
                        [-0.6, 0.0, -0.18],
                        [-0.22, 0.0, -0.06],
                    ],
                );
            }));
            let whole = [[0.2, 0.0], [0.27, 0.4], [0.2, 0.75], [-0.2, 0.75], [-0.25, 0.4], [-0.2, 0.0]];
            let tips = [[0.2, 0.75], [0.1, 1.02], [-0.02, 1.08], [-0.12, 1.02], [-0.2, 0.75]];
            wings(&mut out, Hue::EagleBrown, Hue::DarkBrown, [0.02, 0.04, 0.05], &whole, &tips);
        }
        Kind::Chough => {
            out.push(piece(Part::Body, [0.0; 3], |p| {
                p.ball(Hue::Black, [0.0, 0.0, 0.0], [0.14, 0.045, 0.045], 0.0);
                p.ball(Hue::Black, [0.14, 0.015, 0.0], [0.045, 0.032, 0.03], 0.0);
                p.ball(Hue::Yellow, [0.2, 0.01, 0.0], [0.025, 0.009, 0.008], -0.15);
                p.sheet(
                    Hue::Black,
                    &[[-0.1, 0.0, 0.025], [-0.28, 0.0, 0.05], [-0.28, 0.0, -0.05], [-0.1, 0.0, -0.025]],
                );
            }));
            let whole = [[0.09, 0.0], [0.12, 0.18], [0.03, 0.38], [-0.03, 0.38], [-0.09, 0.18], [-0.09, 0.0]];
            wings(&mut out, Hue::Black, Hue::Black, [0.02, 0.02, 0.02], &whole, &whole[1..5]);
        }
        Kind::Finch => {
            out.push(piece(Part::Body, [0.0; 3], |p| {
                p.ball(Hue::Olive, [0.0, 0.0, 0.0], [0.06, 0.026, 0.025], 0.0);
                p.ball(Hue::Yellow, [0.01, -0.01, 0.0], [0.045, 0.02, 0.02], 0.0);
                p.ball(Hue::Olive, [0.058, 0.01, 0.0], [0.022, 0.019, 0.018], 0.0);
                p.sheet(
                    Hue::DarkBrown,
                    &[[-0.04, 0.0, 0.01], [-0.11, 0.0, 0.022], [-0.11, 0.0, -0.022], [-0.04, 0.0, -0.01]],
                );
            }));
            let whole = [[0.035, 0.0], [0.035, 0.07], [-0.01, 0.125], [-0.04, 0.06], [-0.035, 0.0]];
            wings(&mut out, Hue::Olive, Hue::DarkBrown, [0.01, 0.01, 0.012], &whole, &whole[1..4]);
        }
    }
    out
}

/// A marmot's mound of trodden earth round its burrow at `at`, in the world's frame, with the dark
/// hole in its side.
fn burrow(at: Vec2) -> Mesh {
    const RINGS: usize = 6;
    const SEGS: usize = 20;
    let mut p = Paint::default();
    let place = |r: usize, k: usize| {
        let d = Vec2::from_angle(k as f32 / SEGS as f32 * std::f32::consts::TAU) * r as f32 / RINGS as f32;
        let q = at + d * wild::MOUND.0;
        let sunk = if r == RINGS { 1.5 } else { 0.0 };
        Vec3::new(q.x, terrain::ground_height(q.x, q.y) + wild::mound(q.distance(at)) - sunk, q.y)
    };
    for r in 0..RINGS {
        for k in 0..SEGS {
            let ids = [(r, k), (r, k + 1), (r + 1, k + 1), (r + 1, k)].map(|(r, k)| p.0.vert(place(r, k), Vec2::ZERO));
            p.0.quad(ids[0], ids[1], ids[2], ids[3], Vec3::Y);
        }
    }
    p.colour(0, Hue::DarkBrown);
    let side = place(4, 3);
    p.ball(Hue::Black, side.into(), [0.2, 0.12, 0.2], 0.0);
    for k in 0..5 {
        let stone = place(3 + k % 3, 4 * k + 1);
        p.ball(Hue::Grey, stone.into(), [0.16, 0.09, 0.12], 0.0);
    }
    p.0.build()
}

/// Past this distance (m) one is not drawn: it would be less than a pixel or two.
fn seen_to(kind: Kind) -> f32 {
    match kind {
        Kind::Stag | Kind::Hind | Kind::Eagle => 900.0,
        Kind::Chamois => 700.0,
        Kind::Fox | Kind::Chough => 450.0,
        Kind::Marmot | Kind::Hare | Kind::Duck => 300.0,
        Kind::Finch => 200.0,
    }
}

/// A creature, by its place in `visualization_world::wildlife::wildlife()`.
#[derive(Component)]
pub struct Creature(usize);

/// Where a creature stands, and how it leans.
pub fn stance(kind: Kind, p: &Pose) -> Transform {
    // A marmot that looks about sits up on its haunches.
    let up = match (kind, p.doing) {
        (Kind::Marmot, Doing::Stand { down }) => 1.15 * (1.0 - down),
        _ => 0.0,
    };
    let sits = Vec3::new(-0.2 * (1.0 - up.cos()), 0.19 * up.sin(), 0.0);
    let turn = Quat::from_rotation_y(p.yaw);
    Transform::from_translation(p.pos + turn * sits)
        .with_rotation(turn * Quat::from_rotation_z(p.pitch + up) * Quat::from_rotation_x(p.bank))
}

/// How a part is turned about its joint.
pub fn turned(part: Part, doing: Doing) -> Quat {
    match (part, doing) {
        (Part::Head { graze }, Doing::Stand { down }) => Quat::from_rotation_z(-graze * down),
        (Part::Leg { swing, phase }, Doing::Walk { step }) => Quat::from_rotation_z(swing * (step + phase).sin()),
        // Rolled about the way it flies, the wing's end goes up.
        (Part::Wing(side), Doing::Fly { wings }) => Quat::from_rotation_x(-side * wings),
        _ => Quat::IDENTITY,
    }
}

pub fn spawn_wildlife(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    images: &mut Assets<Image>,
) {
    let all = wild::wildlife();
    if all.is_empty() {
        return;
    }
    let palette = images.add(texture(64, |u, v| PALETTE[(v * 4.0) as usize * 4 + (u * 4.0) as usize]));
    let coat = materials.add(StandardMaterial {
        base_color_texture: Some(palette),
        perceptual_roughness: 0.85,
        reflectance: 0.3,
        ..default()
    });
    for at in all.iter().filter_map(|c| c.burrow) {
        commands.spawn((Name::new("burrow"), rt(meshes.add(burrow(at)), coat.clone(), Transform::IDENTITY)));
    }
    let winter = crate::environment::winter();
    for kind in Kind::ALL {
        let parts: Vec<(Part, Vec3, Handle<Mesh>)> =
            pieces(kind, winter).into_iter().map(|p| (p.part, p.joint, meshes.add(p.shape.0.build()))).collect();
        for (i, _) in all.iter().enumerate().filter(|(_, c)| c.kind == kind) {
            commands
                .spawn((Creature(i), Name::new("wildlife"), Transform::default(), Visibility::default()))
                .with_children(|c| {
                    for (part, joint, mesh) in &parts {
                        let mut e = c.spawn((
                            rt(mesh.clone(), coat.clone(), Transform::from_translation(*joint)),
                            *part,
                            VisibilityRange::abrupt(0.0, seen_to(kind)),
                        ));
                        // A bird's shadow is too far below it to see.
                        if kind.flies() {
                            e.insert(NotShadowCaster);
                        }
                    }
                });
        }
    }
}

/// Puts the animals and birds where they are now.
pub fn move_wildlife(
    time: Res<Time>,
    mut creatures: Query<(&Creature, &mut Transform, &Children)>,
    mut parts: Query<(&Part, &mut Transform), Without<Creature>>,
) {
    if creatures.is_empty() {
        return;
    }
    let (all, t) = (wild::wildlife(), time.elapsed_secs());
    for (c, mut at, children) in &mut creatures {
        let creature = &all[c.0];
        let pose = creature.at(t);
        *at = stance(creature.kind, &pose);
        for &child in children {
            if let Ok((part, mut p)) = parts.get_mut(child) {
                p.rotation = turned(*part, pose.doing);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The lowest and the highest point, and how far it reaches across (z), of a kind that is `doing`.
    fn size(kind: Kind, winter: bool, doing: Doing) -> (f32, f32, f32) {
        let (mut lo, mut hi, mut wide) = (f32::MAX, f32::MIN, 0.0f32);
        for p in pieces(kind, winter) {
            for v in &p.shape.0.pos {
                let q = p.joint + turned(p.part, doing) * *v;
                (lo, hi, wide) = (lo.min(q.y), hi.max(q.y), wide.max(2.0 * q.z.abs()));
            }
        }
        (lo, hi, wide)
    }

    #[test]
    fn the_animals_stand_on_their_feet_and_are_the_right_size() {
        for winter in [false, true] {
            for (kind, tall) in [
                (Kind::Stag, 2.2..2.7),
                (Kind::Hind, 1.5..1.8),
                (Kind::Chamois, 1.1..1.35),
                (Kind::Fox, 0.5..0.65),
                (Kind::Hare, 0.42..0.55),
                (Kind::Marmot, 0.22..0.3),
            ] {
                let (lo, hi, _) = size(kind, winter, Doing::Stand { down: 0.0 });
                assert!(lo.abs() < 0.03, "{kind:?}'s feet are at {lo:.2} m");
                assert!(tall.contains(&hi), "{kind:?} is {hi:.2} m tall");
            }
        }
    }

    #[test]
    fn a_grazing_animals_mouth_is_at_the_grass() {
        for kind in [Kind::Stag, Kind::Hind, Kind::Chamois] {
            let mut lowest = f32::MAX;
            for p in pieces(kind, false).iter().filter(|p| matches!(p.part, Part::Head { .. })) {
                for v in &p.shape.0.pos {
                    lowest = lowest.min((p.joint + turned(p.part, Doing::Stand { down: 1.0 }) * *v).y);
                }
            }
            assert!((-0.05..0.25).contains(&lowest), "{kind:?}'s mouth is {lowest:.2} m up");
        }
    }

    #[test]
    fn wings_span_what_they_should_and_beat_together() {
        for (kind, span) in [(Kind::Eagle, 2.0..2.4), (Kind::Chough, 0.7..0.9), (Kind::Finch, 0.22..0.32)] {
            let (_, _, wide) = size(kind, false, Doing::Fly { wings: 0.0 });
            assert!(span.contains(&wide), "{kind:?} spans {wide:.2} m");
        }
        for side in [-1.0, 1.0] {
            let tip = turned(Part::Wing(side), Doing::Fly { wings: 0.5 }) * Vec3::Z * side;
            assert!(tip.y > 0.4, "both wings go up");
        }
    }

    /// A bird that turns right has its right wing down.
    #[test]
    fn a_bird_leans_into_its_turn() {
        let p = Pose { pos: Vec3::ZERO, yaw: 0.0, pitch: 0.0, bank: 0.5, doing: Doing::Fly { wings: 0.0 } };
        assert!((stance(Kind::Eagle, &p).rotation * Vec3::Z).y < -0.4);
    }
}
