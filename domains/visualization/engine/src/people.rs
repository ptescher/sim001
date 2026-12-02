//! The town's people: skaters going round the ice, people walking the walks, the pavements and
//! the square, and in winter skiers carving down the piste and down the ski area's other runs (in
//! summer, a few people ambling on the court and hikers on the piste's line, hikers with their poles
//! on the mountainside's trails and mountain bikers riding down the trails and the runs' meadow
//! strips).
//!
//! A person is a few small low-poly meshes (legs, a jacket with its arms, a head, a hat), shared by
//! everyone and coloured from small palettes. Where each one is is a pure function of the time
//! ([`pose`]); [`move_people`] puts them there every frame and swings their legs. They are only
//! drawn: the drone flies through them.

use crate::mesh_util::GeoBuilder;
use crate::model::rt;
use bevy::camera::visibility::VisibilityRange;
use bevy::light::NotShadowCaster;
use bevy::prelude::*;
use std::f32::consts::{PI, TAU};
use visualization_world::village::{self, CENTRE, CarPark, SQUARE_RADIUS, STREET_HALF_WIDTH, Village};

/// How fast people walk (m/s, give or take a fifth), and how far a leg's swing carries them (m).
const WALK_SPEED: f32 = 1.3;
const STRIDE: f32 = 1.4;
/// How many people walk: on the walks, the pavements and round the square.
const WALKERS: u32 = 52;
/// How many skate on the ice in winter, and amble on the court in summer.
const SKATERS: u32 = 22;
const ON_THE_COURT: u32 = 6;
/// How many ski down the piste in winter, and hike on its line in summer.
const SKIERS: u32 = 16;
const HIKERS: u32 = 5;
/// In summer: how many hike the mountainside's trails with their poles, and at what pace (m/s);
/// how many ride mountain bikes down the trails and the runs' meadow strips, and how fast (m/s,
/// give or take a quarter), well over a walker's pace.
const TRAIL_HIKERS: u32 = 10;
const HIKE_SPEED: f32 = 1.1;
const BIKERS: u32 = 8;
const RIDE_SPEED: f32 = 7.0;
/// Riders slow for the bends to take them at no more than this sideways (m/s²), and brake and
/// speed up at most this hard (m/s²).
const BEND_ACCEL: f32 = 3.0;
const RIDE_ACCEL: f32 = 1.5;
/// How many ski down the ski area's other runs (`visualization_world::runs`), shared out by their
/// lengths; they start this far below a run's top and stop this far above its foot (m), and keep
/// this far inside its edges.
const RUN_SKIERS: u32 = 18;
const RUN_ENDS: f32 = 20.0;
const RUN_EDGE: f32 = 5.0;
/// The pavement's line, from the middle of the street (m): in summer just off its edge; in winter,
/// when the plough has banked the snow there, along the street's edge inside the bank.
const PAVEMENT_SUMMER: f32 = STREET_HALF_WIDTH + 0.6;
const PAVEMENT_WINTER: f32 = STREET_HALF_WIDTH - 0.8;
/// The pavements go this far from the square (m), as far as the shops and the lodges.
const PAVEMENT_REACH: f32 = 170.0;
/// A walk round the square, this far from its middle (m): between its tree and its lamp posts.
const ROUND_THE_SQUARE: f32 = SQUARE_RADIUS - 5.0;
/// A route is points this far apart (m); none shorter than `SHORTEST`.
const SAMPLE: f32 = 0.5;
const SHORTEST: f32 = 12.0;
/// The skaters keep this far inside the boards (m).
const BOARDS: f32 = 1.5;
/// The ice (and the court) is this far above the ground (m): see `streetscape`.
const ICE: f32 = 0.06;
/// The piste's half width (m), and how far inside its edge the skiers keep.
const PISTE_HALF_WIDTH: f32 = 30.0;
const PISTE_EDGE: f32 = 5.0;
/// The skiers start this far below the top of the piste and stop this far above its foot (m).
const PISTE_TOP: f32 = 15.0;
const PISTE_FOOT: f32 = 40.0;
/// Past this distance (m) a person is not drawn.
const SEEN_TO: f32 = 700.0;

fn rnd(i: u32, k: u32) -> f32 {
    visualization_world::terrain::hash_pub(i as i32 * 6151 + 29, k as i32 * 92_821 - 5)
}

/// A walk: points `step` metres apart along it (x, z); round and round if `looped`, there and back
/// if not.
#[derive(Clone, Debug)]
pub struct Route {
    pub points: Vec<Vec2>,
    pub step: f32,
    pub looped: bool,
}

impl Route {
    /// The route along `line`, evenly resampled.
    pub fn new(line: &[Vec2], looped: bool) -> Route {
        let total: f32 = line.windows(2).map(|w| w[0].distance(w[1])).sum();
        let n = (total / SAMPLE).ceil().max(1.0) as usize;
        let step = total / n as f32;
        let mut points = Vec::with_capacity(n + 1);
        let (mut seg, mut from) = (0, 0.0);
        for k in 0..=n {
            let s = k as f32 * step;
            while seg + 2 < line.len() && from + line[seg].distance(line[seg + 1]) < s {
                from += line[seg].distance(line[seg + 1]);
                seg += 1;
            }
            let (a, b) = (line[seg], line[(seg + 1).min(line.len() - 1)]);
            let f = ((s - from) / a.distance(b).max(1e-6)).clamp(0.0, 1.0);
            points.push(a.lerp(b, f));
        }
        Route { points, step, looped }
    }

    pub fn length(&self) -> f32 {
        self.step * (self.points.len() - 1) as f32
    }

    /// Where one is and which way one goes (x, z), `s` metres along it: round and round a loop,
    /// there and back along a line.
    pub fn at(&self, s: f32) -> (Vec2, Vec2) {
        let length = self.length();
        let (u, back) = if self.looped {
            (s.rem_euclid(length), false)
        } else {
            let m = s.rem_euclid(2.0 * length);
            if m <= length { (m, false) } else { (2.0 * length - m, true) }
        };
        let i = ((u / self.step) as usize).min(self.points.len() - 2);
        let f = (u / self.step - i as f32).clamp(0.0, 1.0);
        let (a, b) = (self.points[i], self.points[i + 1]);
        let dir = (b - a).normalize_or(Vec2::X);
        (a.lerp(b, f), if back { -dir } else { dir })
    }
}

/// The parts of `line` (resampled every `SAMPLE` m) where `clear` holds, each at least `SHORTEST`
/// long, as routes: the whole of a loop if it is clear all round.
fn clear_routes(line: &[Vec2], looped: bool, clear: &impl Fn(Vec2) -> bool) -> Vec<Route> {
    let fine = Route::new(line, looped);
    let ok: Vec<bool> = fine.points.iter().map(|&p| clear(p)).collect();
    if looped && ok.iter().all(|&c| c) {
        return vec![fine];
    }
    let mut out = vec![];
    let mut run: Vec<Vec2> = vec![];
    for (p, c) in fine.points.iter().zip(ok).chain([(&Vec2::ZERO, false)]) {
        if c {
            run.push(*p);
        } else {
            if run.len() > 1 && (run.len() - 1) as f32 * fine.step >= SHORTEST {
                out.push(Route::new(&run, false));
            }
            run.clear();
        }
    }
    out
}

/// The streets as polylines: their segments joined end to end.
fn street_lines(v: &Village) -> Vec<Vec<Vec2>> {
    let mut lines: Vec<Vec<Vec2>> = vec![];
    for &(a, b) in &v.streets {
        match lines.last_mut() {
            Some(l) if l.last().is_some_and(|e| e.distance(a) < 0.01) => l.push(b),
            _ => lines.push(vec![a, b]),
        }
    }
    lines
}

/// `line` moved `by` metres to its left (a positive `by`) or right.
fn offset(line: &[Vec2], by: f32) -> Vec<Vec2> {
    let n = line.len();
    (0..n)
        .map(|i| {
            let d = (line[(i + 1).min(n - 1)] - line[i.saturating_sub(1)]).normalize_or_zero();
            line[i] + d.perp() * by
        })
        .collect()
}

/// The routes people walk: the walks round the rink and to the lift, some of the paths to the
/// chalets' doors, the pavements of the streets near the square, round the square; in summer the
/// piste's line too.
pub fn walk_routes(v: &Village, winter: bool) -> Vec<Route> {
    let clear = |p: Vec2| {
        !village::indoors(p.x, p.y)
            && !crate::terrain::is_water(p.x, p.y)
            && !v.structures.iter().any(|s| s.kind == village::Kind::Pylon && s.center.xz().distance(p) < 1.5)
    };
    let mut lines: Vec<(Vec<Vec2>, bool)> = vec![];
    for (i, path) in v.paths.iter().enumerate() {
        // The walks, and one in three of the paths to a door.
        if path.lit || i % 3 == 0 {
            let looped = path.points.len() > 2 && path.points[0].distance(*path.points.last().unwrap()) < 0.1;
            lines.push((path.points.clone(), looped));
        }
    }
    let kerb = if winter { PAVEMENT_WINTER } else { PAVEMENT_SUMMER };
    for street in street_lines(v) {
        for side in [-1.0, 1.0] {
            let line = village::points_along(&offset(&street, side * kerb), SAMPLE);
            // Near the square only: split where it leaves the town's middle.
            let mut part = vec![];
            for p in line.into_iter().chain([Vec2::splat(f32::MAX)]) {
                if p.distance(CENTRE) < PAVEMENT_REACH {
                    part.push(p);
                } else if part.len() > 1 {
                    lines.push((std::mem::take(&mut part), false));
                } else {
                    part.clear();
                }
            }
        }
    }
    let ring: Vec<Vec2> = (0..=48)
        .map(|k| {
            let a = k as f32 / 48.0 * TAU;
            CENTRE + Vec2::new(a.cos(), a.sin()) * ROUND_THE_SQUARE
        })
        .collect();
    lines.push((ring, true));
    if !winter {
        // Hikers on the piste's line, a little to one side of its middle.
        let (top, foot) = v.piste;
        let side = (foot - top).normalize().perp() * 8.0;
        lines.push((vec![foot + side, top + side], false));
    }
    lines.iter().flat_map(|(l, looped)| clear_routes(l, *looped, &clear)).collect()
}

/// A skater's (or in summer someone ambling on the court's) loop: an oval `a` by `b` (m) about the
/// rink's middle, in its frame, gone round anticlockwise at `speed` (m/s), from `phase`, a little
/// wavy (`wobble` of its size, `waves` times round).
#[derive(Clone, Copy, Debug)]
pub struct Skate {
    pub a: f32,
    pub b: f32,
    pub speed: f32,
    pub phase: f32,
    pub wobble: f32,
    pub waves: f32,
}

/// Where skater `k` is at time `t` (x, z) and which way they go.
pub fn skater_at(rink: &CarPark, k: &Skate, t: f32) -> (Vec2, Vec2) {
    let local = |th: f32| {
        let r = 1.0 + k.wobble * (k.waves * th + k.phase * 3.0).sin();
        Vec2::new(k.a * th.cos(), -k.b * th.sin()) * r
    };
    // Round the oval at about `speed`: its mean radius sets the pace.
    let th = k.phase + k.speed * t / ((k.a + k.b) / 2.0);
    let (p, q) = (rink.to_world(local(th)), rink.to_world(local(th + 1e-3)));
    (p, (q - p).normalize_or(Vec2::X))
}

/// The skaters' loops: as wide as the ice allows, down to half that, at `speed` (m/s) give or
/// take a third.
pub fn skaters(rink: &CarPark, n: u32, speed: f32) -> Vec<Skate> {
    (0..n)
        .map(|i| {
            let wobble = 0.03 + 0.05 * rnd(i, 1);
            let size = 0.5 + 0.5 * rnd(i, 2);
            let room = (rink.half - Vec2::splat(BOARDS)) / (1.0 + wobble);
            Skate {
                a: room.x * size,
                b: room.y * (size * (0.8 + 0.2 * rnd(i, 3))).max(0.35),
                speed: speed * (0.7 + 0.6 * rnd(i, 4)),
                phase: rnd(i, 5) * TAU,
                wobble,
                waves: (2.0 + 3.0 * rnd(i, 6)).floor(),
            }
        })
        .collect()
}

/// A skier's run: down the piste in S-turns, `amp` (m) either side of `lane` (across the piste,
/// from its middle), a turn every half `wave` (m), at `speed` (m/s), from `offset` (m) down it.
#[derive(Clone, Copy, Debug)]
pub struct Ski {
    pub lane: f32,
    pub amp: f32,
    pub wave: f32,
    pub speed: f32,
    pub offset: f32,
}

/// Where skier `k` is at time `t` on `piste` (top, foot) (x, z), which way they go, and which way
/// (and how hard, m/s²) they are turning: back to the top once at the foot.
pub fn skier_at(piste: (Vec2, Vec2), k: &Ski, t: f32) -> (Vec2, Vec2, Vec2) {
    let (top, foot) = piste;
    let down = (foot - top).normalize();
    let side = down.perp();
    let run = top.distance(foot) - PISTE_TOP - PISTE_FOOT;
    // How fast one goes down the line, for `speed` along the curve (on average).
    let w = TAU / k.wave;
    let slope = k.amp * w;
    let pace = k.speed / (1.0 + 0.5 * slope * slope).sqrt();
    let s = (k.offset + pace * t).rem_euclid(run);
    let phase = w * s;
    let across = k.lane + k.amp * phase.sin();
    let p = top + down * (PISTE_TOP + s) + side * across;
    let dir = (down + side * slope * phase.cos()).normalize();
    let turning = side * (-k.amp * w * w * phase.sin() * pace * pace);
    (p, dir, turning)
}

pub fn ski_runs(piste: (Vec2, Vec2), n: u32) -> Vec<Ski> {
    let run = piste.0.distance(piste.1) - PISTE_TOP - PISTE_FOOT;
    (0..n)
        .map(|i| {
            let room = PISTE_HALF_WIDTH - PISTE_EDGE;
            let amp = 7.0 + 7.0 * rnd(i, 11);
            let lane = (room - amp) * (2.0 * rnd(i, 12) - 1.0);
            // Gentle enough that one goes about as fast through a turn as across the slope.
            let wave = (70.0 + 50.0 * rnd(i, 13)).max(amp * TAU / 0.8);
            Ski { lane, amp, wave, speed: 9.3 + 1.2 * rnd(i, 14), offset: run * rnd(i, 15) }
        })
        .collect()
}

/// A skier's way down run `run` of the ski area: S-turns as on the piste ([`Ski`]), `lane` a share
/// of the way from the run's middle to its edge (-1 to 1), following the run's curves.
#[derive(Clone, Copy, Debug)]
pub struct RunSki {
    pub run: usize,
    pub ski: Ski,
}

/// Where skier `k` is at time `t` on their run (x, z), which way they go, and which way (and how
/// hard, m/s²) they are turning: back to the top once at the foot.
pub fn run_skier_at(k: &RunSki, t: f32) -> Option<(Vec2, Vec2, Vec2)> {
    let run = visualization_world::runs::runs()?.runs.get(k.run)?;
    let len = (run.length() - 2.0 * RUN_ENDS).max(1.0);
    let w = TAU / k.ski.wave;
    let pace = k.ski.speed / (1.0 + 0.5 * (k.ski.amp * w).powi(2)).sqrt();
    let s = (k.ski.offset + pace * t).rem_euclid(len) + RUN_ENDS;
    let phase = w * s;
    let (p, d, half) = run.at(s);
    // Wide turns where the run is steep; where it runs gently across the slope, hardly any, to
    // keep the speed.
    let h = |s: f32| {
        let q = run.at(s).0;
        visualization_world::terrain::ground_height(q.x, q.y)
    };
    let grade = (h(s - 12.0) - h(s + 12.0)) / 24.0;
    let amp = k.ski.amp * (0.15 + 0.85 * visualization_world::terrain::smoothstep(0.1, 0.3, grade));
    let slope = amp * w;
    let room = (half - RUN_EDGE - k.ski.amp).max(0.0);
    // Through a tight bend, nearer the middle: never more than half the bend's radius off it.
    let (_, d0, _) = run.at(s - 10.0);
    let (_, d1, _) = run.at(s + 10.0);
    let bend = d0.angle_to(d1).abs();
    let reach = if bend > 1e-3 { 10.0 / bend } else { f32::MAX };
    let across = (k.ski.lane * room + amp * phase.sin()).clamp(-reach, reach);
    let side = d.perp();
    let dir = (d + side * slope * phase.cos()).normalize();
    let turning = side * (-amp * w * w * phase.sin() * pace * pace);
    Some((p + side * across, dir, turning))
}

/// The skiers on the ski area's runs: two on each, the rest of `n` shared out by the runs' lengths.
pub fn run_skiers(n: u32) -> Vec<RunSki> {
    let Some(r) = visualization_world::runs::runs() else { return vec![] };
    let total: f32 = r.runs.iter().map(|run| run.length()).sum();
    let each = 2 * r.runs.len() as u32;
    (0..n.max(each))
        .map(|i| {
            let mut pick = rnd(i, 30) * total;
            let run = if i < each {
                i as usize / 2
            } else {
                r.runs
                    .iter()
                    .position(|run| {
                        pick -= run.length();
                        pick < 0.0
                    })
                    .unwrap_or(0)
            };
            let amp = 3.5 + 3.5 * rnd(i, 31);
            let wave = (60.0 + 40.0 * rnd(i, 32)).max(amp * TAU / 0.8);
            let len = r.runs[run].length() - 2.0 * RUN_ENDS;
            let ski = Ski {
                lane: 2.0 * rnd(i, 33) - 1.0,
                amp,
                wave,
                speed: 8.5 + 2.0 * rnd(i, 34),
                offset: len * rnd(i, 35),
            };
            RunSki { run, ski }
        })
        .collect()
}

/// How someone moves.
#[derive(Clone, Copy, Debug)]
pub enum Motion {
    /// Along route `route`, `speed` m/s, from `offset` m along it.
    Walk {
        route: usize,
        speed: f32,
        offset: f32,
    },
    Skate(Skate),
    Ski(Ski),
    Run(RunSki),
    /// Up and down mountain trail `trail`, `speed` m/s, from `offset` m along it.
    Hike {
        trail: usize,
        speed: f32,
        offset: f32,
    },
    /// Down `line` (one of [`Crowd::descents`]) on a bike, `pace` times as fast as the line's
    /// clock, from `offset` s down it, `lane` m to the right of its middle; back to the top once at
    /// the foot.
    Ride {
        line: usize,
        pace: f32,
        offset: f32,
        lane: f32,
    },
}

/// How someone is built: walking, skating, skiing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Build {
    Walker,
    Skater,
    Skier,
    /// A walker with poles and a rucksack.
    Hiker,
    /// On a mountain bike.
    Biker,
}

/// Someone: how they move, how they are built, which colours they wear (an index into each
/// palette) and how tall they are (a scale on about 1.8 m).
#[derive(Clone, Copy, Debug)]
pub struct Planned {
    pub motion: Motion,
    pub build: Build,
    pub look: u32,
    pub scale: f32,
}

/// What the people move on: the routes, the rink and the piste.
#[derive(Resource, Clone, Debug)]
pub struct Crowd {
    pub routes: Vec<Route>,
    pub rink: CarPark,
    pub piste: (Vec2, Vec2),
    /// The mountainside's trails, foot to head (summer only).
    pub trails: Vec<Route>,
    /// The ways down for the bikes, each from its top: the trails, then the runs (summer only).
    pub descents: Vec<Descent>,
}

/// A way down for the bikes: its route, and when a rider at [`RIDE_SPEED`] on the straights
/// passes each of its points (s), slowing for the bends.
#[derive(Clone, Debug)]
pub struct Descent {
    pub route: Route,
    pub clock: Vec<f32>,
}

impl Descent {
    pub fn new(route: Route) -> Descent {
        let n = route.points.len();
        let len = route.length();
        let mut v: Vec<f32> = (0..n)
            .map(|i| {
                let s = i as f32 * route.step;
                let (_, a) = route.at((s - 5.0).max(0.0));
                let (_, b) = route.at((s + 5.0).min(len));
                let bend = a.angle_to(b).abs() / 10.0;
                (BEND_ACCEL / bend.max(1e-5)).sqrt().min(RIDE_SPEED)
            })
            .collect();
        for i in 1..n {
            v[i] = v[i].min((v[i - 1] * v[i - 1] + 2.0 * RIDE_ACCEL * route.step).sqrt());
        }
        for i in (0..n - 1).rev() {
            v[i] = v[i].min((v[i + 1] * v[i + 1] + 2.0 * RIDE_ACCEL * route.step).sqrt());
        }
        let mut clock = vec![0.0];
        for i in 1..n {
            clock.push(clock[i - 1] + 2.0 * route.step / (v[i - 1] + v[i]).max(0.5));
        }
        Descent { route, clock }
    }

    /// How long the way down takes at [`RIDE_SPEED`] (s).
    pub fn duration(&self) -> f32 {
        *self.clock.last().unwrap()
    }

    /// How far down it (m) a rider is `t` s after leaving its top (round again once at the foot).
    pub fn along(&self, t: f32) -> f32 {
        let t = t.rem_euclid(self.duration());
        let i = self.clock.partition_point(|&c| c <= t).clamp(1, self.clock.len() - 1);
        let (a, b) = (self.clock[i - 1], self.clock[i]);
        ((i - 1) as f32 + ((t - a) / (b - a).max(1e-6)).clamp(0.0, 1.0)) * self.route.step
    }
}

/// The mountainside's trails, foot to head; and the ways down them and down the ski area's runs,
/// each from its top.
pub fn mountain_ways() -> (Vec<Route>, Vec<Descent>) {
    let Some(m) = visualization_world::trails::mountainside() else { return (vec![], vec![]) };
    let h = |p: Vec2| visualization_world::terrain::ground_height(p.x, p.y);
    let trails: Vec<Route> = m.trails.iter().map(|t| Route::new(&t.points, false)).collect();
    let mut descents: Vec<Descent> = m
        .trails
        .iter()
        .map(|t| {
            let mut line = t.points.clone();
            if h(line[0]) < h(*line.last().unwrap()) {
                line.reverse();
            }
            Descent::new(Route::new(&line, false))
        })
        .collect();
    if let Some(r) = visualization_world::runs::runs() {
        descents.extend(r.runs.iter().map(|run| Descent::new(Route::new(&run.line, false))));
    }
    (trails, descents)
}

/// The town's people, and what they move on.
pub fn plan(v: &Village, winter: bool) -> (Crowd, Vec<Planned>) {
    let routes = walk_routes(v, winter);
    let (trails, descents) = if winter { (vec![], vec![]) } else { mountain_ways() };
    let crowd = Crowd { routes, rink: v.rink, piste: v.piste, trails, descents };
    let mut people = vec![];
    let mut n = 0u32;
    let mut person = |motion: Motion, build: Build| {
        n += 1;
        Planned { motion, build, look: (rnd(n, 20) * 1e6) as u32, scale: 0.9 + 0.15 * rnd(n, 21) }
    };
    // The walkers, spread over the routes by their lengths, three times as many near the square as
    // further out; the hikers on the piste's line.
    let piste_line = |r: &Route| village::piste(r.points[0].x, r.points[0].y) > 0.5 && r.length() > 300.0;
    let near = |r: &Route| if r.at(r.length() / 2.0).0.distance(CENTRE) < 100.0 { 3.0 } else { 1.0 };
    let lengths: Vec<f32> =
        crowd.routes.iter().map(|r| if piste_line(r) { 0.0 } else { r.length() * near(r) }).collect();
    let total: f32 = lengths.iter().sum();
    for i in 0..WALKERS {
        let mut pick = rnd(i, 22) * total;
        let route = lengths
            .iter()
            .position(|&l| {
                pick -= l;
                pick < 0.0
            })
            .unwrap_or(0);
        let offset = rnd(i, 23) * 2.0 * crowd.routes[route].length();
        let speed = WALK_SPEED * (0.85 + 0.3 * rnd(i, 24));
        people.push(person(Motion::Walk { route, speed, offset }, Build::Walker));
    }
    if let Some(r) = crowd.routes.iter().position(piste_line) {
        for i in 0..HIKERS {
            let offset = rnd(i, 25) * 2.0 * crowd.routes[r].length();
            people.push(person(Motion::Walk { route: r, speed: 1.1 + 0.2 * rnd(i, 26), offset }, Build::Walker));
        }
    }
    if winter {
        for k in skaters(&v.rink, SKATERS, 4.0) {
            people.push(person(Motion::Skate(k), Build::Skater));
        }
        for k in ski_runs(v.piste, SKIERS) {
            people.push(person(Motion::Ski(k), Build::Skier));
        }
        for k in run_skiers(RUN_SKIERS) {
            people.push(person(Motion::Run(k), Build::Skier));
        }
    } else {
        for k in skaters(&v.rink, ON_THE_COURT, WALK_SPEED) {
            people.push(person(Motion::Skate(k), Build::Walker));
        }
        // Hikers on the trails, shared out among them; bikers down the trails and the runs.
        let n_trails = crowd.trails.len();
        if n_trails > 0 {
            for i in 0..TRAIL_HIKERS {
                let trail = i as usize % n_trails;
                let offset = rnd(i, 50) * 2.0 * crowd.trails[trail].length();
                let speed = HIKE_SPEED * (0.85 + 0.3 * rnd(i, 51));
                people.push(person(Motion::Hike { trail, speed, offset }, Build::Hiker));
            }
            for i in 0..BIKERS {
                // Half on the trails, half on the runs.
                let line = if i % 2 == 0 || crowd.descents.len() == n_trails {
                    (i as usize / 2) % n_trails
                } else {
                    n_trails + (i as usize / 2) % (crowd.descents.len() - n_trails)
                };
                let lane = if line < n_trails { 0.0 } else { 8.0 * (rnd(i, 52) * 2.0 - 1.0) };
                let offset = rnd(i, 53) * crowd.descents[line].duration();
                let pace = 0.8 + 0.4 * rnd(i, 54);
                people.push(person(Motion::Ride { line, pace, offset, lane }, Build::Biker));
            }
        }
    }
    (crowd, people)
}

/// Where someone is at time `t`, standing on the ground `ground(x, z)` (on the ice, at the rink),
/// facing the way they go; a skier stands square to the slope and leans into the turn.
pub fn pose(crowd: &Crowd, m: &Motion, t: f32, ground: impl Fn(f32, f32) -> f32) -> Transform {
    let facing = |d: Vec2| Quat::from_rotation_y((-d.y).atan2(d.x));
    match *m {
        Motion::Walk { route, speed, offset } => {
            let (p, d) = crowd.routes[route].at(offset + speed * t);
            Transform::from_xyz(p.x, ground(p.x, p.y), p.y).with_rotation(facing(d))
        }
        Motion::Skate(k) => {
            let (p, d) = skater_at(&crowd.rink, &k, t);
            let at = Vec3::new(p.x, ground(p.x, p.y) + ICE, p.y);
            // Skaters sway from one blade to the other; walkers on the court do not.
            let sway = if k.speed > 2.0 { 0.1 * (2.2 * t + k.phase).sin() } else { 0.0 };
            Transform::from_translation(at).with_rotation(facing(d) * Quat::from_rotation_x(sway))
        }
        Motion::Hike { trail, speed, offset } => {
            let (p, d) = crowd.trails[trail].at(offset + speed * t);
            Transform::from_xyz(p.x, ground(p.x, p.y), p.y).with_rotation(facing(d))
        }
        Motion::Ride { .. } => {
            let (p, d, turning) = ride_at(crowd, m, t);
            let h = ground(p.x, p.y);
            // Along the slope, leaning into the turn.
            let pitch = (ground(p.x + d.x, p.y + d.y) - h).atan();
            let lean = (turning / 9.81).atan().clamp(-0.5, 0.5);
            Transform::from_translation(Vec3::new(p.x, h, p.y))
                .with_rotation(facing(d) * Quat::from_rotation_z(pitch) * Quat::from_rotation_x(lean))
        }
        Motion::Ski(_) | Motion::Run(_) => {
            let (p, d, turning) = match *m {
                Motion::Run(k) => run_skier_at(&k, t).unwrap_or((Vec2::ZERO, Vec2::X, Vec2::ZERO)),
                Motion::Ski(k) => skier_at(crowd.piste, &k, t),
                _ => unreachable!(),
            };
            let h = ground(p.x, p.y);
            // Square to the slope along the way they go, leaning into the turn.
            let pitch = (ground(p.x + d.x, p.y + d.y) - h).atan();
            let yaw = facing(d);
            let left = yaw * Vec3::Z;
            let lean = (turning.dot(Vec2::new(left.x, left.z)) / 9.81).atan().clamp(-0.6, 0.6);
            Transform::from_translation(Vec3::new(p.x, h, p.y))
                .with_rotation(yaw * Quat::from_rotation_z(pitch) * Quat::from_rotation_x(lean))
        }
    }
}

/// Where a rider is at `t` (x, z), which way they go, and how hard they turn (m/s², positive to
/// the right): down their line and back to its top once at the foot.
pub fn ride_at(crowd: &Crowd, m: &Motion, t: f32) -> (Vec2, Vec2, f32) {
    let Motion::Ride { line, pace, offset, lane } = *m else { return (Vec2::ZERO, Vec2::X, 0.0) };
    let way = &crowd.descents[line];
    let (r, len) = (&way.route, way.route.length());
    let clock = offset + pace * t;
    let s = way.along(clock);
    let speed = (way.along(clock + 0.25) - s).max(0.0) / 0.25 * pace;
    let (p, d) = r.at(s);
    let (_, ahead) = r.at((s + 5.0).min(len));
    let (_, behind) = r.at((s - 5.0).max(0.0));
    let curve = behind.angle_to(ahead) / 10.0;
    (p + d.perp() * lane, d, speed * speed * curve)
}

// ---- the meshes ----

/// A low-poly ellipsoid: `radii` along its own axes, turned by `rot`, about `centre`.
pub(crate) fn ellipsoid(g: &mut GeoBuilder, centre: Vec3, radii: Vec3, rot: Quat) {
    const RINGS: usize = 5;
    const SEGS: usize = 8;
    let mut rows: Vec<Vec<u32>> = vec![];
    for i in 0..=RINGS {
        let lat = PI * i as f32 / RINGS as f32 - PI / 2.0;
        let row = (0..SEGS)
            .map(|j| {
                let lon = TAU * j as f32 / SEGS as f32;
                let unit = Vec3::new(lat.cos() * lon.cos(), lat.sin(), lat.cos() * lon.sin());
                g.vert(centre + rot * (unit * radii), Vec2::ZERO)
            })
            .collect();
        rows.push(row);
    }
    for i in 0..RINGS {
        for j in 0..SEGS {
            let k = (j + 1) % SEGS;
            let (a, b, c, d) = (rows[i][j], rows[i][k], rows[i + 1][k], rows[i + 1][j]);
            let mid = (g.pos[a as usize] + g.pos[b as usize] + g.pos[c as usize] + g.pos[d as usize]) / 4.0;
            g.quad(a, b, c, d, mid - centre);
        }
    }
}

/// A limb from `a` to `b`, `r` thick (across, x and z of its own frame).
pub(crate) fn limb(g: &mut GeoBuilder, a: Vec3, b: Vec3, r: Vec2) {
    let along = b - a;
    let rot = Quat::from_rotation_arc(Vec3::Y, along.normalize());
    ellipsoid(g, (a + b) / 2.0, Vec3::new(r.x, along.length() / 2.0 + r.x.min(r.y) * 0.5, r.y), rot);
}

/// A box from `lo` to `hi`.
pub(crate) fn block(g: &mut GeoBuilder, lo: Vec3, hi: Vec3) {
    let corner = |m: u32| {
        Vec3::new(
            if m & 1 != 0 { hi.x } else { lo.x },
            if m & 2 != 0 { hi.y } else { lo.y },
            if m & 4 != 0 { hi.z } else { lo.z },
        )
    };
    for (q, n) in [
        ([0, 2, 6, 4], -Vec3::X),
        ([1, 3, 7, 5], Vec3::X),
        ([0, 1, 5, 4], -Vec3::Y),
        ([2, 3, 7, 6], Vec3::Y),
        ([0, 1, 3, 2], -Vec3::Z),
        ([4, 5, 7, 6], Vec3::Z),
    ] {
        let ids = q.map(|m| g.vert(corner(m), Vec2::ZERO));
        g.quad(ids[0], ids[1], ids[2], ids[3], n);
    }
}

/// Where a standing person's hips are (m), and how far apart their legs.
pub const HIP: f32 = 0.9;
pub const HIP_SIDE: f32 = 0.095;

/// A standing person's meshes, in their own frame (facing +x, feet on y = 0): a leg (hung from the
/// hip, at the origin), the jacket with its arms, the head, the hat.
pub struct Body {
    pub leg: Mesh,
    pub jacket: Mesh,
    pub head: Mesh,
    pub hat: Mesh,
}

pub fn body() -> Body {
    let mut leg = GeoBuilder::default();
    limb(&mut leg, Vec3::new(0.0, -0.02, 0.0), Vec3::new(0.0, -0.8, 0.0), Vec2::new(0.11, 0.1));
    ellipsoid(&mut leg, Vec3::new(0.04, -0.84, 0.0), Vec3::new(0.13, 0.06, 0.07), Quat::IDENTITY);
    let mut jacket = GeoBuilder::default();
    ellipsoid(&mut jacket, Vec3::new(0.0, 1.2, 0.0), Vec3::new(0.15, 0.36, 0.21), Quat::IDENTITY);
    for side in [-1.0, 1.0] {
        let shoulder = Vec3::new(0.0, 1.44, side * 0.21);
        limb(&mut jacket, shoulder, Vec3::new(0.04, 0.9, side * 0.27), Vec2::new(0.06, 0.06));
    }
    let mut head = GeoBuilder::default();
    ellipsoid(&mut head, Vec3::new(0.01, 1.63, 0.0), Vec3::new(0.1, 0.12, 0.095), Quat::IDENTITY);
    let mut hat = GeoBuilder::default();
    ellipsoid(&mut hat, Vec3::new(0.0, 1.7, 0.0), Vec3::new(0.108, 0.075, 0.102), Quat::IDENTITY);
    ellipsoid(&mut hat, Vec3::new(-0.01, 1.79, 0.0), Vec3::splat(0.035), Quat::IDENTITY);
    Body { leg: leg.build(), jacket: jacket.build(), head: head.build(), hat: hat.build() }
}

/// A skier's meshes, in their own frame (facing +x, the skis' soles on y = 0), crouched: the legs,
/// the jacket and arms, the head, the helmet, the skis and the poles.
pub struct SkierBody {
    pub legs: Mesh,
    pub jacket: Mesh,
    pub head: Mesh,
    pub hat: Mesh,
    pub skis: Mesh,
    pub poles: Mesh,
}

pub fn skier_body() -> SkierBody {
    let mut legs = GeoBuilder::default();
    let mut jacket = GeoBuilder::default();
    let mut skis = GeoBuilder::default();
    let mut poles = GeoBuilder::default();
    for side in [-1.0f32, 1.0] {
        let z = side * 0.13;
        let (hip, knee, ankle) = (Vec3::new(-0.08, 0.78, z), Vec3::new(0.2, 0.46, z), Vec3::new(0.04, 0.14, z));
        limb(&mut legs, hip, knee, Vec2::new(0.09, 0.085));
        limb(&mut legs, knee, ankle, Vec2::new(0.075, 0.075));
        ellipsoid(&mut legs, Vec3::new(0.06, 0.1, z), Vec3::new(0.15, 0.07, 0.075), Quat::IDENTITY);
        block(&mut skis, Vec3::new(-0.75, 0.0, z - 0.045), Vec3::new(0.9, 0.025, z + 0.045));
        // The tips turn up.
        block(&mut skis, Vec3::new(0.9, 0.01, z - 0.045), Vec3::new(1.0, 0.07, z + 0.045));
        let (shoulder, hand) = (Vec3::new(0.16, 1.3, side * 0.2), Vec3::new(0.48, 0.92, side * 0.3));
        limb(&mut jacket, shoulder, hand, Vec2::new(0.06, 0.06));
        limb(&mut poles, hand + Vec3::Y * 0.08, Vec3::new(-0.35, 0.02, side * 0.4), Vec2::new(0.012, 0.012));
    }
    limb(&mut jacket, Vec3::new(-0.08, 0.8, 0.0), Vec3::new(0.18, 1.36, 0.0), Vec2::new(0.16, 0.21));
    let mut head = GeoBuilder::default();
    ellipsoid(&mut head, Vec3::new(0.27, 1.48, 0.0), Vec3::new(0.1, 0.115, 0.095), Quat::IDENTITY);
    let mut hat = GeoBuilder::default();
    ellipsoid(&mut hat, Vec3::new(0.25, 1.53, 0.0), Vec3::new(0.12, 0.1, 0.11), Quat::IDENTITY);
    SkierBody {
        legs: legs.build(),
        jacket: jacket.build(),
        head: head.build(),
        hat: hat.build(),
        skis: skis.build(),
        poles: poles.build(),
    }
}

/// A tyre in the x-y plane, `r` across to its middle, `thick` thick, about `centre`.
fn tyre(g: &mut GeoBuilder, centre: Vec3, r: f32, thick: f32) {
    const SEGS: usize = 14;
    let ring: Vec<[u32; 4]> = (0..SEGS)
        .map(|k| {
            let a = TAU * k as f32 / SEGS as f32;
            let out = Vec3::new(a.cos(), a.sin(), 0.0);
            [(r + thick, 0.0), (r, thick), (r - thick, 0.0), (r, -thick)]
                .map(|(rr, z)| g.vert(centre + out * rr + Vec3::Z * z * 0.8, Vec2::ZERO))
        })
        .collect();
    for k in 0..SEGS {
        let (a, b) = (ring[k], ring[(k + 1) % SEGS]);
        let a_mid = (g.pos[a[0] as usize] + g.pos[a[2] as usize]) / 2.0;
        for i in 0..4 {
            let j = (i + 1) % 4;
            let mid = (g.pos[a[i] as usize] + g.pos[a[j] as usize]) / 2.0;
            g.quad(a[i], b[i], b[j], a[j], mid - a_mid);
        }
    }
}

/// A mountain biker's meshes, in their own frame (facing +x, the tyres on y = 0), standing on the
/// pedals for the way down: the bike's frame, its wheels, the legs, the jersey and arms, the head
/// and the helmet.
pub struct BikerBody {
    pub frame: Mesh,
    pub wheels: Mesh,
    pub legs: Mesh,
    pub jersey: Mesh,
    pub head: Mesh,
    pub helmet: Mesh,
}

pub fn biker_body() -> BikerBody {
    let r = 0.37;
    let (rear, front) = (Vec3::new(-0.58, r, 0.0), Vec3::new(0.6, r, 0.0));
    let bb = Vec3::new(-0.08, 0.33, 0.0);
    let seat = Vec3::new(-0.25, 0.82, 0.0);
    let head_tube = Vec3::new(0.42, 0.86, 0.0);
    let mut wheels = GeoBuilder::default();
    tyre(&mut wheels, rear, r - 0.03, 0.035);
    tyre(&mut wheels, front, r - 0.03, 0.035);
    let mut frame = GeoBuilder::default();
    let tube = Vec2::splat(0.025);
    limb(&mut frame, bb, seat, tube);
    limb(&mut frame, bb, head_tube, Vec2::splat(0.032));
    limb(&mut frame, seat + Vec3::new(0.03, -0.08, 0.0), head_tube, tube);
    for side in [-1.0f32, 1.0] {
        let z = Vec3::Z * side * 0.05;
        limb(&mut frame, bb + z, rear + z, Vec2::splat(0.015));
        limb(&mut frame, seat + Vec3::new(0.0, -0.1, 0.0) + z, rear + z, Vec2::splat(0.013));
        limb(&mut frame, head_tube + z, front + z, Vec2::splat(0.02));
    }
    // The saddle, the stem and the wide bars.
    ellipsoid(&mut frame, seat + Vec3::new(0.0, 0.05, 0.0), Vec3::new(0.13, 0.025, 0.06), Quat::IDENTITY);
    let bars = head_tube + Vec3::new(0.05, 0.12, 0.0);
    limb(&mut frame, head_tube, bars, Vec2::splat(0.02));
    limb(&mut frame, bars - Vec3::Z * 0.38, bars + Vec3::Z * 0.38, Vec2::splat(0.015));
    let mut legs = GeoBuilder::default();
    let hip_y = 1.02;
    for side in [-1.0f32, 1.0] {
        let z = side * 0.13;
        // Cranks level, standing on the pedals, knees bent.
        let pedal = Vec3::new(bb.x + side * 0.16, bb.y + 0.02, side * 0.16);
        let hip = Vec3::new(-0.22, hip_y, z * 0.8);
        let knee = Vec3::new(pedal.x + 0.2, 0.68, z * 1.1);
        limb(&mut legs, hip, knee, Vec2::new(0.085, 0.08));
        limb(&mut legs, knee, pedal + Vec3::Y * 0.06, Vec2::new(0.065, 0.065));
        ellipsoid(&mut legs, pedal + Vec3::new(0.03, 0.04, 0.0), Vec3::new(0.13, 0.05, 0.06), Quat::IDENTITY);
    }
    let mut jersey = GeoBuilder::default();
    let shoulder_y = 1.42;
    limb(&mut jersey, Vec3::new(-0.2, hip_y, 0.0), Vec3::new(0.12, shoulder_y, 0.0), Vec2::new(0.15, 0.19));
    for side in [-1.0f32, 1.0] {
        let shoulder = Vec3::new(0.12, shoulder_y, side * 0.19);
        let elbow = Vec3::new(0.3, 1.18, side * 0.33);
        let hand = bars + Vec3::new(0.0, 0.02, side * 0.32);
        limb(&mut jersey, shoulder, elbow, Vec2::splat(0.055));
        limb(&mut jersey, elbow, hand, Vec2::splat(0.05));
    }
    let mut head = GeoBuilder::default();
    ellipsoid(&mut head, Vec3::new(0.26, 1.58, 0.0), Vec3::new(0.1, 0.115, 0.095), Quat::IDENTITY);
    let mut helmet = GeoBuilder::default();
    ellipsoid(&mut helmet, Vec3::new(0.24, 1.63, 0.0), Vec3::new(0.14, 0.11, 0.125), Quat::from_rotation_z(-0.2));
    // The peak.
    ellipsoid(&mut helmet, Vec3::new(0.37, 1.67, 0.0), Vec3::new(0.06, 0.012, 0.1), Quat::from_rotation_z(-0.2));
    BikerBody {
        frame: frame.build(),
        wheels: wheels.build(),
        legs: legs.build(),
        jersey: jersey.build(),
        head: head.build(),
        helmet: helmet.build(),
    }
}

/// A hiker's kit, in their own frame (as [`body`]): a rucksack on the back, and two walking poles
/// planted ahead and to the sides.
pub fn hiker_kit() -> (Mesh, Mesh) {
    let mut pack = GeoBuilder::default();
    ellipsoid(&mut pack, Vec3::new(-0.24, 1.17, 0.0), Vec3::new(0.12, 0.27, 0.17), Quat::IDENTITY);
    let mut poles = GeoBuilder::default();
    for side in [-1.0f32, 1.0] {
        let hand = Vec3::new(0.12, 0.95, side * 0.3);
        limb(&mut poles, hand + Vec3::Y * 0.08, Vec3::new(0.42, 0.0, side * 0.36), Vec2::splat(0.012));
    }
    (pack.build(), poles.build())
}

// ---- in the world ----

/// Someone in the town, and how they move.
#[derive(Component)]
pub struct Person(pub Motion);

/// A leg that swings: `amp` about `bias` (rad), about `axis` (its own frame), `rate` rad/s from
/// `phase`, from the hip.
#[derive(Component)]
pub struct Stride {
    pub axis: Vec3,
    pub bias: f32,
    pub amp: f32,
    pub rate: f32,
    pub phase: f32,
}

/// Jackets in ski colours, and in summer in summer ones; trousers, hats, skin (sRGB).
pub(crate) const JACKETS: [[f32; 3]; 10] = [
    [0.80, 0.08, 0.06],
    [0.05, 0.25, 0.75],
    [0.95, 0.75, 0.05],
    [0.02, 0.55, 0.55],
    [0.95, 0.40, 0.05],
    [0.75, 0.10, 0.45],
    [0.10, 0.55, 0.15],
    [0.90, 0.90, 0.92],
    [0.08, 0.08, 0.10],
    [0.45, 0.10, 0.70],
];
pub(crate) const SHIRTS: [[f32; 3]; 8] = [
    [0.85, 0.85, 0.85],
    [0.15, 0.30, 0.60],
    [0.70, 0.20, 0.15],
    [0.30, 0.45, 0.30],
    [0.85, 0.65, 0.20],
    [0.10, 0.10, 0.12],
    [0.40, 0.60, 0.75],
    [0.75, 0.45, 0.50],
];
pub(crate) const TROUSERS: [[f32; 3]; 5] =
    [[0.04, 0.04, 0.05], [0.06, 0.08, 0.18], [0.25, 0.25, 0.27], [0.30, 0.05, 0.05], [0.20, 0.16, 0.12]];
pub(crate) const HATS: [[f32; 3]; 6] = [
    [0.85, 0.05, 0.05],
    [0.92, 0.92, 0.92],
    [0.05, 0.10, 0.35],
    [0.95, 0.70, 0.05],
    [0.05, 0.40, 0.20],
    [0.9, 0.3, 0.6],
];
pub(crate) const SKIN: [[f32; 3]; 4] = [[0.87, 0.68, 0.56], [0.76, 0.56, 0.42], [0.55, 0.38, 0.26], [0.35, 0.22, 0.15]];

/// The town's people (none if the place has no town).
pub fn spawn_people(commands: &mut Commands, meshes: &mut Assets<Mesh>, materials: &mut Assets<StandardMaterial>) {
    let Some(v) = village::village() else { return };
    let winter = crate::environment::winter();
    let (crowd, people) = plan(v, winter);
    let cloth = |materials: &mut Assets<StandardMaterial>, c: &[f32; 3], rough: f32| {
        materials.add(StandardMaterial {
            base_color: Color::srgb(c[0], c[1], c[2]),
            perceptual_roughness: rough,
            ..default()
        })
    };
    let jackets: Vec<_> = if winter {
        JACKETS.iter().map(|c| cloth(materials, c, 0.45)).collect()
    } else {
        SHIRTS.iter().map(|c| cloth(materials, c, 0.85)).collect()
    };
    let trousers: Vec<_> = TROUSERS.iter().map(|c| cloth(materials, c, 0.8)).collect();
    let hats: Vec<_> = HATS.iter().map(|c| cloth(materials, c, 0.9)).collect();
    let skin: Vec<_> = SKIN.iter().map(|c| cloth(materials, c, 0.6)).collect();
    let dark = cloth(materials, &[0.05, 0.05, 0.06], 0.4);
    let b = body();
    let (leg, jacket, head, hat) = (meshes.add(b.leg), meshes.add(b.jacket), meshes.add(b.head), meshes.add(b.hat));
    let s = skier_body();
    let sk = (
        meshes.add(s.legs),
        meshes.add(s.jacket),
        meshes.add(s.head),
        meshes.add(s.hat),
        meshes.add(s.skis),
        meshes.add(s.poles),
    );
    let bk = biker_body();
    let bike = (
        meshes.add(bk.frame),
        meshes.add(bk.wheels),
        meshes.add(bk.legs),
        meshes.add(bk.jersey),
        meshes.add(bk.head),
        meshes.add(bk.helmet),
    );
    let kit = hiker_kit();
    let (pack, poles) = (meshes.add(kit.0), meshes.add(kit.1));
    let seen = || VisibilityRange::abrupt(0.0, SEEN_TO);
    for p in &people {
        let l = p.look;
        let coat = jackets[l as usize % jackets.len()].clone();
        let legs = trousers[(l / 7) as usize % trousers.len()].clone();
        let face = skin[(l / 3) as usize % skin.len()].clone();
        let cap = hats[(l / 5) as usize % hats.len()].clone();
        // In summer, a hat on one in three.
        let hatted = winter || l % 3 == 0;
        let at = pose(&crowd, &p.motion, 0.0, crate::terrain::ground_height).with_scale(Vec3::splat(p.scale));
        let mut e = commands.spawn((Person(p.motion), at, Visibility::default()));
        match p.build {
            Build::Skier => {
                e.with_children(|c| {
                    c.spawn((rt(sk.0.clone(), legs, Transform::IDENTITY), seen()));
                    c.spawn((rt(sk.1.clone(), coat, Transform::IDENTITY), seen()));
                    c.spawn((rt(sk.2.clone(), face, Transform::IDENTITY), seen(), NotShadowCaster));
                    c.spawn((rt(sk.3.clone(), cap, Transform::IDENTITY), seen(), NotShadowCaster));
                    c.spawn((rt(sk.4.clone(), dark.clone(), Transform::IDENTITY), seen(), NotShadowCaster));
                    c.spawn((rt(sk.5.clone(), dark.clone(), Transform::IDENTITY), seen(), NotShadowCaster));
                });
            }
            Build::Biker => {
                let frame = hats[(l / 11) as usize % hats.len()].clone();
                e.with_children(|c| {
                    c.spawn((rt(bike.0.clone(), frame, Transform::IDENTITY), seen(), NotShadowCaster));
                    c.spawn((rt(bike.1.clone(), dark.clone(), Transform::IDENTITY), seen(), NotShadowCaster));
                    c.spawn((rt(bike.2.clone(), legs, Transform::IDENTITY), seen(), NotShadowCaster));
                    c.spawn((rt(bike.3.clone(), coat, Transform::IDENTITY), seen(), NotShadowCaster));
                    c.spawn((rt(bike.4.clone(), face, Transform::IDENTITY), seen(), NotShadowCaster));
                    c.spawn((rt(bike.5.clone(), cap, Transform::IDENTITY), seen(), NotShadowCaster));
                });
            }
            Build::Walker | Build::Skater | Build::Hiker => {
                let speed = match p.motion {
                    Motion::Walk { speed, .. } | Motion::Hike { speed, .. } => speed,
                    Motion::Ride { pace, .. } => pace * RIDE_SPEED,
                    Motion::Skate(k) => k.speed,
                    Motion::Ski(k) => k.speed,
                    Motion::Run(k) => k.ski.speed,
                };
                let hiking = p.build == Build::Hiker;
                let sack = hats[(l / 13) as usize % hats.len()].clone();
                let phase = rnd(l, 40) * TAU;
                let skating = p.build == Build::Skater;
                e.with_children(|c| {
                    for side in [-1.0f32, 1.0] {
                        let stride = if skating {
                            // A push out to the side and back, one leg then the other.
                            Stride {
                                axis: Vec3::new(-side, 0.0, -0.6).normalize(),
                                bias: 0.14,
                                amp: 0.14,
                                rate: 2.2,
                                phase: phase + if side > 0.0 { 0.0 } else { PI },
                            }
                        } else {
                            Stride {
                                axis: Vec3::Z,
                                bias: 0.0,
                                amp: 0.38,
                                rate: TAU * speed / STRIDE,
                                phase: phase + if side > 0.0 { 0.0 } else { PI },
                            }
                        };
                        let hip = Transform::from_xyz(0.0, HIP, side * HIP_SIDE);
                        c.spawn((rt(leg.clone(), legs.clone(), hip), stride, seen()));
                    }
                    c.spawn((rt(jacket.clone(), coat, Transform::IDENTITY), seen()));
                    c.spawn((rt(head.clone(), face, Transform::IDENTITY), seen(), NotShadowCaster));
                    if hatted {
                        c.spawn((rt(hat.clone(), cap, Transform::IDENTITY), seen(), NotShadowCaster));
                    }
                    if hiking {
                        c.spawn((rt(pack.clone(), sack, Transform::IDENTITY), seen(), NotShadowCaster));
                        c.spawn((rt(poles.clone(), dark.clone(), Transform::IDENTITY), seen(), NotShadowCaster));
                    }
                });
            }
        }
    }
    commands.insert_resource(crowd);
}

/// Puts everyone where they are now, and swings their legs.
pub fn move_people(
    time: Res<Time>,
    crowd: Option<Res<Crowd>>,
    mut people: Query<(&Person, &mut Transform), Without<Stride>>,
    mut legs: Query<(&Stride, &mut Transform), Without<Person>>,
) {
    let Some(crowd) = crowd else { return };
    let t = time.elapsed_secs();
    for (p, mut at) in &mut people {
        let scale = at.scale;
        *at = pose(&crowd, &p.0, t, crate::terrain::ground_height).with_scale(scale);
    }
    for (s, mut at) in &mut legs {
        let angle = s.bias + s.amp * (s.rate * t + s.phase).sin();
        at.rotation = Quat::from_axis_angle(s.axis, angle);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::mesh::VertexAttributeValues;
    use visualization_world::terrain::ground_height;

    fn points(m: &Mesh) -> Vec<Vec3> {
        match m.attribute(Mesh::ATTRIBUTE_POSITION) {
            Some(VertexAttributeValues::Float32x3(p)) => p.iter().map(|v| Vec3::from_array(*v)).collect(),
            _ => vec![],
        }
    }

    fn span(all: &[Vec3], f: fn(&Vec3) -> f32) -> (f32, f32) {
        (all.iter().map(f).fold(f32::MAX, f32::min), all.iter().map(f).fold(f32::MIN, f32::max))
    }

    /// A person stands about 1.75 m tall, feet on the ground, half a metre across the shoulders.
    #[test]
    fn a_person_is_the_size_of_a_person() {
        let b = body();
        let hip = Vec3::new(0.0, HIP, HIP_SIDE);
        let mut all: Vec<Vec3> = points(&b.leg).iter().map(|p| *p + hip).collect();
        for m in [&b.jacket, &b.head, &b.hat] {
            all.extend(points(m));
        }
        let (lo, hi) = span(&all, |p| p.y);
        assert!(lo.abs() < 0.02, "feet at {lo:.2} m");
        assert!((1.7..1.9).contains(&hi), "{hi:.2} m tall");
        let (l, r) = span(&all, |p| p.z);
        assert!((0.45..0.75).contains(&(r - l)), "{:.2} m across", r - l);
    }

    /// A skier crouches on skis about 1.75 m long, a bit lower than someone standing, poles
    /// trailing.
    #[test]
    fn a_skier_crouches_on_skis() {
        let s = skier_body();
        let all: Vec<Vec3> =
            [&s.legs, &s.jacket, &s.head, &s.hat, &s.skis, &s.poles].iter().flat_map(|m| points(m)).collect();
        let (lo, hi) = span(&all, |p| p.y);
        assert!(lo.abs() < 0.02, "skis at {lo:.2} m");
        assert!((1.4..1.7).contains(&hi), "{hi:.2} m tall crouched");
        let (back, front) = span(&points(&s.skis), |p| p.x);
        assert!((1.6..1.9).contains(&(front - back)), "skis {:.2} m long", front - back);
    }

    /// There and back along a line, round and round a loop; facing the way one goes.
    #[test]
    fn a_route_goes_there_and_back_or_round() {
        let line = Route::new(&[Vec2::ZERO, Vec2::new(10.0, 0.0), Vec2::new(10.0, 10.0)], false);
        assert!((line.length() - 20.0).abs() < 0.01);
        let (p, d) = line.at(5.0);
        assert!(p.distance(Vec2::new(5.0, 0.0)) < 0.01 && d.distance(Vec2::X) < 0.01, "{p} {d}");
        let (p, d) = line.at(35.0);
        assert!(p.distance(Vec2::new(5.0, 0.0)) < 0.01 && d.distance(-Vec2::X) < 0.01, "back: {p} {d}");
        let (p, _) = line.at(-5.0);
        assert!(p.distance(Vec2::new(5.0, 0.0)) < 0.01, "{p}");
        let square = [Vec2::ZERO, Vec2::new(10.0, 0.0), Vec2::new(10.0, 10.0), Vec2::new(0.0, 10.0), Vec2::ZERO];
        let round = Route::new(&square, true);
        let (p, d) = round.at(45.0);
        assert!(p.distance(Vec2::new(5.0, 0.0)) < 0.01 && d.distance(Vec2::X) < 0.01, "round: {p} {d}");
    }

    /// The walkers keep to the walks, the pavements and the square, never in a house or on the
    /// ice, feet on the ground; at a walking pace; between thirty and sixty of them.
    #[test]
    fn walkers_keep_to_the_walks_and_out_of_the_houses() {
        let v = village::village().expect("the town");
        for winter in [false, true] {
            let (crowd, people) = plan(v, winter);
            let walkers: Vec<_> = people.iter().filter(|p| matches!(p.motion, Motion::Walk { .. })).collect();
            let on_foot = walkers.iter().filter(|p| p.build == Build::Walker).count();
            assert!((30..=60).contains(&walkers.len()), "{} walkers", walkers.len());
            assert!(on_foot == walkers.len());
            for r in &crowd.routes {
                let mut s = 0.0;
                while s < r.length() {
                    let (p, _) = r.at(s);
                    assert!(!village::indoors(p.x, p.y), "a walk through a house or the ice at {p}");
                    let on_paving = village::paved(p.x, p.y) > 0.5
                        || village::path(p.x, p.y) > 0.5
                        || village::street(p.x, p.y) < PAVEMENT_SUMMER + 0.5
                        || village::piste(p.x, p.y) > 0.5;
                    assert!(on_paving, "a walk off the paths at {p}");
                    s += 0.37;
                }
            }
            for w in &walkers {
                let Motion::Walk { speed, .. } = w.motion else { unreachable!() };
                assert!((1.0..1.7).contains(&speed), "{speed} m/s");
                for t in [0.0, 17.0, 300.0, 1234.5] {
                    let at = pose(&crowd, &w.motion, t, ground_height).translation;
                    assert!(
                        (at.y - ground_height(at.x, at.z)).abs() < 0.01,
                        "a walker {:.2} m off the ground",
                        at.y - ground_height(at.x, at.z)
                    );
                }
            }
        }
    }

    /// The skaters go round the ice anticlockwise (seen from above), at skating speed, always on
    /// the ice, inside the boards.
    #[test]
    fn skaters_circle_the_ice_anticlockwise() {
        let v = village::village().expect("the town");
        let (crowd, people) = plan(v, true);
        let skaters: Vec<Skate> =
            people.iter().filter_map(|p| if let Motion::Skate(k) = p.motion { Some(k) } else { None }).collect();
        assert!((15..=30).contains(&skaters.len()), "{} skaters", skaters.len());
        for k in &skaters {
            assert!((2.0..7.0).contains(&k.speed), "{} m/s", k.speed);
            let mut t = 0.0;
            while t < 200.0 {
                let (p, d) = skater_at(&crowd.rink, k, t);
                assert!(crowd.rink.contains(p, -1.0), "a skater off the ice at {p}");
                let (q, _) = skater_at(&crowd.rink, k, t + 0.1);
                let speed = p.distance(q) / 0.1;
                assert!((1.5..8.0).contains(&speed), "{speed:.1} m/s");
                assert!(((q - p).normalize().dot(d)) > 0.9, "facing the way they go");
                let r = p - crowd.rink.centre;
                // Anticlockwise from above (about +y): (r × v).y > 0, with (x, z) as here.
                let v3 = Vec3::new(q.x - p.x, 0.0, q.y - p.y);
                assert!(Vec3::new(r.x, 0.0, r.y).cross(v3).y > 0.0, "clockwise at {p}");
                t += 0.53;
            }
            let at = pose(&crowd, &Motion::Skate(*k), 3.0, ground_height).translation;
            assert!((at.y - ICE - ground_height(at.x, at.z)).abs() < 0.03, "on the ice");
        }
        // In summer a few amble on the court.
        let (_, summer) = plan(v, false);
        let court = summer.iter().filter(|p| matches!(p.motion, Motion::Skate(_))).count();
        assert!((3..=10).contains(&court), "{court} on the court");
    }

    /// The skiers come down the piste in S-turns at 8 to 12 m/s, within it, on the snow, and
    /// start again at the top; in summer a few hike on its line instead.
    #[test]
    fn skiers_carve_down_the_piste() {
        let v = village::village().expect("the town");
        let (crowd, people) = plan(v, true);
        let runs: Vec<Ski> =
            people.iter().filter_map(|p| if let Motion::Ski(k) = p.motion { Some(k) } else { None }).collect();
        assert!((10..=20).contains(&runs.len()), "{} skiers", runs.len());
        let (top, foot) = crowd.piste;
        let down = (foot - top).normalize();
        let mut restarts = 0;
        for k in &runs {
            let mut t = 0.0;
            let mut crossings = 0;
            let mut was_left = None;
            while t < 400.0 {
                let (p, d, _) = skier_at(crowd.piste, k, t);
                let across = (p - top).dot(down.perp());
                assert!(across.abs() < PISTE_HALF_WIDTH - 3.0, "{across:.1} m across the piste");
                let along = (p - top).dot(down);
                assert!(along > 0.0 && along < top.distance(foot), "off the piste's ends");
                assert!(!village::indoors(p.x, p.y), "a skier in a house at {p}");
                let (q, _, _) = skier_at(crowd.piste, k, t + 0.1);
                if (q - top).dot(down) < along {
                    restarts += 1;
                } else {
                    let speed = p.distance(q) / 0.1;
                    assert!((7.5..12.5).contains(&speed), "{speed:.1} m/s");
                    assert!((q - p).normalize().dot(d) > 0.95);
                    assert!((q - p).dot(down) > 0.0, "going down");
                }
                let left = across > k.lane;
                if was_left.is_some_and(|w| w != left) {
                    crossings += 1;
                }
                was_left = Some(left);
                t += 0.1;
            }
            assert!(crossings > 10, "only {crossings} turns");
            let at = pose(&crowd, &Motion::Ski(*k), 7.0, ground_height).translation;
            assert!((at.y - ground_height(at.x, at.z)).abs() < 0.03, "on the snow");
        }
        assert!(restarts > 0, "nobody starts again at the top");
        let (_, summer) = plan(v, false);
        assert!(summer.iter().all(|p| p.build != Build::Skier), "no skiing in summer");
    }

    /// In winter skiers come down each of the ski area's runs too, following its curves: inside
    /// its edges, on the snow, going downhill at a skier's speed, and starting again at its top.
    #[test]
    fn skiers_come_down_the_ski_areas_runs() {
        let v = village::village().expect("the town");
        let (crowd, people) = plan(v, true);
        let skiers: Vec<RunSki> =
            people.iter().filter_map(|p| if let Motion::Run(k) = p.motion { Some(k) } else { None }).collect();
        let runs = &visualization_world::runs::runs().unwrap().runs;
        assert!(skiers.len() >= runs.len() * 2, "{} skiers on {} runs", skiers.len(), runs.len());
        for (r, run) in runs.iter().enumerate() {
            assert!(skiers.iter().any(|k| k.run == r), "nobody skis {}", run.name);
        }
        for k in &skiers {
            let mut t = 0.0;
            let (mut down, mut steps) = (0, 0);
            while t < 120.0 {
                // Two seconds at a time, downhill (but now and then across a flat stretch).
                let (a, _, _) = run_skier_at(k, t).unwrap();
                let (b, _, _) = run_skier_at(k, t + 2.0).unwrap();
                if a.distance(b) < 30.0 {
                    steps += 1;
                    if ground_height(b.x, b.y) < ground_height(a.x, a.y) + 0.2 {
                        down += 1;
                    }
                }
                t += 2.0;
            }
            assert!(down * 10 > steps * 8, "uphill too often on {}: {down} of {steps}", runs[k.run].name);
            let mut t = 0.0;
            while t < 120.0 {
                let (p, _, _) = run_skier_at(k, t).unwrap();
                let o = visualization_world::runs::on(p.x, p.y).expect("on a run");
                assert!(o.across.abs() < o.edge - 2.0, "{:.1} m from the edge of a run", o.edge - o.across.abs());
                let (q, _, _) = run_skier_at(k, t + 0.2).unwrap();
                let speed = p.distance(q) / 0.2;
                if speed < 20.0 {
                    assert!((1.0..20.0).contains(&speed), "{speed:.1} m/s on {} at {p} {t} {k:?}", runs[k.run].name);
                }
                t += 0.2;
            }
            let at = pose(&crowd, &Motion::Run(*k), 7.0, ground_height).translation;
            assert!((at.y - ground_height(at.x, at.z)).abs() < 0.03, "on the snow");
        }
        let (_, summer) = plan(v, false);
        assert!(summer.iter().all(|p| !matches!(p.motion, Motion::Run(_))), "no skiing in summer");
    }

    /// In summer hikers with poles walk the mountainside's trails, and mountain bikers ride down
    /// the trails and the runs' meadow strips, downhill, much faster than the hikers, on the
    /// trail or inside the run's edges; in winter none of them are out.
    #[test]
    fn in_summer_hikers_walk_the_trails_and_bikers_ride_down() {
        let v = village::village().expect("the town");
        let (crowd, people) = plan(v, false);
        let hikers: Vec<_> = people.iter().filter(|p| matches!(p.motion, Motion::Hike { .. })).collect();
        let bikers: Vec<_> = people.iter().filter(|p| matches!(p.motion, Motion::Ride { .. })).collect();
        assert!(hikers.len() >= 6 && hikers.iter().all(|p| p.build == Build::Hiker), "{} hikers", hikers.len());
        assert!((4..=12).contains(&bikers.len()) && bikers.iter().all(|p| p.build == Build::Biker));
        for h in &hikers {
            let Motion::Hike { speed, .. } = h.motion else { unreachable!() };
            assert!((0.8..1.5).contains(&speed), "a hiker at {speed} m/s");
            for t in [0.0, 100.0, 1000.0] {
                let at = pose(&crowd, &h.motion, t, ground_height).translation;
                assert!(visualization_world::trails::path(at.x, at.z) > 0.3, "a hiker off the trail at {at}");
            }
        }
        let on_runs =
            bikers.iter().filter(|b| matches!(b.motion, Motion::Ride { line, .. } if line >= crowd.trails.len()));
        assert!(on_runs.count() >= 2, "nobody rides down the runs");
        for b in &bikers {
            let Motion::Ride { line, pace, .. } = b.motion else { unreachable!() };
            let way = &crowd.descents[line];
            let speed = way.route.length() / way.duration() * pace;
            assert!(speed > 3.0 * WALK_SPEED, "a biker at only {speed} m/s on average");
            let (mut down, mut steps) = (0, 0);
            let mut t = 0.0;
            while t < 300.0 {
                let (p, _, turning) = ride_at(&crowd, &b.motion, t);
                assert!(turning.abs() < 9.81, "a biker turns at {turning:.1} m/s²");
                if line < crowd.trails.len() {
                    assert!(visualization_world::trails::path(p.x, p.y) > 0.3, "a biker off the trail at {p}");
                } else {
                    let o = visualization_world::runs::on(p.x, p.y).expect("a biker off the run");
                    assert!(o.across.abs() < o.edge - 1.0, "a biker in the trees at {p}");
                }
                let (q, _, _) = ride_at(&crowd, &b.motion, t + 2.0);
                if p.distance(q) < RIDE_SPEED * pace * 2.5 {
                    steps += 1;
                    down += (ground_height(q.x, q.y) < ground_height(p.x, p.y) + 0.3) as u32;
                }
                t += 2.0;
            }
            assert!(down * 10 >= steps * 8, "a biker goes uphill {} times in {steps}", steps - down);
        }
        let (_, winter) = plan(v, true);
        assert!(
            winter.iter().all(|p| !matches!(p.build, Build::Hiker | Build::Biker)),
            "nobody hikes or bikes in winter"
        );
    }
}
