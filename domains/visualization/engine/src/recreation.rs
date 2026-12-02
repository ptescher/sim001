//! Recreation on the valley floor (the world's `recreation`): the loop and the sledging hill.
//!
//! In winter the loop is a groomed cross-country trail, painted into the snow ([`paint_winter`]):
//! a corduroy lane down the middle and a classic track set either side, whose grooves are also
//! drawn up close as thin ribbons pressed into the snow ([`grooves`]). Skiers go round it in the
//! tracks in a diagonal stride, half of them each way. On the sledging hill a trodden run comes
//! down the slope with a path back up beside it; sledders slide down on wooden sledges, walk back
//! up pulling them on a rope, and a few people stand watching at the foot.
//!
//! In summer the loop is a mown path worn bare down its middle ([`paint_summer`]), with a few
//! people walking or jogging round it, and the sledging slope is meadow, with people sitting on
//! blankets on it.
//!
//! Where everyone is is a pure function of the time ([`round_at`], [`sledder_at`]); the systems
//! [`move_rounders`] and [`move_sledders`] put them there. They are only drawn: the drone flies
//! through them.

use crate::mesh_util::GeoBuilder;
use crate::model::rt;
use crate::people::{self, HIP, HIP_SIDE, Route, Stride};
use crate::terrain::{fbm, gradient_noise, ground_height, smoothstep};
use bevy::camera::visibility::VisibilityRange;
use bevy::light::NotShadowCaster;
use bevy::prelude::*;
use std::f32::consts::{PI, TAU};
use visualization_world::recreation::{
    self, GROOVE_OFFSET, GROOVE_WIDTH, RUN_HALF_WIDTH, Recreation, SET_OFFSET, Sledging, TRACK_HALF_WIDTH, WALK_OFFSET,
};

/// How many go round the loop: skiers in winter, walkers and joggers in summer.
const SKIERS: u32 = 12;
const WALKERS: u32 = 5;
const JOGGERS: u32 = 2;
/// How many sledge, and how many stand watching at the foot of the run.
const SLEDDERS: u32 = 12;
const WATCHERS: u32 = 3;
/// A diagonal stride: how fast (m/s, give or take a fifth) and how far one goes in one cycle of
/// both legs (m).
const SKI_SPEED: f32 = 3.2;
const SKI_CYCLE: f32 = 2.8;
/// How far the legs swing in the stride (rad), and how far forward the skier leans (rad).
const SKI_SWING: f32 = 0.42;
const SKI_LEAN: f32 = 0.2;
/// Walking and jogging (m/s), and the distance of one cycle of both legs (m).
const WALK_SPEED: f32 = 1.3;
const WALK_CYCLE: f32 = 1.4;
const JOG_SPEED: f32 = 2.9;
const JOG_CYCLE: f32 = 2.4;
/// Sledging: the mean speed down the run (m/s), walking back up (m/s), and the wait at the top (s).
const SLIDE: f32 = 3.8;
const CLIMB: f32 = 1.0;
const WAIT: f32 = 15.0;
/// A sledge's seat is this high (m); the sledge trails this far behind the one pulling it (m).
const SEAT: f32 = 0.22;
const TOW: f32 = 1.9;
/// The grooves are this far above the ground (m), and drawn this far from the eye (m).
const GROOVE_UP: f32 = 0.02;
const GROOVES_SEEN_TO: f32 = 220.0;
/// Past this distance (m) a person is not drawn.
const SEEN_TO: f32 = 700.0;

fn rnd(i: u32, k: u32) -> f32 {
    crate::terrain::hash_pub(i as i32 * 3571 + 61, k as i32 * 48_611 - 23)
}

fn mix(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t]
}

fn scale(a: [f32; 3], k: f32) -> [f32; 3] {
    [a[0] * k, a[1] * k, a[2] * k]
}

// ---- the ground ----

/// The run's own frame at `p`: how far down from the top, and how far across toward its side.
fn run_frame(s: &Sledging, p: Vec2) -> (f32, f32) {
    let d = p - s.top;
    (d.dot(s.down()), d.dot(s.side))
}

/// The ground in winter with the trail and the sledging hill on it.
pub fn paint_winter(c: [f32; 3], x: f32, z: f32) -> [f32; 3] {
    let mut c = c;
    if let Some((d, along)) = recreation::across(x, z) {
        let cover = 1.0 - smoothstep(TRACK_HALF_WIDTH - 0.25, TRACK_HALF_WIDTH + 0.25, d.abs());
        if cover > 0.0 {
            // Groomed: smooth and even, a little greyer and cooler than the drifted snow (it has
            // no loose crystals to sparkle), the tiller's corduroy in faint ribs along it.
            let rib = 0.5 + 0.5 * (TAU * d / 0.45).cos();
            let k = (0.92 + 0.015 * rib) * (0.985 + 0.03 * fbm(along / 30.0, d / 4.0 + 3.0, 2));
            c = mix(c, [0.82 * k, 0.85 * k, 0.91 * k], cover);
            // The low walls of loose snow the groomer leaves at its edges: lit on their crest just
            // outside the trail, in shade at their foot just inside it.
            let out = d.abs() - TRACK_HALF_WIDTH;
            let crest = 1.0 - smoothstep(0.0, 0.35, (out - 0.25).abs());
            let foot = 1.0 - smoothstep(0.0, 0.3, (out + 0.15).abs());
            c = mix(c, scale(c, 1.06), crest * 0.8);
            c = mix(c, scale(c, 0.84), foot * 0.8);
            // The classic track sets: two grooves each, in shadow; from any distance a soft grey
            // band, which a texel cannot split into two.
            for set in [-SET_OFFSET, SET_OFFSET] {
                let w = (d - set).abs();
                let pair = 1.0 - smoothstep(0.05, GROOVE_OFFSET + 0.3, w);
                c = mix(c, [0.52, 0.57, 0.67], 0.4 * pair);
            }
        }
    }
    let (run, walk) = recreation::run(x, z);
    if (run > 0.0 || walk > 0.0)
        && let Some(r) = recreation::recreation()
    {
        let (along, across) = run_frame(&r.sledging, Vec2::new(x, z));
        // Packed by the sledges, a little grey, streaked down the hill by their runners.
        let lanes = across * 1.4 + 0.8 * gradient_noise(along / 35.0, across / 6.0);
        let lane = lanes - lanes.floor();
        let runner = (1.0 - smoothstep(0.03, 0.12, (lane - 0.5).abs()))
            * smoothstep(0.35, 0.6, fbm(lanes.floor() * 0.37, along / 40.0, 2));
        let k = 0.94 + 0.08 * fbm(across * 0.8, along / 12.0, 2);
        let packed = mix([0.72 * k, 0.73 * k, 0.77 * k], [0.52, 0.55, 0.63], runner * 0.7);
        c = mix(c, packed, run * 0.9);
        // The path back up, trodden in footprints.
        let prints = 0.9 + 0.15 * fbm(x / 0.5, z / 0.5, 2);
        c = mix(c, scale([0.70, 0.70, 0.72], prints), walk * 0.6);
    }
    c
}

/// The ground in summer with the loop on it: a strip of meadow mown short, worn bare down its
/// middle.
pub fn paint_summer(c: [f32; 3], x: f32, z: f32) -> [f32; 3] {
    let Some((d, along)) = recreation::across(x, z) else { return c };
    let cover = 1.0 - smoothstep(TRACK_HALF_WIDTH - 0.4, TRACK_HALF_WIDTH + 0.2, d.abs());
    if cover <= 0.0 {
        return c;
    }
    let k = 0.93 + 0.14 * fbm(along / 7.0, d / 2.0, 2);
    let c = mix(c, [0.074 * k, 0.13 * k, 0.026 * k], cover * 0.7);
    let worn = WORN + 0.18 * gradient_noise(along / 4.0, 1.7);
    let bare = 1.0 - smoothstep(worn - 0.2, worn + 0.15, d.abs());
    let earth = scale([0.17, 0.14, 0.10], 0.85 + 0.25 * fbm(x / 0.7, z / 0.7, 2));
    mix(c, earth, bare * 0.85)
}

/// Half the width of the bare path down the middle of the mown strip in summer (m).
pub const WORN: f32 = 0.5;

/// How the summer grass grows on the loop: none on its worn middle, mown short either side.
/// Returns how much is bare (0 to 1) and how much is mown.
pub fn mown(x: f32, z: f32) -> (f32, f32) {
    // The grass is flattened under the picnic blankets.
    if let Some(r) = recreation::recreation()
        && r.picnics.iter().any(|p| p.at.distance(Vec2::new(x, z)) < 2.2)
    {
        return (1.0, 1.0);
    }
    let Some((d, _)) = recreation::across(x, z) else { return (0.0, 0.0) };
    let bare = 1.0 - smoothstep(WORN - 0.1, WORN + 0.2, d.abs());
    let mown = 1.0 - smoothstep(TRACK_HALF_WIDTH - 0.3, TRACK_HALF_WIDTH + 0.2, d.abs());
    (bare, mown)
}

/// The grooves of the classic track sets, pressed into the snow: one thin ribbon for each,
/// along the loop, `GROOVE_UP` above the ground, in pieces of about `piece` metres (x, z each
/// piece's middle, its vertices about it).
pub fn grooves(r: &Recreation, piece: f32) -> Vec<(Vec3, Mesh)> {
    let line = visualization_world::village::points_along(&r.ski_loop, 2.0);
    let n = line.len();
    let per = (piece / 2.0).max(2.0) as usize;
    let mut out = vec![];
    let mut start = 0;
    while start + 1 < n {
        let end = (start + per).min(n - 1);
        let mid = line[(start + end) / 2];
        let origin = Vec3::new(mid.x, ground_height(mid.x, mid.y), mid.y);
        let mut g = GeoBuilder::default();
        for set in [-SET_OFFSET, SET_OFFSET] {
            for groove in [-GROOVE_OFFSET, GROOVE_OFFSET] {
                let off = set + groove;
                let mut last: Option<(u32, u32)> = None;
                for i in start..=end {
                    let d = (line[(i + 1).min(n - 1)] - line[i.saturating_sub(1)]).normalize_or_zero();
                    let side = d.perp();
                    let p = line[i] + side * off;
                    let (a, b) = (p + side * GROOVE_WIDTH / 2.0, p - side * GROOVE_WIDTH / 2.0);
                    let at = |q: Vec2| Vec3::new(q.x, ground_height(q.x, q.y) + GROOVE_UP, q.y) - origin;
                    let s = i as f32 * 2.0;
                    let (ia, ib) = (g.vert(at(a), Vec2::new(0.0, s)), g.vert(at(b), Vec2::new(1.0, s)));
                    if let Some((pa, pb)) = last {
                        g.quad(pa, pb, ib, ia, Vec3::Y);
                    }
                    last = Some((ia, ib));
                }
            }
        }
        out.push((origin, g.build()));
        start = end;
    }
    out
}

// ---- going round the loop ----

/// Someone going round the loop: at `speed` (m/s) from `offset` (m round it), `across` the
/// trail's middle (m, positive to the left of the loop's way round), the other way round if
/// `back`; skiing (in the tracks) or on foot.
#[derive(Component, Clone, Copy, Debug)]
pub struct Rounder {
    pub speed: f32,
    pub offset: f32,
    pub across: f32,
    pub back: bool,
    pub skiing: bool,
}

/// The loop, as a route round, for the systems.
#[derive(Resource, Clone, Debug)]
pub struct Loop(pub Route);

/// Where someone going round the loop is at time `t` (x, z) and which way they go.
pub fn round_at(route: &Route, k: &Rounder, t: f32) -> (Vec2, Vec2) {
    let s = if k.back { k.offset - k.speed * t } else { k.offset + k.speed * t };
    let (p, d) = route.at(s);
    let d = if k.back { -d } else { d };
    // `across` is to the left of the loop's own way round, whichever way one goes.
    let left = if k.back { -d.perp() } else { d.perp() };
    (p + left * k.across, d)
}

/// The skiers (in winter) or the walkers and joggers (in summer) going round the loop. A skier
/// keeps to the track set on their right, so half go each way round in the two sets.
pub fn rounders(route: &Route, winter: bool) -> Vec<Rounder> {
    let length = route.length();
    if winter {
        (0..SKIERS)
            .map(|i| {
                let back = i % 2 == 1;
                // The set on the right of the way one goes.
                let across = if back { SET_OFFSET } else { -SET_OFFSET };
                let speed = SKI_SPEED * (0.8 + 0.4 * rnd(i, 1));
                Rounder { speed, offset: length * rnd(i, 2), across, back, skiing: true }
            })
            .collect()
    } else {
        (0..WALKERS + JOGGERS)
            .map(|i| {
                let jog = i >= WALKERS;
                let speed = if jog { JOG_SPEED } else { WALK_SPEED } * (0.85 + 0.3 * rnd(i, 3));
                let across = (rnd(i, 4) - 0.5) * WORN;
                Rounder { speed, offset: length * rnd(i, 5), across, back: rnd(i, 6) < 0.4, skiing: false }
            })
            .collect()
    }
}

/// A part of a skier that swings with the stride: a ski sliding back and forth under its foot
/// (along x, `amp` metres), or a pole swinging about its hand (about z, `amp` radians about
/// `bias`).
#[derive(Component, Clone, Copy, Debug)]
pub struct Swing {
    pub pole: bool,
    pub amp: f32,
    pub bias: f32,
    pub rate: f32,
    pub phase: f32,
    pub base: Vec3,
}

/// Puts everyone going round the loop where they are now (square to the slope along the way
/// they go), and swings the skiers' skis and poles. Their legs swing with the town's people
/// (`people::move_people`).
pub fn move_rounders(
    time: Res<Time>,
    route: Option<Res<Loop>>,
    mut rounders: Query<(&Rounder, &mut Transform), Without<Swing>>,
    mut parts: Query<(&Swing, &mut Transform), Without<Rounder>>,
) {
    let Some(route) = route else { return };
    let t = time.elapsed_secs();
    for (k, mut at) in &mut rounders {
        let scale = at.scale;
        *at = round_pose(&route.0, k, t, ground_height).with_scale(scale);
    }
    for (s, mut at) in &mut parts {
        let w = s.amp * (s.rate * t + s.phase).sin();
        if s.pole {
            at.rotation = Quat::from_rotation_z(s.bias + w);
        } else {
            at.translation = s.base + Vec3::X * w;
        }
    }
}

/// Where someone going round the loop stands at time `t`: on the ground `ground(x, z)`, facing
/// the way they go, square to the slope along it.
pub fn round_pose(route: &Route, k: &Rounder, t: f32, ground: impl Fn(f32, f32) -> f32) -> Transform {
    let (p, d) = round_at(route, k, t);
    let h = ground(p.x, p.y);
    let pitch = (ground(p.x + d.x, p.y + d.y) - h).atan();
    let yaw = Quat::from_rotation_y((-d.y).atan2(d.x));
    Transform::from_xyz(p.x, h, p.y).with_rotation(yaw * Quat::from_rotation_z(pitch))
}

// ---- sledging ----

/// A sledder's round: slide down the run `lane` metres across it (toward its side), stop `stop`
/// metres past its foot, walk back up the path at `climb` m/s pulling the sledge, wait at the
/// top, and go again; `phase` seconds into the round at the start.
#[derive(Clone, Copy, Debug)]
pub struct Sledge {
    pub lane: f32,
    pub stop: f32,
    pub slide: f32,
    pub climb: f32,
    pub phase: f32,
}

/// What a sledder is doing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Doing {
    Sliding,
    Walking,
    Waiting,
}

impl Sledge {
    /// How far the slide goes, from the top (m).
    fn slide_length(&self, s: &Sledging) -> f32 {
        s.length() + self.stop
    }

    /// The way back up: across to the path, up it, and across to the lane at the top.
    pub fn climb_route(&self, s: &Sledging) -> Route {
        let l = self.slide_length(s);
        Route::new(
            &[s.at(l, self.lane), s.at(l - 3.0, WALK_OFFSET), s.at(3.0, WALK_OFFSET), s.at(0.0, self.lane)],
            false,
        )
    }

    /// How long a round takes (s): the slide, the climb and the wait.
    fn period(&self, s: &Sledging, climb: &Route) -> (f32, f32, f32) {
        let slide = self.slide_length(s) / self.slide;
        let walk = climb.length() / self.climb;
        (slide, walk, slide + walk + WAIT)
    }
}

/// Where sledder `k` is at time `t` (x, z), which way they face, and what they are doing. The
/// slide speeds up from the top and slows to a stop on the runout, swaying a little from side to
/// side.
pub fn sledder_at(s: &Sledging, k: &Sledge, climb: &Route, t: f32) -> (Vec2, Vec2, Doing) {
    let (slide, walk, period) = k.period(s, climb);
    let u = (t + k.phase).rem_euclid(period);
    if u < slide {
        let f = u / slide;
        let along = k.slide_length(s) * (1.0 - (PI * f).cos()) / 2.0;
        let sway = 0.8 * (along / 14.0 + k.lane).sin();
        let p = s.at(along, k.lane + sway);
        let q = s.at(along + 0.5, k.lane + 0.8 * ((along + 0.5) / 14.0 + k.lane).sin());
        (p, (q - p).normalize_or(s.down()), Doing::Sliding)
    } else if u < slide + walk {
        let (p, d) = climb.at((u - slide) * k.climb);
        (p, d, Doing::Walking)
    } else {
        (s.at(0.0, k.lane), s.down(), Doing::Waiting)
    }
}

/// The sledders' rounds: in lanes across the run, at different speeds, starting at different
/// times.
pub fn sledges(s: &Sledging) -> Vec<Sledge> {
    (0..SLEDDERS)
        .map(|i| {
            let lane = (RUN_HALF_WIDTH - 2.0) * (2.0 * (i as f32 + 0.5) / SLEDDERS as f32 - 1.0) + rnd(i, 10) - 0.5;
            let k = Sledge {
                lane,
                stop: s.runout * (0.4 + 0.5 * rnd(i, 11)),
                slide: SLIDE * (0.85 + 0.3 * rnd(i, 12)),
                climb: CLIMB * (0.85 + 0.3 * rnd(i, 13)),
                phase: 0.0,
            };
            let climb = k.climb_route(s);
            Sledge { phase: k.period(s, &climb).2 * rnd(i, 14), ..k }
        })
        .collect()
}

/// A sledder, with their sledge and its rope (entities of their own).
#[derive(Component, Clone, Debug)]
pub struct Sledder {
    pub k: Sledge,
    pub climb: Route,
    pub sledge: Entity,
    pub rope: Entity,
    pub stride: f32,
}

/// A sledder's leg: sitting, stretched out in front; walking, swinging.
#[derive(Component, Clone, Copy, Debug)]
pub struct SledLeg {
    pub phase: f32,
}

/// The sledging hill, for the systems.
#[derive(Resource, Clone, Copy, Debug)]
pub struct Hill(pub Sledging);

/// How someone (and their sledge) stands for what they are doing at `p`, facing `d`: sitting on
/// the sledge (pitched down the slope) as it slides, walking with it in tow, standing beside it.
/// Returns the person's transform and the sledge's.
pub fn sledder_pose(p: Vec2, d: Vec2, doing: Doing, ground: impl Fn(f32, f32) -> f32) -> (Transform, Transform) {
    let yaw = |d: Vec2| Quat::from_rotation_y((-d.y).atan2(d.x));
    let h = ground(p.x, p.y);
    let pitch = |q: Vec2, d: Vec2| (ground(q.x + d.x, q.y + d.y) - ground(q.x, q.y)).atan();
    match doing {
        Doing::Sliding => {
            let turn = yaw(d) * Quat::from_rotation_z(pitch(p, d));
            let sledge = Transform::from_xyz(p.x, h, p.y).with_rotation(turn);
            // Hips just above the seat, the sledge's middle under them.
            let body = sledge.transform_point(Vec3::new(-0.15, SEAT + 0.08 - HIP, 0.0));
            (Transform::from_translation(body).with_rotation(turn), sledge)
        }
        Doing::Walking | Doing::Waiting => {
            let body = Transform::from_xyz(p.x, h, p.y).with_rotation(yaw(d));
            // In tow behind, or waiting beside them pointing down the hill.
            let q = if doing == Doing::Walking { p - d * TOW } else { p + d.perp() * 0.7 };
            let sledge = Transform::from_xyz(q.x, ground(q.x, q.y), q.y)
                .with_rotation(yaw(d) * Quat::from_rotation_z(pitch(q, d)));
            (body, sledge)
        }
    }
}

/// Puts the sledders and their sledges where they are now, pulls the ropes taut between hand
/// and sledge (they lie hidden while sliding and waiting), and sets the legs.
pub fn move_sledders(
    time: Res<Time>,
    hill: Option<Res<Hill>>,
    mut sledders: Query<(&Sledder, &Children, &mut Transform)>,
    mut parts: Query<(&mut Transform, &mut Visibility, Option<&SledLeg>), Without<Sledder>>,
) {
    let Some(hill) = hill else { return };
    let t = time.elapsed_secs();
    for (s, children, mut at) in &mut sledders {
        let (p, d, doing) = sledder_at(&hill.0, &s.k, &s.climb, t);
        let (body, sledge) = sledder_pose(p, d, doing, ground_height);
        let scale = at.scale;
        *at = body.with_scale(scale);
        if let Ok((mut st, _, _)) = parts.get_mut(s.sledge) {
            *st = sledge;
        }
        if let Ok((mut rt_, mut vis, _)) = parts.get_mut(s.rope) {
            if doing == Doing::Walking {
                let hand = body.transform_point(Vec3::new(0.05, 0.85, 0.27) * scale.x);
                let front = sledge.transform_point(Vec3::new(0.55, 0.12, 0.0));
                let span = hand - front;
                *rt_ = Transform::from_translation((hand + front) / 2.0)
                    .with_rotation(Quat::from_rotation_arc(Vec3::Y, span.normalize_or(Vec3::Y)))
                    .with_scale(Vec3::new(1.0, span.length(), 1.0));
                *vis = Visibility::Inherited;
            } else {
                *vis = Visibility::Hidden;
            }
        }
        for child in children.iter() {
            if let Ok((mut lt, _, Some(leg))) = parts.get_mut(child) {
                let angle = match doing {
                    Doing::Sliding => PI / 2.0 - 0.25,
                    Doing::Walking => 0.38 * (TAU * s.k.climb / s.stride * t + leg.phase).sin(),
                    Doing::Waiting => 0.0,
                };
                lt.rotation = Quat::from_rotation_z(angle);
            }
        }
    }
}

// ---- meshes ----

/// A wooden sledge, in its own frame (front to +x, the runners' soles on y = 0): two runners
/// curving up in front, posts, and a slatted seat `SEAT` high; about a metre long.
pub fn sledge() -> (Mesh, Mesh) {
    let mut wood = GeoBuilder::default();
    let mut runners = GeoBuilder::default();
    for side in [-1.0f32, 1.0] {
        let z = side * 0.17;
        people::block(&mut runners, Vec3::new(-0.5, 0.0, z - 0.015), Vec3::new(0.38, 0.035, z + 0.015));
        // The front curls up.
        people::limb(&mut runners, Vec3::new(0.36, 0.02, z), Vec3::new(0.5, 0.14, z), Vec2::splat(0.02));
        people::limb(&mut runners, Vec3::new(0.5, 0.14, z), Vec3::new(0.42, SEAT + 0.02, z), Vec2::splat(0.02));
        for x in [-0.36, 0.2] {
            people::block(&mut wood, Vec3::new(x - 0.025, 0.03, z - 0.02), Vec3::new(x + 0.025, SEAT, z + 0.02));
        }
    }
    for k in 0..4 {
        let x0 = -0.46 + 0.22 * k as f32;
        people::block(&mut wood, Vec3::new(x0, SEAT - 0.03, -0.2), Vec3::new(x0 + 0.17, SEAT, 0.2));
    }
    (wood.build(), runners.build())
}

/// A pair of cross-country skis, each its own mesh (front to +x, soles on y = 0): long and thin,
/// the tips turned up. And a pole, from its grip at the origin down and back to its basket.
pub fn ski_gear() -> (Mesh, Mesh) {
    let mut ski = GeoBuilder::default();
    people::block(&mut ski, Vec3::new(-0.9, 0.0, -0.023), Vec3::new(0.95, 0.018, 0.023));
    people::block(&mut ski, Vec3::new(0.95, 0.01, -0.023), Vec3::new(1.07, 0.06, 0.023));
    let mut pole = GeoBuilder::default();
    people::limb(&mut pole, Vec3::ZERO, Vec3::new(0.0, -1.32, 0.0), Vec2::splat(0.01));
    people::ellipsoid(&mut pole, Vec3::new(0.0, -1.22, 0.0), Vec3::new(0.05, 0.008, 0.05), Quat::IDENTITY);
    (ski.build(), pole.build())
}

/// A rope, a unit long along y about the origin (scaled to length).
fn rope() -> Mesh {
    let mut g = GeoBuilder::default();
    people::block(&mut g, Vec3::new(-0.006, -0.5, -0.006), Vec3::new(0.006, 0.5, 0.006));
    g.build()
}

/// A blanket spread on the ground `at`, turned by `yaw`, 1.8 by 1.4 m, a little above it.
fn blanket(g: &mut GeoBuilder, at: Vec2, yaw: f32) {
    let (sin, cos) = yaw.sin_cos();
    let local = |u: f32, v: f32| at + Vec2::new(u * cos + v * sin, -u * sin + v * cos);
    let n = 4;
    let mut ids = vec![];
    for j in 0..=n {
        for i in 0..=n {
            let (u, v) = (-0.9 + 1.8 * i as f32 / n as f32, -0.7 + 1.4 * j as f32 / n as f32);
            let p = local(u, v);
            ids.push(g.vert(Vec3::new(p.x, ground_height(p.x, p.y) + 0.03, p.y), Vec2::new(u, v) + 0.9));
        }
    }
    for j in 0..n {
        for i in 0..n {
            let k = j * (n + 1) + i;
            g.quad(ids[k], ids[k + 1], ids[k + n + 2], ids[k + n + 1], Vec3::Y);
        }
    }
}

/// A checked picnic blanket's pattern, in tiles of the uv.
fn check(u: f32, v: f32) -> [f32; 3] {
    let (a, b) = ((u * 5.0).floor() as i32, (v * 5.0).floor() as i32);
    let stripe = |k: i32| k.rem_euclid(2) == 0;
    match (stripe(a), stripe(b)) {
        (true, true) => [0.62, 0.05, 0.05],
        (false, false) => [0.92, 0.90, 0.86],
        _ => [0.80, 0.42, 0.40],
    }
}

// ---- in the world ----

struct Kit {
    leg: Handle<Mesh>,
    jacket: Handle<Mesh>,
    head: Handle<Mesh>,
    hat: Handle<Mesh>,
    tops: Vec<Handle<StandardMaterial>>,
    trousers: Vec<Handle<StandardMaterial>>,
    skin: Vec<Handle<StandardMaterial>>,
    hats: Vec<Handle<StandardMaterial>>,
}

impl Kit {
    fn pick(v: &[Handle<StandardMaterial>], i: u32, k: u32) -> &Handle<StandardMaterial> {
        &v[(rnd(i, k) * v.len() as f32) as usize % v.len()]
    }
}

/// How a person's legs are set.
#[derive(Clone, Copy)]
enum Legs {
    /// Swinging with a stride of `cycle` metres at `speed`.
    Striding {
        speed: f32,
        cycle: f32,
        amp: f32,
    },
    /// Sitting on the ground, stretched out in front.
    Sitting,
    Standing,
    /// A sledder's, set by `move_sledders`.
    Sledding,
}

/// A person's body under `parent`: legs, jacket, head and (in winter, or on one in three) a hat.
/// The upper body leans forward by `lean` (rad) from the hips.
fn dress(c: &mut ChildSpawnerCommands, kit: &Kit, i: u32, legs: Legs, lean: f32, winter: bool) {
    let seen = || VisibilityRange::abrupt(0.0, SEEN_TO);
    let trousers = Kit::pick(&kit.trousers, i, 21).clone();
    let phase = rnd(i, 22) * TAU;
    for side in [-1.0f32, 1.0] {
        let hip = Transform::from_xyz(0.0, HIP, side * HIP_SIDE);
        let other = if side > 0.0 { 0.0 } else { PI };
        let mesh = rt(kit.leg.clone(), trousers.clone(), hip);
        match legs {
            Legs::Striding { speed, cycle, amp } => {
                c.spawn((
                    mesh,
                    Stride { axis: Vec3::Z, bias: 0.0, amp, rate: TAU * speed / cycle, phase: phase + other },
                    seen(),
                ));
            }
            Legs::Sitting => {
                c.spawn((
                    rt(kit.leg.clone(), trousers.clone(), hip.with_rotation(Quat::from_rotation_z(PI / 2.0 - 0.1))),
                    seen(),
                ));
            }
            Legs::Standing => {
                c.spawn((mesh, seen()));
            }
            Legs::Sledding => {
                c.spawn((mesh, SledLeg { phase: phase + other }, seen()));
            }
        }
    }
    let top = Kit::pick(&kit.tops, i, 23).clone();
    let skin = Kit::pick(&kit.skin, i, 24).clone();
    let hat = Kit::pick(&kit.hats, i, 25).clone();
    let hatted = winter || rnd(i, 26) < 0.33;
    // The upper body, turned about the hips.
    let torso = Transform::from_xyz(0.0, HIP, 0.0).with_rotation(Quat::from_rotation_z(-lean));
    c.spawn((torso, Visibility::default())).with_children(|u| {
        let down = Transform::from_xyz(0.0, -HIP, 0.0);
        u.spawn((rt(kit.jacket.clone(), top, down), seen()));
        u.spawn((rt(kit.head.clone(), skin, down), seen(), NotShadowCaster));
        if hatted {
            u.spawn((rt(kit.hat.clone(), hat, down), seen(), NotShadowCaster));
        }
    });
}

/// The loop's grooves and people and the sledging hill's (none if the place has no town).
pub fn spawn_recreation(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    images: &mut Assets<Image>,
) {
    let Some(r) = recreation::recreation() else { return };
    let winter = crate::environment::winter();
    let cloth = |m: &mut Assets<StandardMaterial>, c: &[f32; 3], rough: f32| {
        m.add(StandardMaterial { base_color: Color::srgb(c[0], c[1], c[2]), perceptual_roughness: rough, ..default() })
    };
    let b = people::body();
    let kit = Kit {
        leg: meshes.add(b.leg),
        jacket: meshes.add(b.jacket),
        head: meshes.add(b.head),
        hat: meshes.add(b.hat),
        tops: if winter { people::JACKETS.as_slice() } else { people::SHIRTS.as_slice() }
            .iter()
            .map(|c| cloth(materials, c, if winter { 0.45 } else { 0.85 }))
            .collect(),
        trousers: people::TROUSERS.iter().map(|c| cloth(materials, c, 0.8)).collect(),
        skin: people::SKIN.iter().map(|c| cloth(materials, c, 0.6)).collect(),
        hats: people::HATS.iter().map(|c| cloth(materials, c, 0.9)).collect(),
    };
    let seen = || VisibilityRange::abrupt(0.0, SEEN_TO);
    let mut n = 0u32;
    let mut next = || {
        n += 1;
        n
    };

    // Round the loop.
    let route = Route::new(&r.ski_loop, true);
    let (ski, pole) = ski_gear();
    let (ski, pole) = (meshes.add(ski), meshes.add(pole));
    let gear: Vec<_> = [[0.85, 0.85, 0.87], [0.10, 0.12, 0.16], [0.75, 0.10, 0.08]]
        .iter()
        .map(|c| cloth(materials, c, 0.35))
        .collect();
    let dark = cloth(materials, &[0.05, 0.05, 0.06], 0.4);
    for k in rounders(&route, winter) {
        let i = next();
        let at = round_pose(&route, &k, 0.0, ground_height).with_scale(Vec3::splat(0.92 + 0.14 * rnd(i, 30)));
        let mut e = commands.spawn((k, at, Visibility::default()));
        if k.skiing {
            let rate = TAU * k.speed / SKI_CYCLE;
            let phase = rnd(i, 22) * TAU;
            let paint = Kit::pick(&gear, i, 31).clone();
            e.with_children(|c| {
                dress(c, &kit, i, Legs::Striding { speed: k.speed, cycle: SKI_CYCLE, amp: SKI_SWING }, SKI_LEAN, true);
                for side in [-1.0f32, 1.0] {
                    let other = if side > 0.0 { 0.0 } else { PI };
                    // The ski under its foot, sliding with the leg's swing.
                    let base = Vec3::new(0.0, 0.0, side * HIP_SIDE);
                    let glide =
                        Swing { pole: false, amp: 0.84 * SKI_SWING, bias: 0.0, rate, phase: phase + other, base };
                    c.spawn((
                        rt(ski.clone(), paint.clone(), Transform::from_translation(base)),
                        glide,
                        seen(),
                        NotShadowCaster,
                    ));
                    // The pole in the other hand, planted as the opposite leg comes through.
                    let hand = Vec3::new(0.12, 0.98, side * 0.3);
                    let swing =
                        Swing { pole: true, amp: 0.45, bias: 0.25, rate, phase: phase + other + PI, base: hand };
                    c.spawn((
                        rt(pole.clone(), dark.clone(), Transform::from_translation(hand)),
                        swing,
                        seen(),
                        NotShadowCaster,
                    ));
                }
            });
        } else {
            let (cycle, amp) = if k.speed > 2.0 { (JOG_CYCLE, 0.6) } else { (WALK_CYCLE, 0.38) };
            let lean = if k.speed > 2.0 { 0.12 } else { 0.0 };
            e.with_children(|c| dress(c, &kit, i, Legs::Striding { speed: k.speed, cycle, amp }, lean, false));
        }
    }
    commands.insert_resource(Loop(route));

    if winter {
        // The grooves, close up.
        let shade = materials.add(StandardMaterial {
            base_color: Color::srgb(0.50, 0.56, 0.68),
            perceptual_roughness: 0.95,
            ..default()
        });
        for (origin, mesh) in grooves(r, 100.0) {
            commands.spawn((
                rt(meshes.add(mesh), shade.clone(), Transform::from_translation(origin)),
                VisibilityRange::abrupt(0.0, GROOVES_SEEN_TO),
                NotShadowCaster,
            ));
        }

        // The sledgers, their sledges and ropes, and the people watching at the foot.
        let s = r.sledging;
        let (wood, runners) = sledge();
        let (wood, runners, cord) = (meshes.add(wood), meshes.add(runners), meshes.add(rope()));
        let woods: Vec<_> = [[0.55, 0.36, 0.20], [0.40, 0.25, 0.14], [0.70, 0.12, 0.08]]
            .iter()
            .map(|c| cloth(materials, c, 0.7))
            .collect();
        let steel = cloth(materials, &[0.12, 0.12, 0.13], 0.5);
        let red = cloth(materials, &[0.6, 0.1, 0.08], 0.8);
        for k in sledges(&s) {
            let i = next();
            let climb = k.climb_route(&s);
            let (p, d, doing) = sledder_at(&s, &k, &climb, 0.0);
            let (body, at) = sledder_pose(p, d, doing, ground_height);
            let paint = Kit::pick(&woods, i, 32).clone();
            let sledge_e = commands
                .spawn((at, Visibility::default()))
                .with_children(|c| {
                    c.spawn((rt(wood.clone(), paint, Transform::IDENTITY), seen(), NotShadowCaster));
                    c.spawn((rt(runners.clone(), steel.clone(), Transform::IDENTITY), seen(), NotShadowCaster));
                })
                .id();
            let rope_e = commands
                .spawn((
                    rt(cord.clone(), red.clone(), Transform::IDENTITY),
                    Visibility::Hidden,
                    seen(),
                    NotShadowCaster,
                ))
                .id();
            // Children are smaller, and so are their strides.
            let size = if rnd(i, 33) < 0.6 { 0.6 + 0.2 * rnd(i, 34) } else { 0.92 + 0.12 * rnd(i, 34) };
            let sledder = Sledder { k, climb, sledge: sledge_e, rope: rope_e, stride: WALK_CYCLE * size };
            commands
                .spawn((sledder, body.with_scale(Vec3::splat(size)), Visibility::default()))
                .with_children(|c| dress(c, &kit, i, Legs::Sledding, 0.0, true));
        }
        commands.insert_resource(Hill(s));
        for w in 0..WATCHERS {
            let i = next();
            let at =
                s.at(s.length() + s.runout + 2.0 + 1.5 * w as f32, -RUN_HALF_WIDTH + 2.0 + 2.2 * w as f32 + rnd(i, 35));
            let look = -s.down() + s.side * (rnd(i, 36) - 0.5);
            let t = Transform::from_xyz(at.x, ground_height(at.x, at.y), at.y)
                .with_rotation(Quat::from_rotation_y((-look.y).atan2(look.x)));
            commands.spawn((t, Visibility::default())).with_children(|c| dress(c, &kit, i, Legs::Standing, 0.0, true));
        }
    } else {
        // Picnics on the sledging slope's meadow: two on each blanket, sitting looking down the
        // valley, a basket beside them.
        let pattern = images.add(crate::mesh_util::texture(128, check));
        let rug = materials.add(StandardMaterial {
            base_color_texture: Some(pattern),
            perceptual_roughness: 0.95,
            ..default()
        });
        let wicker = cloth(materials, &[0.45, 0.32, 0.17], 0.9);
        let mut rugs = GeoBuilder::default();
        let mut baskets = GeoBuilder::default();
        for p in &r.picnics {
            blanket(&mut rugs, p.at, p.yaw);
            let (sin, cos) = p.yaw.sin_cos();
            let local = |u: f32, v: f32| p.at + Vec2::new(u * cos + v * sin, -u * sin + v * cos);
            let b = local(-0.5, 0.95);
            let h = ground_height(b.x, b.y);
            people::block(
                &mut baskets,
                Vec3::new(b.x - 0.22, h, b.y - 0.16),
                Vec3::new(b.x + 0.22, h + 0.26, b.y + 0.16),
            );
            for v in [-0.35f32, 0.35] {
                let i = next();
                let q = local(-0.35, v);
                let turn = Quat::from_rotation_y(p.yaw + 0.25 * v.signum() * (rnd(i, 37) - 0.2));
                let t = Transform::from_xyz(q.x, ground_height(q.x, q.y) + 0.03 - HIP + 0.12, q.y).with_rotation(turn);
                commands
                    .spawn((t, Visibility::default()))
                    .with_children(|c| dress(c, &kit, i, Legs::Sitting, -0.1, false));
            }
        }
        // Merged in the world's frame (a few hundred triangles) and drawn at any distance: a
        // visibility range would be measured from the world's origin.
        commands.spawn((rt(meshes.add(rugs.build()), rug, Transform::IDENTITY), NotShadowCaster));
        commands.spawn((rt(meshes.add(baskets.build()), wicker, Transform::IDENTITY), NotShadowCaster));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::mesh::VertexAttributeValues;

    fn r() -> &'static Recreation {
        recreation::recreation().expect("the Alpine Valley has its loop and its sledging hill")
    }

    fn points(m: &Mesh) -> Vec<Vec3> {
        match m.attribute(Mesh::ATTRIBUTE_POSITION) {
            Some(VertexAttributeValues::Float32x3(p)) => p.iter().map(|v| Vec3::from_array(*v)).collect(),
            _ => vec![],
        }
    }

    fn lum(c: [f32; 3]) -> f32 {
        0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]
    }

    /// The skiers keep in the track sets, half of them each way round, at a skiing pace, skis on
    /// the snow; in summer people walk or jog on the worn middle of the path.
    #[test]
    fn skiers_go_round_in_the_tracks() {
        let route = Route::new(&r().ski_loop, true);
        let skiers = rounders(&route, true);
        assert!((5..=12).contains(&skiers.len()), "{} skiers", skiers.len());
        assert!(skiers.iter().filter(|k| k.back).count() * 2 == skiers.len(), "half go each way");
        for k in &skiers {
            for t in [0.0, 13.0, 200.0, 777.7] {
                let (p, d) = round_at(&route, k, t);
                let (across, _) = recreation::across(p.x, p.y).expect("on the trail");
                assert!((across.abs() - SET_OFFSET).abs() < 0.15, "a skier {across:.2} m across, out of the tracks");
                // The set on their right.
                let right = -d.perp();
                let (a2, _) = recreation::across(p.x + right.x, p.y + right.y).unwrap();
                assert!(a2.abs() > across.abs(), "a skier in the set on their left");
                let (q, _) = round_at(&route, k, t + 0.5);
                let speed = p.distance(q) / 0.5;
                assert!((2.0..4.5).contains(&speed), "{speed:.1} m/s");
                assert!((q - p).normalize().dot(d) > 0.95, "facing the way they go");
                let at = round_pose(&route, k, t, ground_height).translation;
                assert!((at.y - ground_height(at.x, at.z)).abs() < 0.01);
            }
        }
        let summer = rounders(&route, false);
        assert!((4..=10).contains(&summer.len()));
        for k in &summer {
            let (p, _) = round_at(&route, k, 55.0);
            assert!(mown(p.x, p.y).0 > 0.5, "someone off the worn path at {p}");
            assert!(!k.skiing);
        }
    }

    /// Sledders slide down the run (picking up speed, never faster than a sledge goes) and stop on
    /// the runout, walk back up the path beside it and wait at the top, round and round.
    #[test]
    fn sledders_slide_down_and_walk_back_up() {
        let s = r().sledging;
        let all = sledges(&s);
        assert!((6..=12).contains(&all.len()));
        let mut seen = [false; 3];
        for k in &all {
            let climb = k.climb_route(&s);
            let mut t = 0.0;
            while t < 600.0 {
                let (p, d, doing) = sledder_at(&s, k, &climb, t);
                let (q, _, next) = sledder_at(&s, k, &climb, t + 0.2);
                let (along, across) = run_frame(&s, p);
                let speed = p.distance(q) / 0.2;
                match doing {
                    Doing::Sliding => {
                        seen[0] = true;
                        assert!(across.abs() < RUN_HALF_WIDTH, "a sledge off the run, {across:.1} m across");
                        assert!(along > -0.1 && along < s.length() + s.runout + 0.1, "off the end of the run");
                        if next == Doing::Sliding {
                            assert!(speed < 9.0, "{speed:.1} m/s on a sledge");
                            assert!(run_frame(&s, q).0 >= along - 1e-3, "sliding up the hill");
                        }
                        assert!(d.dot(s.down()) > 0.9);
                    }
                    Doing::Walking => {
                        seen[1] = true;
                        if next == Doing::Walking {
                            assert!((0.5..1.5).contains(&speed), "walking at {speed:.1} m/s");
                        }
                        // Up the path, not up the run, but where it crosses at the ends.
                        if along > 6.0 && along < s.length() {
                            assert!(recreation::run(p.x, p.y).1 > 0.5, "walking up off the path at {p}");
                        }
                    }
                    Doing::Waiting => seen[2] = true,
                }
                t += 0.7;
            }
        }
        assert!(seen.iter().all(|&s| s), "sliding, walking and waiting: {seen:?}");
    }

    /// Sitting on the sledge as it slides, the sledge on the snow; walking, the sledge in tow
    /// behind on the snow.
    #[test]
    fn the_sledge_stays_on_the_snow() {
        let s = r().sledging;
        for (doing, p) in [(Doing::Sliding, s.at(40.0, 0.0)), (Doing::Walking, s.at(40.0, WALK_OFFSET))] {
            let (body, sledge) = sledder_pose(p, s.down(), doing, ground_height);
            let at = sledge.translation;
            assert!((at.y - ground_height(at.x, at.z)).abs() < 0.01, "a sledge off the snow");
            if doing == Doing::Sliding {
                let hips = body.transform_point(Vec3::Y * HIP);
                assert!((hips.y - ground_height(hips.x, hips.z) - SEAT).abs() < 0.2, "not on the seat");
            } else {
                assert!((body.translation.xz().distance(at.xz()) - TOW).abs() < 0.01);
            }
        }
        let (wood, runners) = sledge();
        let all: Vec<Vec3> = points(&wood).into_iter().chain(points(&runners)).collect();
        let lo = all.iter().map(|p| p.y).fold(f32::MAX, f32::min);
        let (back, front) =
            (all.iter().map(|p| p.x).fold(f32::MAX, f32::min), all.iter().map(|p| p.x).fold(f32::MIN, f32::max));
        assert!(lo.abs() < 0.02, "runners at {lo}");
        assert!((0.85..1.2).contains(&(front - back)), "a {:.2} m sledge", front - back);
    }

    /// The groomed trail is set off from the snow beside it, with edges, and its grooves are darker; in summer the
    /// worn middle is darker than the mown strip, and grass does not grow on it.
    #[test]
    fn the_trail_is_painted() {
        let l = &r().ski_loop;
        let (p, d) = (l[40], (l[41] - l[39]).normalize());
        let at = |off: f32| p + d.perp() * off;
        let snow = [0.80, 0.82, 0.86];
        let paint = |q: Vec2| paint_winter(snow, q.x, q.y);
        let lane = lum(paint(at(0.0)));
        let groove = lum(paint(at(SET_OFFSET + GROOVE_OFFSET)));
        let beside = lum(paint(at(TRACK_HALF_WIDTH + 3.0)));
        assert!((lane - beside).abs() > beside * 0.02, "groomed {lane:.3} like the snow beside it {beside:.3}");
        assert!(groove < lane * 0.9, "groove {groove:.3} vs lane {lane:.3}");
        let crest = lum(paint(at(TRACK_HALF_WIDTH + 0.25)));
        assert!(crest > lum(paint(at(TRACK_HALF_WIDTH - 0.15))), "no edge to the trail");
        let meadow = [0.08, 0.16, 0.03];
        let (worn, edge) = (paint_summer(meadow, at(0.0).x, at(0.0).y), paint_summer(meadow, at(1.6).x, at(1.6).y));
        assert!(worn[0] > worn[1] * 0.9, "the worn middle is not bare earth: {worn:?}");
        assert!(edge[1] > edge[0] * 1.3, "the mown strip is not grass: {edge:?}");
        assert!((mown(at(0.0).x, at(0.0).y).0 - 1.0).abs() < 1e-3, "grass on the worn path");
        let (_, m) = mown(at(1.6).x, at(1.6).y);
        assert!(m > 0.9, "not mown beside the path");
        for p in &r().picnics {
            assert_eq!(mown(p.at.x, p.at.y).0, 1.0, "grass growing through a blanket at {}", p.at);
        }
        let far = at(TRACK_HALF_WIDTH + 3.0);
        assert_eq!(paint_summer(meadow, far.x, far.y), meadow);
        // The sledging run is packed snow, its path trodden.
        let s = r().sledging;
        let on_run = s.at(30.0, 0.0);
        assert!(paint_winter(snow, on_run.x, on_run.y) != snow);
    }

    /// The grooves lie on the snow in the track sets, all round the loop, in a few thousand
    /// triangles.
    #[test]
    fn the_grooves_lie_in_the_tracks() {
        let pieces = grooves(r(), 100.0);
        let mut tris = 0;
        for (origin, m) in &pieces {
            if let Some(bevy::mesh::Indices::U32(i)) = m.indices() {
                tris += i.len() / 3;
            }
            for v in points(m).iter().step_by(11) {
                let w = *v + *origin;
                assert!((w.y - ground_height(w.x, w.z) - GROOVE_UP).abs() < 0.01, "a groove off the snow at {w}");
                let (a, _) = recreation::across(w.x, w.z).unwrap();
                let off = (a.abs() - SET_OFFSET).abs();
                assert!((off - GROOVE_OFFSET).abs() < GROOVE_WIDTH, "a groove {a:.2} m across");
            }
            assert!(points(m).iter().all(|v| v.xz().length() < 80.0), "a piece longer than it should be");
        }
        assert!(pieces.len() > 10);
        assert!((2_000..20_000).contains(&tris), "{tris} triangles of grooves");
    }
}
