//! The clubhouse: a chalet beside the airfield that a small quadcopter can fly in. It has a great room
//! open to the roof, a kitchen and a boot room that make a loop with it, and stairs up to a gallery with
//! a bunk room and a den.
//!
//! It is made of boxes ([`Part`]) and of things that are not ([`Prop`]), and there is one list of them: the renderer draws them
//! (`visualization_engine::clubhouse`) and the physics hits them ([`obstacles`]), so what a drone hits is
//! what the pilot sees. The boxes are in the clubhouse's own frame: x east and z south from its middle, y
//! up from the floor of the ground storey. It stands square to the world's axes.

use crate::terrain::{self, Building, Look, Roof};
use glam::{Quat, Vec2, Vec3};
use simulation_physics::{Obstacle, Shape, Start};
use std::sync::OnceLock;

/// The middle of the clubhouse (x, z), and half its footprint (m).
pub const MIDDLE: Vec2 = Vec2::new(30.0, 75.0);
pub const HALF: Vec2 = Vec2::new(9.0, 6.0);
/// The outer walls, and the ones between the rooms (m).
const WALL: f32 = 0.3;
const PARTITION: f32 = 0.14;
/// The ceiling of the low rooms, the floor of the gallery over it, and the ceiling of the rooms up there
/// (m). The great room and the gallery have none: they are open to the boards under the roof.
const LOW: f32 = 2.7;
pub const GALLERY: f32 = 2.95;
const HIGH: f32 = 5.2;
/// The eaves and the ridge, and the pitch of the roof between them (degrees).
pub const EAVES: f32 = 5.5;
pub const RIDGE: f32 = 9.25;
pub const PITCH: f32 = 32.0;
/// The great room's east wall, which carries the gallery's edge, and the wall between the gallery's
/// passage and its rooms (x).
const EAST: f32 = 1.0;
pub const PASSAGE: f32 = 3.2;
/// How deep the terrace in front of the open door is (m).
const TERRACE: f32 = 2.6;
/// How thick a rug is (m).
const RUG: f32 = 0.008;
/// The floor is this much over the highest ground under it (m): over the grass too.
const STEP: f32 = 0.25;
/// The open terrace door in the north wall: from and to (x), and its head (m).
const DOOR: (f32, f32) = (-5.2, -2.8);
const DOOR_HEAD: f32 = 2.3;

/// The boards under the roof: how thick they are, and how far under the roof's face (m, upright).
const BOARDS: f32 = 0.2;
const UNDER_ROOF: f32 = 0.06;

/// What a part is made of, for the renderer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Finish {
    /// White lime plaster: the walls between the rooms.
    Plaster,
    /// Old dark boards off a barn: the outer walls inside, the chimney breast.
    Barn,
    /// Boards of pine: the ceilings.
    Pine,
    /// Floorboards of oak.
    Floor,
    /// Hewn beams, posts and rails.
    Timber,
    /// Oak furniture.
    Wood,
    /// A wall of field stones.
    Stone,
    /// Pale travertine.
    Hearth,
    /// A white worktop with grey veins.
    Marble,
    /// Painted kitchen fronts: sage.
    Paint,
    /// The fridge, the tap.
    Steel,
    /// Black iron: the firebox, the ovens, lanterns.
    Iron,
    /// Handles.
    Brass,
    /// Upholstery and blankets: a red plaid, and two plain cloths.
    Red,
    Grey,
    Blue,
    /// Knobbly cream wool.
    Wool,
    /// Bed linen, lampshades.
    Linen,
    /// A red and white check.
    Gingham,
    /// Rows of books.
    Books,
    /// Woven willow, green leaves, and linen with a lamp behind it.
    Wicker,
    Leaf,
    Shade,
    /// A picture on a wall, by its number (of [`PICTURES`]).
    Art(u8),
    /// Window panes: they let the light through.
    Glass,
    /// A lit lamp, and the embers.
    Lit,
    Fire,
}

/// How many pictures there are.
pub const PICTURES: u8 = 8;

/// A box of the clubhouse, in its own frame.
#[derive(Clone, Copy, Debug)]
pub struct Part {
    pub lo: Vec3,
    pub hi: Vec3,
    pub finish: Finish,
    /// It is in a drone's way (a window's frame is not, which is in line with its pane).
    pub solid: bool,
    /// How it is turned about its middle, round the x axis (radians): the boards and rafters of the roof.
    pub pitch: f32,
}

impl Part {
    pub fn middle(&self) -> Vec3 {
        0.5 * (self.lo + self.hi)
    }

    /// The turn from its own frame to the clubhouse's.
    pub fn turn(&self) -> Quat {
        Quat::from_rotation_x(self.pitch)
    }

    /// `v` in the frame it is square to.
    fn own(&self, v: Vec3) -> Vec3 {
        if self.pitch == 0.0 { v } else { self.turn().inverse() * v }
    }

    /// Whether `p` is in it, or within `margin` of it.
    pub fn contains(&self, p: Vec3, margin: f32) -> bool {
        self.own(p - self.middle()).abs().cmplt(0.5 * (self.hi - self.lo) + margin).all()
    }

    /// How far along `dir` a line from `from` meets it, and the way out of the face it meets there.
    /// A line that starts inside does not meet it.
    pub fn met_by(&self, from: Vec3, dir: Vec3) -> Option<(f32, Vec3)> {
        let (from, dir, half) = (self.own(from - self.middle()), self.own(dir), 0.5 * (self.hi - self.lo));
        let inv = dir.recip();
        let (a, b) = ((-half - from) * inv, (half - from) * inv);
        let (near, far) = (a.min(b), a.max(b));
        let t = near.max_element();
        if !(t >= 0.0 && t <= far.min_element()) {
            return None;
        }
        let axis = near.max_position();
        let mut out = Vec3::ZERO;
        out[axis] = -dir[axis].signum();
        Some((t, if self.pitch == 0.0 { out } else { self.turn() * out }))
    }

    /// The upright boxes that are in a drone's way where it is: itself, or steps up its slope.
    fn steps(&self) -> Vec<(Vec3, Vec3)> {
        if self.pitch == 0.0 {
            return vec![(self.lo, self.hi)];
        }
        let (turn, middle, half) = (self.turn(), self.middle(), 0.5 * (self.hi - self.lo));
        // The wide boards in fine steps, a rafter in coarser ones.
        let step = if half.x > 0.5 { 0.14 } else { 0.28 };
        let n = (2.0 * half.z / step).ceil() as usize;
        (0..n)
            .map(|k| {
                let at = |k: usize| half.z * (2.0 * k as f32 / n as f32 - 1.0);
                let ends = [(-half.y, at(k)), (half.y, at(k)), (-half.y, at(k + 1)), (half.y, at(k + 1))]
                    .map(|(y, z)| middle + turn * Vec3::new(0.0, y, z));
                let (lo, hi) =
                    (ends.into_iter().reduce(Vec3::min).unwrap(), ends.into_iter().reduce(Vec3::max).unwrap());
                (lo - Vec3::X * half.x, hi + Vec3::X * half.x)
            })
            .collect()
    }
}

/// A thing in the rooms that is no box.
#[derive(Clone, Copy, Debug)]
pub struct Prop {
    pub kind: PropKind,
    /// The middle of its foot (a shade's: of its rim), and how it is turned.
    pub at: Vec3,
    pub turn: Quat,
    /// How wide, high and deep it is (m).
    pub size: Vec3,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PropKind {
    /// A linen lampshade with its lamp in it.
    Shade,
    Cushion(Finish),
    /// A wicker basket of firewood.
    Basket,
    /// The logs in the fire.
    Logs,
    /// An iron lantern with a candle.
    Lantern,
    Bowl(Finish),
    Mug,
    /// A few books, one on another.
    BookPile,
    /// A jug of green branches.
    Vase,
    /// A stool with a cushion on it.
    Stool,
    /// A kitchen tap.
    Tap,
    /// A cutting board that leans on the wall.
    Board,
}

impl Prop {
    /// Whether it is in a drone's way: what is as big as a drone is.
    pub fn solid(&self) -> bool {
        use PropKind::*;
        matches!(self.kind, Shade | Basket | Lantern | Vase | Stool) || self.size.min_element() > 0.14
    }
}

/// A lamp, or the fire.
#[derive(Clone, Copy, Debug)]
pub struct Lamp {
    pub at: Vec3,
    /// Its light, 1 for a ceiling lamp of a low room.
    pub power: f32,
    pub fire: bool,
}

pub struct Clubhouse {
    /// The middle of the floor of the ground storey, in the world.
    pub origin: Vec3,
    pub parts: Vec<Part>,
    pub props: Vec<Prop>,
    pub lamps: Vec<Lamp>,
}

/// The Christmas tree in the corner of the great room, in winter: its foot, its height and the reach of
/// its lowest branches.
pub const TREE: (Vec3, f32, f32) = (Vec3::new(-7.75, 0.0, 4.75), 2.4, 0.7);

/// The clubhouse of the Alpine Valley; none in another place.
pub fn clubhouse() -> Option<&'static Clubhouse> {
    static ONE: OnceLock<Option<Clubhouse>> = OnceLock::new();
    ONE.get_or_init(|| terrain::alpine().then(build)).as_ref()
}

/// Where the pilot stands in the great room, and which way they look, as the scene `clubhouse` starts:
/// toward the open door.
pub fn stand() -> Option<Start> {
    clubhouse().map(|c| Start { pos: c.origin + Vec3::new(-2.6, 0.0, 4.7), heading: 0.0 })
}

/// Whether `p` is in one of the rooms.
pub fn indoors(p: Vec3) -> bool {
    clubhouse().is_some_and(|c| {
        let at = p - c.origin;
        at.x.abs() < HALF.x - WALL && at.z.abs() < HALF.y - WALL && (-0.1..ceiling(at.x, at.z)).contains(&at.y)
    })
}

/// How high the rooms are at (x, z) of the clubhouse's own frame, up to the ceiling or the boards under
/// the roof.
pub fn ceiling(x: f32, z: f32) -> f32 {
    if x < PASSAGE + 0.5 * PARTITION { slope(z) - BOARDS / PITCH.to_radians().cos() } else { HIGH }
}

/// How high the top of the boards under the roof is.
fn slope(z: f32) -> f32 {
    EAVES + (HALF.y - z.abs()) * PITCH.to_radians().tan() - UNDER_ROOF
}

/// The floor of the ground storey at (x, z), if that is in the clubhouse: it lies over the land.
pub fn floor(x: f32, z: f32) -> Option<f32> {
    let at = (Vec2::new(x, z) - MIDDLE).abs();
    if at.x > HALF.x || at.y > HALF.y {
        return None;
    }
    clubhouse().map(|c| c.origin.y)
}

/// How much the clubhouse keeps the trees, the grass and the rocks away from (x, z), 0 to 1.
pub fn clearing(x: f32, z: f32) -> f32 {
    let far = ((Vec2::new(x, z) - MIDDLE).abs() - HALF).max(Vec2::ZERO).length();
    if far < 14.0 && terrain::alpine() { ((14.0 - far) / 6.0).min(1.0) } else { 0.0 }
}

/// Whether the clubhouse or its terrace covers the ground at (x, z).
pub fn covers(x: f32, z: f32) -> bool {
    let at = Vec2::new(x, z) - MIDDLE;
    let on = |lo: Vec2, hi: Vec2| at.cmpge(lo - 0.3).all() && at.cmple(hi + 0.3).all();
    terrain::alpine()
        && (on(-HALF, HALF) || on(Vec2::new(DOOR.0 - 1.0, -HALF.y - TERRACE), Vec2::new(DOOR.1 + 1.0, 0.0)))
}

/// The nearest part that a line of `far` m from `from` along `dir` (unit, in the world) meets, and how
/// far along that is, with the way out of it there.
pub fn first_met(parts: &[Part], from: Vec3, dir: Vec3, far: f32) -> Option<(usize, f32, Vec3)> {
    let mut first = None;
    let mut near = far;
    for (i, p) in parts.iter().enumerate() {
        if let Some((t, out)) = p.met_by(from, dir)
            && t < near
        {
            near = t;
            first = Some((i, t, out));
        }
    }
    first
}

/// Where a camera that wants to be at `to` to look at `from` can be: this side of what is between them
/// in the clubhouse.
pub fn in_sight(from: Vec3, to: Vec3) -> Vec3 {
    let Some(c) = clubhouse().filter(|_| indoors(from)) else { return to };
    let (dir, far) = (to - from).normalize_and_length();
    const CLEAR: f32 = 0.06;
    match c
        .parts
        .iter()
        .filter(|p| p.solid)
        .filter_map(|p| p.met_by(from - c.origin, dir))
        .map(|m| m.0)
        .reduce(f32::min)
    {
        Some(t) if t < far + CLEAR => from + dir * (t - CLEAR).max(0.0),
        _ => to,
    }
}

/// The clubhouse as a building of the valley: what the maps draw, and what stops the lamps outside.
/// ([`terrain::obstacles`] takes its parts, not its box.)
pub fn building() -> Option<Building> {
    clubhouse().map(|c| Building {
        center: c.origin + Vec3::Y * 0.5 * RIDGE,
        size: Vec3::new(2.0 * HALF.x, RIDGE, 2.0 * HALF.y),
        yaw: 0.0,
        roof: Roof::Other,
        look: Look::Chalet,
    })
}

/// Whether `b` is the clubhouse.
pub fn is_it(b: &Building) -> bool {
    building().is_some_and(|c| c.center == b.center)
}

/// What a drone can hit of it: its solid parts, its roof, and in winter the tree.
pub fn obstacles() -> Vec<Obstacle> {
    let Some(c) = clubhouse() else { return vec![] };
    let block = |lo: Vec3, hi: Vec3| {
        let (lo, hi) = (lo + c.origin, hi + c.origin);
        let half = 0.5 * Vec2::new(hi.x - lo.x, hi.z - lo.z);
        let shape = Shape::Block { half, yaw: 0.0 };
        Obstacle { pos: 0.5 * (lo + hi), radius: half.length(), top: hi.y, bottom: lo.y, shape }
    };
    let mut all: Vec<Obstacle> =
        c.parts.iter().filter(|p| p.solid).flat_map(Part::steps).map(|(lo, hi)| block(lo, hi)).collect();
    all.extend(c.props.iter().filter(|p| p.solid()).map(|p| {
        let pos = c.origin + p.at;
        let radius = 0.5 * p.size.x.max(p.size.z);
        Obstacle { pos, radius, top: pos.y + p.size.y, bottom: pos.y, shape: Shape::Solid }
    }));
    // The roof over the rooms that have a ceiling, in steps up to the ridge.
    const STEPS: usize = 6;
    let step = (RIDGE - EAVES) / STEPS as f32;
    for k in 0..STEPS {
        let (lo, wide) = (EAVES + k as f32 * step, HALF.y * (1.0 - (k as f32 + 0.5) / STEPS as f32));
        all.push(block(Vec3::new(PASSAGE + PARTITION, lo, -wide), Vec3::new(HALF.x, lo + step, wide)));
    }
    if crate::environment::winter() {
        let (foot, height, reach) = TREE;
        let pos = c.origin + foot;
        all.push(Obstacle { pos, radius: reach, top: pos.y + height, bottom: pos.y - 0.1, shape: Shape::Conifer });
    }
    all
}

/// The parts as they are put up.
#[derive(Default)]
struct Builder {
    parts: Vec<Part>,
    props: Vec<Prop>,
    lamps: Vec<Lamp>,
}

/// An opening in a wall: from and to along it, its sill and its head.
#[derive(Clone, Copy)]
struct Opening {
    along: (f32, f32),
    sill: f32,
    head: f32,
    /// A window; else a doorway, which is open.
    glazed: bool,
}

fn window(a: f32, b: f32, sill: f32, head: f32) -> Opening {
    Opening { along: (a, b), sill, head, glazed: true }
}

fn doorway(a: f32, b: f32, head: f32) -> Opening {
    Opening { along: (a, b), sill: f32::MIN, head, glazed: false }
}

impl Builder {
    fn put(&mut self, finish: Finish, solid: bool, lo: [f32; 3], hi: [f32; 3]) {
        let (lo, hi) = (Vec3::from(lo), Vec3::from(hi));
        assert!(lo.cmplt(hi).all(), "{finish:?} from {lo} to {hi}");
        self.parts.push(Part { lo, hi, finish, solid, pitch: 0.0 });
    }

    /// A beam from `a` to `b` (y, z), `wide` along x round `x` and `deep` the other way.
    fn slanted(&mut self, finish: Finish, (x, wide): (f32, f32), deep: f32, a: Vec2, b: Vec2) {
        let (way, middle) = (b - a, 0.5 * (a + b));
        let half = Vec3::new(0.5 * wide, 0.5 * deep, 0.5 * way.length());
        let middle = Vec3::new(x, middle.x, middle.y);
        // Its own z axis, turned round x, points from the end with the lower z to the other.
        let pitch = if way.y >= 0.0 { (-way.x).atan2(way.y) } else { way.x.atan2(-way.y) };
        self.parts.push(Part { lo: middle - half, hi: middle + half, finish, solid: true, pitch });
    }

    fn prop(&mut self, kind: PropKind, at: [f32; 3], size: [f32; 3]) {
        self.turned(kind, at, size, 0.0, 0.0);
    }

    /// A thing turned by `yaw` and leaning back by `lean` (degrees).
    fn turned(&mut self, kind: PropKind, at: [f32; 3], size: [f32; 3], yaw: f32, lean: f32) {
        let turn = Quat::from_rotation_y(yaw.to_radians()) * Quat::from_rotation_x(-lean.to_radians());
        self.props.push(Prop { kind, at: at.into(), turn, size: size.into() });
    }

    /// Picture `n`, `high`, in its frame, on a wall whose face is at `wall` and looks along `out` (an axis), its
    /// middle at (`along`, `y`).
    fn picture(&mut self, n: u8, out: Vec3, wall: f32, (along, y): (f32, f32), high: f32, frame: Finish) {
        let wide = high * ASPECT[n as usize];
        let across = if out.x != 0.0 { Vec3::Z } else { Vec3::X };
        let middle = out.abs() * wall + across * along + Vec3::Y * y;
        let mut slab = |finish, a: Vec2, b: Vec2, deep: f32| {
            let (p, q) = (middle + across * a.x + Vec3::Y * a.y, middle + across * b.x + Vec3::Y * b.y + out * deep);
            self.put(finish, false, p.min(q).into(), p.max(q).into());
        };
        let half = 0.5 * Vec2::new(wide, high);
        slab(Finish::Art(n), -half, half, 0.012);
        let edge = 0.022 + 0.018 * wide.min(high);
        let outer = half + edge;
        slab(frame, Vec2::new(-outer.x, half.y), outer, 0.032);
        slab(frame, -outer, Vec2::new(outer.x, -half.y), 0.032);
        slab(frame, Vec2::new(-outer.x, -half.y), Vec2::new(-half.x, half.y), 0.032);
        slab(frame, Vec2::new(half.x, -half.y), Vec2::new(outer.x, half.y), 0.032);
    }

    /// Panelled fronts on a cupboard whose face is at `face` and looks along `out` (an axis), from `lo` to
    /// `hi` (along it, up): `cols` by `rows` of them, each with a frame round a sunk panel and a handle.
    fn fronts(&mut self, out: Vec3, face: f32, lo: Vec2, hi: Vec2, (cols, rows): (usize, usize)) {
        let across = if out.x != 0.0 { Vec3::Z } else { Vec3::X };
        let mut slab = |finish, a: Vec2, b: Vec2, from: f32, deep: f32| {
            let at = |q: Vec2, d: f32| out.abs() * face + across * q.x + Vec3::Y * q.y + out * d;
            let (p, q) = (at(a, from), at(b, deep));
            self.put(finish, false, p.min(q).into(), p.max(q).into());
        };
        const GAP: f32 = 0.004;
        const PROUD: f32 = 0.018;
        let cell = (hi - lo) / Vec2::new(cols as f32, rows as f32);
        for (i, j) in (0..cols).flat_map(|i| (0..rows).map(move |j| (i, j))) {
            let a = lo + cell * Vec2::new(i as f32, j as f32) + GAP;
            let b = lo + cell * Vec2::new((i + 1) as f32, (j + 1) as f32) - GAP;
            let bar = (0.17 * (b - a).min_element()).clamp(0.026, 0.065);
            slab(Finish::Paint, a, Vec2::new(b.x, a.y + bar), 0.0, PROUD);
            slab(Finish::Paint, Vec2::new(a.x, b.y - bar), b, 0.0, PROUD);
            slab(Finish::Paint, Vec2::new(a.x, a.y + bar), Vec2::new(a.x + bar, b.y - bar), 0.0, PROUD);
            slab(Finish::Paint, Vec2::new(b.x - bar, a.y + bar), Vec2::new(b.x, b.y - bar), 0.0, PROUD);
            // A cup handle: in the middle of a drawer, at the top of a low door and the foot of a high one.
            let drawer = b.x - a.x > 0.8 * (b.y - a.y);
            let y = if drawer {
                0.5 * (a.y + b.y) + 0.01
            } else if b.y > 1.4 {
                a.y + 0.5 * bar
            } else {
                b.y - 0.5 * bar
            };
            let x = 0.5 * (a.x + b.x);
            let from = if drawer { 0.0 } else { PROUD };
            slab(Finish::Brass, Vec2::new(x - 0.042, y - 0.015), Vec2::new(x + 0.042, y + 0.015), from, from + 0.026);
        }
    }

    /// A sofa on the floor from `lo` to `hi` (x, z) that looks along `out` (an axis), with loose cushions.
    fn sofa(&mut self, finish: Finish, lo: Vec2, hi: Vec2, out: Vec2) {
        let (size, middle) = (hi - lo, 0.5 * (lo + hi));
        let along = out.perp().abs();
        let (long, deep) = (size.dot(along), size.dot(out.abs()));
        const ARM: f32 = 0.2;
        const BACK: f32 = 0.22;
        // From and to along it, up, and from its back to its front.
        let mut slab = |finish, a: (f32, f32), y: (f32, f32), d: (f32, f32)| {
            let at = |a: f32, d: f32| middle + along * a + out * (d - 0.5 * deep);
            let (p, q) = (at(a.0, d.0), at(a.1, d.1));
            let (p, q) = (p.min(q), p.max(q));
            self.solid(finish, [p.x, y.0, p.y], [q.x, y.1, q.y]);
        };
        let h = 0.5 * long;
        slab(finish, (-h + 0.02, h - 0.02), (0.06, 0.27), (0.02, deep - 0.03));
        for s in [-1.0, 1.0] {
            let (a, b) = (s * h, s * (h - ARM));
            slab(finish, (a.min(b), a.max(b)), (0.05, 0.62), (0.0, deep));
        }
        slab(finish, (-h + ARM, h - ARM), (0.05, 0.80), (0.0, BACK));
        // Two seats and two backs.
        for s in [-1.0f32, 1.0] {
            let (a, b) = (0.0f32, s * (h - ARM));
            slab(finish, (a.min(b), a.max(b)), (0.27, 0.45), (BACK, deep + 0.01));
            slab(finish, (a.min(b), a.max(b)), (0.45, 0.88), (BACK - 0.02, BACK + 0.16));
        }
        let yaw = out.x.atan2(out.y).to_degrees();
        for (s, of, turn) in [(-1.0, Finish::Gingham, 14.0), (1.0, Finish::Wool, -16.0), (0.72, Finish::Red, 5.0)] {
            let at = middle + along * (s * (h - ARM - 0.24)) + out * (BACK + 0.25 - 0.5 * deep);
            self.turned(PropKind::Cushion(of), [at.x, 0.45, at.y], [0.44, 0.42, 0.17], yaw + turn, 20.0);
        }
    }

    fn solid(&mut self, finish: Finish, lo: [f32; 3], hi: [f32; 3]) {
        self.put(finish, true, lo, hi);
    }

    /// A rug from `lo` to `hi` (x, z) on the floor at `y`. It reaches down into the floor: a drone lies
    /// on it, and nothing solid is too thin to stop one.
    fn rug(&mut self, finish: Finish, lo: [f32; 2], hi: [f32; 2], y: f32) {
        self.solid(finish, [lo[0], y - 0.03, lo[1]], [hi[0], y + RUG, hi[1]]);
    }

    fn lamp(&mut self, at: [f32; 3], power: f32) {
        self.lamps.push(Lamp { at: at.into(), power, fire: false });
    }

    /// A lamp on a cord from the ceiling at `from`, in a shade `wide` across that is in a drone's way.
    fn pendant(&mut self, at: [f32; 3], wide: f32, from: f32, power: f32) {
        let [x, y, z] = at;
        let high = 0.62 * wide;
        self.put(Finish::Iron, false, [x - 0.006, y + high, z - 0.006], [x + 0.006, from, z + 0.006]);
        self.prop(PropKind::Shade, at, [wide, high, wide]);
        self.lamp([x, y + 0.06, z], power);
    }

    /// A lamp flat on the ceiling at height `y`.
    fn ceiling_lamp(&mut self, x: f32, y: f32, z: f32, power: f32) {
        self.put(Finish::Lit, false, [x - 0.18, y - 0.05, z - 0.18], [x + 0.18, y, z + 0.18]);
        self.lamp([x, y - 0.16, z], power);
    }

    /// A wall `thick` from `at` (its lower side), along x (or z with `along_z`) from `a` to `b` and from
    /// `lo` to `hi` up, with its openings.
    #[allow(clippy::too_many_arguments)]
    fn wall(
        &mut self,
        finish: Finish,
        along_z: bool,
        (at, thick): (f32, f32),
        (a, b): (f32, f32),
        (lo, hi): (f32, f32),
        openings: &[Opening],
    ) {
        let place = |t: f32, y: f32, d: f32| if along_z { [at + d, y, t] } else { [t, y, at + d] };
        // Cut at each opening's sides, then each strip at the sills and heads of the openings in it.
        let mut cuts: Vec<f32> = openings.iter().flat_map(|o| [o.along.0, o.along.1]).chain([a, b]).collect();
        cuts.sort_by(f32::total_cmp);
        cuts.dedup();
        for w in cuts.windows(2) {
            let mut over: Vec<&Opening> = openings.iter().filter(|o| o.along.0 <= w[0] && o.along.1 >= w[1]).collect();
            over.sort_by(|p, q| p.sill.total_cmp(&q.sill));
            let mut from = lo;
            for o in over {
                if o.sill > from {
                    self.solid(finish, place(w[0], from, 0.0), place(w[1], o.sill, thick));
                }
                from = o.head;
            }
            if hi > from {
                self.solid(finish, place(w[0], from, 0.0), place(w[1], hi, thick));
            }
        }
        for o in openings.iter().filter(|o| o.glazed) {
            let ((t0, t1), mid) = (o.along, 0.5 * thick);
            self.solid(Finish::Glass, place(t0, o.sill, mid - 0.05), place(t1, o.head, mid + 0.05));
            // Its frame round the pane, and a bar in every metre and a half.
            const BAR: f32 = 0.06;
            let mut bar = |lo: (f32, f32), hi: (f32, f32)| {
                self.put(Finish::Wood, false, place(lo.0, lo.1, mid - 0.07), place(hi.0, hi.1, mid + 0.07));
            };
            bar((t0, o.sill), (t1, o.sill + BAR));
            bar((t0, o.head - BAR), (t1, o.head));
            let n = ((t1 - t0) / 1.5).ceil() as usize;
            for k in 0..=n {
                let t = t0 + (t1 - t0 - BAR) * k as f32 / n as f32;
                bar((t, o.sill), (t + BAR, o.head));
            }
            if o.head - o.sill > 2.5 {
                let y = 0.5 * (o.sill + o.head);
                bar((t0, y), (t1, y + BAR));
            }
        }
    }

    /// A table: its top from `lo` to `hi` (x, z), `high` over the floor `y`, on four legs.
    fn table(&mut self, finish: Finish, lo: [f32; 2], hi: [f32; 2], y: f32, high: f32) {
        const LEG: f32 = 0.07;
        self.solid(finish, [lo[0], y + high - 0.07, lo[1]], [hi[0], y + high, hi[1]]);
        for x in [lo[0] + 0.05, hi[0] - 0.05 - LEG] {
            for z in [lo[1] + 0.05, hi[1] - 0.05 - LEG] {
                self.solid(finish, [x, y, z], [x + LEG, y + high - 0.07, z + LEG]);
            }
        }
    }
}

/// How wide each picture is for its height.
pub const ASPECT: [f32; PICTURES as usize] = [1.75, 1.75, 0.70, 0.74, 0.74, 0.74, 1.30, 0.70];

fn build() -> Clubhouse {
    use Finish::*;
    use PropKind::*;
    let mut b = Builder::default();
    let (w, d) = (HALF.x, HALF.y);
    let (iw, id) = (w - WALL, d - WALL);

    // ---- the shell: a stone foot down into the ground, the floor, the outer walls, the ceilings ----
    b.solid(Stone, [-w, -1.5, -d], [w, -0.05, d]);
    b.put(Floor, false, [-iw, -0.05, -id], [iw, 0.0, id]);
    b.solid(Timber, [DOOR.0 - 1.0, -1.5, -d - TERRACE], [DOOR.1 + 1.0, -0.03, -d]);
    let (tall, low) = ((0.35, 4.6), (0.9, 2.2));
    // (The kitchen's are white inside.)
    let (white, floors) = (EAST + 0.5 * PARTITION, LOW + 0.1);
    b.wall(
        Barn,
        false,
        (-d, WALL),
        (-w, white),
        (-0.05, EAVES),
        &[
            doorway(DOOR.0, DOOR.1, DOOR_HEAD),
            window(-8.0, -6.0, low.0, low.1),
            window(-8.0, -6.0, 3.2, 4.6),
            window(DOOR.0, DOOR.1, 3.2, 4.6),
        ],
    );
    b.wall(Plaster, false, (-d, WALL), (white, w), (-0.05, floors), &[window(2.8, 5.2, 1.1, 2.2)]);
    b.wall(Barn, false, (-d, WALL), (white, w), (floors, EAVES), &[window(5.2, 6.4, GALLERY + 0.9, 4.9)]);
    b.wall(
        Barn,
        false,
        (id, WALL),
        (-w, w),
        (-0.05, EAVES),
        &[
            window(-7.0, -4.6, tall.0, tall.1),
            window(-4.0, -1.6, tall.0, tall.1),
            window(5.4, 7.4, low.0, low.1),
            window(4.6, 6.8, GALLERY + 0.9, 4.9),
        ],
    );
    b.wall(
        Barn,
        true,
        (-w, WALL),
        (-id, id),
        (-0.05, EAVES),
        &[window(-4.4, -2.4, low.0, low.1), window(2.0, 3.8, low.0, low.1)],
    );
    b.wall(Plaster, true, (iw, WALL), (-id, 0.0), (-0.05, floors), &[window(-3.8, -1.8, 1.1, 2.2)]);
    b.wall(Barn, true, (iw, WALL), (0.0, id), (-0.05, floors), &[]);
    b.wall(
        Barn,
        true,
        (iw, WALL),
        (-id, id),
        (floors, EAVES),
        &[window(-3.9, -2.1, GALLERY + 0.9, 4.9), window(1.8, 4.2, GALLERY + 0.9, 4.9)],
    );
    b.solid(Pine, [PASSAGE + PARTITION, HIGH, -id], [iw, EAVES, id]);
    // The front door, shut, in the boot room.
    b.solid(Timber, [2.2, 0.0, id - 0.05], [3.2, 2.1, id]);
    roof(&mut b);

    // ---- the rooms: the great room's east wall, and the wall between the kitchen and the boot room ----
    b.wall(
        Plaster,
        true,
        (EAST, PARTITION),
        (-id, id),
        (0.0, LOW),
        &[doorway(-4.1, -2.4, 2.2), doorway(2.7, 3.8, 2.1)],
    );
    b.wall(
        Plaster,
        false,
        (-0.5 * PARTITION, PARTITION),
        (EAST + PARTITION, iw),
        (0.0, LOW),
        &[doorway(6.1, 7.2, 2.1)],
    );
    b.solid(Pine, [EAST, LOW, -id], [iw, GALLERY, id]);
    b.wall(
        Plaster,
        true,
        (PASSAGE, PARTITION),
        (-id, id),
        (GALLERY, HIGH),
        &[doorway(-3.6, -2.5, GALLERY + 2.05), doorway(2.2, 3.5, GALLERY + 2.05)],
    );
    let upstairs = (PASSAGE + PARTITION, iw);
    b.wall(
        Plaster,
        false,
        (-0.5 * PARTITION, PARTITION),
        upstairs,
        (GALLERY, HIGH),
        &[doorway(5.2, 6.3, GALLERY + 2.05)],
    );
    // The joists of the low rooms.
    for x in [1.62, 2.40, 3.45, 4.45, 5.45, 6.45, 7.45, 8.30] {
        for (z0, z1) in [(-id, -0.5 * PARTITION), (0.5 * PARTITION, id)] {
            b.solid(Timber, [x - 0.07, LOW - 0.13, z0], [x + 0.07, LOW, z1]);
        }
    }

    // ---- the stairs along the north wall, and the gallery's rail ----
    const RISERS: usize = 14;
    let (foot, stair) = (-2.4, (-id, -id + 1.0));
    let (tread, riser) = ((EAST - foot) / RISERS as f32, GALLERY / RISERS as f32);
    for k in 0..RISERS {
        let x = foot + k as f32 * tread;
        let top = (k + 1) as f32 * riser;
        b.solid(Plaster, [x, 0.0, stair.0], [x + tread, top - 0.05, stair.1 - 0.02]);
        b.solid(Wood, [x - 0.025, top - 0.05, stair.0], [x + tread, top, stair.1 + 0.02]);
    }
    b.solid(Timber, [foot - 0.12, 0.0, stair.1], [foot, 1.1, stair.1 + 0.12]);
    // The beam under the gallery's edge, and the rail on it.
    b.solid(Timber, [EAST - 0.09, LOW - 0.04, stair.1 + 0.02], [EAST, GALLERY + 0.03, id]);
    b.solid(Timber, [EAST - 0.03, GALLERY + 0.92, stair.1 + 0.02], [EAST + 0.09, GALLERY + 1.0, id]);
    b.solid(Barn, [EAST, GALLERY, stair.1 + 0.02], [EAST + 0.06, GALLERY + 0.92, id]);

    great_room(&mut b);
    kitchen(&mut b);

    // ---- the boot room ----
    b.table(Wood, [4.0, 5.2], [8.0, 5.65], 0.0, 0.46);
    b.turned(Cushion(Gingham), [4.5, 0.46, 5.50], [0.42, 0.40, 0.15], 184.0, 14.0);
    b.prop(Basket, [7.4, 0.46, 5.42], [0.36, 0.30, 0.36]);
    b.solid(Wood, [2.0, 1.7, 0.07], [5.2, 1.77, 0.35]);
    for (k, coat) in [Red, Blue, Grey, Red].into_iter().enumerate() {
        let x = 2.2 + 0.75 * k as f32;
        b.solid(coat, [x, 0.75, 0.07], [x + 0.45, 1.6, 0.25]);
    }
    // Skis in their rack on the east wall.
    for k in 0..7 {
        let z = 1.4 + 0.3 * k as f32;
        b.solid([Red, Blue, Linen][k % 3], [iw - 0.12, 0.0, z], [iw, 1.62 + 0.04 * (k % 4) as f32, z + 0.1]);
    }
    b.rug(Red, [2.2, 1.9], [7.0, 3.5], 0.0);
    b.ceiling_lamp(4.95, LOW, 2.8, 1.0);
    b.picture(5, Vec3::X, EAST + PARTITION, (1.5, 1.55), 0.80, Wood);

    // ---- the gallery ----
    let up = GALLERY;
    b.solid(Grey, [1.35, up + 0.05, 4.55], [2.3, up + 0.42, 5.5]);
    b.solid(Grey, [1.35, up + 0.42, 5.28], [2.3, up + 0.98, 5.5]);
    b.turned(Cushion(Red), [1.82, up + 0.42, 5.12], [0.44, 0.40, 0.16], 176.0, 18.0);
    b.picture(4, Vec3::NEG_X, PASSAGE, (-1.35, up + 1.45), 0.80, Timber);
    b.picture(3, Vec3::NEG_X, PASSAGE, (-0.10, up + 1.45), 0.80, Timber);
    b.picture(7, Vec3::NEG_X, PASSAGE, (1.15, up + 1.45), 0.80, Timber);
    b.rug(Grey, [1.55, -3.6], [2.75, 4.2], up);
    // The bunk room: two bunks along the east wall.
    for z in [(-id, -id + 0.95), (-1.05, -0.07)] {
        let (x0, x1) = (6.7, iw);
        for y in [0.3, 1.35] {
            b.solid(Wood, [x0, up + y, z.0], [x1, up + y + 0.08, z.1]);
            b.solid(Linen, [x0 + 0.05, up + y + 0.08, z.0 + 0.04], [x1 - 0.04, up + y + 0.22, z.1 - 0.04]);
            b.solid(Red, [x0 + 0.04, up + y + 0.19, z.0 + 0.03], [x1 - 0.6, up + y + 0.26, z.1 - 0.03]);
            b.turned(Cushion(Linen), [x1 - 0.30, up + y + 0.20, 0.5 * (z.0 + z.1)], [0.62, 0.36, 0.15], 270.0, 78.0);
        }
        for x in [x0, x1 - 0.07] {
            for z in [z.0, z.1 - 0.07] {
                b.solid(Wood, [x, up, z], [x + 0.07, up + 1.75, z + 0.07]);
            }
        }
    }
    b.rug(Wool, [4.3, -4.3], [6.3, -1.4], up);
    b.ceiling_lamp(5.0, HIGH, -2.8, 0.9);
    b.picture(2, Vec3::NEG_Z, 0.5 * PARTITION, (4.2, up + 1.35), 0.85, Wood);
    // The den: a table for table tennis.
    b.table(Paint, [4.4, 2.0], [7.14, 3.53], up, 0.76);
    b.solid(Linen, [5.74, up + 0.76, 1.9], [5.8, up + 0.91, 3.63]);
    b.ceiling_lamp(5.77, HIGH, 2.77, 0.9);
    b.ceiling_lamp(2.1, 4.95, 0.0, 0.7);
    b.picture(6, Vec3::Z, 0.5 * PARTITION, (4.2, up + 1.35), 0.75, Iron);
    b.picture(7, Vec3::X, PASSAGE + PARTITION, (4.55, up + 1.35), 0.90, Wood);

    let (nx, nz) = (18, 12);
    let high = (0..=nx)
        .flat_map(|i| (0..=nz).map(move |j| (i, j)))
        .map(|(i, j)| {
            let at = MIDDLE - HALF + 2.0 * HALF * Vec2::new(i as f32 / nx as f32, j as f32 / nz as f32);
            crate::surface::drawn(at.x, at.y)
        })
        .fold(f32::MIN, f32::max);
    Clubhouse { origin: Vec3::new(MIDDLE.x, high + STEP, MIDDLE.y), parts: b.parts, props: b.props, lamps: b.lamps }
}

/// The boards under the roof over the great room and the gallery, what carries them, and the walls up to
/// them at its two ends.
fn roof(b: &mut Builder) {
    use Finish::*;
    let (iw, id) = (HALF.x - WALL, HALF.y - WALL);
    let cos = PITCH.to_radians().cos();
    let east = PASSAGE + PARTITION;
    const RAFTER: (f32, f32) = (0.12, 0.19);
    let boards = |z: f32| slope(z) - 0.5 * BOARDS / cos;
    let under = |z: f32, depth: f32| ceiling(0.0, z) - depth / cos;
    for s in [-1.0f32, 1.0] {
        let end = HALF.y - 0.05;
        let middle = 0.5 * (east - iw);
        b.slanted(Pine, (middle, east + iw), BOARDS, Vec2::new(boards(0.0), 0.0), Vec2::new(boards(end), s * end));
        let n = 14;
        for k in 0..n {
            let x = -iw + 0.35 + (EAST + iw - 0.45) * k as f32 / (n - 1) as f32;
            let at = |z: f32| Vec2::new(under(z, 0.5 * RAFTER.1), s * z);
            b.slanted(Timber, (x, RAFTER.0), RAFTER.1, at(0.0), at(id + 0.05));
        }
        // A purlin half way up.
        let top = under(2.9, RAFTER.1) + 0.05;
        let z = s * 2.9;
        b.solid(Timber, [-iw, top - 0.34, z - 0.14], [east - PARTITION, top, z + 0.14]);
    }
    let ridge = under(0.0, RAFTER.1);
    b.solid(Timber, [-iw, ridge - 0.38, -0.16], [east - PARTITION, ridge, 0.16]);
    // Three trusses: a tie across the room, a post on it, and two struts.
    for x in [-6.75, -3.85, -1.0] {
        b.solid(Timber, [x - 0.17, 4.92, -id], [x + 0.17, 5.28, id]);
        b.solid(Timber, [x - 0.13, 5.28, -0.13], [x + 0.13, ridge - 0.38, 0.13]);
        for s in [-1.0f32, 1.0] {
            let head = under(2.7, RAFTER.1) - 0.26;
            b.slanted(Timber, (x, 0.18), 0.18, Vec2::new(5.45, s * 0.1), Vec2::new(head, s * 2.72));
        }
    }
    // The gable walls, course by course: each course's upper corners are in the boards.
    const COURSE: f32 = 0.15;
    b.solid(Plaster, [PASSAGE, HIGH, -id], [east, EAVES, id]);
    for k in 0.. {
        let lo = EAVES + k as f32 * COURSE;
        let z = HALF.y - (lo + COURSE + 2.0 * UNDER_ROOF - EAVES) / PITCH.to_radians().tan();
        if z < 0.1 {
            break;
        }
        let z = z.min(id);
        b.solid(Barn, [-HALF.x + 0.05, lo, -z], [-iw, lo + COURSE, z]);
        b.solid(Plaster, [PASSAGE, lo, -z], [east, lo + COURSE, z]);
    }
}

fn great_room(b: &mut Builder) {
    use Finish::*;
    use PropKind::*;
    let (iw, id) = (HALF.x - WALL, HALF.y - WALL);
    // The chimney breast on the west wall, in old boards up to the roof, with the fire in it over a long
    // seat of travertine.
    let (back, front) = (-iw, -iw + 0.75);
    const SEAT: f32 = 0.42;
    const HEAD: f32 = 1.16;
    let fire = 0.78;
    b.solid(Hearth, [back, 0.0, -1.9], [front + 0.5, SEAT, 1.9]);
    for (z0, z1) in [(-1.3, -fire), (fire, 1.3)] {
        b.solid(Stone, [back, SEAT, z0], [front, HEAD, z1]);
    }
    b.solid(Barn, [back, HEAD, -1.3], [front, ceiling(0.0, 1.3), 1.3]);
    b.solid(Iron, [back, SEAT, -fire], [back + 0.08, HEAD, fire]);
    b.solid(Iron, [back + 0.08, HEAD - 0.04, -fire], [front, HEAD, fire]);
    for z in [-fire, fire - 0.03] {
        b.solid(Iron, [back + 0.08, SEAT, z], [front - 0.02, HEAD - 0.04, z + 0.03]);
    }
    b.solid(Timber, [front - 0.02, HEAD, -1.62], [front + 0.33, HEAD + 0.16, 1.62]);
    b.put(Fire, false, [back + 0.24, SEAT, -0.36], [back + 0.58, SEAT + 0.03, 0.36]);
    b.turned(Logs, [back + 0.41, SEAT, 0.0], [0.95, 0.24, 0.42], 90.0, 0.0);
    b.lamps.push(Lamp { at: Vec3::new(front + 0.16, SEAT + 0.36, 0.0), power: 0.32, fire: true });
    b.picture(0, Vec3::X, front, (0.0, 2.24), 1.0, Timber);
    let shelf = HEAD + 0.16;
    b.prop(Mug, [front + 0.16, shelf, -1.38], [0.10, 0.10, 0.10]);
    b.prop(Vase, [front + 0.15, shelf, 1.30], [0.26, 0.42, 0.26]);
    b.turned(BookPile, [front + 0.15, shelf, -1.08], [0.24, 0.12, 0.17], 80.0, 0.0);
    b.prop(Lantern, [front + 0.22, SEAT, -1.55], [0.19, 0.38, 0.19]);
    b.prop(Lantern, [front + 0.16, SEAT, 1.62], [0.17, 0.30, 0.17]);
    b.prop(Lantern, [front + 0.10, 0.0, 2.22], [0.26, 0.72, 0.26]);
    b.prop(Basket, [front - 0.12, 0.0, -2.28], [0.56, 0.50, 0.56]);

    // Two sofas round a low table on a rug: one faces the fire, the other has its back to the windows.
    b.rug(Wool, [-7.35, -1.75], [-3.25, 2.55], 0.0);
    b.sofa(Linen, Vec2::new(-4.45, -1.35), Vec2::new(-3.45, 1.25), Vec2::NEG_X);
    b.sofa(Grey, Vec2::new(-6.95, 2.40), Vec2::new(-4.65, 3.40), Vec2::NEG_Y);
    b.put(Red, false, [-4.60, 0.50, -1.37], [-3.70, 0.645, -1.13]);
    b.solid(Wood, [-6.65, 0.33, -0.70], [-5.30, 0.42, 0.85]);
    for z in [-0.50, 0.55] {
        b.solid(Wood, [-6.45, 0.02, z], [-5.50, 0.33, z + 0.10]);
    }
    b.turned(BookPile, [-6.25, 0.42, -0.30], [0.32, 0.12, 0.24], 78.0, 0.0);
    b.turned(BookPile, [-5.62, 0.42, -0.38], [0.30, 0.09, 0.22], 100.0, 0.0);
    b.prop(Bowl(Wood), [-6.10, 0.42, 0.38], [0.46, 0.17, 0.46]);
    b.turned(Mug, [-5.62, 0.42, 0.20], [0.10, 0.09, 0.10], 40.0, 0.0);
    b.turned(Mug, [-5.52, 0.42, 0.42], [0.10, 0.09, 0.10], 150.0, 0.0);

    // The dining table and its benches, under a lamp.
    b.table(Wood, [-1.5, -0.9], [-0.5, 1.7], 0.0, 0.76);
    b.table(Wood, [-1.95, -0.7], [-1.62, 1.5], 0.0, 0.45);
    b.table(Wood, [-0.38, -0.7], [-0.05, 1.5], 0.0, 0.45);
    b.prop(Vase, [-1.0, 0.76, 0.42], [0.34, 0.52, 0.34]);
    b.prop(Bowl(Plaster), [-0.98, 0.76, 1.10], [0.30, 0.12, 0.30]);
    for (x, z) in [(-1.27, -0.45), (-0.74, -0.40), (-1.26, 0.85), (-0.72, 0.80)] {
        b.turned(Mug, [x, 0.76, z], [0.10, 0.09, 0.10], 170.0 * x, 0.0);
    }
    b.pendant([-1.0, 1.85, 0.4], 0.62, 4.92, 0.7);
    b.solid(Books, [EAST - 0.34, 0.0, -2.0], [EAST, 2.1, -0.95]);
    b.picture(1, Vec3::NEG_X, EAST, (0.42, 1.66), 0.88, Timber);
    b.picture(3, Vec3::NEG_X, EAST, (1.92, 1.66), 0.70, Wood);
    b.picture(5, Vec3::NEG_Z, id, (-0.35, 1.70), 0.95, Timber);
    // Up the stairs.
    for (n, x, y) in [(2, -1.72, 2.25), (6, -0.72, 3.10), (7, 0.28, 3.95)] {
        b.picture(n, Vec3::Z, -id, (x, y), 0.68, Wood);
    }
    // High on the wall by the chimney.
    b.picture(4, Vec3::X, -iw, (3.75, 3.45), 1.35, Timber);
    b.picture(5, Vec3::X, -iw, (-3.55, 3.45), 1.35, Timber);
    // The great lamp in the middle, below the trusses.
    b.pendant([-5.3, 3.45, 0.2], 0.95, 8.2, 2.8);
}

fn kitchen(b: &mut Builder) {
    use Finish::*;
    use PropKind::*;
    let (iw, north) = (HALF.x - WALL, -HALF.y + WALL);
    const TOP: f32 = 0.94;
    const BASE: f32 = 0.88;
    let z = Vec3::Z;
    let west = EAST + PARTITION;
    // The fridge is behind a tall front.
    b.solid(Paint, [west, 0.0, north], [1.84, 2.30, north + 0.62]);
    b.fronts(z, north + 0.62, Vec2::new(west, 0.08), Vec2::new(1.84, 1.36), (1, 1));
    b.fronts(z, north + 0.62, Vec2::new(west, 1.36), Vec2::new(1.84, 2.28), (1, 1));
    // Along the north wall: low cupboards under a marble top, with a deep sink under the window, and a
    // tall one with the ovens at the end.
    let face = north + 0.58;
    b.solid(Paint, [1.85, 0.0, north], [7.75, BASE, face]);
    b.solid(Marble, [1.85, BASE, north], [7.75, TOP, face + 0.04]);
    b.fronts(z, face, Vec2::new(1.85, 0.08), Vec2::new(3.60, BASE), (3, 1));
    b.solid(Plaster, [3.62, 0.58, face], [4.42, TOP + 0.01, face + 0.06]);
    b.fronts(z, face, Vec2::new(3.60, 0.08), Vec2::new(4.44, 0.57), (2, 1));
    b.fronts(z, face, Vec2::new(4.44, 0.08), Vec2::new(5.64, BASE), (2, 3));
    b.fronts(z, face, Vec2::new(5.64, 0.08), Vec2::new(7.75, BASE), (4, 1));
    b.prop(Tap, [4.02, TOP, north + 0.15], [0.10, 0.44, 0.26]);
    b.solid(Paint, [7.75, 0.0, north], [iw, 2.40, face + 0.02]);
    b.fronts(z, face + 0.02, Vec2::new(7.75, 0.08), Vec2::new(iw, 0.60), (1, 1));
    for (lo, hi) in [(0.63, 1.17), (1.20, 1.66)] {
        b.put(Iron, false, [7.80, lo, face + 0.02], [iw - 0.05, hi, face + 0.045]);
        b.put(Steel, false, [7.88, hi - 0.10, face + 0.06], [iw - 0.13, hi - 0.08, face + 0.08]);
    }
    b.fronts(z, face + 0.02, Vec2::new(7.75, 1.70), Vec2::new(iw, 2.38), (1, 1));
    // A dresser by the window, open in front, with the crockery.
    let (x0, x1, deep) = (1.87, 2.72, north + 0.36);
    b.solid(Paint, [x0, TOP, north], [x1, 2.44, north + 0.04]);
    for x in [x0, x1 - 0.04] {
        b.solid(Paint, [x, TOP, north + 0.04], [x + 0.04, 2.44, deep]);
    }
    for y in [TOP, 1.34, 1.70, 2.06, 2.40] {
        b.solid(Paint, [x0 + 0.04, y, north + 0.04], [x1 - 0.04, y + 0.03, deep]);
    }
    b.put(Paint, false, [x0 - 0.02, 2.43, north], [x1 + 0.02, 2.49, deep + 0.03]);
    for (k, y) in [TOP + 0.03, 1.37, 1.73, 2.09].into_iter().enumerate() {
        for j in 0..4 {
            let x = x0 + 0.15 + 0.185 * j as f32;
            let at = [x, y, north + 0.21];
            match (k + j) % 3 {
                0 => b.prop(Bowl([Plaster, Linen][k % 2]), at, [0.17, 0.085, 0.17]),
                1 => b.turned(Mug, at, [0.10, 0.10, 0.10], 60.0 * j as f32, 0.0),
                _ => b.prop(Bowl(Marble), at, [0.15, 0.10, 0.15]),
            }
        }
    }
    // The cupboards on the wall, and a blind over the window.
    b.solid(Paint, [5.45, 1.5, north], [7.75, 2.40, north + 0.34]);
    b.fronts(z, north + 0.34, Vec2::new(5.45, 1.5), Vec2::new(7.75, 2.40), (4, 1));
    b.solid(Linen, [2.80, 1.98, north - 0.12], [5.20, 2.34, north + 0.07]);
    b.turned(Board, [5.02, TOP, north + 0.10], [0.24, 0.40, 0.025], 6.0, 10.0);
    b.prop(Vase, [2.98, TOP, north + 0.20], [0.16, 0.30, 0.16]);
    b.turned(BookPile, [6.35, TOP, north + 0.24], [0.27, 0.11, 0.20], 12.0, 0.0);
    b.prop(Bowl(Wood), [7.05, TOP, north + 0.30], [0.26, 0.10, 0.26]);

    // The island, with drawers and doors toward the room.
    let (lo, hi) = (Vec2::new(3.6, -3.35), Vec2::new(5.8, -2.55));
    b.solid(Paint, [lo.x, 0.0, lo.y], [hi.x, BASE, hi.y]);
    b.solid(Marble, [lo.x - 0.12, BASE, lo.y - 0.10], [hi.x + 0.12, TOP, hi.y + 0.22]);
    b.fronts(z, hi.y, Vec2::new(lo.x, 0.08), Vec2::new(4.62, BASE), (2, 1));
    b.fronts(z, hi.y, Vec2::new(4.62, 0.08), Vec2::new(hi.x, BASE), (3, 3));
    b.fronts(Vec3::NEG_Z, lo.y, Vec2::new(lo.x, 0.08), Vec2::new(hi.x, BASE), (4, 1));
    b.fronts(Vec3::X, hi.x, Vec2::new(lo.y, 0.08), Vec2::new(hi.y, BASE), (1, 1));
    b.fronts(Vec3::NEG_X, lo.x, Vec2::new(lo.y, 0.08), Vec2::new(hi.y, BASE), (1, 1));
    b.prop(Bowl(Plaster), [4.15, TOP, -2.95], [0.34, 0.15, 0.34]);
    b.prop(Vase, [5.55, TOP, -3.05], [0.34, 0.56, 0.34]);
    b.turned(Mug, [4.85, TOP, -2.70], [0.10, 0.09, 0.10], 200.0, 0.0);
    for x in [3.95, 4.75] {
        b.turned(Stool, [x, 0.0, -2.02], [0.42, 0.68, 0.42], 12.0 * x, 0.0);
    }
    for x in [4.05, 5.25] {
        b.pendant([x, 1.78, -2.95], 0.52, LOW, 0.45);
    }
    b.ceiling_lamp(7.0, LOW, -2.4, 0.7);
    b.picture(1, Vec3::NEG_Z, -0.5 * PARTITION, (3.0, 1.62), 0.78, Timber);
    b.picture(7, Vec3::NEG_Z, -0.5 * PARTITION, (4.75, 1.62), 0.78, Wood);
    b.picture(3, Vec3::X, west, (-1.45, 1.55), 0.62, Timber);
    b.picture(2, Vec3::X, west, (-0.62, 1.55), 0.62, Timber);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn house() -> &'static Clubhouse {
        clubhouse().expect("the Alpine Valley has its clubhouse")
    }

    /// A way through the rooms, in the clubhouse's frame, with room for a whoop all along it.
    fn free(points: &[Vec3]) {
        let c = house();
        for w in points.windows(2) {
            for k in 0..=200 {
                let p = w[0].lerp(w[1], k as f32 / 200.0);
                let hit = c.parts.iter().find(|part| part.solid && part.contains(p, 0.15));
                assert!(hit.is_none(), "at {p} between {} and {}: {:?}", w[0], w[1], hit);
            }
        }
    }

    #[test]
    fn it_stands_on_open_ground() {
        let trees = terrain::trees();
        for b in terrain::buildings().iter().filter(|b| !is_it(b)) {
            let gap = (Vec2::new(b.center.x, b.center.z) - MIDDLE).length();
            assert!(gap > HALF.length() + 0.5 * b.size.length(), "{:?} stands in it", b.center);
        }
        for i in -14..=14 {
            for j in -12..=12 {
                let (x, z) = (MIDDLE.x + i as f32, MIDDLE.y + j as f32);
                assert!(!terrain::is_runway(x, z) && !crate::surface::is_water(x, z));
                assert!(
                    crate::village::street(x, z) > 5.0 && crate::village::path(x, z) == 0.0,
                    "a street at {x}, {z}"
                );
                assert!(crate::farms::track(x, z) == 0.0, "a track at {x}, {z}");
                assert!(trees.iter().all(|t| (t.pos.x - x).hypot(t.pos.z - z) > 1.0), "a tree at {x}, {z}");
            }
        }
    }

    /// The floor lies over the ground everywhere in it, by a step and not by a storey.
    #[test]
    fn the_ground_does_not_come_through_the_floor() {
        let y = house().origin.y;
        for i in -36..=36 {
            for j in -24..=24 {
                let (x, z) = (MIDDLE.x + i as f32 * 0.25, MIDDLE.y + j as f32 * 0.25);
                let ground = crate::surface::drawn(x, z);
                assert!((0.1..1.2).contains(&(y - ground)), "{} m at {x}, {z}", y - ground);
                assert_eq!(crate::surface::height(x, z), y, "an aircraft lands on the floor");
                assert_eq!(crate::surface::normal(x, z), Vec3::Y, "which is level");
            }
        }
        assert!(crate::surface::height(MIDDLE.x + 12.0, MIDDLE.y) < y);
    }

    #[test]
    fn the_rooms_make_a_loop() {
        let v = Vec3::new;
        free(&[v(-2.4, 1.2, 2.4), v(-0.2, 1.3, 3.25), v(2.0, 1.3, 3.25), v(6.65, 1.3, 2.5), v(6.65, 1.3, -1.2)]);
        free(&[v(6.65, 1.3, -1.2), v(2.4, 1.3, -1.2), v(2.4, 1.3, -3.25), v(-1.0, 1.3, -3.25), v(-2.6, 1.3, -2.6)]);
        free(&[v(-2.6, 1.3, -2.6), v(-2.4, 1.2, 2.4)]);
    }

    /// Up the stairs, along the gallery, through its rooms, and over the rail back to the great room.
    #[test]
    fn the_stairs_and_the_gallery_make_another() {
        let v = Vec3::new;
        free(&[v(-3.0, 0.9, -5.2), v(0.6, 3.9, -5.2), v(2.1, 4.2, -4.9), v(2.1, 4.2, -3.05), v(4.4, 4.2, -3.05)]);
        free(&[v(4.4, 4.2, -3.05), v(5.75, 4.2, -1.6), v(5.75, 4.2, 1.2), v(4.0, 4.2, 1.4), v(3.9, 4.2, 2.85)]);
        free(&[v(3.9, 4.2, 2.85), v(2.1, 4.2, 2.85), v(-2.4, 4.2, 2.85)]);
    }

    #[test]
    fn the_terrace_door_is_open_to_the_field() {
        let (c, z) = (house(), -HALF.y);
        free(&[Vec3::new(-4.0, 1.2, -3.0), Vec3::new(-4.0, 1.2, z - 6.0)]);
        assert!(indoors(c.origin + Vec3::new(-4.0, 1.2, -4.0)));
        assert!(!indoors(c.origin + Vec3::new(-4.0, 1.2, z - 1.0)));
        assert!(!indoors(terrain::start().pos), "the pilot box is outdoors");
    }

    /// The pilot stands on open floor and sees the whoop, which starts 2.2 m in front of them.
    #[test]
    fn the_pilot_has_room_to_stand_and_to_start() {
        let s = stand().unwrap();
        let at = s.pos - house().origin;
        assert!(indoors(s.pos + Vec3::Y));
        free(&[at + Vec3::Y * 0.3, at + Vec3::Y * 1.8]);
        free(&[at + Vec3::Y * 1.7, at + Vec3::new(0.0, 0.2, -2.2)]);
        free(&[at + Vec3::new(0.0, 0.2, -2.2), at + Vec3::new(0.0, 2.0, -2.2)]);
    }

    /// Nothing solid is so thin that a fast whoop could go through it, and it all stands in the house.
    #[test]
    fn its_parts_are_thick_enough_and_in_place() {
        let c = house();
        assert!(c.parts.len() > 100, "{} parts", c.parts.len());
        for p in &c.parts {
            let size = p.hi - p.lo;
            assert!(!p.solid || size.min_element() > 0.029, "{p:?} is thin");
            assert!(p.lo.x >= -HALF.x && p.hi.x <= HALF.x, "{p:?} is outside");
            assert!(p.pitch != 0.0 || p.hi.z <= HALF.y, "{p:?} is outside");
        }
        for l in &c.lamps {
            assert!(indoors(c.origin + l.at), "{l:?}");
            assert!(!c.parts.iter().any(|p| p.contains(l.at, 0.0)), "{l:?} is in a part");
        }
    }

    /// The boards under the roof go up over the great room without a gap, and a drone stops under them.
    #[test]
    fn the_great_room_is_open_to_the_roof() {
        let c = house();
        assert!(ceiling(-5.0, 0.0) > 8.5 && ceiling(-5.0, 5.7) > 5.2 && ceiling(6.0, 0.0) == HIGH);
        let walls: Vec<Part> = c.parts.iter().copied().filter(|p| p.finish != Finish::Glass).collect();
        let steps: Vec<(Vec3, Vec3)> = walls.iter().flat_map(Part::steps).collect();
        for (i, j) in (0..=24).flat_map(|i| (0..=22).map(move |j| (i, j))) {
            // (Clear of the chimney breast.)
            let (x, z) = (-7.8 + 10.8 * i as f32 / 24.0, -5.5 + 0.5 * j as f32);
            let from = Vec3::new(x, 4.6, z);
            let (_, t, _) = first_met(&walls, from, Vec3::Y, 20.0).expect("a roof over it");
            assert!(from.y + t <= ceiling(x, z) + 0.01, "a gap at {from}: it is {} high", from.y + t);
            let hit = steps.iter().filter(|(lo, hi)| x > lo.x && x < hi.x && z > lo.z && z < hi.z && hi.y > from.y);
            let low = hit.map(|(lo, _)| lo.y).fold(f32::MAX, f32::min);
            assert!((low - from.y - t).abs() < 0.20, "seen at {}, hit at {low}, over {x}, {z}", from.y + t);
        }
        // Nor is there one between the walls and the roof.
        for k in 0..400 {
            let a = k as f32 * 2.399_963;
            let up = 0.05 + 0.9 * (k as f32 / 400.0);
            let dir = Vec3::new(a.cos(), up, a.sin()).normalize();
            let from = Vec3::new(-2.4, 5.6, 1.4);
            let (_, t, _) = first_met(&walls, from, dir, 40.0).unwrap_or_else(|| panic!("a hole along {dir}"));
            let at = from + dir * t;
            assert!(at.x.abs() <= HALF.x && at.z.abs() <= HALF.y && at.y < RIDGE, "{at}");
        }
    }

    /// Things stand on something, in a room, and clear of the walls; pictures hang on walls and not on
    /// each other or over a window.
    #[test]
    fn everything_is_in_its_place() {
        let c = house();
        assert!(c.props.len() > 40);
        for p in &c.props {
            assert!(indoors(c.origin + p.at + Vec3::Y * 0.02), "{p:?}");
            if p.kind != PropKind::Shade {
                let on = c.parts.iter().any(|q| q.contains(p.at - Vec3::Y * 0.01, 0.0));
                assert!(on, "{p:?} is in the air");
            }
        }
        let mut hung = [0; PICTURES as usize];
        for p in &c.parts {
            let Finish::Art(n) = p.finish else { continue };
            hung[n as usize] += 1;
            let size = p.hi - p.lo;
            let across = if size.x < size.z { Vec3::Z } else { Vec3::X };
            let out = if size.x < size.z { Vec3::X } else { Vec3::Z };
            assert!((size.dot(across) / size.y - ASPECT[n as usize]).abs() < 0.01);
            let backed = |q: Vec3| {
                [-1.0, 1.0].iter().any(|s| {
                    let q = q + out * s * 0.03;
                    c.parts.iter().any(|o| matches!(o.finish, Finish::Plaster | Finish::Barn) && o.contains(q, 0.0))
                })
            };
            for (s, t) in [(-0.5, -0.5), (0.5, -0.5), (-0.5, 0.5), (0.5, 0.5), (0.0, 0.0)] {
                let q = p.middle() + across * size.dot(across) * s + Vec3::Y * size.y * t;
                assert!(backed(q), "picture {n} at {q} has no wall behind it");
                let front =
                    |o: &&Part| o.solid && !matches!(o.finish, Finish::Plaster | Finish::Barn) && o.contains(q, 0.05);
                assert!(!c.parts.iter().any(|o| front(&o)), "picture {n} at {q} is behind something");
            }
        }
        assert!(hung.iter().all(|n| *n > 0), "{hung:?}");
    }

    #[test]
    fn a_camera_stays_in_the_room() {
        let o = house().origin;
        let (from, behind) = (o + Vec3::new(-8.3, 1.5, 4.0), o + Vec3::new(-9.6, 1.7, 4.0));
        let at = in_sight(from, behind);
        assert!(indoors(at) && at.x < from.x, "{at}");
        let free = o + Vec3::new(-7.8, 1.6, 4.0);
        assert_eq!(in_sight(from, free), free);
        let field = Vec3::new(0.0, 5.0, 0.0);
        assert_eq!(in_sight(field, field + Vec3::X), field + Vec3::X, "outdoors nothing holds it");
    }

    #[test]
    fn a_drone_hits_its_parts_and_not_its_box() {
        let all = terrain::obstacles(&[], &terrain::buildings());
        let o = house().origin;
        let inside = |p: Vec3| {
            all.iter().any(|b| match b.shape {
                Shape::Block { half, .. } => {
                    (p.x - b.pos.x).abs() < half.x && (p.z - b.pos.z).abs() < half.y && p.y < b.top && p.y > b.bottom
                }
                _ => false,
            })
        };
        assert!(!inside(o + Vec3::new(-2.6, 1.0, 2.5)), "the great room is air");
        assert!(inside(o + Vec3::new(-HALF.x + 0.1, 1.0, 1.5)), "its wall is not");
        assert!(inside(o + Vec3::new(6.0, RIDGE - 1.0, 0.0)), "nor is its roof");
    }
}
