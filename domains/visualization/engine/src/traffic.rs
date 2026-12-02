//! The town's traffic: cars, the yellow post bus and in winter the snowplough, driving on the
//! right along the streets, round the tree in the square, out to the field and up to the car park
//! by the lift, where some of the cars park for a while and back out again.
//!
//! The streets are a small road network ([`Network`]): each street is two lanes, one each way,
//! [`LANE`] metres either side of its middle; the square is a little roundabout round its tree;
//! a dead end is a turn (a turning loop at the field's gate, a tight U-turn elsewhere); the car
//! park's aisle has branches into its empty bays. The vehicles ([`Traffic`]) are stepped at a
//! fixed rate from time 0, so where everyone is is a function of the time: each keeps to its lane
//! at its own pace under the speed limit, slows for the square and the turns, keeps its distance
//! from whatever is ahead of it, and waits at a junction until its way is clear. The bus stops at
//! the shelter on the main street for [`BUS_STOP`] seconds. At a level crossing they stop short of
//! the barriers while the road over the line is shut (`railway::road_shut`, the barriers' own
//! timing) and go on when the booms are up again, never stopping on the rails. At dusk in winter the headlights and
//! tail lights glow (in the picture only: no real lights), and the plough's beacon flashes.
//!
//! They are only drawn: the drone flies through them.

use crate::mesh_util::GeoBuilder;
use crate::model::rt;
use bevy::camera::visibility::VisibilityRange;
use bevy::light::NotShadowCaster;
use bevy::prelude::*;
use std::f32::consts::{PI, TAU};
use visualization_world::railway::{self as line, Carries};
use visualization_world::village::{self, CENTRE, SQUARE_RADIUS, Village};

/// How far either side of a street's middle its lanes run (m): they drive on the right.
pub const LANE: f32 = 1.8;
/// The roundabout round the square's tree: its radius (m).
pub const RING: f32 = 6.6;
/// The streets come into the square this far from its middle (m), where the roundabout's
/// approaches begin.
const ARM: f32 = 17.0;
/// A lane's points are this far apart (m).
const STEP: f32 = 1.0;
/// The traffic is stepped this often (s).
pub const DT: f32 = 0.05;
/// How far apart (bumper to bumper, m) the vehicles stop behind one another, and how hard they
/// plan to brake (m/s²) and can brake at most.
const GAP: f32 = 2.5;
const BRAKE: f32 = 2.5;
const HARD: f32 = 6.0;
/// Speed limits (m/s): out of town, in town, coming into the square, on the roundabout, on a
/// turn, in the car park, in and out of a bay.
pub const OPEN: f32 = 12.0;
pub const IN_TOWN: f32 = 9.0;
const NEAR_SQUARE: f32 = 6.0;
pub const SQUARE: f32 = 4.5;
const TURN: f32 = 2.5;
const LOOP: f32 = 4.0;
const CAR_PARK: f32 = 3.5;
const BAY: f32 = 1.5;
/// How long the bus waits at its stop (s).
pub const BUS_STOP: f32 = 20.0;
/// How many cars drive about the town.
pub const CARS: usize = 14;
/// Past this distance (m) a vehicle is not drawn.
const SEEN_TO: f32 = 900.0;

fn rnd(i: u32, k: u32) -> f32 {
    visualization_world::terrain::hash_pub(i as i32 * 4441 + 7, k as i32 * 77_317 - 13)
}

/// The unit vector at `a` (rad) in the ground's (x, z).
fn unit(a: f32) -> Vec2 {
    Vec2::new(a.cos(), a.sin())
}

/// The way round the roundabout at angle `a`: the tree on the left, as one drives on the right.
fn round_at(a: f32) -> Vec2 {
    Vec2::new(a.sin(), -a.cos())
}

fn bezier(p0: Vec2, p1: Vec2, p2: Vec2, p3: Vec2) -> Vec<Vec2> {
    (0..=24)
        .map(|k| {
            let t = k as f32 / 24.0;
            let u = 1.0 - t;
            p0 * u * u * u + p1 * 3.0 * u * u * t + p2 * 3.0 * u * t * t + p3 * t * t * t
        })
        .collect()
}

/// `line` with points `STEP` apart (its ends kept), no two the same.
fn resample(line: &[Vec2]) -> Vec<Vec2> {
    let mut out: Vec<Vec2> = vec![];
    for p in village::points_along(line, STEP) {
        if out.last().is_none_or(|q| q.distance(p) > 1e-3) {
            out.push(p);
        }
    }
    out
}

/// `line` moved `by` metres to its right (the way one goes along it).
fn to_the_right(line: &[Vec2], by: f32) -> Vec<Vec2> {
    let n = line.len();
    (0..n)
        .map(|i| {
            let d = (line[(i + 1).min(n - 1)] - line[i.saturating_sub(1)]).normalize_or_zero();
            line[i] + d.perp() * by
        })
        .collect()
}

/// What a lane is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    /// A street's lane, out from the square (`out`) or in to it, of street `arm`.
    Street {
        arm: usize,
        out: bool,
    },
    /// A stretch of the roundabout.
    Ring,
    /// Onto the roundabout from street `arm`, and off it.
    Entry(usize),
    Exit(usize),
    /// The turn at the end of street `arm`.
    Turn(usize),
    /// Into bay `b` of the car park, nose first, and backing out of it.
    BayIn(usize),
    BayOut(usize),
}

/// One lane: a line of points one drives along, the speed limit at each, and where it leads.
#[derive(Clone, Debug)]
pub struct Lane {
    pub points: Vec<Vec2>,
    pub along: Vec<f32>,
    pub limit: Vec<f32>,
    pub next: Vec<usize>,
    pub role: Role,
    /// One goes onto it only when its way is clear: no one on a lane it `conflicts` with, no one
    /// in its `clear` stretches (lane, from, to), room where it leads; on an `exclusive` lane
    /// (a bay) no one else at all.
    pub gated: bool,
    pub exclusive: bool,
    pub conflicts: Vec<usize>,
    pub clear: Vec<(usize, f32, f32)>,
    /// Driven backwards (backing out of a bay).
    pub reverse: bool,
    /// Where it goes over the railway at a level crossing: from and to (m along it, between the
    /// barriers) and which crossing (of `railway::crossings`).
    pub over_line: Vec<(f32, f32, usize)>,
}

impl Lane {
    fn new(line: &[Vec2], role: Role, limit: impl Fn(Vec2) -> f32) -> Lane {
        let points = resample(line);
        let mut along = vec![0.0];
        for w in points.windows(2) {
            along.push(along.last().unwrap() + w[0].distance(w[1]));
        }
        let limit = points.iter().map(|&p| limit(p)).collect();
        let gated = matches!(role, Role::Entry(_) | Role::Turn(_) | Role::BayIn(_) | Role::BayOut(_));
        let exclusive = matches!(role, Role::BayIn(_) | Role::BayOut(_));
        Lane {
            points,
            along,
            limit,
            next: vec![],
            role,
            gated,
            exclusive,
            conflicts: vec![],
            clear: vec![],
            reverse: matches!(role, Role::BayOut(_)),
            over_line: vec![],
        }
    }

    pub fn length(&self) -> f32 {
        *self.along.last().unwrap()
    }

    fn index(&self, s: f32) -> (usize, f32) {
        let n = self.points.len();
        if n < 2 {
            return (0, 0.0);
        }
        let i = self.along.partition_point(|&a| a <= s).clamp(1, n - 1) - 1;
        let f = ((s - self.along[i]) / (self.along[i + 1] - self.along[i]).max(1e-6)).clamp(0.0, 1.0);
        (i, f)
    }

    /// Where one is `s` metres along it (x, z), and which way it goes there.
    pub fn at(&self, s: f32) -> (Vec2, Vec2) {
        if self.points.len() < 2 {
            return (self.points[0], Vec2::X);
        }
        let (i, f) = self.index(s);
        let (a, b) = (self.points[i], self.points[i + 1]);
        (a.lerp(b, f), (b - a).normalize_or(Vec2::X))
    }

    pub fn limit_at(&self, s: f32) -> f32 {
        let (i, f) = self.index(s);
        let j = (i + 1).min(self.limit.len() - 1);
        self.limit[i].min(if f > 0.0 { self.limit[j] } else { self.limit[i] })
    }

    /// The point of the lane nearest `p`: how far along it, and how far from it.
    fn nearest(&self, p: Vec2) -> (f32, f32) {
        let mut best = (0.0, f32::MAX);
        for (i, w) in self.points.windows(2).enumerate() {
            let ab = w[1] - w[0];
            let t = ((p - w[0]).dot(ab) / ab.length_squared().max(1e-9)).clamp(0.0, 1.0);
            let d = p.distance(w[0] + ab * t);
            if d < best.1 {
                best = (self.along[i] + t * ab.length(), d);
            }
        }
        best
    }
}

/// A street out of the square: its middle line from the square to its end.
#[derive(Clone, Debug)]
pub struct Arm {
    pub line: Vec<Vec2>,
    pub out: usize,
    pub inn: usize,
    /// It ends at the field (its turn a loop at the gate), or in the car park.
    pub field: bool,
    pub car_park: bool,
}

/// An empty bay in the car park: where a car stands in it (x, z) and which way it faces.
#[derive(Clone, Copy, Debug)]
pub struct Bay {
    pub at: Vec2,
    pub facing: Vec2,
}

/// The town's roads as lanes.
#[derive(Clone, Debug)]
pub struct Network {
    pub lanes: Vec<Lane>,
    pub arms: Vec<Arm>,
    pub bays: Vec<Bay>,
    /// Where the bus stops: on which lane, how far along.
    pub bus_stop: Option<(usize, f32)>,
    /// The end of the road at the field, where one turns on its gravel.
    pub field_end: Option<Vec2>,
}

/// How fast one may drive at `p` on a street.
fn street_limit(v: &Village, p: Vec2) -> f32 {
    let d = p.distance(CENTRE);
    if v.car_park.contains(p, 2.0) {
        CAR_PARK
    } else if d < 45.0 {
        NEAR_SQUARE
    } else if d < 220.0 {
        IN_TOWN
    } else {
        OPEN
    }
}

fn seg_dist(p: Vec2, a: Vec2, b: Vec2) -> f32 {
    let ab = b - a;
    let t = ((p - a).dot(ab) / ab.length_squared().max(1e-9)).clamp(0.0, 1.0);
    p.distance(a + ab * t)
}

/// The streets as lines out of the square, each from where it comes into the square (at `ARM`
/// from its middle, or its own end if that is further out) to its far end.
fn street_arms(v: &Village) -> Vec<Vec<Vec2>> {
    // The main street runs through the middle of the square: two streets out of it.
    let mut segs: Vec<(Vec2, Vec2)> = vec![];
    for &(a, b) in &v.streets {
        if seg_dist(CENTRE, a, b) < 0.5 && a.distance(CENTRE) > 0.5 && b.distance(CENTRE) > 0.5 {
            segs.push((a, CENTRE));
            segs.push((CENTRE, b));
        } else {
            segs.push((a, b));
        }
    }
    let mut nodes: Vec<Vec2> = vec![];
    let mut node = |p: Vec2| match nodes.iter().position(|q| q.distance(p) < 0.5) {
        Some(i) => i,
        None => {
            nodes.push(p);
            nodes.len() - 1
        }
    };
    let ends: Vec<(usize, usize)> = segs.iter().map(|&(a, b)| (node(a), node(b))).collect();
    let mut links: Vec<Vec<(usize, usize)>> = vec![vec![]; nodes.len()];
    for (k, &(a, b)) in ends.iter().enumerate() {
        links[a].push((k, b));
        links[b].push((k, a));
    }
    // Chains of segments between the nodes where streets meet or end.
    let mut used = vec![false; segs.len()];
    let mut lines: Vec<Vec<Vec2>> = vec![];
    for start in 0..nodes.len() {
        if links[start].len() == 2 {
            continue;
        }
        for &(k0, n0) in &links[start] {
            if used[k0] {
                continue;
            }
            used[k0] = true;
            let mut line = vec![nodes[start], nodes[n0]];
            let mut at = n0;
            while links[at].len() == 2 {
                let Some(&(k, n)) = links[at].iter().find(|(k, _)| !used[*k]) else { break };
                used[k] = true;
                line.push(nodes[n]);
                at = n;
            }
            lines.push(line);
        }
    }
    let mut arms = vec![];
    for mut line in lines {
        let near = |p: Vec2| p.distance(CENTRE) < SQUARE_RADIUS + 1.0;
        if !near(line[0]) {
            line.reverse();
        }
        if !near(line[0]) {
            continue;
        }
        let line = resample(&line);
        // From where it crosses `ARM`.
        let mut out = vec![];
        for w in line.windows(2) {
            let (da, db) = (w[0].distance(CENTRE), w[1].distance(CENTRE));
            if out.is_empty() {
                if da >= ARM {
                    out.push(w[0]);
                } else if db >= ARM {
                    let f = (ARM - da) / (db - da);
                    out.push(w[0].lerp(w[1], f));
                }
            }
            if !out.is_empty() && db >= ARM {
                out.push(w[1]);
            }
        }
        if out.len() > 1 && out[0].distance(CENTRE) > ARM + 1.0 {
            // A street that stops short of `ARM` comes straight in to it, so that it meets the
            // roundabout square on.
            let start = out[0];
            let u = (start - CENTRE).normalize();
            let from = CENTRE + u * ARM;
            let d0 = (out[1] - out[0]).normalize();
            let reach = from.distance(start) * 0.45;
            let mut lead = bezier(from, from + u * reach, start - d0 * reach, start);
            lead.pop();
            lead.extend(out);
            out = resample(&lead);
        }
        let out = resample(&out);
        if out.len() > 1 {
            arms.push(out);
        }
    }
    arms
}

impl Network {
    /// The lanes of `v`'s streets; the bus stops beside `shelter` (its middle on the ground).
    pub fn new(v: &Village, shelter: Option<Vec2>) -> Network {
        let mut lanes: Vec<Lane> = vec![];
        let mut arms: Vec<Arm> = vec![];
        let field_gate = v.road_to_field.first().map(|s| s.0);
        let entrance = v.car_park.to_world(Vec2::new(-v.car_park.half.x, 0.0));
        let limit = |p: Vec2| street_limit(v, p);
        for mut line in street_arms(v) {
            let end = *line.last().unwrap();
            let field = field_gate.is_some_and(|g| g.distance(end) < 1.0);
            let car_park = end.distance(entrance) < 1.5;
            if car_park {
                // On down the aisle to its far end.
                line.push(v.car_park.to_world(Vec2::new(v.car_park.half.x - 7.0, 0.0)));
                line = resample(&line);
            }
            let k = arms.len();
            let out = lanes.len();
            lanes.push(Lane::new(&to_the_right(&line, LANE), Role::Street { arm: k, out: true }, limit));
            let back: Vec<Vec2> = line.iter().rev().copied().collect();
            lanes.push(Lane::new(&to_the_right(&back, LANE), Role::Street { arm: k, out: false }, limit));
            arms.push(Arm { line, out, inn: out + 1, field, car_park });
        }
        // The turns at the streets' ends.
        let mut turns = vec![];
        for (k, arm) in arms.iter().enumerate() {
            let n = arm.line.len();
            let end = arm.line[n - 1];
            let d = (end - arm.line[n - 2]).normalize();
            let right = d.perp();
            let from = *lanes[arm.out].points.last().unwrap();
            let to = lanes[arm.inn].points[0];
            let line: Vec<Vec2> = if arm.field {
                // A loop on the gravel at the field's gate.
                let far = end + d * 11.0;
                let mut l = bezier(from, from + d * 6.0, far + right * 6.0, far);
                l.extend(bezier(far, far - right * 6.0, to + d * 6.0, to).into_iter().skip(1));
                l
            } else {
                (0..=12)
                    .map(|i| {
                        let a = PI * i as f32 / 12.0;
                        end + (right * a.cos() + d * a.sin()) * LANE
                    })
                    .collect()
            };
            let pace = if arm.field { LOOP } else { TURN };
            turns.push(lanes.len());
            lanes.push(Lane::new(&line, Role::Turn(k), |_| pace));
        }
        for (k, arm) in arms.iter().enumerate() {
            lanes[arm.out].next = vec![turns[k]];
            lanes[turns[k]].next = vec![arm.inn];
        }
        // The roundabout: where each street comes off it and goes onto it, the tree on one's left.
        let angle = |a: &Arm| {
            let p = a.line[0] - CENTRE;
            p.y.atan2(p.x).rem_euclid(TAU)
        };
        let angles: Vec<f32> = arms.iter().map(angle).collect();
        // The neighbour of street k round the roundabout, up (anticlockwise) or down, and the gap.
        let neighbour = |k: usize, up: bool| {
            (0..arms.len())
                .filter(|&j| j != k)
                .map(|j| {
                    let g = if up { angles[j] - angles[k] } else { angles[k] - angles[j] };
                    (j, g.rem_euclid(TAU))
                })
                .min_by(|a, b| a.1.total_cmp(&b.1))
                .unwrap()
        };
        // Between two streets, 14 degrees of roundabout at least; the rest shared, the main
        // streets (which the bus and the plough take) getting the most of it, for a gentle
        // turn, up to 40 degrees.
        let main = |k: usize| arms[k].field || arms[k].car_park;
        let share = |k: usize, other: usize, g: f32| {
            let spare = g - 14f32.to_radians();
            let most = 40f32.to_radians();
            let least = 6f32.to_radians();
            match (main(k), main(other)) {
                (true, false) => (spare - least).min(most),
                (false, true) => (spare - (spare - least).min(most)).max(least).min(most),
                _ => (spare / 2.0).min(most),
            }
        };
        // (angle, arm, coming off it)
        let mut marks: Vec<(f32, usize, bool)> = vec![];
        for (k, &a) in angles.iter().enumerate() {
            let (up, gu) = neighbour(k, true);
            let (down, gd) = neighbour(k, false);
            marks.push(((a + share(k, up, gu)).rem_euclid(TAU), k, true));
            marks.push(((a - share(k, down, gd)).rem_euclid(TAU), k, false));
        }
        marks.sort_by(|a, b| b.0.total_cmp(&a.0));
        let first_ring = lanes.len();
        let m = marks.len();
        for i in 0..m {
            let a0 = marks[i].0;
            let mut a1 = marks[(i + 1) % m].0;
            if a1 >= a0 {
                a1 -= TAU;
            }
            let n = ((a0 - a1) * RING / STEP).ceil().max(2.0) as usize;
            let arc: Vec<Vec2> = (0..=n).map(|j| CENTRE + unit(a0 + (a1 - a0) * j as f32 / n as f32) * RING).collect();
            lanes.push(Lane::new(&arc, Role::Ring, |_| SQUARE));
        }
        let mut entries = vec![];
        for i in 0..m {
            // Stretch i runs from mark i to mark i + 1.
            let into = (i + 1) % m;
            let (a, k, off) = marks[into];
            let q = CENTRE + unit(a) * RING;
            let t = round_at(a);
            let arm = &arms[k];
            let ring_next = first_ring + into;
            if off {
                let p3 = lanes[arm.out].points[0];
                let d3 = lanes[arm.out].at(0.0).1;
                let reach = q.distance(p3);
                let exit = lanes.len();
                let line = bezier(q, q + t * reach * 0.4, p3 - d3 * reach * 0.3, p3);
                lanes.push(Lane::new(&line, Role::Exit(k), |_| SQUARE));
                lanes[exit].next = vec![arm.out];
                lanes[first_ring + i].next = vec![ring_next, exit];
            } else {
                let inn = &lanes[arm.inn];
                let (p0, d0) = inn.at(inn.length());
                let reach = q.distance(p0);
                let entry = lanes.len();
                let line = bezier(p0, p0 + d0 * reach * 0.3, q - t * reach * 0.4, q);
                lanes.push(Lane::new(&line, Role::Entry(k), |_| SQUARE));
                lanes[entry].next = vec![ring_next];
                lanes[arm.inn].next = vec![entry];
                lanes[first_ring + i].next = vec![ring_next];
                entries.push((entry, ring_next, first_ring + i));
            }
        }
        // Clear of the roundabout for a few metres either side of where one comes on.
        for (entry, ring_next, before) in entries {
            let mut clear = vec![];
            let (mut lane, mut need) = (ring_next, 8.0f32);
            while need > 0.0 {
                let len = lanes[lane].length();
                clear.push((lane, 0.0, need.min(len)));
                need -= len;
                lane = lanes[lane].next[0];
            }
            let (mut lane, mut need) = (before, 14.0f32);
            while need > 0.0 {
                let len = lanes[lane].length();
                clear.push((lane, (len - need).max(0.0), len));
                need -= len;
                lane = first_ring + (lane - first_ring + m - 1) % m;
            }
            lanes[entry].clear = clear;
        }
        let mut net = Network { lanes, arms, bays: vec![], bus_stop: None, field_end: field_gate };
        net.add_bays(v);
        // Lanes one waits for one another on: those that come within a vehicle's width or so.
        let gated: Vec<usize> = (0..net.lanes.len()).filter(|&l| net.lanes[l].gated).collect();
        let exits: Vec<usize> = (0..net.lanes.len()).filter(|&l| matches!(net.lanes[l].role, Role::Exit(_))).collect();
        for &a in &gated {
            let mut c = vec![];
            for &b in gated.iter().chain(exits.iter()) {
                // Two ways on whose stretches of roundabout to keep clear overlap: one at a time.
                let shared = net.lanes[a].clear.iter().any(|w| net.lanes[b].clear.iter().any(|x| x.0 == w.0));
                if a != b && (net.closest(a, b) < 3.0 || shared) {
                    c.push(b);
                }
            }
            // Off the roundabout across where one comes on: those leaving it wait (a car on its
            // way off it waits on the roundabout for one coming on to have passed).
            for &b in &c {
                if matches!(net.lanes[b].role, Role::Exit(_)) {
                    let len = net.lanes[b].length();
                    net.lanes[a].clear.push((b, 0.0, len));
                }
            }
            net.lanes[a].conflicts = c;
        }
        if let Some(sh) = shelter {
            net.bus_stop = (0..net.lanes.len())
                .filter(|&l| matches!(net.lanes[l].role, Role::Street { .. }))
                .map(|l| {
                    let (s, d) = net.lanes[l].nearest(sh);
                    (l, s, d)
                })
                .filter(|&(_, _, d)| d < 4.5)
                .min_by(|a, b| a.2.total_cmp(&b.2))
                .map(|(l, s, _)| (l, s));
        }
        net.find_level_crossings();
        net
    }

    /// Where each lane goes over the railway at a street's level crossing: the stretch of it
    /// between the barriers.
    fn find_level_crossings(&mut self) {
        for (ci, c) in line::crossings().iter().enumerate() {
            if c.carries != Carries::Road {
                continue;
            }
            for lane in &mut self.lanes {
                let (len, mut s) = (lane.length(), 0.0);
                let mut over: Option<(f32, f32)> = None;
                while s <= len {
                    // Its middle, or either side of the widest vehicle on it.
                    let (p, d) = lane.at(s);
                    let between =
                        |q: Vec2| line::across(q.x, q.y).is_some_and(|(v, _)| v.abs() < crate::railway::BARRIER_OUT);
                    if p.distance(c.at) < c.width + 10.0
                        && [-1.4f32, 0.0, 1.4].iter().any(|&o| between(p + d.perp() * o))
                    {
                        over = Some(over.map_or((s, s), |(a, _)| (a, s)));
                    }
                    s += 0.25;
                }
                if let Some((a, b)) = over {
                    lane.over_line.push((a, b, ci));
                }
            }
        }
    }

    fn closest(&self, a: usize, b: usize) -> f32 {
        let (pa, pb) = (&self.lanes[a].points, &self.lanes[b].points);
        pa.iter().flat_map(|p| pb.iter().map(move |q| p.distance(*q))).fold(f32::MAX, f32::min)
    }

    /// The car park's empty bays, a few of them, each a branch off the aisle's lane on its side
    /// (the lane split where the branch leaves it).
    fn add_bays(&mut self, v: &Village) {
        let Some(k) = self.arms.iter().position(|a| a.car_park) else { return };
        let cp = &v.car_park;
        let mut spots = vec![];
        for row in [-1.0f32, 1.0] {
            let y = row * (cp.half.y - 3.2);
            let mut x = -cp.half.x + 2.0;
            while x < cp.half.x - 1.5 {
                let p = cp.to_world(Vec2::new(x, y));
                let taken = v.cars.iter().any(|c| c.pos.xz().distance(p) < 1.0);
                if !taken && x > -cp.half.x + 12.0 && x < cp.half.x - 9.0 {
                    spots.push((p, cp.to_world(Vec2::new(x, 0.0))));
                }
                x += 2.8;
            }
        }
        // Not two side by side: one at most every three bays along a row.
        let mut picked: Vec<(Vec2, Vec2)> = vec![];
        for s in spots {
            if picked.iter().all(|p| p.0.distance(s.0) > 8.0) && picked.len() < 4 {
                picked.push(s);
            }
        }
        let mut joins: Vec<(usize, f32, usize)> = vec![];
        for (at, aisle) in picked {
            let facing = (at - aisle).normalize();
            let b = self.bays.len();
            self.bays.push(Bay { at, facing });
            // Off the lane that has the bay on its right.
            let out = self.arms[k].out;
            let lane = if self.lanes[out].at(self.lanes[out].nearest(aisle).0).1.perp().dot(facing) > 0.0 {
                out
            } else {
                self.arms[k].inn
            };
            let (s_bay, _) = self.lanes[lane].nearest(aisle);
            joins.push((lane, s_bay - 6.0, b));
        }
        // Split each lane where its branches leave it, the furthest along first.
        joins.sort_by(|a, b| b.1.total_cmp(&a.1));
        for (lane, s, b) in joins {
            let rest = self.split(lane, s);
            let (p, d) = self.lanes[rest].at(0.0);
            let bay = self.bays[b];
            let line = bezier(p, p + d * 4.0, bay.at - bay.facing * 3.0, bay.at);
            let into = self.lanes.len();
            self.lanes.push(Lane::new(&line, Role::BayIn(b), |_| BAY));
            let back: Vec<Vec2> = line.iter().rev().copied().collect();
            self.lanes.push(Lane::new(&back, Role::BayOut(b), |_| BAY));
            let out = into + 1;
            self.lanes[into].next = vec![out];
            self.lanes[out].next = vec![rest];
            self.lanes[lane].next = vec![rest, into];
        }
        // Backing out only when the aisle is clear a little way either side.
        for out in 0..self.lanes.len() {
            if !matches!(self.lanes[out].role, Role::BayOut(_)) {
                continue;
            }
            let rest = self.lanes[out].next[0];
            let mut clear = vec![(rest, 0.0, 8.0f32.min(self.lanes[rest].length()))];
            let (mut at, mut need) = (rest, 15.0f32);
            while need > 0.0 {
                let Some(before) = (0..self.lanes.len())
                    .find(|&l| self.lanes[l].next.contains(&at) && matches!(self.lanes[l].role, Role::Street { .. }))
                else {
                    break;
                };
                let len = self.lanes[before].length();
                clear.push((before, (len - need).max(0.0), len));
                need -= len;
                at = before;
            }
            self.lanes[out].clear = clear;
        }
    }

    /// Splits lane `l` at `s`: `l` keeps what comes before, a new lane (returned) what comes
    /// after, and where `l` led.
    fn split(&mut self, l: usize, s: f32) -> usize {
        let lane = &self.lanes[l];
        let (i, f) = lane.index(s);
        let mid = lane.points[i].lerp(lane.points[i + 1], f);
        let mut head: Vec<Vec2> = lane.points[..=i].to_vec();
        head.push(mid);
        let mut tail = vec![mid];
        tail.extend(&lane.points[i + 1..]);
        let limits = (lane.limit[..=i].to_vec(), lane.limit[i..].to_vec());
        let mk = |pts: Vec<Vec2>, lim: Vec<f32>, role: Role| {
            let mut along = vec![0.0];
            for w in pts.windows(2) {
                along.push(along.last().unwrap() + w[0].distance(w[1]));
            }
            let mut limit = lim;
            limit.resize(pts.len(), *limit.last().unwrap());
            let mut out = Lane::new(&pts[..2], role, |_| 0.0);
            out.points = pts;
            out.along = along;
            out.limit = limit;
            out
        };
        let role = lane.role;
        let next = lane.next.clone();
        let mut rest = mk(tail, limits.1, role);
        rest.next = next;
        let mut before = mk(head, limits.0, role);
        before.next = vec![];
        self.lanes[l] = before;
        self.lanes.push(rest);
        self.lanes.len() - 1
    }
}

/// What a vehicle is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Car,
    Bus,
    Plough,
}

impl Kind {
    /// How long and wide it is (m).
    pub fn size(self) -> Vec2 {
        match self {
            Kind::Car => Vec2::new(4.4, 1.8),
            Kind::Bus => Vec2::new(7.4, 2.4),
            Kind::Plough => Vec2::new(6.5, 2.6),
        }
    }
}

/// One vehicle and how it is driving.
#[derive(Clone, Debug)]
pub struct Vehicle {
    pub kind: Kind,
    pub paint: u8,
    /// It parks in the car park now and then.
    pub parker: bool,
    /// Its own pace: a share of the speed limit; how fast it speeds up (m/s²).
    pub pace: f32,
    pub accel: f32,
    pub lane: usize,
    pub s: f32,
    pub v: f32,
    /// The lanes it will take next, and those it has come along (the latest first).
    pub plan: Vec<usize>,
    pub trail: Vec<usize>,
    /// The gated lane ahead it may go onto.
    pub granted: Option<usize>,
    /// Standing (at the bus stop, in a bay) until then.
    pub wait_until: f32,
    pub served: bool,
    pub parked: bool,
    pub park_again: f32,
    /// The street it will leave the roundabout by.
    pub target: Option<usize>,
    pub draws: u32,
    pub id: u32,
}

impl Vehicle {
    pub fn length(&self) -> f32 {
        self.kind.size().x
    }
    pub fn width(&self) -> f32 {
        self.kind.size().y
    }
}

/// The traffic at time `t`.
#[derive(Clone, Debug)]
pub struct Traffic {
    pub net: Network,
    pub vehicles: Vec<Vehicle>,
    pub t: f32,
    holders: Vec<Vec<usize>>,
}

/// Where each vehicle's body is on the lanes: (lane, from, to).
type Spans = Vec<Vec<(usize, f32, f32)>>;

impl Traffic {
    /// The town's traffic at time 0: the cars spread along the streets, the bus, and in winter
    /// the plough.
    pub fn new(v: &Village, winter: bool, shelter: Option<Vec2>) -> Traffic {
        let net = Network::new(v, shelter);
        let main = |field: bool| net.arms.iter().position(|a| a.field == field && (field || a.car_park));
        let mut vehicles = vec![];
        let mut at = |kind: Kind, lane: usize, s: f32, id: u32| {
            let paint = (rnd(id, 1) * 8.0) as u8;
            let pace = match kind {
                Kind::Car => 0.78 + 0.22 * rnd(id, 2),
                Kind::Bus => 0.8,
                Kind::Plough => 0.62,
            };
            let accel = if kind == Kind::Car { 1.6 + 0.6 * rnd(id, 3) } else { 1.0 };
            vehicles.push(Vehicle {
                kind,
                paint,
                parker: kind == Kind::Car && id.is_multiple_of(2),
                pace,
                accel,
                lane,
                s,
                v: 0.0,
                plan: vec![],
                trail: vec![],
                granted: None,
                wait_until: 0.0,
                served: false,
                parked: false,
                park_again: 0.0,
                target: None,
                draws: 0,
                id,
            });
        };
        let mut taken: Vec<(usize, f32)> = vec![];
        if let Some(w) = main(true) {
            let l = net.arms[w].out;
            at(Kind::Bus, l, 60.0, 900);
            taken.push((l, 60.0));
        }
        if winter && let Some(e) = main(false) {
            let l = net.arms[e].inn;
            at(Kind::Plough, l, 30.0, 901);
            taken.push((l, 30.0));
        }
        // The cars: spots every 40 m along the streets' lanes, picked at random.
        let mut spots: Vec<(usize, f32, f32)> = vec![];
        for (l, lane) in net.lanes.iter().enumerate() {
            if !matches!(lane.role, Role::Street { .. }) || !lane.next.iter().all(|&n| n != l) {
                continue;
            }
            let mut s = 25.0;
            while s < lane.length() - 25.0 {
                if taken.iter().all(|&(tl, ts)| tl != l || (ts - s).abs() > 20.0) {
                    // Most of them in the town, fewer out on the road to the field.
                    let out_of_town = net.lanes[l].at(s).0.distance(CENTRE) > 250.0;
                    spots.push((l, s, rnd(spots.len() as u32, 4) * if out_of_town { 3.0 } else { 1.0 }));
                }
                s += 40.0;
            }
        }
        spots.sort_by(|a, b| a.2.total_cmp(&b.2));
        for (k, &(l, s, _)) in spots.iter().take(CARS).enumerate() {
            at(Kind::Car, l, s, k as u32);
        }
        let n = net.lanes.len();
        let mut t = Traffic { net, vehicles, t: 0.0, holders: vec![vec![]; n] };
        for k in 0..t.vehicles.len() {
            t.extend(k);
        }
        t
    }

    fn draw(&mut self, k: usize) -> f32 {
        let v = &mut self.vehicles[k];
        v.draws += 1;
        rnd(v.id * 31 + 5, v.draws + 100)
    }

    /// Which lane vehicle `k` takes after `lane`.
    fn choose(&mut self, k: usize, lane: usize) -> usize {
        let next = self.net.lanes[lane].next.clone();
        if next.len() == 1 {
            let n = next[0];
            if let Role::Entry(from) = self.net.lanes[n].role {
                let target = self.pick_street(k, from);
                self.vehicles[k].target = Some(target);
            }
            return n;
        }
        // Off the roundabout where it is going.
        if let Some(&exit) = next.iter().find(|&&n| matches!(self.net.lanes[n].role, Role::Exit(_))) {
            let Role::Exit(arm) = self.net.lanes[exit].role else { unreachable!() };
            return if self.vehicles[k].target == Some(arm) { exit } else { next[0] };
        }
        // Into a bay, now and then, if it is free.
        if let Some(&bay) = next.iter().find(|&&n| matches!(self.net.lanes[n].role, Role::BayIn(_))) {
            let veh = &self.vehicles[k];
            let free = self.holders[bay].is_empty() && self.holders[bay + 1].is_empty();
            let wants = veh.parker && !veh.parked && self.t >= veh.park_again;
            if wants && free && self.draw(k) < 0.5 {
                return bay;
            }
        }
        next[0]
    }

    /// Which street vehicle `k`, coming onto the roundabout from street `from`, leaves it by: the
    /// bus and the plough run between the field and the car park; a car goes to any other.
    fn pick_street(&mut self, k: usize, from: usize) -> usize {
        let arms = &self.net.arms;
        if self.vehicles[k].kind != Kind::Car {
            let field = arms.iter().position(|a| a.field);
            let park = arms.iter().position(|a| a.car_park);
            if let (Some(f), Some(p)) = (field, park) {
                return if from == f { p } else { f };
            }
        }
        let weights: Vec<f32> = arms.iter().enumerate().map(|(j, _)| if j == from { 0.0 } else { 1.0 }).collect();
        let total: f32 = weights.iter().sum();
        let mut pick = self.draw(k) * total;
        for (j, w) in weights.iter().enumerate() {
            pick -= w;
            if pick < 0.0 && *w > 0.0 {
                return j;
            }
        }
        weights.iter().rposition(|&w| w > 0.0).unwrap_or(0)
    }

    /// Plans vehicle `k`'s way at least 70 m ahead.
    fn extend(&mut self, k: usize) {
        loop {
            let v = &self.vehicles[k];
            let ahead: f32 =
                self.net.lanes[v.lane].length() - v.s + v.plan.iter().map(|&l| self.net.lanes[l].length()).sum::<f32>();
            if ahead > 70.0 || v.plan.len() >= 12 {
                break;
            }
            let last = *v.plan.last().unwrap_or(&v.lane);
            let n = self.choose(k, last);
            self.vehicles[k].plan.push(n);
        }
    }

    /// The stretches of lane each vehicle's body covers.
    fn spans(&self) -> Spans {
        self.vehicles
            .iter()
            .map(|v| {
                let half = v.length() / 2.0;
                let len = self.net.lanes[v.lane].length();
                let mut out = vec![(v.lane, (v.s - half).max(0.0), (v.s + half).min(len))];
                let mut back = half - v.s;
                for &l in &v.trail {
                    if back <= 0.0 {
                        break;
                    }
                    let ll = self.net.lanes[l].length();
                    out.push((l, (ll - back).max(0.0), ll));
                    back -= ll;
                }
                let mut fwd = v.s + half - len;
                for &l in &v.plan {
                    if fwd <= 0.0 {
                        break;
                    }
                    let ll = self.net.lanes[l].length();
                    out.push((l, 0.0, fwd.min(ll)));
                    fwd -= ll;
                }
                out
            })
            .collect()
    }

    /// Whether vehicle `k` may go onto gated lane `l` now.
    fn may_enter(&self, k: usize, l: usize, spans: &Spans) -> bool {
        let lane = &self.net.lanes[l];
        let others = |x: usize| self.holders[x].iter().any(|&h| h != k);
        if lane.conflicts.iter().any(|&c| others(c)) || (lane.exclusive && others(l)) {
            return false;
        }
        for &(w, a, b) in &lane.clear {
            for (j, sp) in spans.iter().enumerate() {
                if j != k && sp.iter().any(|&(x, lo, hi)| x == w && hi > a - 1.0 && lo < b + 1.0) {
                    return false;
                }
            }
        }
        // Room where it leads, for it and for those on it already.
        if !lane.exclusive && lane.next.len() == 1 {
            let mut need = self.vehicles[k].length() + GAP;
            for &h in &self.holders[l] {
                if h != k {
                    need += self.vehicles[h].length() + GAP;
                }
            }
            let (mut n, mut from) = (lane.next[0], 0.0);
            while from < need {
                for (j, sp) in spans.iter().enumerate() {
                    if j == k {
                        continue;
                    }
                    for &(x, lo, _) in sp {
                        if x == n && from + lo < need {
                            return false;
                        }
                    }
                }
                from += self.net.lanes[n].length();
                n = self.net.lanes[n].next[0];
            }
        }
        true
    }

    /// Moves everyone on by `DT`.
    pub fn step(&mut self) {
        let spans = self.spans();
        // Who is on (or may go onto) each gated lane.
        for h in &mut self.holders {
            h.clear();
        }
        for (k, sp) in spans.iter().enumerate() {
            // A car standing in a bay holds only the bay, not the way out of it its nose reaches
            // into, until it is ready to leave.
            let veh = &self.vehicles[k];
            let parked = veh.parked && self.t < veh.wait_until;
            for &(l, _, _) in sp {
                if parked && l != veh.lane {
                    continue;
                }
                if self.net.lanes[l].gated && !self.holders[l].contains(&k) {
                    self.holders[l].push(k);
                }
            }
            if let Some(g) = self.vehicles[k].granted {
                self.holders[g].push(k);
            }
        }
        let poses: Vec<(Vec2, Vec2)> = (0..self.vehicles.len()).map(|k| self.pose(k)).collect();
        let shut = shut_crossings(self.t);
        let speeds: Vec<f32> = (0..self.vehicles.len()).map(|k| self.speed(k, &spans, &poses, &shut)).collect();
        for (k, &v) in speeds.iter().enumerate() {
            self.vehicles[k].v = v;
            self.advance(k);
        }
        self.t += DT;
    }

    /// How fast vehicle `k` goes over the next step.
    fn speed(&mut self, k: usize, spans: &Spans, poses: &[(Vec2, Vec2)], shut: &[bool]) -> f32 {
        let t = self.t;
        let veh = self.vehicles[k].clone();
        if t < veh.wait_until {
            return 0.0;
        }
        let to_end = self.net.lanes[veh.lane].length() - veh.s;
        // Onto a gated lane only when its way is clear.
        if let Some(&next) = veh.plan.first()
            && self.net.lanes[next].gated
            && veh.granted != Some(next)
            && to_end < veh.v * veh.v / (2.0 * BRAKE) + 6.0
        {
            if self.may_enter(k, next, spans) {
                self.vehicles[k].granted = Some(next);
                self.holders[next].push(k);
            } else if matches!(self.net.lanes[next].role, Role::BayIn(_)) {
                // The bay is taken: drive on by.
                let on = self.net.lanes[veh.lane].next[0];
                self.vehicles[k].plan = vec![on];
                self.extend(k);
            }
        }
        let veh = &self.vehicles[k];
        let lanes = &self.net.lanes;
        let here = &lanes[veh.lane];
        let (len, width) = (veh.length(), veh.width());
        // The speed limit ahead, and the room to slow for it.
        let mut cap = veh.pace * here.limit_at(veh.s);
        let path: Vec<(usize, f32)> = {
            let mut p = vec![(veh.lane, -veh.s)];
            let mut off = to_end;
            for &l in &veh.plan {
                p.push((l, off));
                off += lanes[l].length();
            }
            p
        };
        // At the limit by the time its nose gets there.
        let mut d = 0.0;
        while d < 45.0 {
            if let Some(lim) = point_limit(lanes, &path, d) {
                let room = (d - len / 2.0).max(0.0);
                cap = cap.min(((veh.pace * lim).powi(2) + 2.0 * BRAKE * room).sqrt());
            }
            d += 1.0;
        }
        // How far it has to stop in: behind whoever is ahead on its way, at the line of a gated
        // lane it may not go onto yet, at the bus stop.
        let mut room = f32::MAX;
        for (j, sp) in spans.iter().enumerate() {
            if j == k {
                continue;
            }
            for &(l, lo, hi) in sp {
                for &(pl, off) in &path {
                    if pl == l && hi + off > 0.0 && (pl != veh.lane || hi > veh.s) {
                        let gap = (lo + off).max(0.0) - len / 2.0 - GAP;
                        room = room.min(gap);
                    }
                }
            }
        }
        if let Some(&next) = veh.plan.first()
            && lanes[next].gated
            && veh.granted != Some(next)
        {
            let back = if matches!(here.role, Role::BayIn(_)) { 0.0 } else { len / 2.0 + 0.3 };
            room = room.min(to_end - back);
        }
        // At a level crossing: stopped short of the barriers while the road over the line is shut,
        // or while there is no room for it on the far side (never stopping on the rails); once
        // past the line where it could still stop, on over it.
        for &(pl, off) in &path {
            for &(a, b, ci) in &lanes[pl].over_line {
                // How far its nose is from the stop line, a metre short of the barriers' line (a
                // little past it if it slid over braking: it stops there all the same).
                let to_line = off + a - len / 2.0 - 1.0;
                if !(-0.8..=60.0).contains(&to_line) {
                    continue;
                }
                let can_stop = to_line + 0.8 >= veh.v * veh.v / (2.0 * HARD);
                let beyond = off + b + len + GAP + 1.0;
                let blocked = spans.iter().enumerate().any(|(j, sp)| {
                    j != k
                        && self.vehicles[j].v < 3.0
                        && sp.iter().any(|&(l, lo, hi)| {
                            path.iter().any(|&(ql, qoff)| ql == l && qoff + hi > off + a && qoff + lo < beyond)
                        })
                });
                if can_stop && (shut.get(ci).copied().unwrap_or(false) || blocked) {
                    room = room.min(to_line);
                }
            }
        }
        // Giving way to whoever is coming on (onto the roundabout, out of a bay) in front of it,
        // unless it is coming on itself.
        let coming_on = self.holders.iter().any(|h| h.contains(&k));
        for (g, holders) in self.holders.iter().enumerate() {
            if coming_on || !holders.iter().any(|&h| h != k) {
                continue;
            }
            // Already in its way: on out of it.
            let inside = spans[k]
                .iter()
                .any(|&(l, lo, hi)| lanes[g].clear.iter().any(|&(w, a, b)| w == l && hi > a - 0.5 && lo < b + 0.5));
            if inside {
                continue;
            }
            for &(w, a, _) in &lanes[g].clear {
                for &(pl, off) in &path {
                    if pl == w && off + a >= len / 2.0 {
                        room = room.min(off + a - len / 2.0 - 1.0);
                    }
                }
            }
        }
        if veh.kind == Kind::Bus
            && !veh.served
            && let Some((l, s)) = self.net.bus_stop
            && l == veh.lane
            && veh.s <= s
        {
            room = room.min(s - veh.s);
        }
        // Whatever stands in its way, whichever lane it is on.
        let c = poses[k].0;
        let reach = veh.v * veh.v / (2.0 * BRAKE) + 4.0;
        let mut ahead = len / 2.0 + 0.5;
        'look: while ahead < len / 2.0 + reach {
            let Some(q) = point_on(lanes, &path, ahead) else { break };
            for (j, &(cj, fj)) in poses.iter().enumerate() {
                if j == k || cj.distance(c) > 45.0 {
                    continue;
                }
                let o = &self.vehicles[j];
                let r = q - cj;
                let along = r.dot(fj).abs();
                let across = r.dot(fj.perp()).abs();
                if along < o.length() / 2.0 + 0.3 && across < o.width() / 2.0 + width / 2.0 + 0.2 {
                    room = room.min(ahead - len / 2.0 - 1.0);
                    break 'look;
                }
            }
            ahead += 0.5;
        }
        let stop = (2.0 * BRAKE * room.max(0.0)).sqrt();
        let want = cap.min(stop);
        if room <= 0.02 {
            return 0.0;
        }
        let v = veh.v;
        if want < v - HARD * DT {
            // Brakes harder than it likes only when it must.
            if room < GAP { want } else { v - HARD * DT }
        } else {
            want.min(v + veh.accel * DT).max(0.0)
        }
    }

    /// Moves vehicle `k` along its way at its speed.
    fn advance(&mut self, k: usize) {
        let t = self.t;
        {
            let veh = &mut self.vehicles[k];
            let was = veh.s;
            veh.s += veh.v * DT;
            // Stopping at the bus stop.
            if veh.kind == Kind::Bus
                && !veh.served
                && let Some((l, s)) = self.net.bus_stop
                && l == veh.lane
                && veh.s >= s - 0.3
                && was < s
            {
                veh.served = true;
                veh.v = 0.0;
                veh.wait_until = t + BUS_STOP;
            }
        }
        loop {
            let veh = &self.vehicles[k];
            let len = self.net.lanes[veh.lane].length();
            if veh.s <= len {
                break;
            }
            let Some(&next) = veh.plan.first() else {
                self.vehicles[k].s = len;
                break;
            };
            if self.net.lanes[next].gated && veh.granted != Some(next) {
                self.vehicles[k].s = len;
                break;
            }
            let was_reverse = self.net.lanes[veh.lane].reverse;
            let leaving = veh.lane;
            let veh = &mut self.vehicles[k];
            veh.s -= len;
            veh.trail.insert(0, leaving);
            veh.trail.truncate(6);
            veh.lane = next;
            veh.plan.remove(0);
            if veh.granted == Some(next) {
                veh.granted = None;
            }
            veh.served = false;
            if was_reverse {
                veh.s = 0.0;
                veh.v = 0.0;
            }
            if veh.parked && !matches!(self.net.lanes[next].role, Role::BayIn(_) | Role::BayOut(_)) {
                veh.parked = false;
                veh.park_again = t + 240.0;
            }
        }
        // Parked: at the end of a bay, for a while.
        let veh = &self.vehicles[k];
        if matches!(self.net.lanes[veh.lane].role, Role::BayIn(_))
            && !veh.parked
            && veh.s >= self.net.lanes[veh.lane].length() - 0.05
        {
            let stay = 40.0 + 80.0 * self.draw(k);
            let veh = &mut self.vehicles[k];
            veh.parked = true;
            veh.v = 0.0;
            veh.wait_until = t + stay;
            // It asks to back out when it is ready to, not while it stands in the bay: the aisle
            // stays open to the others meanwhile.
            veh.granted = None;
        }
        self.extend(k);
    }

    /// Steps on to time `t`.
    pub fn run_to(&mut self, t: f32) {
        while self.t + DT <= t + 1e-4 {
            self.step();
        }
    }

    /// Where vehicle `k` is (the middle of its body, x and z) and which way its nose points.
    pub fn pose(&self, k: usize) -> (Vec2, Vec2) {
        let veh = &self.vehicles[k];
        let lanes = &self.net.lanes;
        let lane = &lanes[veh.lane];
        let (c, d) = lane.at(veh.s);
        if lane.reverse {
            return (c, -d);
        }
        if veh.trail.first().is_some_and(|&l| lanes[l].reverse) && veh.s < veh.length() {
            return (c, d);
        }
        let reach = 0.35 * veh.length();
        let front = self.along_path(k, reach);
        let rear = self.along_path(k, -reach);
        // Its axles on the way: the body between them.
        ((front + rear) / 2.0, (front - rear).normalize_or(d))
    }

    /// The point `ds` metres along vehicle `k`'s way from it (behind it if negative), not
    /// through a lane driven the other way.
    fn along_path(&self, k: usize, ds: f32) -> Vec2 {
        let veh = &self.vehicles[k];
        let lanes = &self.net.lanes;
        let mut s = veh.s + ds;
        let mut lane = veh.lane;
        if s >= 0.0 {
            let mut plan = veh.plan.iter();
            loop {
                let len = lanes[lane].length();
                if s <= len {
                    return lanes[lane].at(s).0;
                }
                match plan.next() {
                    Some(&n) if !lanes[n].reverse => {
                        s -= len;
                        lane = n;
                    }
                    _ => {
                        let (p, d) = lanes[lane].at(len);
                        return p + d * (s - len);
                    }
                }
            }
        }
        let mut trail = veh.trail.iter();
        loop {
            match trail.next() {
                Some(&n) if !lanes[n].reverse => {
                    lane = n;
                    s += lanes[n].length();
                    if s >= 0.0 {
                        return lanes[lane].at(s).0;
                    }
                }
                _ => {
                    let (p, d) = lanes[lane].at(0.0);
                    return p + d * s;
                }
            }
        }
    }

    /// The corners of vehicle `k`'s body (x, z).
    pub fn body(&self, k: usize) -> [Vec2; 4] {
        let (c, f) = self.pose(k);
        let size = self.vehicles[k].kind.size() / 2.0;
        let (a, b) = (f * size.x, f.perp() * size.y);
        [c + a + b, c + a - b, c - a - b, c - a + b]
    }
}

/// Which level crossings' roads are shut at time `t` (by index of `railway::crossings`) to a
/// vehicle coming to them, by the barriers' own timing.
fn shut_crossings(t: f32) -> Vec<bool> {
    let Some(r) = line::railway() else { return vec![] };
    line::crossings()
        .iter()
        .map(|c| c.carries == Carries::Road && crate::railway::road_shut(r, c.along, t, crate::railway::CLEAR_CROSSING))
        .collect()
}

/// The point `d` metres along a way (lanes with how far along the way each starts).
fn point_on(lanes: &[Lane], path: &[(usize, f32)], d: f32) -> Option<Vec2> {
    let at = d;
    for (i, &(l, off)) in path.iter().enumerate() {
        let s = at - off;
        let end = path.get(i + 1).map_or(f32::MAX, |p| p.1);
        if at < end || i + 1 == path.len() {
            return (s <= lanes[l].length()).then(|| lanes[l].at(s).0);
        }
    }
    None
}

/// The speed limit `d` metres along a way.
fn point_limit(lanes: &[Lane], path: &[(usize, f32)], d: f32) -> Option<f32> {
    let at = d;
    for (i, &(l, off)) in path.iter().enumerate() {
        let end = path.get(i + 1).map_or(f32::MAX, |p| p.1);
        if at < end || i + 1 == path.len() {
            let s = at - off;
            return (s <= lanes[l].length()).then(|| lanes[l].limit_at(s));
        }
    }
    None
}

// ---- the meshes ----

/// A box from `lo` to `hi`.
fn block(g: &mut GeoBuilder, lo: Vec3, hi: Vec3) {
    turned_block(g, (lo + hi) / 2.0, (hi - lo) / 2.0, 0.0);
}

/// A box about `c`, `half` either way along its own axes, turned by `yaw` about +Y.
fn turned_block(g: &mut GeoBuilder, c: Vec3, half: Vec3, yaw: f32) {
    let rot = Quat::from_rotation_y(yaw);
    let corner = |m: u32| {
        c + rot
            * Vec3::new(
                if m & 1 != 0 { half.x } else { -half.x },
                if m & 2 != 0 { half.y } else { -half.y },
                if m & 4 != 0 { half.z } else { -half.z },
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
        g.quad(ids[0], ids[1], ids[2], ids[3], rot * n);
    }
}

/// A wheel: an eight-sided disc of radius `r`, `w` wide, its axle across at (x, z), standing on
/// y = 0.
fn wheel(g: &mut GeoBuilder, x: f32, z: f32, r: f32, w: f32) {
    let c = Vec3::new(x, r, z);
    let ring = |side: f32| -> Vec<Vec3> {
        (0..8)
            .map(|k| {
                let a = k as f32 * TAU / 8.0;
                c + Vec3::new(a.cos() * r, a.sin() * r, side * w / 2.0)
            })
            .collect()
    };
    let (a, b) = (ring(-1.0), ring(1.0));
    for k in 0..8 {
        let j = (k + 1) % 8;
        let ids = [a[k], a[j], b[j], b[k]].map(|p| g.vert(p, Vec2::ZERO));
        let mid = (a[k] + a[j]) / 2.0;
        g.quad(ids[0], ids[1], ids[2], ids[3], Vec3::new(mid.x - c.x, mid.y - c.y, 0.0));
    }
    for (rim, n) in [(&a, -Vec3::Z), (&b, Vec3::Z)] {
        let hub = g.vert(c + n * w / 2.0, Vec2::ZERO);
        for k in 0..8 {
            let (p, q) = (g.vert(rim[k], Vec2::ZERO), g.vert(rim[(k + 1) % 8], Vec2::ZERO));
            g.tri(hub, p, q, n);
        }
    }
}

/// A vehicle's meshes in its own frame (nose to +x, wheels on y = 0): its paint, glass, the dark
/// parts (wheels, bumpers, the plough's chassis), the snow on its roof, the headlights, the tail
/// lights, the beacon.
pub struct Parts {
    pub paint: Mesh,
    pub glass: Mesh,
    pub dark: Mesh,
    pub snow: Option<Mesh>,
    pub head: Mesh,
    pub tail: Mesh,
    pub beacon: Option<Mesh>,
    /// The bus's red stripe and the plough's blade, in their own colour.
    pub trim: Option<Mesh>,
}

/// The lamps at a vehicle's nose (at `front`) and tail (at `back`), `apart` across, at `y`.
fn lamps(front: f32, back: f32, apart: f32, y: f32) -> (Mesh, Mesh) {
    let mut head = GeoBuilder::default();
    let mut tail = GeoBuilder::default();
    for side in [-1.0f32, 1.0] {
        let z = side * apart / 2.0;
        block(&mut head, Vec3::new(front - 0.02, y - 0.07, z - 0.14), Vec3::new(front + 0.03, y + 0.07, z + 0.14));
        block(&mut tail, Vec3::new(back - 0.03, y - 0.06, z - 0.1), Vec3::new(back + 0.02, y + 0.06, z + 0.1));
    }
    (head.build(), tail.build())
}

/// A car: the car park's car (`streetscape::car_parts`) on wheels.
pub fn car(snow: bool) -> Parts {
    let c = crate::streetscape::car_parts(snow);
    let mut dark = GeoBuilder::default();
    for x in [-1.4f32, 1.4] {
        for z in [-0.78f32, 0.78] {
            wheel(&mut dark, x, z, 0.32, 0.22);
        }
    }
    let (head, tail) = lamps(2.2, -2.2, 1.3, 0.7);
    Parts { paint: c.body, glass: c.cabin, dark: dark.build(), snow: c.snow, head, tail, beacon: None, trim: None }
}

/// The post bus: a long yellow box with a band of windows, a red stripe, six wheels.
pub fn bus(snow: bool) -> Parts {
    let (hl, hw) = (3.7, 1.2);
    let mut paint = GeoBuilder::default();
    block(&mut paint, Vec3::new(-hl, 0.35, -hw), Vec3::new(hl, 3.0, hw));
    let mut glass = GeoBuilder::default();
    block(&mut glass, Vec3::new(-hl + 0.4, 1.65, -hw - 0.02), Vec3::new(hl - 0.9, 2.6, hw + 0.02));
    // The windscreen, deep, and the door's glass.
    block(&mut glass, Vec3::new(hl - 0.02, 1.05, -hw + 0.12), Vec3::new(hl + 0.02, 2.75, hw - 0.12));
    block(&mut glass, Vec3::new(hl - 2.2, 0.5, hw - 0.02), Vec3::new(hl - 1.2, 2.6, hw + 0.02));
    let mut trim = GeoBuilder::default();
    block(&mut trim, Vec3::new(-hl - 0.01, 1.2, -hw - 0.01), Vec3::new(hl + 0.01, 1.35, hw + 0.01));
    let mut dark = GeoBuilder::default();
    for x in [-2.2f32, 2.5] {
        for z in [-1.0f32, 1.0] {
            wheel(&mut dark, x, z, 0.48, 0.3);
        }
    }
    block(&mut dark, Vec3::new(-hl - 0.05, 0.35, -hw), Vec3::new(-hl + 0.05, 0.7, hw));
    block(&mut dark, Vec3::new(hl - 0.05, 0.35, -hw), Vec3::new(hl + 0.05, 0.7, hw));
    let snow = snow.then(|| {
        let mut g = GeoBuilder::default();
        block(&mut g, Vec3::new(-hl + 0.3, 3.0, -hw + 0.1), Vec3::new(hl - 0.6, 3.1, hw - 0.1));
        g.build()
    });
    let (head, tail) = lamps(hl, -hl, 1.9, 0.75);
    Parts {
        paint: paint.build(),
        glass: glass.build(),
        dark: dark.build(),
        snow,
        head,
        tail,
        beacon: None,
        trim: Some(trim.build()),
    }
}

/// The snowplough: an orange lorry (cab, and the grit spreader behind) on a dark chassis, its
/// blade angled across its nose, an amber beacon on the cab's roof.
pub fn plough() -> Parts {
    let mut paint = GeoBuilder::default();
    block(&mut paint, Vec3::new(0.0, 1.0, -1.15), Vec3::new(1.75, 2.9, 1.15));
    block(&mut paint, Vec3::new(-3.2, 1.1, -1.15), Vec3::new(-0.2, 2.5, 1.15));
    let mut glass = GeoBuilder::default();
    block(&mut glass, Vec3::new(0.9, 2.0, -1.17), Vec3::new(1.65, 2.7, 1.17));
    block(&mut glass, Vec3::new(1.73, 1.9, -1.0), Vec3::new(1.77, 2.75, 1.0));
    let mut dark = GeoBuilder::default();
    block(&mut dark, Vec3::new(-3.25, 0.55, -1.0), Vec3::new(1.9, 1.05, 1.0));
    for x in [-2.4f32, -1.4, 1.0] {
        for z in [-1.0f32, 1.0] {
            wheel(&mut dark, x, z, 0.55, 0.36);
        }
    }
    // The blade's arms.
    block(&mut dark, Vec3::new(1.75, 0.5, -0.5), Vec3::new(2.45, 0.75, 0.5));
    let mut trim = GeoBuilder::default();
    turned_block(&mut trim, Vec3::new(2.55, 0.55, 0.0), Vec3::new(0.08, 0.5, 1.45), 0.45);
    let mut beacon = GeoBuilder::default();
    block(&mut beacon, Vec3::new(0.75, 2.9, -0.15), Vec3::new(1.05, 3.15, 0.15));
    let (head, tail) = lamps(1.77, -3.2, 1.7, 1.3);
    Parts {
        paint: paint.build(),
        glass: glass.build(),
        dark: dark.build(),
        snow: None,
        head,
        tail,
        beacon: Some(beacon.build()),
        trim: Some(trim.build()),
    }
}

// ---- in the world ----

/// The traffic, stepped on with the time: where everyone was a step ago and is now.
#[derive(Resource)]
pub struct Town {
    pub traffic: Traffic,
    before: Vec<Transform>,
    now: Vec<Transform>,
}

/// A vehicle in the world, by its index in the traffic.
#[derive(Component)]
pub struct Driven(pub usize);

/// The plough's flashing beacon.
#[derive(Component)]
pub struct Beacon;

/// The paints of the car park's cars (`streetscape`).
const PAINT: [[f32; 3]; 8] = [
    [0.03, 0.03, 0.035],
    [0.6, 0.6, 0.62],
    [0.8, 0.8, 0.8],
    [0.12, 0.12, 0.13],
    [0.04, 0.07, 0.16],
    [0.25, 0.03, 0.03],
    [0.05, 0.1, 0.07],
    [0.45, 0.4, 0.33],
];

/// Vehicle `k` on the ground: its wheels on it, pitched and rolled to the slope.
fn placed(traffic: &Traffic, k: usize, ground: impl Fn(f32, f32) -> f32) -> Transform {
    let (c, f) = traffic.pose(k);
    let size = traffic.vehicles[k].kind.size();
    let (front, rear) = (c + f * 0.3 * size.x, c - f * 0.3 * size.x);
    let (left, right) = (c - f.perp() * 0.4 * size.y, c + f.perp() * 0.4 * size.y);
    let (hf, hr) = (ground(front.x, front.y), ground(rear.x, rear.y));
    let (hl, hrt) = (ground(left.x, left.y), ground(right.x, right.y));
    let y = ((hf + hr) / 2.0).max(ground(c.x, c.y)) - 0.02;
    let pitch = ((hf - hr) / (0.6 * size.x)).atan();
    let roll = ((hrt - hl) / (0.8 * size.y)).atan();
    let yaw = Quat::from_rotation_y((-f.y).atan2(f.x));
    Transform::from_xyz(c.x, y, c.y).with_rotation(yaw * Quat::from_rotation_z(pitch) * Quat::from_rotation_x(-roll))
}

fn all_placed(traffic: &Traffic) -> Vec<Transform> {
    (0..traffic.vehicles.len()).map(|k| placed(traffic, k, crate::terrain::ground_height)).collect()
}

/// The town's traffic (none if the place has no town).
pub fn spawn_traffic(commands: &mut Commands, meshes: &mut Assets<Mesh>, materials: &mut Assets<StandardMaterial>) {
    let Some(v) = village::village() else { return };
    let winter = crate::environment::winter();
    let dusk = crate::festive::festive();
    let shelter =
        crate::furniture::layout(v).iter().find(|i| i.what == crate::furniture::What::BusShelter).map(|i| i.at.xz());
    let traffic = Traffic::new(v, winter, shelter);
    let solid = |materials: &mut Assets<StandardMaterial>, c: [f32; 3], rough: f32, metal: f32| {
        materials.add(StandardMaterial {
            base_color: Color::srgb(c[0], c[1], c[2]),
            perceptual_roughness: rough,
            metallic: metal,
            ..default()
        })
    };
    let glow = |materials: &mut Assets<StandardMaterial>, c: [f32; 3], g: f32| {
        materials.add(StandardMaterial {
            base_color: Color::srgb(0.05, 0.05, 0.05),
            emissive: LinearRgba::rgb(c[0] * g, c[1] * g, c[2] * g),
            perceptual_roughness: 0.4,
            ..default()
        })
    };
    let paints: Vec<_> = PAINT.iter().map(|&c| solid(materials, c, 0.3, 0.15)).collect();
    let yellow = solid(materials, [0.95, 0.72, 0.02], 0.35, 0.1);
    let orange = solid(materials, [1.0, 0.33, 0.02], 0.45, 0.1);
    let red = solid(materials, [0.7, 0.03, 0.03], 0.4, 0.1);
    let glass = materials.add(StandardMaterial {
        base_color: Color::srgb(0.03, 0.035, 0.04),
        perceptual_roughness: 0.1,
        reflectance: 0.6,
        ..default()
    });
    let dark = solid(materials, [0.03, 0.03, 0.03], 0.8, 0.0);
    let snow = solid(materials, [0.90, 0.92, 0.95], 0.8, 0.0);
    // At dusk the lamps glow; by day they are just glass and red plastic.
    let (head, tail) = if dusk {
        (glow(materials, [1.0, 0.86, 0.68], 800.0), glow(materials, [1.0, 0.03, 0.02], 300.0))
    } else {
        (solid(materials, [0.8, 0.8, 0.78], 0.1, 0.0), solid(materials, [0.45, 0.02, 0.02], 0.3, 0.0))
    };
    let amber = glow(materials, [1.0, 0.45, 0.04], 1500.0);
    let mut add = |p: Parts| {
        (
            meshes.add(p.paint),
            meshes.add(p.glass),
            meshes.add(p.dark),
            p.snow.map(|m| meshes.add(m)),
            meshes.add(p.head),
            meshes.add(p.tail),
            p.beacon.map(|m| meshes.add(m)),
            p.trim.map(|m| meshes.add(m)),
        )
    };
    let kinds = [add(car(winter)), add(bus(winter)), add(plough())];
    let seen = || VisibilityRange::abrupt(0.0, SEEN_TO);
    let now = all_placed(&traffic);
    for (k, veh) in traffic.vehicles.iter().enumerate() {
        let (body, cabin, under, roof, lamps_f, lamps_r, beacon, trim) = match veh.kind {
            Kind::Car => &kinds[0],
            Kind::Bus => &kinds[1],
            Kind::Plough => &kinds[2],
        };
        let coat = match veh.kind {
            Kind::Car => paints[veh.paint as usize % paints.len()].clone(),
            Kind::Bus => yellow.clone(),
            Kind::Plough => orange.clone(),
        };
        let trim_mat = if veh.kind == Kind::Bus { red.clone() } else { orange.clone() };
        let id = Transform::IDENTITY;
        commands.spawn((Driven(k), now[k], Visibility::default())).with_children(|c| {
            c.spawn((rt(body.clone(), coat, id), seen()));
            c.spawn((rt(cabin.clone(), glass.clone(), id), seen(), NotShadowCaster));
            c.spawn((rt(under.clone(), dark.clone(), id), seen(), NotShadowCaster));
            if let Some(m) = roof {
                c.spawn((rt(m.clone(), snow.clone(), id), seen(), NotShadowCaster));
            }
            c.spawn((rt(lamps_f.clone(), head.clone(), id), seen(), NotShadowCaster));
            c.spawn((rt(lamps_r.clone(), tail.clone(), id), seen(), NotShadowCaster));
            if let Some(m) = trim {
                c.spawn((rt(m.clone(), trim_mat, id), seen()));
            }
            if let Some(m) = beacon {
                c.spawn((rt(m.clone(), amber.clone(), id), seen(), NotShadowCaster, Beacon));
            }
        });
    }
    commands.insert_resource(Town { traffic, before: now.clone(), now });
}

/// Steps the traffic on to the time, puts everyone where they are, flashes the beacon.
pub fn move_traffic(
    time: Res<Time>,
    town: Option<ResMut<Town>>,
    mut driven: Query<(&Driven, &mut Transform)>,
    mut beacons: Query<&mut Visibility, With<Beacon>>,
) {
    let Some(mut town) = town else { return };
    let t = time.elapsed_secs();
    let mut steps = 0;
    while town.traffic.t + DT <= t && steps < 4000 {
        town.traffic.step();
        steps += 1;
        if town.traffic.t + DT > t {
            let next = all_placed(&town.traffic);
            town.before = std::mem::replace(&mut town.now, next);
        }
    }
    let f = ((t - town.traffic.t) / DT).clamp(0.0, 1.0);
    for (d, mut at) in &mut driven {
        let (a, b) = (town.before[d.0], town.now[d.0]);
        at.translation = a.translation.lerp(b.translation, f);
        at.rotation = a.rotation.slerp(b.rotation, f);
    }
    let on = (t * 2.4).fract() < 0.45;
    for mut vis in &mut beacons {
        *vis = if on { Visibility::Inherited } else { Visibility::Hidden };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::furniture::{self, What};
    use bevy::mesh::VertexAttributeValues;

    fn town() -> &'static Village {
        village::village().expect("the town")
    }

    fn shelter() -> Option<Vec2> {
        furniture::layout(town()).iter().find(|i| i.what == What::BusShelter).map(|i| i.at.xz())
    }

    fn points(m: &Mesh) -> Vec<Vec3> {
        match m.attribute(Mesh::ATTRIBUTE_POSITION) {
            Some(VertexAttributeValues::Float32x3(p)) => p.iter().map(|v| Vec3::from_array(*v)).collect(),
            _ => vec![],
        }
    }

    fn span(parts: &[&Mesh]) -> (Vec3, Vec3) {
        let all: Vec<Vec3> = parts.iter().flat_map(|m| points(m)).collect();
        (all.iter().fold(Vec3::MAX, |a, &b| a.min(b)), all.iter().fold(Vec3::MIN, |a, &b| a.max(b)))
    }

    /// A street's lanes run on the right of its middle, a lane's width out, all along it; every
    /// lane leads somewhere, and every street meets the roundabout both ways.
    #[test]
    fn the_lanes_keep_to_the_right_and_lead_somewhere() {
        let net = Network::new(town(), shelter());
        assert!(net.arms.len() >= 4, "{} streets out of the square", net.arms.len());
        for lane in &net.lanes {
            assert!(!lane.next.is_empty(), "a lane {:?} that leads nowhere", lane.role);
            if let Role::Street { .. } = lane.role {
                for &p in lane.points.iter().step_by(5) {
                    let mid = village::street(p.x, p.y);
                    if p.distance(CENTRE) > SQUARE_RADIUS && !town().car_park.contains(p, 0.0) {
                        assert!((mid - LANE).abs() < 0.35, "{:?} {mid:.2} m from the middle at {p}", lane.role);
                    }
                }
            }
        }
        for k in 0..net.arms.len() {
            assert!(
                net.lanes.iter().any(|l| l.role == Role::Entry(k)) && net.lanes.iter().any(|l| l.role == Role::Exit(k))
            );
        }
        // On the right: the lane out is on the right of the way out.
        let arm = &net.arms[0];
        let (p, d) = net.lanes[arm.out].at(20.0);
        let (q, _) = net.lanes[arm.inn].at(net.lanes[arm.inn].nearest(p).0);
        assert!((p - q).dot(d.perp()) > 3.0, "the lane out is on the right");
        assert!(net.bus_stop.is_some(), "the bus stops by the shelter");
        assert!(!net.bays.is_empty(), "some empty bays to park in");
    }

    /// The bus stops at the shelter.
    fn run(t_end: f32, winter: bool, mut each: impl FnMut(&Traffic)) -> Traffic {
        let mut tr = Traffic::new(town(), winter, shelter());
        while tr.t < t_end {
            tr.step();
            each(&tr);
        }
        tr
    }

    fn overlap(a: &[Vec2; 4], b: &[Vec2; 4]) -> bool {
        // Separating axes of two rectangles.
        for poly in [a, b] {
            for i in 0..4 {
                let e = poly[(i + 1) % 4] - poly[i];
                let n = e.perp().normalize();
                let pa = a.iter().map(|p| p.dot(n));
                let pb = b.iter().map(|p| p.dot(n));
                let (a0, a1) = pa.fold((f32::MAX, f32::MIN), |(lo, hi), x| (lo.min(x), hi.max(x)));
                let (b0, b1) = pb.fold((f32::MAX, f32::MIN), |(lo, hi), x| (lo.min(x), hi.max(x)));
                if a1 < b0 || b1 < a0 {
                    return false;
                }
            }
        }
        true
    }

    /// Over a quarter of an hour, in summer and in winter: no two vehicles ever touch, none comes
    /// within 6 m of the one ahead on its lane, none drives faster than the limit, and every one
    /// keeps going (no jam that never clears).
    #[test]
    fn the_traffic_never_collides_and_keeps_moving() {
        for winter in [false, true] {
            let mut travelled: Vec<f32> = vec![];
            let mut fastest = 0.0f32;
            let mut on_ring = 0.0f32;
            let tr = run(900.0, winter, |tr| {
                if travelled.is_empty() {
                    travelled = vec![0.0; tr.vehicles.len()];
                }
                let n = tr.vehicles.len();
                let bodies: Vec<[Vec2; 4]> = (0..n).map(|k| tr.body(k)).collect();
                for i in 0..n {
                    let a = &tr.vehicles[i];
                    travelled[i] += a.v * DT;
                    fastest = fastest.max(a.v);
                    assert!(a.v <= OPEN + 0.01, "{:?} at {:.1} m/s", a.kind, a.v);
                    let lane = &tr.net.lanes[a.lane];
                    if matches!(lane.role, Role::Ring | Role::Entry(_) | Role::Exit(_)) {
                        on_ring = on_ring.max(a.v);
                    }
                    for j in i + 1..n {
                        let b = &tr.vehicles[j];
                        assert!(
                            !overlap(&bodies[i], &bodies[j]),
                            "{:?} {i} and {:?} {j} collide at {:.1} s: {:?} {:.1} {:.1} {:?} / {:?} {:.1} {:.1} {:?}",
                            a.kind,
                            b.kind,
                            tr.t,
                            tr.net.lanes[a.lane].role,
                            a.s,
                            a.v,
                            a.plan,
                            tr.net.lanes[b.lane].role,
                            b.s,
                            b.v,
                            b.plan
                        );
                        if a.lane == b.lane && a.kind == Kind::Car && b.kind == Kind::Car {
                            assert!(
                                (a.s - b.s).abs() >= 6.0,
                                "cars {i} and {j} {:.1} m apart at {:.1} s",
                                (a.s - b.s).abs(),
                                tr.t
                            );
                        }
                    }
                }
            });
            for (k, d) in travelled.iter().enumerate() {
                assert!(*d > 1500.0, "{:?} {k} went only {d:.0} m in a quarter of an hour", tr.vehicles[k].kind);
            }
            assert!(fastest > 9.0, "the fastest went {fastest:.1} m/s");
            assert!(on_ring <= SQUARE + 0.01, "{on_ring:.1} m/s round the square");
        }
    }

    /// Everywhere a vehicle goes is paved (but the turning loop at the field's gate), never in a
    /// house or on the ice, never into the square's tree, its fountain, its market or anything
    /// else on the street.
    #[test]
    fn the_traffic_keeps_to_the_paving() {
        let v = town();
        let items = furniture::layout(v);
        let mut count = 0;
        let mut checked = 0.0;
        run(600.0, true, |tr| {
            if tr.t < checked + 0.5 {
                return;
            }
            checked = tr.t;
            for k in 0..tr.vehicles.len() {
                let (c, f) = tr.pose(k);
                let size = tr.vehicles[k].kind.size() / 2.0;
                for a in [-1.0f32, -0.5, 0.0, 0.5, 1.0] {
                    // The body, not its mirrors (nor the plough's blade, out over the bank).
                    for b in [-0.8f32, 0.0, 0.8] {
                        let p = c + f * size.x * a + f.perp() * size.y * b;
                        count += 1;
                        let gate = tr.net.field_end.is_some_and(|g| g.distance(p) < 20.0);
                        let w = &tr.vehicles[k];
                        assert!(
                            gate || village::paved(p.x, p.y) > 0.5,
                            "{:?} {k} off the paving at {p} ({:.2}) at {:.1} s on {:?} s {:.1}, street {:.2}",
                            w.kind,
                            village::paved(p.x, p.y),
                            tr.t,
                            tr.net.lanes[w.lane].role,
                            w.s,
                            village::street(p.x, p.y)
                        );
                        assert!(!village::indoors(p.x, p.y), "{:?} {k} in a house at {p}", tr.vehicles[k].kind);
                        assert!(!visualization_world::farms::indoors(p.x, p.y), "in a barn at {p}");
                        assert!(
                            p.distance(CENTRE) > 4.6,
                            "{:?} {k} in the square's tree at {p} on {:?} s {:.1}",
                            w.kind,
                            tr.net.lanes[w.lane].role,
                            w.s
                        );
                        for i in items.iter().filter(|i| i.at.xz().distance(p) < 8.0) {
                            let (s, cs) = i.yaw.sin_cos();
                            let d = p - i.at.xz();
                            let l = Vec2::new(d.x * cs - d.y * s, d.x * s + d.y * cs);
                            let inside = l.x.abs() < i.half.x && l.y.abs() < i.half.y;
                            assert!(!inside, "{:?} {k} drives through a {:?} at {p}", tr.vehicles[k].kind, i.what);
                        }
                    }
                }
            }
        });
        assert!(count > 1000);
    }

    /// The bus stops at the shelter for twenty seconds, and the cars park in the car park now
    /// and then, and back out again.
    #[test]
    fn the_bus_stops_and_cars_park() {
        let sh = shelter().expect("a shelter");
        let mut stopped_since: Option<f32> = None;
        let mut stops: Vec<f32> = vec![];
        let mut parked = std::collections::HashSet::new();
        let mut unparked = std::collections::HashSet::new();
        run(900.0, false, |tr| {
            let bus = tr.vehicles.iter().position(|v| v.kind == Kind::Bus).unwrap();
            let (c, _) = tr.pose(bus);
            if tr.vehicles[bus].v == 0.0 && c.distance(sh) < 8.0 {
                stopped_since.get_or_insert(tr.t);
            } else if let Some(s) = stopped_since.take() {
                stops.push(tr.t - s);
            }
            for (k, v) in tr.vehicles.iter().enumerate() {
                match tr.net.lanes[v.lane].role {
                    Role::BayIn(_) if v.parked => {
                        parked.insert(k);
                    }
                    Role::BayOut(_) if parked.contains(&k) => {
                        unparked.insert(k);
                    }
                    _ => {}
                }
            }
        });
        assert!(!stops.is_empty(), "the bus never stopped at the shelter");
        assert!(stops.iter().all(|&s| (BUS_STOP - 0.5..BUS_STOP + 3.0).contains(&s)), "stops of {stops:?} s");
        assert!(!parked.is_empty() && !unparked.is_empty(), "parked {parked:?}, backed out {unparked:?}");
    }

    /// At the level crossings road vehicles wait for the train: none is ever between a crossing's
    /// barriers while they are coming down, down or going up, and some do wait at them and then
    /// go on over the line.
    #[test]
    fn the_traffic_waits_at_the_level_crossings() {
        use crate::railway::{self as rail, BARRIER_OUT};
        use visualization_world::railway as line;
        let r = line::railway().expect("the railway");
        let xings: Vec<_> = line::crossings().iter().filter(|c| c.carries == line::Carries::Road).collect();
        assert!(!xings.is_empty(), "no street crosses the line");
        let (mut waited, mut crossed_after) = (0, 0);
        let mut was_waiting = [false; 20];
        run(1500.0, false, |tr| {
            for (k, w) in tr.vehicles.iter().enumerate() {
                let (c, f) = tr.pose(k);
                let size = w.kind.size() / 2.0;
                for x in &xings {
                    if c.distance(x.at) > 30.0 {
                        continue;
                    }
                    let down = rail::boom_down(r, x.along, tr.t);
                    let mut inside = false;
                    for a in [-1.0f32, 0.0, 1.0] {
                        for b in [-1.0f32, 1.0] {
                            let p = c + f * size.x * a + f.perp() * size.y * b;
                            if let Some((v, _)) = line::across(p.x, p.y) {
                                inside |= v.abs() < BARRIER_OUT && p.distance(x.at) < x.width + 8.0;
                            }
                        }
                    }
                    assert!(
                        !(inside && down > 0.0),
                        "{:?} {k} between the barriers at {} with them {down:.2} down at {:.1} s",
                        w.kind,
                        x.at,
                        tr.t
                    );
                    let waiting = down > 0.0 && w.v == 0.0 && !inside;
                    if waiting && !was_waiting[k] {
                        waited += 1;
                    }
                    if inside && was_waiting[k] && down == 0.0 {
                        crossed_after += 1;
                        was_waiting[k] = false;
                    }
                    was_waiting[k] |= waiting;
                }
            }
        });
        assert!(waited > 0, "no one ever waited at a crossing");
        assert!(crossed_after > 0, "no one went on over the line after waiting");
    }

    /// The same every time: where everyone is is a function of the time.
    #[test]
    fn the_traffic_is_the_same_every_time() {
        let a = run(120.0, true, |_| {});
        let b = run(120.0, true, |_| {});
        for k in 0..a.vehicles.len() {
            assert_eq!(a.pose(k), b.pose(k));
        }
    }

    /// A car is a car on wheels; the bus (a small post bus for the village) about seven and a half metres long and three high; the
    /// plough's blade wider than the plough.
    #[test]
    fn the_vehicles_are_the_size_of_vehicles() {
        let c = car(true);
        let (lo, hi) = span(&[&c.paint, &c.glass, &c.dark]);
        assert!(lo.y.abs() < 0.01 && (4.2..4.7).contains(&(hi.x - lo.x)), "{lo} {hi}");
        let b = bus(false);
        let (lo, hi) = span(&[&b.paint, &b.glass, &b.dark]);
        assert!((7.0..7.8).contains(&(hi.x - lo.x)) && (2.8..3.3).contains(&hi.y), "{lo} {hi}");
        let p = plough();
        let (lo, hi) = span(&[&p.paint, &p.dark]);
        let (blo, bhi) = span(&[p.trim.as_ref().unwrap()]);
        assert!(bhi.z - blo.z > hi.z - lo.z, "the blade is {:.1} m across", bhi.z - blo.z);
        assert!(bhi.x - lo.x < Kind::Plough.size().x + 0.1 && (lo.x + bhi.x).abs() < 0.2 && bhi.z - blo.z < 3.2);
        assert!(p.beacon.is_some());
    }
}
