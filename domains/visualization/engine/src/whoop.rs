//! The BETAFPV Air65 II, from the manufacturer's product pictures: a one-piece plastic frame of
//! four thin rings, each with a motor on three struts under it, the flight controller's bare board
//! set as a diamond between them, a cage of a canopy that holds the camera, and the battery slung
//! under the board.
//!
//! The motors and the props are where `simulation_aircraft::air65` has them, and it rests on the
//! height that the flight model says. The other sizes are read off the pictures, scaled by the
//! 31 mm props. Everything here is in millimetres, about the CG (x right, y up, -z ahead).

use crate::prop::Prop;
use crate::smallparts::SmallParts;
use bevy::prelude::*;
use simulation_aircraft::air65::{BOTTOM, DUCT_RADIUS, LAYOUT, MOTOR_Y, PROP_RADIUS};
use std::collections::BTreeMap;
use std::f32::consts::{FRAC_PI_2, FRAC_PI_4, TAU};

/// The eye of the nose camera's view (m), which is the camera's lens, and how far it looks up.
pub const EYE: Vec3 = Vec3::new(0.0, 0.012, -0.022);
pub const CAMERA_TILT: f32 = 20.0 * TAU / 360.0;

/// Gemfan's 1219S: 31 mm across, a pitch of 1.9 cm.
pub const PROP: Prop = Prop { radius: PROP_RADIUS, hub: 0.0023, pitch: 0.019, chord: 0.0062, blades: 3 };

/// The bell's top (m): the prop turns above it.
pub const BELL_TOP: f32 = 0.0013;

/// What a part is made of.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Kind {
    /// The frame's and the canopy's grey plastic.
    Frame,
    /// Rubber, wires, screws and the camera's body.
    Black,
    /// The circuit boards' faces, their edges and their pads, and the chips on them.
    Board,
    BoardEdge,
    Pad,
    Chip,
    /// The motors' bells and shafts, and their windings.
    Silver,
    Copper,
    /// The battery's plug and its wires.
    White,
    Blue,
    Red,
    /// The battery's printed wrap.
    Label,
    Glass,
    /// The prop's hub: clear, smoky plastic.
    Smoke,
}

/// The parts made of each kind of stuff.
#[derive(Default)]
struct Parts(BTreeMap<Kind, SmallParts>);

impl Parts {
    fn of(&mut self, kind: Kind) -> &mut SmallParts {
        self.0.entry(kind).or_default()
    }

    fn build(self) -> Vec<(Kind, Mesh)> {
        self.0.into_iter().map(|(k, p)| (k, p.build())).collect()
    }
}

// The rings: their inside, their outside, and how high they stand (mm).
const RING_INSIDE: f32 = PROP_RADIUS * 1000.0 + 0.7;
const RING_OUTSIDE: f32 = DUCT_RADIUS * 1000.0;
const RING_LOW: f32 = 1.0;
const RING_TOP: f32 = 5.0;
/// The middle of the ring's wall.
const RING: f32 = RING_INSIDE + 0.8;
/// The plate under each motor.
const MOUNT_LOW: f32 = -5.9;
const MOUNT_TOP: f32 = -4.7;
/// The flight controller's board: a square turned 45 degrees, half its side, its underside, and
/// how far out its mounting holes are.
const BOARD_HALF: f32 = 12.6;
const BOARD_LOW: f32 = -2.6;
const BOARD_TOP: f32 = -1.6;
const HOLE: f32 = 18.2;
/// The holes: ahead, left and behind (`3-point mounting`).
const HOLES: [Vec3; 3] = [Vec3::new(0.0, 0.0, -HOLE), Vec3::new(-HOLE, 0.0, 0.0), Vec3::new(0.0, 0.0, HOLE)];

/// Everything that doesn't turn, in metres.
pub fn body() -> Vec<(Kind, Mesh)> {
    let mut p = Parts::default();
    for (x, z, ..) in LAYOUT {
        duct(&mut p, 1000.0 * Vec3::new(x, 0.0, z));
    }
    braces(&mut p);
    board(&mut p);
    battery(&mut p);
    camera(&mut p);
    canopy(&mut p);
    antenna(&mut p);
    p.build()
}

/// A point `r` from the motor at `m`, at `degrees` from straight out to the side (towards the
/// nearer end of the whoop), at height `y`: the four corners mirror each other.
fn round_motor(m: Vec3, r: f32, degrees: f32, y: f32) -> Vec3 {
    let (s, c) = degrees.to_radians().sin_cos();
    m + Vec3::new(m.x.signum() * r * c, y, m.z.signum() * r * s)
}

/// The struts from a motor to its ring: one to the outer corner, one towards the battery and one
/// towards the motor beside it.
const STRUTS: [f32; 3] = [54.0, 174.0, 294.0];

/// A ring round the prop, with its motor's plate, struts, and the parts of the motor that stand
/// still.
fn duct(p: &mut Parts, m: Vec3) {
    let at = Transform::from_translation(m);
    let r = RING_INSIDE;
    // A thin wall that opens out to a rounded lip at the top.
    let wall = [
        (r + 0.1, RING_LOW),
        (r + 0.9, RING_LOW),
        (r + 1.1, 2.6),
        (RING_OUTSIDE - 0.1, 4.0),
        (RING_OUTSIDE, 4.6),
        (r + 1.3, RING_TOP),
        (r + 0.8, RING_TOP),
        (r + 0.4, 4.5),
        (r + 0.1, 3.4),
        (r, 2.4),
        (r + 0.1, RING_LOW),
    ];
    p.of(Kind::Frame).turned(at, 72, &wall);
    let plate = [(1.5, MOUNT_LOW), (3.7, MOUNT_LOW), (3.7, MOUNT_TOP), (1.5, MOUNT_TOP), (1.5, MOUNT_LOW)];
    p.of(Kind::Frame).turned(at, 24, &plate);
    for a in STRUTS {
        let lobe = Transform::from_translation(round_motor(m, 3.6, a, MOUNT_LOW));
        p.of(Kind::Frame).cylinder(lobe, 16, 1.7, MOUNT_TOP - MOUNT_LOW);
        let screw = Transform::from_translation(round_motor(m, 3.6, a, MOUNT_LOW - 0.35));
        p.of(Kind::Black).cylinder(screw, 12, 1.0, 0.5);
        // Low and flat from the plate, then up to the ring, leaning a little to one side.
        let strut = [(3.8, 0.0, -5.2), (8.5, 7.0, -4.9), (13.2, 5.0, -2.6), (RING, 0.0, RING_LOW + 0.6)]
            .map(|(r, lean, y)| round_motor(m, r, a + lean, y));
        p.of(Kind::Frame).rod(&strut, Vec2::new(0.6, 0.75), Vec3::Y);
    }
    // A small foot under the outer strut.
    let foot = [(RING - 0.3, RING_LOW + 0.6), (RING + 0.2, -1.4), (RING - 1.0, -3.6)]
        .map(|(r, y)| round_motor(m, r, STRUTS[0], y));
    p.of(Kind::Frame).rod(&foot, Vec2::new(0.9, 0.5), m.with_y(0.0).normalize());

    // The motor's own board and its stator: nine copper windings round a core, seen through the
    // bell's windows.
    let on = |y: f32| Transform::from_translation(m + Vec3::Y * y);
    p.of(Kind::BoardEdge).cylinder(on(MOUNT_TOP), 24, 4.0, 0.5);
    p.of(Kind::Black).cylinder(on(MOUNT_TOP + 0.5), 24, 3.6, 0.4);
    p.of(Kind::Black).cylinder(on(-3.6), 16, 1.4, 4.2);
    for i in 0..9 {
        let turn = Quat::from_rotation_y(i as f32 / 9.0 * TAU);
        let coil = Transform::from_translation(m + turn * Vec3::X * 2.4 + Vec3::Y * -1.6).with_rotation(turn);
        p.of(Kind::Copper).block(coil, Vec3::new(1.6, 3.0, 0.9));
    }
    // Its three wires, side by side, from a sleeve on the motor to the board.
    let inward = -m.with_y(0.0).normalize();
    let across = inward.cross(Vec3::Y);
    let sleeve = Transform::from_translation(m + inward * 5.0 + Vec3::Y * -3.9)
        .with_rotation(Quat::from_rotation_arc(Vec3::X, inward));
    p.of(Kind::Black).block(sleeve, Vec3::new(2.8, 1.3, 3.6));
    for i in [-1.0, 0.0, 1.0] {
        let wire = [(6.0, -3.9), (11.0, -4.3), (16.0, -3.8), (20.5, BOARD_LOW)]
            .map(|(r, y)| m + inward * r + across * i * 1.05 + Vec3::Y * y);
        p.of(Kind::Black).rod(&wire, Vec2::splat(0.48), Vec3::Y);
    }
}

/// What joins the rings: a brace between each two, the rails and straps that hold the battery,
/// and the posts that the board stands on.
fn braces(p: &mut Parts) {
    let m = 1000.0 * LAYOUT[0].0;
    let (near, far) = {
        // Where the strut towards the battery, and the one towards the next motor, meet the ring.
        let q = round_motor(Vec3::new(m, 0.0, m), RING, STRUTS[1], 0.0);
        (q.x, q.z)
    };
    let frame = p.of(Kind::Frame);
    let half = Vec2::new(0.6, 1.3);
    let y = 2.6;
    for s in [-1.0, 1.0] {
        // Ahead and behind, then left and right.
        let ends = [(-near, far), (0.0, far + 1.6), (near, far)];
        frame.rod(&ends.map(|(a, b)| Vec3::new(a, y, s * b)), half, Vec3::Y);
        frame.rod(&ends.map(|(a, b)| Vec3::new(s * b, y, a)), half, Vec3::Y);
        // A rail along each side of the battery.
        let rail = [
            Vec3::new(s * near, 1.6, -far),
            Vec3::new(s * 7.6, -2.6, -17.0),
            Vec3::new(s * 8.0, -4.6, -7.0),
            Vec3::new(s * 8.0, -4.6, 7.0),
            Vec3::new(s * 7.6, -2.6, 17.0),
            Vec3::new(s * near, 1.6, far),
        ];
        frame.rod(&rail, Vec2::new(0.6, 0.7), Vec3::Y);
        // The straps under it, which the whoop rests on.
        let low = 1000.0 * BOTTOM + 0.35;
        let strap = [
            Vec3::new(-8.0, -4.6, s * 6.5),
            Vec3::new(-7.0, -8.0, s * 6.5),
            Vec3::new(-6.2, low, s * 6.5),
            Vec3::new(0.0, low, s * 6.5),
            Vec3::new(6.2, low, s * 6.5),
            Vec3::new(7.0, -8.0, s * 6.5),
            Vec3::new(8.0, -4.6, s * 6.5),
        ];
        frame.rod(&strap, Vec2::new(0.35, 1.0), Vec3::Z);
    }
    for hole in HOLES {
        let out = hole.normalize();
        frame.cylinder(Transform::from_translation(hole + Vec3::Y * -5.0), 20, 2.3, 0.9);
        frame.cylinder(Transform::from_translation(hole + Vec3::Y * -4.2), 14, 1.1, 5.0);
        let arm = [out * (far + 1.4) + Vec3::Y * 1.8, out * 23.0 + Vec3::Y * -2.8, out * 19.0 + Vec3::Y * -4.6];
        frame.rod(&arm, Vec2::new(0.8, 0.6), Vec3::Y);
    }
}

/// A square with its corners cut, turned `turn` about Y.
fn cut_square(half: f32, cut: f32, turn: f32) -> Vec<Vec2> {
    let (a, b) = (half, half - cut);
    [(a, -b), (a, b), (b, a), (-b, a), (-a, b), (-a, -b), (-b, -a), (b, -a)]
        .map(|(x, z)| Vec2::from_angle(turn).rotate(Vec2::new(x, z)))
        .to_vec()
}

/// A number from 0 to 1 that looks random, the same each time.
fn scatter(i: u32) -> f32 {
    let h = (i.wrapping_add(17)).wrapping_mul(0x9E37_79B1);
    ((h ^ (h >> 15)).wrapping_mul(0x85EB_CA6B) >> 16) as f32 / 65535.0
}

/// The flight controller: a bare board with its chips on both faces, on rubber at its three holes.
fn board(p: &mut Parts) {
    let low = Transform::from_xyz(0.0, BOARD_LOW, 0.0);
    let thick = BOARD_TOP - BOARD_LOW;
    p.of(Kind::BoardEdge).plate(low, &cut_square(BOARD_HALF, 2.0, FRAC_PI_4), thick);
    // The black faces stand a hair off the edge's green.
    let face = cut_square(BOARD_HALF - 0.08, 2.0, FRAC_PI_4);
    p.of(Kind::Board).plate(Transform::from_xyz(0.0, BOARD_TOP, 0.0), &face, 0.06);
    p.of(Kind::Board).plate(Transform::from_xyz(0.0, BOARD_LOW - 0.06, 0.0), &face, 0.06);
    for hole in HOLES {
        let at = |y: f32| Transform::from_translation(hole + Vec3::Y * y);
        let ear = [(1.3, 0.0), (2.5, 0.0), (2.5, thick), (1.3, thick), (1.3, 0.0)];
        p.of(Kind::BoardEdge).turned(at(BOARD_LOW), 20, &ear);
        // The neck between the ear and the board.
        let neck = Transform::from_translation(hole * 0.87 + Vec3::Y * 0.5 * (BOARD_LOW + BOARD_TOP));
        p.of(Kind::BoardEdge).block(neck, Vec3::new(3.6, thick - 0.02, 3.6));
        // The rubber, in its groove, and the screw's head on the canopy's foot.
        for (y, r) in [(BOARD_LOW - 1.1, 2.0), (BOARD_TOP, 2.0)] {
            let bead = [(1.2, 0.0), (r - 0.4, 0.0), (r, 0.4), (r, 0.7), (r - 0.4, 1.1), (1.2, 1.1)];
            p.of(Kind::Black).turned(at(y), 20, &bead);
        }
        p.of(Kind::Black).turned(
            at(0.6),
            18,
            &[(0.0, 0.0), (1.6, 0.0), (1.6, 0.5), (1.1, 0.95), (0.6, 0.95), (0.4, 0.5), (0.0, 0.5)],
        );
    }

    // The board's own directions: along its sides.
    let turn = Quat::from_rotation_y(FRAC_PI_4);
    let mut put = |kind: Kind, x: f32, z: f32, size: Vec3, top: bool| {
        let y = if top { BOARD_TOP + 0.05 + 0.5 * size.y } else { BOARD_LOW - 0.05 - 0.5 * size.y };
        p.of(kind).block(Transform::from_translation(turn * Vec3::new(x, y, z)).with_rotation(turn), size);
    };
    // The big chips: the processor, the four motor drivers' transistors, the video transmitter, the
    // receiver, the gyro.
    let chips = [
        (0.4, 1.6, 6.4, 6.4, 0.8),
        (-7.6, 1.8, 4.2, 4.2, 0.7),
        (6.9, -4.2, 3.6, 4.6, 0.8),
        (-1.2, -6.8, 5.2, 4.0, 0.7),
        (-7.4, -5.0, 3.0, 3.0, 0.9),
        (7.4, 3.4, 2.8, 2.8, 0.7),
        (1.8, 8.4, 4.8, 2.8, 0.6),
        (-5.6, 8.2, 3.0, 3.0, 0.7),
    ];
    for (x, z, w, d, h) in chips {
        put(Kind::Chip, x, z, Vec3::new(w, h, d), true);
        put(Kind::Chip, -x, z, Vec3::new(w, 0.9 * h, d), false);
    }
    // The motors' solder pads by the sides, three to a motor.
    for side in 0..4 {
        for k in [-1.0, 0.0, 1.0] {
            let q = Vec2::from_angle(side as f32 * FRAC_PI_2).rotate(Vec2::new(BOARD_HALF - 0.9, 1.5 * k));
            put(Kind::Pad, q.x, q.y, Vec3::new(1.0, 0.08, 1.0), true);
            put(Kind::Pad, q.x, q.y, Vec3::new(1.0, 0.08, 1.0), false);
        }
    }
    // Resistors and capacitors, in the room that the chips leave.
    for i in 0..170 {
        let at = |k: u32| (scatter(3 * i + k) - 0.5) * 2.0 * (BOARD_HALF - 1.8);
        let (x, z) = (at(0), at(1));
        let clear = |(cx, cz, w, d, _): &(f32, f32, f32, f32, f32)| {
            (x - cx).abs() > 0.5 * w + 0.45 || (z - cz).abs() > 0.5 * d + 0.45
        };
        if !chips.iter().all(clear) {
            continue;
        }
        let across = scatter(3 * i + 2);
        let size = if across > 0.5 { Vec3::new(0.7, 0.32, 0.38) } else { Vec3::new(0.38, 0.32, 0.7) };
        put(if across.fract() * 10.0 % 1.0 > 0.45 { Kind::Pad } else { Kind::Chip }, x, z, size, true);
    }
}

/// The battery in its straps, its black end cap, and the plug and wires at the back.
fn battery(p: &mut Parts) {
    let low = 1000.0 * BOTTOM + 0.7;
    let (top, front, back) = (-4.9, -28.0, 26.0);
    let y = 0.5 * (low + top);
    let along = |z0: f32, z1: f32| Transform::from_xyz(0.0, y, 0.5 * (z0 + z1));
    p.of(Kind::Label).block(along(front, back), Vec3::new(11.2, top - low, back - front));
    // The wrap is printed on the top and the underside; the sides and the ends are black.
    p.of(Kind::Black).block(along(front - 0.1, back), Vec3::new(11.4, top - low - 0.5, back - front));
    p.of(Kind::Black).block(along(back, back + 6.5), Vec3::new(11.5, top - low + 0.3, 6.5));
    let plug = back + 6.5;
    p.of(Kind::White).block(Transform::from_xyz(0.0, y, plug + 2.0), Vec3::new(5.2, 4.4, 4.0));
    p.of(Kind::White).block(Transform::from_xyz(0.0, y, plug + 5.6), Vec3::new(7.2, 5.2, 3.4));
    // The pigtail loops up from the board's back and down to the plug, between the rear rings.
    for (kind, x) in [(Kind::Blue, -1.1), (Kind::Red, 1.1)] {
        let loop_ = [
            Vec3::new(5.5 + x, BOARD_TOP, 9.0),
            Vec3::new(4.6 + x, 4.6, 12.5),
            Vec3::new(2.6 + x, 7.4, 19.5),
            Vec3::new(1.0 + x, 5.6, 29.0),
            Vec3::new(x, -1.5, 37.0),
            Vec3::new(x, y + 1.6, plug + 6.0),
        ];
        p.of(kind).rod(&loop_, Vec2::splat(0.75), Vec3::X);
    }
}

/// Where the camera is: its Y axis looks out of the lens, from the back of its barrel.
fn camera_at() -> Transform {
    let look = Quat::from_rotation_x(CAMERA_TILT) * Vec3::NEG_Z;
    Transform::from_translation(1000.0 * EYE - look * (LENS + 0.2))
        .with_rotation(Quat::from_rotation_x(CAMERA_TILT - FRAC_PI_2))
}

/// The camera's length, to the front of its lens.
const LENS: f32 = 7.6;

fn camera(p: &mut Parts) {
    let at = camera_at();
    p.of(Kind::Black).block(at * Transform::from_xyz(0.0, 0.9, 0.0), Vec3::new(8.4, 1.8, 8.4));
    // The barrel, its focus ring, and the hollow that the lens sits in.
    let barrel = [
        (0.0, 1.8),
        (4.2, 1.8),
        (4.2, 4.2),
        (4.6, 4.4),
        (4.6, 6.9),
        (4.2, 7.3),
        (3.3, 7.3),
        (2.5, 6.4),
        (2.5, 6.0),
        (0.0, 6.0),
    ];
    p.of(Kind::Black).turned(at, 36, &barrel);
    let dome = [(2.45, 6.1), (2.2, 6.7), (1.6, 7.2), (0.8, 7.5), (0.0, LENS)];
    p.of(Kind::Glass).turned(at, 24, &dome);
    // Its circuit board, behind it.
    let back = |y: f32| at * Transform::from_xyz(0.0, y, 0.0);
    p.of(Kind::BoardEdge).block(back(-0.7), Vec3::new(9.4, 0.8, 9.4));
    p.of(Kind::Board).block(back(-0.7), Vec3::new(9.2, 0.92, 9.2));
    for (x, z, w, d) in [(-1.8, 1.4, 3.4, 3.4), (2.6, -1.8, 2.0, 2.6), (2.2, 2.6, 1.4, 1.4), (-2.6, -2.8, 2.2, 1.2)] {
        p.of(Kind::Chip).block(at * Transform::from_xyz(x, -1.5, z), Vec3::new(w, 0.7, d));
    }
    for i in 0..4 {
        p.of(Kind::Pad).block(at * Transform::from_xyz(-3.0 + 2.0 * i as f32, -1.2, 4.0), Vec3::new(1.1, 0.12, 0.9));
    }
}

/// The canopy: a hoop round the camera, and ribs from it to the board's three holes.
fn canopy(p: &mut Parts) {
    let at = camera_at();
    let frame = p.of(Kind::Frame);
    let hoop = [(4.75, 2.2), (5.9, 2.2), (6.1, 2.8), (6.1, 5.0), (5.7, 5.5), (4.75, 5.5), (4.75, 2.2)];
    frame.turned(at, 40, &hoop);
    // A point on the hoop, `degrees` round from its right side towards its top.
    let on = |degrees: f32| {
        let (s, c) = degrees.to_radians().sin_cos();
        at * Vec3::new(5.4 * c, 3.8, 5.4 * s)
    };
    let foot = |hole: Vec3| hole + Vec3::Y * 0.2;
    for hole in HOLES {
        let washer = [(1.1, -0.5), (2.4, -0.5), (2.4, 0.4), (1.1, 0.4), (1.1, -0.5)];
        frame.turned(Transform::from_translation(foot(hole)), 20, &washer);
    }
    let strap = Vec2::new(1.45, 0.55);
    for s in [-1.0, 1.0] {
        // Down to the hole ahead.
        let angle = if s < 0.0 { 235.0 } else { 305.0 };
        let shin = [on(angle), Vec3::new(s * 2.8, 2.6, -17.4), foot(HOLES[0]) + Vec3::X * s * 1.5];
        frame.rod(&shin, Vec2::new(0.8, 0.7), Vec3::Z);
        // Over the top and down to the hole behind.
        let angle = if s < 0.0 { 125.0 } else { 55.0 };
        let over = [
            on(angle),
            Vec3::new(s * 4.4, 17.0, -9.5),
            Vec3::new(s * 5.2, 14.6, -1.0),
            Vec3::new(s * 4.4, 7.6, 8.0),
            Vec3::new(s * 2.6, 1.6, 15.0),
            foot(HOLES[2]) + Vec3::new(s * 1.2, 0.0, -1.2),
        ];
        frame.rod(&over, strap, Vec3::Y);
        // Down the side: to the hole on the left, and round to the rib behind on the right.
        let side = if s < 0.0 {
            [on(180.0), Vec3::new(-8.0, 7.6, -11.0), Vec3::new(-11.5, 3.0, -5.0), foot(HOLES[1]) + Vec3::X * 1.6]
        } else {
            [on(0.0), Vec3::new(8.2, 7.4, -10.0), Vec3::new(8.4, 7.2, -2.0), Vec3::new(4.7, 8.6, 7.0)]
        };
        frame.rod(&side, strap, Vec3::Y);
    }
    // The bridge between the two ribs, over the camera's board.
    let bridge = [Vec3::new(-4.4, 17.0, -9.5), Vec3::new(0.0, 17.8, -9.9), Vec3::new(4.4, 17.0, -9.5)];
    frame.rod(&bridge, strap, Vec3::Y);
}

/// The video aerial, a sleeved wire that leans back over the tail, and the receiver's fine one.
fn antenna(p: &mut Parts) {
    let mast = [Vec3::new(-2.0, BOARD_TOP, 10.0), Vec3::new(-2.6, 7.0, 13.0), Vec3::new(-4.2, 21.0, 21.0)];
    p.of(Kind::Black).rod(&mast, Vec2::splat(0.7), Vec3::X);
    let tip = [mast[2], mast[2] + Vec3::new(-0.4, 3.2, 1.9)];
    p.of(Kind::Silver).rod(&tip, Vec2::splat(0.3), Vec3::X);
    let fine = [Vec3::new(4.0, -0.9, -9.0), Vec3::new(-1.0, 0.4, -3.0), Vec3::new(-8.5, -0.8, 5.0)];
    p.of(Kind::Red).rod(&fine, Vec2::splat(0.22), Vec3::Y);
}

/// What turns with the prop, but its blades: the motor's bell, with its windowed copper top, the
/// shaft, and the prop's hub. In metres, about the prop's centre, as the motor's axis has it
/// (thrusting towards -Z).
pub fn rotor() -> Vec<(Kind, Mesh)> {
    let mut p = Parts::default();
    let at =
        Transform::from_rotation(Quat::from_rotation_x(-FRAC_PI_2)) * Transform::from_xyz(0.0, -1000.0 * MOTOR_Y, 0.0);
    let top = 1000.0 * BELL_TOP;
    let bell = [(3.7, -3.7), (4.1, -3.7), (4.1, top - 0.7), (3.7, top - 0.7), (3.7, -3.7)];
    p.of(Kind::Silver).turned(at, 36, &bell);
    let rim = [(3.4, top - 0.7), (4.1, top - 0.7), (4.1, top - 0.3), (3.8, top), (3.4, top), (3.4, top - 0.7)];
    p.of(Kind::Copper).turned(at, 36, &rim);
    p.of(Kind::Copper).cylinder(at * Transform::from_xyz(0.0, top - 0.7, 0.0), 20, 1.2, 0.7);
    for i in 0..5 {
        let turn = Transform::from_rotation(Quat::from_rotation_y(i as f32 / 5.0 * TAU));
        p.of(Kind::Copper).block(at * turn * Transform::from_xyz(2.3, top - 0.38, 0.0), Vec3::new(2.4, 0.6, 0.7));
    }
    p.of(Kind::Silver).cylinder(at * Transform::from_xyz(0.0, top, 0.0), 12, 0.5, 5.9);
    let r = 1000.0 * PROP.hub;
    let hub = [(0.6, top + 0.3), (r, top + 0.3), (r, 6.4), (r - 0.3, 6.8), (0.6, 6.8), (0.6, top + 0.3)];
    p.of(Kind::Smoke).turned(at, 24, &hub);
    p.build()
}

/// The battery's wrap: lime green, with black and yellow shards across it.
pub fn label() -> Image {
    crate::mesh_util::texture(256, |u, v| {
        // Straight-edged bands at a slant, one set across the other. The wrap is five times as long
        // (u) as it is wide.
        let band = |a: f32, b: f32, k: f32| 1.0 - 4.0 * ((u * a + v * b + k).rem_euclid(1.0) - 0.5).abs();
        let shard = 0.6 * band(5.0, 1.0, 0.1) + 0.5 * band(-3.0, 1.0, 0.35) + 0.3 * band(9.0, -1.0, 0.0);
        if shard > 0.5 {
            [0.012, 0.016, 0.012]
        } else if shard < -0.35 {
            [0.62, 0.70, 0.02]
        } else {
            [0.16, 0.52, 0.04]
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prop::tests::points;

    fn of(parts: &[(Kind, Mesh)], kind: Kind) -> Vec<Vec3> {
        parts.iter().filter(|(k, _)| *k == kind).flat_map(|(_, m)| points(m)).collect()
    }

    /// The rings are open: they clear the props and each other, stand no taller than a few
    /// millimetres, and nothing but the struts closes them below.
    #[test]
    fn the_ducts_are_thin_rings_that_clear_the_props_and_each_other() {
        let frame = of(&body(), Kind::Frame);
        let (x, z, ..) = LAYOUT[0];
        let from_motor = |p: &Vec3| Vec2::new(p.x - x, p.z - z).length();
        // At the prop's height there is nothing inside the ring.
        let inside = frame.iter().filter(|p| p.y > 0.0015 && p.y < 0.006).map(from_motor).fold(1.0, f32::min);
        assert!(inside > PROP_RADIUS + 0.0004, "the prop hits the frame {inside} m out");
        assert!(RING_OUTSIDE < 1000.0 * x, "the rings run into each other");
        const { assert!(RING_TOP - RING_LOW < 5.0, "a pipe, not a ring") };
        // The rings are joined up: the frame crosses the middle, ahead, behind, left and right.
        for (a, b) in [(0.0, 1.0), (0.0, -1.0), (1.0, 0.0), (-1.0, 0.0)] {
            let d = Vec3::new(a, 0.0, b);
            assert!(frame.iter().any(|p| p.dot(d) > 0.02 && (*p - d * p.dot(d)).with_y(0.0).length() < 0.002));
        }
    }

    /// What you see touch a wall is what the physics touches it with.
    #[test]
    fn the_rings_reach_as_far_as_the_flight_models_ducts() {
        use simulation_aircraft::air65::ARM;
        let out = of(&body(), Kind::Frame).iter().map(|p| p.x.abs()).fold(0.0, f32::max);
        let duct = ARM + DUCT_RADIUS;
        assert!((out - duct).abs() < 0.00003, "the rings reach {out} m, the ducts {duct} m");
    }

    #[test]
    fn it_rests_where_the_flight_model_says_and_fits_under_its_top() {
        let all: Vec<Vec3> = body().iter().flat_map(|(_, m)| points(m)).collect();
        let low = all.iter().map(|p| p.y).fold(1.0, f32::min);
        assert!((low - BOTTOM).abs() < 0.0003, "it rests on {low}");
        let canopy = of(&body(), Kind::Frame).iter().map(|p| p.y).fold(0.0, f32::max);
        assert!((canopy - simulation_aircraft::air65::TOP).abs() < 0.004, "the canopy's top is at {canopy}");
    }

    /// The nose camera's view is out of the camera that you see: its lens is at the eye, and
    /// nothing of the whoop is just ahead of it.
    #[test]
    fn the_view_looks_out_of_the_lens() {
        let body = body();
        let look = Quat::from_rotation_x(CAMERA_TILT) * Vec3::NEG_Z;
        assert!(look.y > 0.2, "the camera looks up");
        let glass = of(&body, Kind::Glass).iter().map(|p| p.distance(EYE)).fold(1.0, f32::min);
        assert!(glass < 0.0005, "the lens is {glass} m from the eye");
        for p in body.iter().flat_map(|(_, m)| points(m)) {
            let d = p - EYE;
            assert!(d.dot(look) < 0.0002 || d.normalize().dot(look) < 0.75, "{p} is in the picture");
        }
    }

    #[test]
    fn the_prop_turns_on_top_of_the_motor() {
        let low = points(&crate::prop::blades(&PROP, 1.0)).iter().map(|p| p.z).fold(0.0, f32::max);
        assert!(MOTOR_Y - low > BELL_TOP, "the blades cut into the bell");
        let hub = of(&rotor(), Kind::Smoke);
        let (above, below) = hub.iter().fold((0.0f32, 0.0f32), |(a, b), p| (a.min(p.z), b.max(p.z)));
        assert!(above < -0.001 && below > low, "the hub holds the blades: {above} to {below}");
    }
}
