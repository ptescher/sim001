//! The ski area (`visualization_world::village`): the chairlift, running, and the piste beside it.
//!
//! The lift's haul rope is one loop: up one side of the line of pylons, round a bullwheel at the
//! top station, down the other side and round a bullwheel at the bottom, sagging a little between
//! its supports. Quad chairs hang from it a little under forty metres apart and ride it at a
//! fixed-grip lift's 2.3 m/s ([`move_chairs`]). At each station the rope comes down to a bullwheel
//! low under an open terminal roof and runs level over the deck, so that the chairs come round at
//! knee height, to sit down on and to stand up from ([`stations`]: the terminals, the queue and
//! the ticket hut at the bottom, the restaurant's terrace at the top).
//!
//! In winter the piste is a working ski run: groomed in corduroy down the fall line, a little
//! brighter than the snow beside it (painted into the ground, [`paint_winter`]), with ski tracks in
//! the powder under the lift; red marker poles along both edges (orange-topped on the right going
//! down, as in Austria), floodlights on its left edge for the evening, snow cannons on its right,
//! red padding round the pylons' feet, a snowcat parked at the bottom, and feather flags at the
//! bottom station. In summer it is a strip of mown grass ([`paint_summer`]).

use crate::mesh_util::GeoBuilder;
use crate::model::rt;
use crate::terrain::{self, fbm, gradient_noise};
use bevy::light::NotShadowCaster;
use bevy::prelude::*;
use std::f32::consts::{PI, TAU};
use std::sync::OnceLock;
use visualization_world::village::{self, DECK_OUT, Lift, PISTE_HALF_WIDTH};

pub mod runs;
pub mod stations;

/// The chairs' speed along the rope (m/s): a fixed-grip chairlift's.
pub const CHAIR_SPEED: f32 = 2.3;
/// From the grip on the rope down to the seat (m).
pub const HANG: f32 = village::CHAIR_HANG;
/// The two sides of the rope are this far apart (m): the bullwheels' diameter.
pub const CABLE_GAP: f32 = 5.0;
/// A chair about every this many metres of rope.
const CHAIR_EVERY: f32 = 38.0;
/// The rope sags this share of a span in the middle (not over a station's deck, where sheaves
/// hold it level).
const SAG: f32 = village::CABLE_SAG;

/// The haul rope's loop: up one side of the lift and down the other, round a bullwheel at each end.
#[derive(Resource)]
pub struct CableLoop {
    pts: Vec<Vec3>,
    cum: Vec<f32>,
    /// The two bullwheels' centres, bottom and top.
    pub wheels: [Vec3; 2],
}

/// A chair on the lift: the `0`th of the loop's chairs.
#[derive(Component)]
pub struct Chair(pub usize);

impl CableLoop {
    pub fn of(l: &Lift) -> CableLoop {
        let d2 = l.dir();
        let dir = Vec3::new(d2.x, 0.0, d2.y);
        // Right of the line, looking up it: the chairs climb on this side, as traffic keeps right.
        let side = Vec3::new(-d2.y, 0.0, d2.x);
        // Each bullwheel low over its station's deck, and the rope held level from it to the front
        // of the deck.
        let on = |p: Vec2, h: f32| Vec3::new(p.x, h, p.y);
        let wheels = [on(l.bottom.xz(), l.cable_bottom), on(l.top.xz(), l.cable_top)];
        let mut supports = vec![wheels[0], on(l.at_station(0, DECK_OUT.1, 0.0), l.cable_bottom)];
        supports.extend(l.pylons.iter().map(|&(foot, h)| foot + Vec3::Y * h));
        supports.push(on(l.at_station(1, DECK_OUT.1, 0.0), l.cable_top));
        supports.push(wheels[1]);
        let r = CABLE_GAP / 2.0;
        // One side, from the bottom wheel to the top, sagging between supports.
        let line = |off: Vec3| {
            let mut out = vec![];
            for w in supports.windows(2) {
                let (p, q) = (w[0] + off, w[1] + off);
                let span = p.xz().distance(q.xz());
                let sag = if span > 2.0 * DECK_OUT.1 { SAG * span } else { 0.0 };
                for k in 0..10 {
                    let u = k as f32 / 10.0;
                    out.push(p.lerp(q, u) - Vec3::Y * 4.0 * sag * u * (1.0 - u));
                }
            }
            out.push(*supports.last().unwrap() + off);
            out
        };
        let mut pts = line(side * r);
        // Round the top wheel, from the up side through its far end to the down side.
        for k in 1..12 {
            let th = PI * k as f32 / 12.0;
            pts.push(wheels[1] + (side * th.cos() + dir * th.sin()) * r);
        }
        let mut down = line(-side * r);
        down.reverse();
        pts.extend(down);
        // Round the bottom wheel, back to the start.
        for k in 1..=12 {
            let th = PI * k as f32 / 12.0;
            pts.push(wheels[0] - (side * th.cos() + dir * th.sin()) * r);
        }
        let mut cum = vec![0.0];
        for w in pts.windows(2) {
            cum.push(cum.last().unwrap() + w[0].distance(w[1]));
        }
        CableLoop { pts, cum, wheels }
    }

    /// The rope's length (m).
    pub fn length(&self) -> f32 {
        *self.cum.last().unwrap()
    }

    /// The point `s` metres along the rope from the bottom wheel's up side, and the way the rope
    /// runs there.
    pub fn at(&self, s: f32) -> (Vec3, Vec3) {
        let s = s.rem_euclid(self.length());
        let i = self.cum.partition_point(|&c| c <= s).clamp(1, self.pts.len() - 1);
        let (p, q) = (self.pts[i - 1], self.pts[i]);
        let span = (self.cum[i] - self.cum[i - 1]).max(1e-6);
        (p.lerp(q, (s - self.cum[i - 1]) / span), (q - p).normalize())
    }

    /// The rope as a closed polyline (its last point is its first).
    pub fn points(&self) -> &[Vec3] {
        &self.pts
    }

    /// How many chairs hang on it.
    pub fn chairs(&self) -> usize {
        (self.length() / CHAIR_EVERY).round() as usize
    }

    /// Where chair `i`'s grip is on the rope after `t` seconds, and which way it is going.
    pub fn chair_grip(&self, i: usize, t: f32) -> (Vec3, Vec3) {
        self.at(i as f32 * self.length() / self.chairs() as f32 + CHAIR_SPEED * t)
    }
}

/// Moves each chair along the rope, hanging straight down and facing the way it goes.
pub fn move_chairs(time: Res<Time>, lift: Option<Res<CableLoop>>, mut chairs: Query<(&Chair, &mut Transform)>) {
    let Some(lift) = lift else { return };
    let t = time.elapsed_secs();
    for (c, mut tr) in &mut chairs {
        let (grip, dir) = lift.chair_grip(c.0, t);
        tr.translation = grip;
        tr.rotation = Quat::from_rotation_y(dir.x.atan2(dir.z));
    }
}

/// The piste in its own frame: `u` across it (positive to the right, looking down), `v` down it
/// from the top.
struct Frame {
    top: Vec2,
    down: Vec2,
    right: Vec2,
    len: f32,
    lo: Vec2,
    hi: Vec2,
    /// The lift's line, bottom to top, for the ski tracks under it.
    lift: (Vec2, Vec2),
}

fn frame() -> Option<&'static Frame> {
    static FRAME: OnceLock<Option<Frame>> = OnceLock::new();
    FRAME
        .get_or_init(|| {
            let v = village::village()?;
            let (top, bottom) = v.piste;
            let lift = (v.lift.bottom.xz(), v.lift.top.xz());
            let down = (bottom - top).normalize();
            let reach = Vec2::splat(PISTE_HALF_WIDTH + 80.0);
            Some(Frame {
                top,
                down,
                right: Vec2::new(-down.y, down.x),
                len: top.distance(bottom),
                lo: top.min(bottom).min(lift.0).min(lift.1) - reach,
                hi: top.max(bottom).max(lift.0).max(lift.1) + reach,
                lift,
            })
        })
        .as_ref()
}

impl Frame {
    fn near(&self, p: Vec2) -> bool {
        p.cmpge(self.lo).all() && p.cmple(self.hi).all()
    }
    fn local(&self, p: Vec2) -> (f32, f32) {
        let d = p - self.top;
        (d.dot(self.right), d.dot(self.down))
    }
    fn world(&self, u: f32, v: f32) -> Vec3 {
        let p = self.top + self.right * u + self.down * v;
        Vec3::new(p.x, terrain::ground_height(p.x, p.y), p.y)
    }
    /// How much of (u, v) is on the run, with a soft, slightly ragged edge.
    fn cover(&self, u: f32, v: f32) -> f32 {
        let along = (-v).max(v - self.len).max(0.0);
        let d = (u * u + along * along).sqrt() + 1.2 * gradient_noise(v / 14.0, u.signum() * 5.0);
        1.0 - smoothstep(PISTE_HALF_WIDTH - 5.0, PISTE_HALF_WIDTH - 1.0, d)
    }
}

fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn mix(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t]
}

/// The snowcat's passes are this wide (m), and its tiller combs ribs this far apart into them.
const PASS: f32 = 5.4;
const RIB: f32 = 1.8;

/// The groomed snow of the piste at (x, z), if (x, z) is near it: how much of it is groomed (0 to
/// 1), and where it is across the snowcat's line (m, to the right looking down). The driver keeps to a line down
/// the fall line, give or take, so the tiller's ribs run along it ([`crate::snow`] combs them in).
pub fn groom(x: f32, z: f32) -> Option<(f32, f32)> {
    let f = frame()?;
    let p = Vec2::new(x, z);
    if !f.near(p) {
        return None;
    }
    let (u, v) = f.local(p);
    Some((f.cover(u, v).max(0.0), u + 0.5 * gradient_noise(v / 110.0, 3.0)))
}

/// The groomed snow at (x, z) on the piste or any of the runs: the most groomed of them, as
/// [`groom`].
pub fn groomed(x: f32, z: f32) -> Option<(f32, f32)> {
    match (groom(x, z), runs::groom(x, z)) {
        (Some(a), Some(b)) => Some(if a.0 >= b.0 { a } else { b }),
        (a, b) => a.or(b),
    }
}

/// The snow on the piste and under the lift, given the snow `c` the ground has at (x, z): the run
/// groomed in passes down the fall line, each pass ribbed and a little different from the next, a
/// shaded seam where two passes meet, and brighter than the loose snow beside it; and a few ski
/// tracks wandering down the powder under the lift.
pub fn paint_winter(c: [f32; 3], x: f32, z: f32) -> [f32; 3] {
    let Some(f) = frame() else { return c };
    let p = Vec2::new(x, z);
    if !f.near(p) {
        return c;
    }
    let mut c = c;
    if let Some((cover, line)) = groom(x, z).filter(|g| g.0 > 0.0) {
        let (u, v) = f.local(p);
        let uu = line + PASS * 0.5;
        let pass = (uu / PASS).floor();
        let at = uu / PASS - pass;
        let tone = 0.96 + 0.07 * terrain::hash_pub(pass as i32, 11);
        let seam = 1.0 - smoothstep(0.0, 0.12, at.min(1.0 - at));
        let rib = 0.5 + 0.5 * (TAU * uu / RIB).cos();
        let k = tone * (0.975 + 0.03 * rib) * (1.0 - 0.10 * seam) * (0.985 + 0.03 * fbm(u / 25.0, v / 25.0, 2));
        let groomed = [0.86 * k, 0.875 * k, 0.91 * k];
        c = mix(c, groomed, cover);
    }
    // Ski tracks in the powder under the lift, each a shaded groove swinging from turn to turn.
    let (la, lb) = f.lift;
    let ld = (lb - la).normalize();
    let along = (p - la).dot(ld);
    let lift_len = la.distance(lb);
    if along > 30.0 && along < lift_len - 30.0 {
        let across = (p - la).perp_dot(ld);
        for k in 0..3 {
            let kf = k as f32;
            let centre = -6.0 + 6.0 * kf + 4.5 * (along / (7.0 + 2.0 * kf) + kf * 2.1).sin();
            let groove = 1.0 - smoothstep(0.15, 0.6, (across - centre).abs());
            if groove > 0.0 {
                c = mix(c, [0.58, 0.62, 0.70], groove * 0.45);
            }
        }
    }
    c
}

/// The run in summer: a strip of meadow mown short, lighter, in faint bands down the slope.
pub fn paint_summer(c: [f32; 3], x: f32, z: f32) -> [f32; 3] {
    let Some(f) = frame() else { return c };
    let p = Vec2::new(x, z);
    if !f.near(p) {
        return c;
    }
    let (u, v) = f.local(p);
    let cover = f.cover(u, v);
    if cover <= 0.0 {
        return c;
    }
    let band = 0.5 + 0.5 * (PI * u / 2.4).sin().signum() * smoothstep(0.0, 0.3, (PI * u / 2.4).sin().abs());
    let k = (0.95 + 0.07 * band) * (0.9 + 0.2 * fbm(u / 9.0, v / 9.0, 2));
    let mown = [0.070 * k, 0.135 * k, 0.022 * k];
    mix(c, mown, cover * 0.75)
}

/// Marker poles along both edges of the run, about every forty metres: (foot, on the right going
/// down).
pub fn markers() -> Vec<(Vec3, bool)> {
    let Some(f) = frame() else { return vec![] };
    let n = (f.len / 40.0).round() as usize;
    let mut out = vec![];
    for i in 0..=n {
        let v = f.len * i as f32 / n as f32;
        for right in [false, true] {
            let u = if right { PISTE_HALF_WIDTH - 1.5 } else { -(PISTE_HALF_WIDTH - 1.5) };
            // The right-hand poles halfway between the left-hand ones.
            let v = if right { (v + 20.0).min(f.len) } else { v };
            out.push((f.world(u, v), right));
        }
    }
    out
}

/// Floodlight masts along the left edge of the lower half of the run.
pub fn floodlights() -> Vec<Vec3> {
    let Some(f) = frame() else { return vec![] };
    let mut out = vec![];
    let mut v = f.len - 25.0;
    while v > f.len * 0.4 {
        out.push(f.world(-(PISTE_HALF_WIDTH - 1.0), v));
        v -= 75.0;
    }
    out
}

/// Snow cannons on the right edge.
pub fn cannons() -> Vec<Vec3> {
    let Some(f) = frame() else { return vec![] };
    [0.3, 0.55, 0.8].iter().map(|k| f.world(PISTE_HALF_WIDTH - 1.0, f.len * k)).collect()
}

/// The snowcat, parked near the bottom of the run, facing up it: its foot and its yaw.
pub fn snowcat() -> (Vec3, f32) {
    let Some(f) = frame() else { return (Vec3::ZERO, 0.0) };
    let up = -f.down;
    (f.world(-14.0, f.len - 45.0), up.x.atan2(up.y))
}

/// A snowcat in its own frame (+z forward, its tracks' soles on y = 0): the red body and cab, the
/// black tracks and glass, the steel blade in front and the tiller behind, the orange beacon.
fn snowcat_parts() -> [Parts; 4] {
    let (mut body, mut black, mut steelwork, mut beacon) =
        (Parts::default(), Parts::default(), Parts::default(), Parts::default());
    for x in [-1.75, 1.75] {
        black.cube(Vec3::new(x, 0.5, 0.0), Vec3::new(1.0, 1.0, 5.2), Quat::IDENTITY);
    }
    body.cube(Vec3::new(0.0, 1.45, -0.4), Vec3::new(2.6, 0.9, 4.2), Quat::IDENTITY);
    black.cube(Vec3::new(0.0, 2.55, 0.6), Vec3::new(2.3, 1.3, 1.9), Quat::IDENTITY);
    body.cube(Vec3::new(0.0, 3.25, 0.6), Vec3::new(2.45, 0.14, 2.05), Quat::IDENTITY);
    for x in [-1.12, 1.12] {
        body.cube(Vec3::new(x, 2.55, 0.6), Vec3::new(0.08, 1.3, 0.25), Quat::IDENTITY);
    }
    steelwork.cube(Vec3::new(0.0, 0.75, 3.3), Vec3::new(4.6, 1.2, 0.22), Quat::from_rotation_x(-0.15));
    steelwork.bar(Vec3::new(-0.8, 0.9, 2.6), Vec3::new(-0.8, 0.8, 3.25), 0.15);
    steelwork.bar(Vec3::new(0.8, 0.9, 2.6), Vec3::new(0.8, 0.8, 3.25), 0.15);
    steelwork.cube(Vec3::new(0.0, 0.45, -3.35), Vec3::new(4.3, 0.55, 1.1), Quat::IDENTITY);
    beacon.cube(Vec3::new(0.0, 3.4, 0.6), Vec3::new(1.2, 0.14, 0.2), Quat::IDENTITY);
    [body, black, steelwork, beacon]
}

/// Builds boxes and bars into one mesh.
#[derive(Default)]
struct Parts(GeoBuilder);

impl Parts {
    /// A box of `size`, centred at `c`, turned by `rot`.
    fn cube(&mut self, c: Vec3, size: Vec3, rot: Quat) {
        let h = size / 2.0;
        for axis in 0..3 {
            for s in [-1.0f32, 1.0] {
                let mut n = Vec3::ZERO;
                n[axis] = s;
                let (a, b) = ((axis + 1) % 3, (axis + 2) % 3);
                let corner = |i: f32, j: f32| {
                    let mut p = n * h;
                    p[a] = i * h[a];
                    p[b] = j * h[b];
                    c + rot * p
                };
                let g = &mut self.0;
                let v: Vec<u32> = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]
                    .iter()
                    .map(|&(i, j)| g.vert(corner(i, j), Vec2::new((i + 1.0) / 2.0, (j + 1.0) / 2.0)))
                    .collect();
                g.quad(v[0], v[1], v[2], v[3], rot * n);
            }
        }
    }

    /// A square bar `w` thick from `a` to `b`.
    fn bar(&mut self, a: Vec3, b: Vec3, w: f32) {
        let d = b - a;
        let rot = Quat::from_rotation_arc(Vec3::Y, d.normalize());
        self.cube((a + b) / 2.0, Vec3::new(w, d.length(), w), rot);
    }

    fn mesh(self, meshes: &mut Assets<Mesh>) -> Handle<Mesh> {
        meshes.add(self.0.build())
    }
}

/// A quad chair, in its grip's frame (+z the way it travels): the frame and safety bar, and the
/// cushions.
fn chair() -> (Parts, Parts) {
    let (mut frame, mut pad) = (Parts::default(), Parts::default());
    let w = 1.05;
    let (back_z, top_y, seat_y) = (-0.45, -2.0, -2.62);
    // The grip on the rope, the hanger down from it and bent back to the top of the seat's back.
    frame.cube(Vec3::new(0.0, -0.08, 0.0), Vec3::new(0.25, 0.22, 0.55), Quat::IDENTITY);
    frame.bar(Vec3::new(0.0, -0.1, 0.0), Vec3::new(0.0, -1.6, 0.0), 0.09);
    frame.bar(Vec3::new(0.0, -1.6, 0.0), Vec3::new(0.0, top_y, back_z), 0.09);
    // The top rail, the sides down to the seat and forward under it.
    frame.bar(Vec3::new(-w, top_y, back_z), Vec3::new(w, top_y, back_z), 0.07);
    for x in [-w, w] {
        frame.bar(Vec3::new(x, top_y, back_z), Vec3::new(x, seat_y - 0.05, back_z + 0.05), 0.06);
        frame.bar(Vec3::new(x, seat_y - 0.05, back_z + 0.05), Vec3::new(x, seat_y - 0.05, 0.15), 0.06);
        // The safety bar's arms, from a pivot on the top rail forward and down.
        frame.bar(Vec3::new(x, top_y, back_z), Vec3::new(x, -2.22, 0.42), 0.045);
    }
    frame.bar(Vec3::new(-w, -2.22, 0.42), Vec3::new(w, -2.22, 0.42), 0.045);
    // The footrest hanging from it.
    for x in [-0.6, 0.6] {
        frame.bar(Vec3::new(x, -2.22, 0.42), Vec3::new(x, -2.95, 0.5), 0.04);
    }
    frame.bar(Vec3::new(-0.7, -2.95, 0.5), Vec3::new(0.7, -2.95, 0.5), 0.05);
    // The cushions: the seat, and the back leaning back a little.
    pad.cube(Vec3::new(0.0, seat_y, -0.15), Vec3::new(2.0, 0.09, 0.55), Quat::IDENTITY);
    pad.cube(Vec3::new(0.0, -2.3, back_z + 0.04), Vec3::new(2.0, 0.55, 0.08), Quat::from_rotation_x(-0.18));
    (frame, pad)
}

fn colour(materials: &mut Assets<StandardMaterial>, c: [f32; 3], rough: f32, metal: f32) -> Handle<StandardMaterial> {
    materials.add(StandardMaterial {
        base_color: Color::srgb(c[0], c[1], c[2]),
        perceptual_roughness: rough,
        metallic: metal,
        ..default()
    })
}

/// The lift: its pylons, the rope, the bullwheels and the chairs; and in winter the piste's poles,
/// lights, cannons, the snowcat and the flags at the bottom station.
pub fn spawn_ski_area(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    images: &mut Assets<Image>,
) {
    let Some(v) = village::village() else { return };
    let steel = colour(materials, [0.55, 0.57, 0.60], 0.45, 0.8);
    let rope = colour(materials, [0.12, 0.12, 0.13], 0.5, 0.6);
    let cushion = colour(materials, [0.08, 0.16, 0.42], 0.7, 0.0);
    let l = &v.lift;
    let (a, b) = (l.bottom.xz(), l.top.xz());
    let dir = (b - a).normalize();
    let yaw = (-dir.y).atan2(dir.x);

    // Each pylon: a post, a crossarm carrying the rope's two sides.
    let mut pylons = Parts::default();
    for &(foot, h) in &l.pylons {
        pylons.bar(foot, foot + Vec3::Y * h, 0.7);
        pylons.cube(foot + Vec3::Y * h, Vec3::new(0.4, 0.4, CABLE_GAP + 1.4), Quat::from_rotation_y(yaw));
    }
    commands.spawn(rt(pylons.mesh(meshes), steel.clone(), Transform::IDENTITY));

    // The rope, as one mesh; the bullwheels on their posts.
    let lp = CableLoop::of(l);
    let mut wire = Parts::default();
    for w in lp.points().windows(2) {
        wire.bar(w[0], w[1], 0.06);
    }
    commands.spawn((rt(wire.mesh(meshes), rope, Transform::IDENTITY), NotShadowCaster));
    stations::spawn_stations(commands, meshes, materials, images, l, &lp);

    // The chairs, placed where they are at the start; `move_chairs` carries them round.
    let (frame, pad) = chair();
    let (frame, pad) = (frame.mesh(meshes), pad.mesh(meshes));
    for i in 0..lp.chairs() {
        let (grip, d) = lp.chair_grip(i, 0.0);
        let at = Transform::from_translation(grip).with_rotation(Quat::from_rotation_y(d.x.atan2(d.z)));
        commands.spawn((rt(frame.clone(), steel.clone(), at), Chair(i)));
        commands.spawn((rt(pad.clone(), cushion.clone(), at), Chair(i)));
    }
    commands.insert_resource(lp);

    if crate::environment::winter() {
        spawn_winter(commands, meshes, materials, l, yaw);
    }
}

fn spawn_winter(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    l: &Lift,
    yaw: f32,
) {
    let Some(f) = frame() else { return };
    let red = colour(materials, [0.75, 0.05, 0.04], 0.6, 0.0);
    let orange = colour(materials, [1.0, 0.38, 0.02], 0.55, 0.0);
    let yellow = colour(materials, [0.95, 0.70, 0.05], 0.5, 0.1);
    let grey = colour(materials, [0.35, 0.36, 0.38], 0.5, 0.6);
    let dark = colour(materials, [0.03, 0.03, 0.035], 0.4, 0.2);
    let blue = colour(materials, [0.05, 0.18, 0.62], 0.7, 0.0);
    let lamp = materials.add(StandardMaterial {
        base_color: Color::srgb(0.9, 0.85, 0.7),
        emissive: LinearRgba::rgb(1.0 * 300.0, 0.82 * 300.0, 0.6 * 300.0),
        ..default()
    });
    let world = |p: Parts, m: &Handle<StandardMaterial>, cmd: &mut Commands, meshes: &mut Assets<Mesh>| {
        cmd.spawn(rt(p.mesh(meshes), m.clone(), Transform::IDENTITY));
    };

    // Marker poles: the piste's red, orange-topped on the right going down.
    let (mut poles, mut tops) = (Parts::default(), Parts::default());
    for (foot, right) in markers() {
        let h = if right { 1.55 } else { 1.9 };
        poles.bar(foot - Vec3::Y * 0.3, foot + Vec3::Y * h, 0.06);
        if right {
            tops.bar(foot + Vec3::Y * h, foot + Vec3::Y * 1.9, 0.065);
        }
    }
    world(poles, &red, commands, meshes);
    world(tops, &orange, commands, meshes);

    // Red padding round each pylon's foot.
    let mut padding = Parts::default();
    for &(foot, _) in &l.pylons {
        padding.cube(foot + Vec3::Y * 1.1, Vec3::new(1.5, 2.6, 1.5), Quat::from_rotation_y(yaw));
    }
    world(padding, &red, commands, meshes);

    // Floodlights: a mast, a crossbar and two lamps turned down toward the run.
    let (mut masts, mut lamps) = (Parts::default(), Parts::default());
    let toward = Vec3::new(f.right.x, 0.0, f.right.y);
    let along = Vec3::new(f.down.x, 0.0, f.down.y);
    let face = Quat::from_rotation_arc(Vec3::Z, toward) * Quat::from_rotation_x(0.6);
    for foot in floodlights() {
        let top = foot + Vec3::Y * 11.0;
        masts.bar(foot - Vec3::Y * 0.3, top, 0.22);
        masts.bar(top - along * 0.9, top + along * 0.9, 0.12);
        for s in [-0.75, 0.75] {
            lamps.cube(top + along * s + toward * 0.3 - Vec3::Y * 0.1, Vec3::new(0.7, 0.45, 0.25), face);
        }
    }
    world(masts, &grey, commands, meshes);
    commands.spawn((rt(lamps.mesh(meshes), lamp, Transform::IDENTITY), NotShadowCaster));

    // Snow cannons: a fan gun on a short tower, aimed up over the run.
    let (mut towers, mut guns, mut rims) = (Parts::default(), Parts::default(), Parts::default());
    let aim = Quat::from_rotation_arc(Vec3::Y, (-toward + Vec3::Y * 0.5).normalize());
    for foot in cannons() {
        towers.cube(foot + Vec3::Y * 0.3, Vec3::new(0.9, 0.6, 0.9), Quat::IDENTITY);
        towers.bar(foot, foot + Vec3::Y * 3.6, 0.2);
        let head = foot + Vec3::Y * 3.9;
        guns.cube(head, Vec3::new(1.15, 1.3, 1.15), aim * Quat::from_rotation_y(PI / 4.0));
        rims.cube(head + aim * Vec3::Y * 0.7, Vec3::new(1.25, 0.15, 1.25), aim * Quat::from_rotation_y(PI / 4.0));
    }
    world(towers, &grey, commands, meshes);
    world(guns, &yellow, commands, meshes);
    world(rims, &dark, commands, meshes);

    // The snowcat, parked.
    let (foot, cat_yaw) = snowcat();
    let [body, black, steelwork, beacon] = snowcat_parts();
    let at = Transform::from_translation(foot).with_rotation(Quat::from_rotation_y(cat_yaw));
    commands.spawn(rt(body.mesh(meshes), red.clone(), at));
    commands.spawn(rt(black.mesh(meshes), dark.clone(), at));
    commands.spawn(rt(steelwork.mesh(meshes), grey.clone(), at));
    commands.spawn(rt(beacon.mesh(meshes), orange.clone(), at));

    // Feather flags either side of the front of the bottom station's deck.
    let lift_dir = (l.top - l.bottom).with_y(0.0).normalize();
    let side = Vec3::new(-lift_dir.z, 0.0, lift_dir.x);
    let mut flag_poles = Parts::default();
    let mut flags: [Parts; 3] = Default::default();
    for (k, s) in [-8.0f32, -10.0, 8.0, 10.0].into_iter().enumerate() {
        let p = l.at_station(0, DECK_OUT.1 + 1.5 + k as f32 % 2.0 * 2.5, s);
        let foot = Vec3::new(p.x, terrain::ground_height(p.x, p.y), p.y);
        flag_poles.bar(foot - Vec3::Y * 0.3, foot + Vec3::Y * 4.6, 0.05);
        let cloth = foot + Vec3::Y * 2.9 + side * s.signum() * 0.4;
        flags[[0, 1, 2, 0][k]].cube(cloth, Vec3::new(0.03, 3.2, 0.75), Quat::from_rotation_arc(Vec3::Z, side));
    }
    world(flag_poles, &grey, commands, meshes);
    for (flag, m) in flags.into_iter().zip([&red, &blue, &yellow]) {
        world(flag, m, commands, meshes);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terrain::ground_height;
    use visualization_world::village::{self, PISTE_HALF_WIDTH};

    fn lift() -> &'static village::Lift {
        &village::village().expect("the valley has its village").lift
    }

    fn seg_dist(p: Vec2, a: Vec2, b: Vec2) -> f32 {
        let ab = b - a;
        let t = ((p - a).dot(ab) / ab.length_squared().max(1e-6)).clamp(0.0, 1.0);
        p.distance(a + ab * t)
    }

    fn on_loop(c: &CableLoop, p: Vec3) -> f32 {
        c.points().windows(2).map(|w| p.distance(nearest(w[0], w[1], p))).fold(f32::MAX, f32::min)
    }

    fn nearest(a: Vec3, b: Vec3, p: Vec3) -> Vec3 {
        let ab = b - a;
        a + ab * ((p - a).dot(ab) / ab.length_squared().max(1e-9)).clamp(0.0, 1.0)
    }

    /// The rope runs up one side of the lift and down the other: twice the lift's length and once
    /// round each bullwheel, never far from the lift's line.
    #[test]
    fn the_cable_loops_up_one_side_and_down_the_other() {
        let l = lift();
        let c = CableLoop::of(l);
        // The rope's length up the slope, end to end (it climbs steeply near the top).
        let len = Vec3::new(l.bottom.x, l.cable_bottom, l.bottom.z).distance(Vec3::new(l.top.x, l.cable_top, l.top.z));
        assert!(
            c.length() > 2.0 * len * 0.97 && c.length() < 2.0 * len * 1.08,
            "the loop is {:.0} m for a {len:.0} m lift",
            c.length()
        );
        for p in c.points() {
            assert!(seg_dist(p.xz(), l.bottom.xz(), l.top.xz()) < 3.0, "{p} strays from the lift's line");
        }
        // The first half climbs, the second comes down.
        let (up, _) = c.at(c.length() * 0.25);
        let (down, _) = c.at(c.length() * 0.75);
        let (_, t_up) = c.at(c.length() * 0.25);
        let (_, t_down) = c.at(c.length() * 0.75);
        assert!(t_up.y > 0.0 && t_down.y < 0.0, "up {t_up}, down {t_down}");
        assert!(up.distance(down) > 3.0, "the two sides are apart");
    }

    /// Between two pylons the rope sags below the straight line from one to the other.
    #[test]
    fn the_cable_sags_between_its_supports() {
        let l = lift();
        let c = CableLoop::of(l);
        let (foot, h) = l.pylons[0];
        let top = foot + Vec3::Y * h;
        let (foot2, h2) = l.pylons[1];
        let top2 = foot2 + Vec3::Y * h2;
        let mid = (top + top2) / 2.0;
        // The loop's point nearest the middle of the span (on the up side, a little off the line).
        let low = c.points().iter().filter(|p| p.xz().distance(mid.xz()) < 4.0).map(|p| p.y).fold(f32::MAX, f32::min);
        let sag = mid.y - low;
        let span = top.distance(top2);
        assert!(sag > span * 0.005 && sag < span * 0.03, "sags {sag:.2} m over {span:.0} m");
    }

    /// Over ten minutes each chair stays on the rope, moves along it at the lift's speed, and its
    /// seat stays off the ground.
    #[test]
    fn chairs_ride_the_cable_at_the_lifts_speed() {
        let c = CableLoop::of(lift());
        let n = c.chairs();
        assert!(n >= 20, "{n} chairs");
        let gap = c.length() / n as f32;
        assert!((30.0..50.0).contains(&gap), "a chair every {gap:.0} m");
        let mut t = 0.0;
        while t < 600.0 {
            for i in (0..n).step_by(3) {
                let (grip, dir) = c.chair_grip(i, t);
                assert!(on_loop(&c, grip) < 0.05, "chair {i} at {t:.0} s is off the cable");
                assert!((dir.length() - 1.0).abs() < 1e-3);
                let seat = grip.y - HANG;
                let ground = ground_height(grip.x, grip.z);
                assert!(seat > ground + 0.4, "chair {i} at {t:.0} s scrapes the ground ({:.1} m)", seat - ground);
                let (later, _) = c.chair_grip(i, t + 1.0);
                let moved = later.distance(grip);
                assert!(moved > 1.9 && moved < CHAIR_SPEED + 0.01, "chair {i} moved {moved:.2} m in a second");
            }
            t += 13.7;
        }
    }

    fn frame() -> (Vec2, Vec2, Vec2, f32) {
        let (top, bottom) = village::village().unwrap().piste;
        let down = (bottom - top).normalize();
        (top, bottom, Vec2::new(-down.y, down.x), top.distance(bottom))
    }

    /// Marker poles stand along both edges of the piste every forty metres or so, on the ground.
    #[test]
    fn marker_poles_line_both_edges_of_the_piste() {
        let (top, bottom, _, len) = frame();
        let m = markers();
        for right in [false, true] {
            let side: Vec<_> = m.iter().filter(|(_, r)| *r == right).collect();
            assert!(side.len() as f32 >= len / 45.0, "{} poles on one side of a {len:.0} m run", side.len());
        }
        for (p, _) in &m {
            let d = seg_dist(p.xz(), top, bottom);
            assert!((d - PISTE_HALF_WIDTH).abs() < 3.0, "a pole {d:.1} m from the middle");
            assert!((p.y - ground_height(p.x, p.z)).abs() < 0.05, "a pole floats");
        }
    }

    /// The floodlights and the snow cannons stand by the piste's edge, clear of the trees; the
    /// snowcat is parked at the bottom of the run, on it.
    #[test]
    fn the_lights_cannons_and_snowcat_stand_by_the_run() {
        let (top, bottom, _, _) = frame();
        let lights = floodlights();
        let guns = cannons();
        assert!(lights.len() >= 4 && guns.len() >= 2, "{} lights, {} cannons", lights.len(), guns.len());
        let trees = crate::terrain::trees();
        for p in lights.iter().chain(&guns) {
            let d = seg_dist(p.xz(), top, bottom);
            assert!((d - PISTE_HALF_WIDTH).abs() < 4.0, "{p} is {d:.1} m from the middle");
            assert!((p.y - ground_height(p.x, p.z)).abs() < 0.05);
            let tree = trees.iter().map(|t| t.pos.xz().distance(p.xz())).fold(f32::MAX, f32::min);
            assert!(tree > 2.5, "a tree {tree:.1} m from {p}");
        }
        let (cat, _) = snowcat();
        assert!(village::piste(cat.x, cat.z) > 0.9, "the snowcat is on the piste");
        assert!(cat.xz().distance(bottom) < 120.0, "near the bottom");
        assert!(!village::indoors(cat.x, cat.z));
    }

    fn lum(c: [f32; 3]) -> f32 {
        c[0] * 0.2126 + c[1] * 0.7152 + c[2] * 0.0722
    }

    /// The groomed run is brighter than the snow beside it and striped along the fall line: its
    /// colour changes across the run, hardly along it.
    #[test]
    fn the_piste_is_groomed_in_stripes_down_the_fall_line() {
        let (top, bottom, right, _) = frame();
        let snow = [0.80, 0.82, 0.86];
        let mid = (top + bottom) / 2.0;
        let at = |p: Vec2| lum(paint_winter(snow, p.x, p.y));
        let across: Vec<f32> = (0..200).map(|k| at(mid + right * (-20.0 + k as f32 * 0.2))).collect();
        let down = (bottom - top).normalize();
        let along: Vec<f32> = (0..200).map(|k| at(mid + right * 3.3 + down * (k as f32 * 0.2))).collect();
        let spread = |v: &[f32]| {
            let m = v.iter().sum::<f32>() / v.len() as f32;
            (v.iter().map(|x| (x - m) * (x - m)).sum::<f32>() / v.len() as f32).sqrt()
        };
        assert!(spread(&across) > 2.5 * spread(&along), "across {:.4}, along {:.4}", spread(&across), spread(&along));
        let mean = across.iter().sum::<f32>() / across.len() as f32;
        assert!(mean > lum(snow), "groomed {mean:.3} vs snow {:.3}", lum(snow));
        let off = mid + right * (PISTE_HALF_WIDTH + 60.0);
        assert_eq!(paint_winter(snow, off.x, off.y), snow, "the forest beside it is untouched");
    }

    /// In summer the run is a mown strip of grass, the meadow beside it left alone.
    #[test]
    fn in_summer_the_piste_is_mown_grass() {
        let (top, bottom, right, _) = frame();
        let meadow = [0.06, 0.13, 0.02];
        let mid = (top + bottom) / 2.0;
        let on = paint_summer(meadow, mid.x, mid.y);
        assert_ne!(on, meadow);
        assert!(on[1] > on[0] && on[1] > on[2], "still green: {on:?}");
        let off = mid + right * (PISTE_HALF_WIDTH + 30.0);
        assert_eq!(paint_summer(meadow, off.x, off.y), meadow);
    }
}
