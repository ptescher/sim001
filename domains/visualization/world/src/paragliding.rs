//! Paragliding over the valley on a summer day. A grassy launch meadow on the slope near the
//! chairlift's top station faces down the valley toward the town; a flat landing field on the
//! valley floor near the town has a windsock and a target cross. A handful of paragliders take off
//! from the launch one after another, climb in a thermal in front of it in slow circles, glide down
//! the valley (some by way of a second thermal over a sunny spur), lose their height over the
//! landing field's side, fly a downwind leg, a base and a final into the field and land on the
//! target; then they bundle their wings and walk off, and in a while they are back at the launch.
//!
//! Each flight is laid out once, the same every time, by flying it: a glider at its trim speed
//! ([`TRIM`], a little different for each) sinks gently in still air ([`SINK`]) and more in a turn,
//! and rises in the thermals' lift ([`Thermal::lift`]). Where each glider is is then a function of
//! the time alone ([`paragliders`]), so anything (the renderer, an air-traffic picture for a drone)
//! can ask where they are. In winter the launch and the field are under snow and nobody flies.
//!
//! The meadows are open ground: the terrain keeps the forest off them ([`clearing`]); the launch
//! is gently sloped grass clear of the lift, the cableway, the hut and the trails, the landing
//! field flat grass clear of the houses, the streets, the farms, the railway and its wires, the
//! stream and the drone's own airfield.

use crate::terrain::{self, Building};
use glam::{Vec2, Vec3, Vec3Swizzles};
use std::sync::OnceLock;

/// How many paragliders fly.
pub const GLIDERS: usize = 5;
/// The trim airspeed (m/s), give or take [`TRIM_SPREAD`] from glider to glider.
pub const TRIM: f32 = 10.5;
pub const TRIM_SPREAD: f32 = 1.0;
/// The sink rate in straight flight in still air (m/s): a glide of about nine to one.
pub const SINK: f32 = 1.15;
/// Gliding and thermalling, a glider keeps at least this high over the ground (m); only on its
/// launch and its approach and landing is it lower.
pub const MIN_HEIGHT: f32 = 30.0;
/// And at least this far from the lift's cable and the cableway's (m).
pub const CABLE_DISTANCE: f32 = 60.0;
/// The launch meadow's half size (m): down the slope and across it.
pub const LAUNCH_HALF: Vec2 = Vec2::new(20.0, 22.0);
/// The landing field's half size (m): along the way they land and across it.
pub const FIELD_HALF: Vec2 = Vec2::new(75.0, 40.0);
/// The flights are sampled this often (s).
pub const DT: f32 = 0.25;
/// The harness's hang point is this far above the pilot's feet (m), and the wing's middle this
/// far above that.
pub const HANG: f32 = 1.2;
pub const LINES: f32 = 7.2;

/// How steep the launch may be (rise over run, over its whole size): gently sloped, a walk and a
/// run down, but steep enough that the ground falls away under a glider as it takes off.
pub const LAUNCH_SLOPE: (f32, f32) = (0.15, 0.45);
/// The landing field is no steeper than this anywhere.
pub const FIELD_SLOPE: f32 = 0.05;
/// Nowhere on the launch is the ground further than this from an even slope (m).
pub const LAUNCH_ROUGH: f32 = 4.0;

/// The wing's state.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Wing {
    /// Laid out on the grass behind the pilot in a crescent, ready.
    Laid,
    /// Coming up overhead, 0 (on the grass) to 1 (overhead).
    Rising(f32),
    /// Flying overhead.
    Flying,
    /// Collapsed on the grass behind the pilot after landing.
    Down,
    /// Bundled up and carried.
    Packed,
}

/// What a glider is doing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    /// Standing at the launch, the wing laid out behind.
    Ready,
    /// Pulling the wing up, running down the meadow and climbing away from the slope.
    Launch,
    /// Circling in a thermal.
    Thermal,
    /// Gliding from one place to the next.
    Glide,
    /// Losing height over the side of the landing field, then the circuit, the final and the
    /// landing.
    Approach,
    /// Landed, standing on the field by the wing.
    Landed,
    /// Walking off the field with the wing in its bag.
    WalkOff,
}

/// A paraglider now: the pilot's feet (in flight, the bottom of the harness), which way it flies
/// and how far it banks.
#[derive(Clone, Copy, Debug)]
pub struct Glider {
    /// Which glider (0 to [`GLIDERS`]): the same one flight after flight.
    pub id: usize,
    pub pos: Vec3,
    /// The way it goes (x, z, unit).
    pub heading: Vec2,
    /// Banked into a turn (rad, positive banking to its right).
    pub bank: f32,
    /// Its velocity (m/s).
    pub velocity: Vec3,
    pub wing: Wing,
    pub phase: Phase,
}

impl Glider {
    /// The yaw about +Y that turns a thing's own +x the way it flies.
    pub fn yaw(&self) -> f32 {
        (-self.heading.y).atan2(self.heading.x)
    }

    /// Whether it is in the air.
    pub fn airborne(&self) -> bool {
        matches!(self.phase, Phase::Thermal | Phase::Glide) || (self.wing == Wing::Flying && self.height() > 2.0)
    }

    /// How high its pilot is over the ground (m).
    pub fn height(&self) -> f32 {
        self.pos.y - terrain::ground_height(self.pos.x, self.pos.z)
    }

    /// The middle of its wing, overhead (m): where it is as air traffic.
    pub fn wing_centre(&self) -> Vec3 {
        let side = Vec3::new(-self.heading.y, 0.0, self.heading.x);
        let up = Vec3::Y * self.bank.cos() + side * self.bank.sin();
        self.pos + Vec3::Y * HANG + up * LINES
    }
}

/// A meadow: a rectangle on the ground, its long side `half.x` along `along`.
#[derive(Clone, Copy, Debug)]
pub struct Meadow {
    pub centre: Vec2,
    /// Along it (unit): down the launch's slope; the way they land on the field.
    pub along: Vec2,
    pub half: Vec2,
}

impl Meadow {
    /// A point `a` metres along it and `c` across (to the right looking along).
    pub fn at(&self, a: f32, c: f32) -> Vec2 {
        self.centre + self.along * a + self.along.perp() * c
    }

    /// (along, across) of `p` in its frame.
    pub fn local(&self, p: Vec2) -> Vec2 {
        let d = p - self.centre;
        Vec2::new(d.dot(self.along), d.dot(self.along.perp()))
    }

    pub fn contains(&self, p: Vec2, margin: f32) -> bool {
        let l = self.local(p);
        l.x.abs() <= self.half.x + margin && l.y.abs() <= self.half.y + margin
    }

    /// Points over it (and `margin` past its edges) every `step` metres.
    pub fn points(&self, step: f32, margin: f32) -> Vec<Vec2> {
        let (na, nc) = (((self.half.x + margin) / step).ceil() as i32, ((self.half.y + margin) / step).ceil() as i32);
        let mut out = vec![];
        for i in -na..=na {
            for j in -nc..=nc {
                let (a, c) = (i as f32 * step, j as f32 * step);
                out.push(self.at(
                    a.clamp(-self.half.x - margin, self.half.x + margin),
                    c.clamp(-self.half.y - margin, self.half.y + margin),
                ));
            }
        }
        out
    }

    /// The yaw about +Y that turns a thing's own +x along it.
    pub fn yaw(&self) -> f32 {
        (-self.along.y).atan2(self.along.x)
    }
}

/// A thermal: a column of rising air over a sunny slope, strongest in its middle.
#[derive(Clone, Copy, Debug)]
pub struct Thermal {
    pub centre: Vec2,
    /// The core's radius (m): the lift falls off past it.
    pub radius: f32,
    /// The air's rise in the core (m/s).
    pub strength: f32,
    /// How high it goes (m above the world's zero): the lift dies away under it.
    pub top: f32,
    /// Which way the gliders circle in it: 1 to the left (anticlockwise seen from above), -1 to
    /// the right. All the gliders in a thermal turn the same way.
    pub turn: f32,
}

impl Thermal {
    /// The air's rise (m/s) at `p`.
    pub fn lift(&self, p: Vec3) -> f32 {
        let d = p.xz().distance(self.centre) / self.radius;
        self.strength * (-d * d).exp() * (1.0 - terrain::smoothstep(self.top - 60.0, self.top, p.y))
    }
}

/// The landing circuit: from the high key beside the field down the downwind leg, across on the
/// base leg and down the final to the target.
#[derive(Clone, Debug)]
pub struct Circuit {
    /// Where they lose height over the side of the field before the circuit (x, z).
    pub key: Vec2,
    /// The legs' corners, from the key to the target.
    pub legs: Vec<Vec2>,
    /// Where they land.
    pub target: Vec2,
    /// The height they start the circuit at, over the target (m).
    pub height: f32,
}

#[derive(Clone, Copy, Debug)]
struct Sample {
    pos: Vec3,
    heading: Vec2,
    bank: f32,
    wing: Wing,
    phase: Phase,
}

/// One glider's flight, from standing at the launch to walking off the field, and when it flies
/// it: every `period` seconds, from `offset` seconds before the clock starts.
#[derive(Clone, Debug)]
pub struct Flight {
    samples: Vec<Sample>,
    pub period: f32,
    pub offset: f32,
}

impl Flight {
    /// How long it is (s), launch to walking off.
    pub fn duration(&self) -> f32 {
        (self.samples.len() - 1) as f32 * DT
    }

    /// Where the glider is `tau` seconds into it.
    fn at(&self, id: usize, tau: f32) -> Glider {
        let u = (tau / DT).clamp(0.0, (self.samples.len() - 1) as f32);
        let i = (u as usize).min(self.samples.len() - 2);
        let f = u - i as f32;
        let (a, b) = (self.samples[i], self.samples[i + 1]);
        Glider {
            id,
            pos: a.pos.lerp(b.pos, f),
            heading: a.heading.lerp(b.heading, f).normalize_or(a.heading),
            bank: a.bank + (b.bank - a.bank) * f,
            velocity: (b.pos - a.pos) / DT,
            wing: match (a.wing, b.wing) {
                (Wing::Rising(x), Wing::Rising(y)) => Wing::Rising(x + (y - x) * f),
                (w, _) => w,
            },
            phase: a.phase,
        }
    }

    /// Every sample of it as a glider, for a test to look over.
    pub fn track(&self, id: usize) -> Vec<Glider> {
        (0..self.samples.len()).map(|k| self.at(id, k as f32 * DT)).collect()
    }
}

/// The launch, the landing field, the thermals and the flights.
#[derive(Clone, Debug)]
pub struct Paragliding {
    pub launch: Meadow,
    pub field: Meadow,
    /// The windsocks: at the launch's foot, beside its top, and at the field's corner.
    pub socks: Vec<Vec2>,
    pub thermals: Vec<Thermal>,
    pub circuit: Circuit,
    /// The way in over the last of the final, kept clear of trees.
    pub lane: Meadow,
    pub flights: Vec<Flight>,
}

static PARAGLIDING: OnceLock<Paragliding> = OnceLock::new();

/// The paragliding, if the place has it: the Alpine Valley does (its meadows are there in every
/// season; only in summer does anybody fly). Laid out after the ski area's runs.
pub fn paragliding() -> Option<&'static Paragliding> {
    if !crate::environment::has_village() {
        return None;
    }
    if let Some(p) = PARAGLIDING.get() {
        return Some(p);
    }
    if terrain::is_laying_out() {
        return None;
    }
    // The runs shape the ground the launch is looked for on: lay them out first.
    crate::runs::runs()?;
    Some(PARAGLIDING.get_or_init(|| terrain::laying_out(lay_out)))
}

/// The paragliders in the valley at time `t` (s): those at the launch, in the air, on the field and
/// walking off it. None in winter.
pub fn paragliders(t: f32) -> Vec<Glider> {
    gliders_at(t, crate::environment::winter())
}

fn gliders_at(t: f32, winter: bool) -> Vec<Glider> {
    if winter {
        return vec![];
    }
    let Some(p) = paragliding() else { return vec![] };
    p.flights
        .iter()
        .enumerate()
        .filter_map(|(id, f)| {
            let tau = (t + f.offset).rem_euclid(f.period);
            (tau <= f.duration()).then(|| f.at(id, tau))
        })
        .collect()
}

/// How much the meadows keep the forest away from (x, z), 0 to 1.
pub fn clearing(x: f32, z: f32) -> f32 {
    let Some(pg) = paragliding() else { return 0.0 };
    let p = Vec2::new(x, z);
    if p.distance(pg.launch.centre) > 100.0 && p.distance(pg.field.centre) > 400.0 {
        return 0.0;
    }
    [(&pg.launch, 14.0), (&pg.field, 20.0), (&pg.lane, 10.0)]
        .iter()
        .map(|(m, soft)| {
            let l = m.local(p).abs() - m.half;
            let out = l.max(Vec2::ZERO).length();
            1.0 - terrain::smoothstep(*soft * 0.5, *soft, out)
        })
        .fold(0.0, f32::max)
}

// ---- laying out ----

fn rnd(i: u32, k: u32) -> f32 {
    terrain::hash_pub(i as i32 * 4099 + 61, k as i32 * 65_537 - 13)
}

fn h(p: Vec2) -> f32 {
    terrain::ground_height(p.x, p.y)
}

pub(crate) fn seg_dist(p: Vec2, a: Vec2, b: Vec2) -> f32 {
    let ab = b - a;
    let t = ((p - a).dot(ab) / ab.length_squared().max(1e-6)).clamp(0.0, 1.0);
    p.distance(a + ab * t)
}

fn line_dist(line: &[Vec2], p: Vec2) -> f32 {
    line.windows(2).map(|w| seg_dist(p, w[0], w[1])).fold(f32::MAX, f32::min)
}

/// How far `p` is from the walls of building `b` (m; 0 inside).
pub fn building_dist(b: &Building, p: Vec2) -> f32 {
    let d = p - b.center.xz();
    let (s, c) = b.yaw.sin_cos();
    // World = rotate(yaw) local about +Y: local x = d.x cos - d.z sin, local z = d.x sin + d.z cos.
    let local = Vec2::new(d.x * c - d.y * s, d.x * s + d.y * c);
    (local.abs() - b.size.xz() / 2.0).max(Vec2::ZERO).length()
}

/// The cables the gliders keep away from, as 3D polylines: the chairlift's and the cableway's.
pub fn cables() -> Vec<Vec<Vec3>> {
    let mut out = vec![];
    if let Some(v) = crate::village::village() {
        let l = &v.lift;
        out.push(
            (0..=200)
                .map(|k| {
                    let t = k as f32 / 200.0;
                    let p = l.bottom.xz().lerp(l.top.xz(), t);
                    Vec3::new(p.x, l.cable_at(t) - l.sag_at(t), p.y)
                })
                .collect(),
        );
    }
    if let Some(m) = crate::trails::mountainside() {
        let c = &m.cableway;
        out.push(
            (0..c.supports.len() - 1)
                .flat_map(|i| (0..20).map(move |k| (i, k as f32 / 20.0)))
                .map(|(i, s)| c.cable_at(i, s))
                .collect(),
        );
    }
    out
}

/// The railway's contact wire, every few metres (x, height, z).
pub fn catenary() -> Vec<Vec3> {
    let Some(r) = crate::railway::railway() else { return vec![] };
    let n = (r.length() / 5.0) as usize;
    (0..=n)
        .map(|k| r.length() * k as f32 / n as f32)
        .filter(|&a| r.open(a))
        .map(|a| {
            let p = r.at(a);
            Vec3::new(p.x, r.rail_top(a) + 5.6, p.y)
        })
        .collect()
}

/// A grid over the ground that answers quickly whether a point is clear (of the houses, the
/// streets, the railway... see [`lay_out`]).
struct Open {
    lo: Vec2,
    cell: f32,
    n: usize,
    ok: Vec<bool>,
}

impl Open {
    fn new(centre: Vec2, half: f32, cell: f32, clear: impl Fn(Vec2) -> bool) -> Open {
        let n = (2.0 * half / cell) as usize;
        let lo = centre - Vec2::splat(half);
        let ok = (0..n * n).map(|k| clear(lo + Vec2::new((k % n) as f32, (k / n) as f32) * cell)).collect();
        Open { lo, cell, n, ok }
    }

    fn get(&self, p: Vec2) -> bool {
        let c = ((p - self.lo) / self.cell).round();
        if c.x < 0.0 || c.y < 0.0 || c.x >= self.n as f32 || c.y >= self.n as f32 {
            return false;
        }
        self.ok[c.y as usize * self.n + c.x as usize]
    }
}

/// Where the launch is looked for: round the top station, and as far as the hut.
const LAUNCH_SEARCH: f32 = 650.0;
/// The landing field is looked for this far from the town's middle (m), as near as it can be to
/// [`FIELD_FROM_TOWN`].
const FIELD_SEARCH: f32 = 900.0;
const FIELD_FROM_TOWN: f32 = 380.0;

fn lay_out() -> Paragliding {
    let v = crate::village::village().expect("the paragliding is in the Alpine Valley, with its town");
    let m = crate::trails::mountainside().expect("and its mountainside");
    let buildings = terrain::buildings();
    let lift = (v.lift.bottom.xz(), v.lift.top.xz());
    let cableway: Vec<Vec2> = m.cableway.supports.iter().map(|s| s.0.xz()).collect();
    let near_building = |p: Vec2, d: f32| {
        buildings.iter().any(|b| b.center.xz().distance(p) < d + b.size.length() && building_dist(b, p) < d)
    };

    // The launch: a meadow down the slope from near the top station, facing the town.
    let top = v.lift.top.xz();
    let to_town = (crate::village::CENTRE - top).normalize();
    let trails: Vec<&[Vec2]> = m.trails.iter().map(|t| t.points.as_slice()).collect();
    let launch_open = Open::new(top, LAUNCH_SEARCH + 60.0, 6.0, |p| {
        seg_dist(p, lift.0, lift.1) > CABLE_DISTANCE + 10.0
            && line_dist(&cableway, p) > CABLE_DISTANCE + 10.0
            && !near_building(p, 25.0)
            && trails.iter().all(|t| line_dist(t, p) > 4.0)
            && m.crosses.iter().chain(&m.cairns).all(|c| c.distance(p) > 12.0)
    });
    let mut best: Option<(f32, Meadow)> = None;
    let step = 10.0;
    let n = (LAUNCH_SEARCH / step) as i32;
    for i in -n..=n {
        for j in -n..=n {
            let c = top + Vec2::new(i as f32, j as f32) * step;
            if c.distance(top) > LAUNCH_SEARCH || h(c) < v.lift.top.y - 150.0 {
                continue;
            }
            // The plane that fits the ground over the meadow's size: down it, and how steep.
            let probe = Meadow { centre: c, along: Vec2::X, half: Vec2::splat(LAUNCH_HALF.y) };
            let pts = probe.points(6.0, 0.0);
            let mean = pts.iter().map(|&p| h(p)).sum::<f32>() / pts.len() as f32;
            let (mut gx, mut gz, mut sx, mut sz) = (0.0, 0.0, 0.0, 0.0);
            for &p in &pts {
                let d = p - c;
                gx += (h(p) - mean) * d.x;
                gz += (h(p) - mean) * d.y;
                sx += d.x * d.x;
                sz += d.y * d.y;
            }
            let g = Vec2::new(gx / sx, gz / sz);
            let slope = g.length();
            let Some(along) = (-g).try_normalize() else { continue };
            if along.dot(to_town) < 0.3 {
                continue;
            }
            if !(LAUNCH_SLOPE.0..=LAUNCH_SLOPE.1).contains(&slope) {
                continue;
            }
            let meadow = Meadow { centre: c, along, half: LAUNCH_HALF };
            // The ground keeps falling away in front of it.
            let foot = h(meadow.at(LAUNCH_HALF.x, 0.0));
            if h(meadow.at(LAUNCH_HALF.x + 120.0, 0.0)) > foot - 30.0
                || h(meadow.at(LAUNCH_HALF.x + 300.0, 0.0)) > foot - 80.0
            {
                continue;
            }
            let pts = meadow.points(6.0, 6.0);
            if !pts.iter().all(|&p| launch_open.get(p)) {
                continue;
            }
            // Even: no bumps or hollows on the plane.
            let r = pts.iter().map(|&p| (h(p) - mean - g.dot(p - c)).abs()).fold(0.0, f32::max);
            if r > LAUNCH_ROUGH {
                continue;
            }
            let score = r * 2.0 + c.distance(top) * 0.01 + (slope - 0.3).abs() * 20.0 - h(c) * 0.02;
            if best.as_ref().is_none_or(|(s, _)| score < *s) {
                best = Some((score, meadow));
            }
        }
    }
    let launch = best.expect("a launch meadow near the top station").1;

    // The landing field: flat grass near the town, clear of everything.
    let out = crate::farms::outskirts();
    let rec = crate::recreation::recreation();
    let rail: Vec<Vec2> = catenary().iter().map(|p| p.xz()).collect();
    let field_open = Open::new(crate::village::CENTRE, FIELD_SEARCH + 100.0, 8.0, |p| {
        let inside = |ring: &[Vec2]| {
            let mut inside = false;
            for w in ring.windows(2) {
                let (a, b) = (w[0], w[1]);
                if (a.y > p.y) != (b.y > p.y) && p.x < a.x + (p.y - a.y) / (b.y - a.y) * (b.x - a.x) {
                    inside = !inside;
                }
            }
            inside
        };
        h(p) < 40.0
            && !terrain::is_water(p.x, p.y)
            && terrain::lake_factor(p.x, p.y) > 1.5
            && p.distance(terrain::RUNWAY_CENTER) > 500.0
            && seg_dist(p, lift.0, lift.1) > 120.0
            && line_dist(&cableway, p) > 120.0
            && rail.iter().all(|r| r.distance(p) > 90.0)
            && crate::stream::distance(p.x, p.y) > 25.0
            && crate::runs::cover(p.x, p.y) == 0.0
            && crate::village::piste(p.x, p.y) == 0.0
            && !crate::village::indoors(p.x, p.y)
            && v.streets.iter().all(|s| seg_dist(p, s.0, s.1) > 15.0)
            && v.paths.iter().all(|s| line_dist(&s.points, p) > 8.0)
            && v.fences.iter().all(|f| line_dist(f, p) > 10.0)
            && !near_building(p, 35.0)
            && trails.iter().all(|t| line_dist(t, p) > 8.0)
            && out.is_none_or(|o| {
                o.fences.iter().all(|f| line_dist(f, p) > 12.0)
                    && o.tracks.iter().all(|t| line_dist(t, p) > 10.0)
                    && !inside(&o.pasture)
                    && !inside(&o.meadow)
                    && o.yards.iter().all(|y| !inside(y))
            })
            && rec.is_none_or(|r| {
                line_dist(&r.ski_loop, p) > 12.0
                    && crate::recreation::run(p.x, p.y) == (0.0, 0.0)
                    && r.picnics.iter().all(|k| k.at.distance(p) > 20.0)
                    && p.distance(r.sledging.end()) > 40.0
            })
            && crate::lakeside::clearing(p.x, p.y) == 0.0
    });
    let mut best: Option<(f32, Meadow)> = None;
    let step = 15.0;
    let n = (FIELD_SEARCH / step) as i32;
    for i in -n..=n {
        for j in -n..=n {
            let c = crate::village::CENTRE + Vec2::new(i as f32, j as f32) * step;
            let d = c.distance(crate::village::CENTRE);
            if d > FIELD_SEARCH || !field_open.get(c) {
                continue;
            }
            for k in 0..8 {
                let a = k as f32 * std::f32::consts::PI / 8.0;
                let meadow = Meadow { centre: c, along: Vec2::from_angle(a), half: FIELD_HALF };
                let pts = meadow.points(10.0, 0.0);
                if !pts.iter().all(|&p| field_open.get(p)) {
                    continue;
                }
                let hs: Vec<f32> = pts.iter().map(|&p| h(p)).collect();
                let (lo, hi) = hs.iter().fold((f32::MAX, f32::MIN), |(l, u), &x| (l.min(x), u.max(x)));
                if hi - lo > FIELD_SLOPE * 2.0 * FIELD_HALF.y {
                    continue;
                }
                let score = (d - FIELD_FROM_TOWN).abs() + (hi - lo) * 10.0;
                if best.as_ref().is_none_or(|(s, _)| score < *s) {
                    best = Some((score, meadow));
                }
            }
        }
    }
    let mut field = best.expect("a landing field near the town").1;

    // They land the way that leaves the circuit over the most open ground: the downwind and base
    // legs on the field's open side.
    let circuit_for = |field: &Meadow, side: f32| {
        let target = field.at(-field.half.x + 35.0, 0.0);
        let off = side * (field.half.y + 110.0);
        let key = field.at(field.half.x + 40.0, off);
        let legs = vec![key, field.at(-field.half.x - 150.0, off), field.at(-field.half.x - 150.0, 0.0), target];
        Circuit { key, legs, target, height: 0.0 }
    };
    let crowded = |c: &Circuit| {
        let line = &c.legs;
        buildings.iter().filter(|b| line_dist(line, b.center.xz()) < 40.0).count() as f32
            + rail.iter().filter(|r| line_dist(line, **r) < 40.0).count() as f32 * 0.5
    };
    let mut choice = None;
    for dir in [1.0, -1.0] {
        let f = Meadow { along: field.along * dir, ..field };
        for side in [1.0, -1.0] {
            let c = circuit_for(&f, side);
            let score = crowded(&c);
            if choice.as_ref().is_none_or(|(s, _, _)| score < *s) {
                choice = Some((score, f, c));
            }
        }
    }
    let (_, f, mut circuit) = choice.unwrap();
    field = f;
    let length: f32 = circuit.legs.windows(2).map(|w| w[0].distance(w[1])).sum();
    // At about seven to one, a little steeper than the glide: they come in with height to spare
    // and use the brakes.
    circuit.height = length / 7.0;

    // The thermals: one off the slope in front of the launch, and one over a sunny spur on the
    // valley's side between there and the town.
    let launch_top = h(launch.centre);
    let house = launch.at(LAUNCH_HALF.x + 300.0, 0.0);
    let mut thermals = vec![Thermal { centre: house, radius: 55.0, strength: 3.4, top: launch_top + 330.0, turn: 1.0 }];
    let mid = launch.centre.lerp(field.centre, 0.5);
    let across = (field.centre - launch.centre).normalize().perp();
    let spur = [-1.0, 1.0]
        .into_iter()
        .flat_map(|s| (3..=8).map(move |k| mid + across * s * 70.0 * k as f32))
        .filter(|&p| seg_dist(p, lift.0, lift.1) > 250.0 && line_dist(&cableway, p) > 250.0)
        .max_by(|a, b| h(*a).total_cmp(&h(*b)))
        .unwrap_or(mid);
    thermals.push(Thermal {
        centre: spur,
        radius: 50.0,
        strength: 3.0,
        top: (h(spur) + 300.0).max(launch_top + 180.0),
        turn: -1.0,
    });

    let socks =
        vec![launch.at(LAUNCH_HALF.x + 4.0, -LAUNCH_HALF.y - 3.0), field.at(-field.half.x + 10.0, field.half.y + 6.0)];
    let n = circuit.legs.len();
    let (from, to) = (circuit.legs[n - 2], field.at(-field.half.x, 0.0));
    let lane =
        Meadow { centre: from.lerp(to, 0.5), along: field.along, half: Vec2::new(from.distance(to) / 2.0, 30.0) };
    let mut pg = Paragliding { launch, field, socks, thermals, circuit, lane, flights: vec![] };
    pg.flights = (0..GLIDERS).map(|i| fly(&pg, i as u32)).collect();
    // Spread out: each takes off a minute or two after the one before.
    let mut start = 0.0;
    for (i, f) in pg.flights.iter_mut().enumerate() {
        f.period = f.duration() + 60.0 + 120.0 * rnd(i as u32, 1);
        f.offset = f.period - start;
        start += 70.0 + 50.0 * rnd(i as u32, 2);
    }
    pg
}

/// The flight of glider `i`: stand at the launch, pull up, run, fly its plan, land, walk off.
fn fly(pg: &Paragliding, i: u32) -> Flight {
    let trim = TRIM + TRIM_SPREAD * (2.0 * rnd(i, 3) - 1.0);
    let sink = SINK * (0.92 + 0.16 * rnd(i, 4));
    let l = &pg.launch;
    let across = (rnd(i, 5) * 2.0 - 1.0) * (LAUNCH_HALF.y - 8.0);
    let start = l.at(-LAUNCH_HALF.x + 6.0, across);
    let mut s = Sim {
        pos: Vec3::new(start.x, h(start), start.y),
        heading: l.along,
        bank: 0.0,
        samples: vec![],
        thermals: pg.thermals.clone(),
    };
    // Ready, the wing laid out behind; then up overhead.
    s.hold(8.0 + 6.0 * rnd(i, 6), Wing::Laid, Phase::Ready);
    let rise = 3.5;
    for k in 0..(rise / DT) as usize {
        s.push(Wing::Rising(k as f32 * DT / rise), Phase::Launch);
    }
    // The run down the meadow, faster and faster until the wing lifts the pilot off.
    let mut v = 1.5;
    while v < trim * 0.8 {
        v += 1.6 * DT;
        let p = s.pos.xz() + s.heading * v * DT;
        let lift_off = (v - 6.0).max(0.0) * 0.12;
        s.pos = Vec3::new(p.x, (h(p) + lift_off).max(s.pos.y - sink * DT), p.y);
        s.push(Wing::Flying, Phase::Launch);
    }
    // Away from the slope, straight out, until well clear of it.
    while s.agl() < MIN_HEIGHT + 5.0 && s.samples.len() < 4000 {
        let d = s.heading;
        s.step(d, trim, sink, Phase::Launch);
    }
    // The plan: up in the house thermal; then some go to the spur's thermal; then down the
    // valley to the field.
    let tops = [pg.thermals[0].top - 70.0 - 80.0 * rnd(i, 7), pg.thermals[1].top - 70.0 - 60.0 * rnd(i, 8)];
    s.thermal(0, tops[0], trim, sink, i);
    if i % 3 != 2 {
        s.glide_to(pg.thermals[1].centre, trim, sink, 60.0);
        s.thermal(1, tops[1], trim, sink, i);
    }
    let c = &pg.circuit;
    s.glide_to(c.key, trim, sink, 50.0);
    // Down in wide circles over the key to the circuit's height.
    let ground = h(c.target);
    let mut turns = 0;
    while s.pos.y > ground + c.height + 3.0 && turns < 4000 {
        let d = s.orbit_dir(c.key, 45.0, 1.0);
        s.step(d, trim, sink + 1.4, Phase::Approach);
        turns += 1;
    }
    // Round the circuit, coming down the glide to the target, the last of it braked.
    let legs = &c.legs;
    let total: f32 = legs.windows(2).map(|w| w[0].distance(w[1])).sum();
    let from = s.pos.y;
    let mut leg = 0;
    let mut speed = trim;
    while leg + 1 < legs.len() {
        let (a, b) = (legs[leg], legs[leg + 1]);
        let p = s.pos.xz();
        let along = ((p - a).dot(b - a) / a.distance_squared(b)).clamp(0.0, 1.0);
        if along >= 0.999 || p.distance(b) < 12.0 && leg + 2 < legs.len() {
            leg += 1;
            continue;
        }
        let ahead = a.lerp(b, along) + (b - a).normalize() * 35.0;
        let to = if ahead.distance(a) > a.distance(b) { b } else { ahead };
        let remaining: f32 = p.distance(b) + legs[leg + 1..].windows(2).map(|w| w[0].distance(w[1])).sum::<f32>();
        if leg + 2 == legs.len() && remaining < 30.0 {
            // The flare.
            speed = (speed - 2.5 * DT).max(3.0);
        }
        if remaining < 1.5 {
            break;
        }
        let height = ground + (from - ground) * (remaining / total.max(remaining)).clamp(0.0, 1.0);
        let dir = (to - p).normalize_or(s.heading);
        s.turn_toward(dir, speed);
        let q = s.pos.xz() + s.heading * speed * DT;
        s.pos = Vec3::new(q.x, height.max(h(q)), q.y);
        s.push(Wing::Flying, Phase::Approach);
    }
    // On the ground: a few running steps, then the wing comes down behind.
    for k in 0..8 {
        let p = s.pos.xz() + s.heading * (3.0 - k as f32 * 0.35) * DT;
        s.pos = Vec3::new(p.x, h(p), p.y);
        s.bank = 0.0;
        s.push(Wing::Flying, Phase::Landed);
    }
    s.hold(25.0 + 10.0 * rnd(i, 9), Wing::Down, Phase::Landed);
    // Walk off to the field's edge with the wing in its bag.
    let f = &pg.field;
    let edge = f.at(f.local(s.pos.xz()).x, f.half.y + 4.0);
    while s.pos.xz().distance(edge) > 1.0 {
        let d = (edge - s.pos.xz()).normalize();
        s.heading = d;
        let p = s.pos.xz() + d * 1.2 * DT;
        s.pos = Vec3::new(p.x, h(p), p.y);
        s.push(Wing::Packed, Phase::WalkOff);
    }
    Flight { samples: s.samples, period: 0.0, offset: 0.0 }
}

/// A glider being flown.
struct Sim {
    pos: Vec3,
    heading: Vec2,
    bank: f32,
    samples: Vec<Sample>,
    thermals: Vec<Thermal>,
}

/// The fastest a glider turns (rad/s): about a 25 m circle at trim.
const TURN_RATE: f32 = 0.42;

impl Sim {
    fn push(&mut self, wing: Wing, phase: Phase) {
        self.samples.push(Sample { pos: self.pos, heading: self.heading, bank: self.bank, wing, phase });
    }

    fn hold(&mut self, secs: f32, wing: Wing, phase: Phase) {
        self.bank = 0.0;
        for _ in 0..(secs / DT) as usize {
            self.push(wing, phase);
        }
    }

    fn agl(&self) -> f32 {
        self.pos.y - h(self.pos.xz())
    }

    /// Turns toward `dir` at most at the turn rate, banking for it (eased in and out).
    fn turn_toward(&mut self, dir: Vec2, speed: f32) {
        let angle = self.heading.angle_to(dir);
        let rate = (angle / DT).clamp(-TURN_RATE, TURN_RATE) * 0.8;
        self.heading = Vec2::from_angle(rate * DT).rotate(self.heading).normalize();
        // A positive rate in (x, z), with +z to the south, turns to the right: it banks right.
        let want = (speed * rate / 9.81).atan();
        self.bank += (want - self.bank) * (DT / 1.2).min(1.0);
    }

    /// One step: turn toward `dir` and fly on, sinking (more in a turn), lifted by the thermals.
    fn step(&mut self, dir: Vec2, speed: f32, sink: f32, phase: Phase) {
        self.turn_toward(dir, speed);
        let turning = 1.0 / self.bank.cos().max(0.5);
        let lift: f32 = self.thermals.iter().map(|t| t.lift(self.pos)).sum();
        let vz = lift - sink * turning.powf(1.5);
        let p = self.pos.xz() + self.heading * speed * DT;
        self.pos = Vec3::new(p.x, self.pos.y + vz * DT, p.y);
        self.push(Wing::Flying, phase);
    }

    /// Which way to steer to circle `centre` at `radius`, turning `turn` (1 left, -1 right).
    fn orbit_dir(&self, centre: Vec2, radius: f32, turn: f32) -> Vec2 {
        let d = self.pos.xz() - centre;
        if d.length() > radius * 3.0 {
            return (centre - self.pos.xz()).normalize();
        }
        let a = d.y.atan2(d.x);
        // Seen from above with +z to the south, a left turn goes clockwise in (x, z).
        let next = a - turn * 0.6;
        let carrot = centre + Vec2::new(next.cos(), next.sin()) * radius;
        (carrot - self.pos.xz()).normalize_or(self.heading)
    }

    /// Circles in thermal `k` until it reaches `top`.
    fn thermal(&mut self, k: usize, top: f32, speed: f32, sink: f32, i: u32) {
        let t = self.thermals[k];
        let radius = 26.0 + 10.0 * rnd(i, 20 + k as u32);
        // Into the thermal first.
        let mut n = 0;
        while self.pos.xz().distance(t.centre) > radius * 1.5 && n < 4000 {
            let d = (t.centre - self.pos.xz()).normalize();
            self.step(d, speed, sink, Phase::Glide);
            n += 1;
        }
        let mut n = 0;
        while self.pos.y < top && n < 6000 {
            let d = self.orbit_dir(t.centre, radius, t.turn);
            self.step(d, speed, sink, Phase::Thermal);
            n += 1;
        }
    }

    /// Glides straight to `to`, to within `near` metres.
    fn glide_to(&mut self, to: Vec2, speed: f32, sink: f32, near: f32) {
        let mut n = 0;
        while self.pos.xz().distance(to) > near && n < 8000 {
            let d = (to - self.pos.xz()).normalize();
            self.step(d, speed, sink, Phase::Glide);
            n += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pg() -> &'static Paragliding {
        paragliding().expect("the Alpine Valley has its paragliding")
    }

    fn tracks() -> Vec<Vec<Glider>> {
        pg().flights.iter().enumerate().map(|(i, f)| f.track(i)).collect()
    }

    fn in_the_air(g: &Glider) -> bool {
        matches!(g.phase, Phase::Thermal | Phase::Glide | Phase::Approach | Phase::Launch) && g.wing == Wing::Flying
    }

    /// The plane through the ground over a meadow: how steep, and how far the ground strays from
    /// it.
    fn plane(m: &Meadow) -> (f32, f32) {
        let pts = m.points(4.0, 0.0);
        let mean = pts.iter().map(|&p| h(p)).sum::<f32>() / pts.len() as f32;
        let (mut gx, mut gz, mut sx, mut sz) = (0.0, 0.0, 0.0, 0.0);
        for &p in &pts {
            let d = p - m.centre;
            gx += (h(p) - mean) * d.x;
            gz += (h(p) - mean) * d.y;
            sx += d.x * d.x;
            sz += d.y * d.y;
        }
        let g = Vec2::new(gx / sx, gz / sz);
        let rough = pts.iter().map(|&p| (h(p) - mean - g.dot(p - m.centre)).abs()).fold(0.0, f32::max);
        (g.length(), rough)
    }

    #[test]
    fn the_launch_is_a_gently_sloped_meadow_facing_down_the_valley() {
        let p = pg();
        let l = &p.launch;
        let (slope, rough) = plane(l);
        assert!((LAUNCH_SLOPE.0..=LAUNCH_SLOPE.1 + 0.03).contains(&slope), "the launch is {slope:.2} steep");
        assert!(rough <= LAUNCH_ROUGH + 0.5, "the launch strays {rough:.1} m from an even slope");
        // Downhill along it, and on toward the town.
        assert!(h(l.at(-l.half.x, 0.0)) > h(l.at(l.half.x, 0.0)) + 8.0, "the launch slopes down along it");
        assert!(l.along.dot((crate::village::CENTRE - l.centre).normalize()) > 0.3, "it faces down the valley");
        let v = crate::village::village().unwrap();
        assert!(h(l.centre) > 100.0, "the launch is {} m up", h(l.centre));
        assert!(l.centre.distance(v.lift.top.xz()) < 450.0, "the launch is a walk from the top station");
    }

    #[test]
    fn the_landing_field_is_flat_grass_near_the_town() {
        let f = &pg().field;
        let (slope, rough) = plane(f);
        assert!(slope < FIELD_SLOPE && rough < 2.5, "the field is {slope:.2} steep and {rough:.1} m rough");
        let d = f.centre.distance(crate::village::CENTRE);
        assert!((250.0..700.0).contains(&d), "the field is {d} m from the town's middle");
        assert!(f.centre.distance(terrain::RUNWAY_CENTER) > 450.0, "the field is well off the drone's airfield");
        for p in f.points(5.0, 0.0) {
            assert!(!terrain::is_water(p.x, p.y), "water on the field at {p}");
            assert!(crate::stream::distance(p.x, p.y) > 20.0, "the stream crosses the field at {p}");
        }
    }

    #[test]
    fn the_meadows_are_clear_of_trees_houses_wires_and_the_lift() {
        let p = pg();
        let trees = terrain::trees();
        let buildings = terrain::buildings();
        let cables = cables();
        let wire = catenary();
        let v = crate::village::village().unwrap();
        let out = crate::farms::outskirts().unwrap();
        for (m, name, wire_room) in [(&p.launch, "launch", 200.0), (&p.field, "landing field", 90.0)] {
            for t in &trees {
                assert!(!m.contains(t.pos.xz(), 4.0), "a tree at {} on the {name}", t.pos);
            }
            for q in m.points(5.0, 0.0) {
                for b in &buildings {
                    assert!(building_dist(b, q) > 20.0, "a building at {} by the {name}", b.center);
                }
                let ground = Vec3::new(q.x, h(q), q.y);
                for c in &cables {
                    let d = c.iter().map(|k| k.xz().distance(q)).fold(f32::MAX, f32::min);
                    assert!(d > CABLE_DISTANCE, "a cable passes {d} m from the {name} at {q}");
                }
                let d = wire.iter().map(|k| k.distance(ground)).fold(f32::MAX, f32::min);
                assert!(d > wire_room, "the railway's wires pass {d} m from the {name} at {q}");
                for f in v.fences.iter().chain(&out.fences) {
                    assert!(f.iter().all(|k| k.distance(q) > 8.0), "a fence on the {name} at {q}");
                }
                for s in &v.streets {
                    assert!(seg_dist(q, s.0, s.1) > 10.0, "a street crosses the {name} at {q}");
                }
            }
        }
        // The windsocks stand beside them, not on them.
        for s in &p.socks {
            assert!(!p.launch.contains(*s, 1.0) && !p.field.contains(*s, 1.0), "a windsock in the way at {s}");
            assert!(p.launch.contains(*s, 10.0) || p.field.contains(*s, 10.0), "a windsock far off at {s}");
        }
    }

    #[test]
    fn gliding_and_thermalling_they_keep_high_over_the_ground() {
        for t in tracks() {
            for g in t.iter().filter(|g| matches!(g.phase, Phase::Thermal | Phase::Glide)) {
                assert!(
                    g.height() >= MIN_HEIGHT,
                    "glider {} is {:.1} m over the ground at {}",
                    g.id,
                    g.height(),
                    g.pos
                );
            }
        }
    }

    #[test]
    fn they_keep_clear_of_the_cables_and_the_railways_wires() {
        let cables = cables();
        let wire = catenary();
        for t in tracks() {
            for g in t.iter().filter(|g| in_the_air(g)) {
                for c in [g.pos, g.wing_centre()] {
                    let d = cables.iter().flatten().map(|k| k.distance(c)).fold(f32::MAX, f32::min);
                    assert!(d >= CABLE_DISTANCE, "glider {} passes {d:.0} m from a cable at {}", g.id, g.pos);
                    let d = wire.iter().map(|k| k.distance(c)).fold(f32::MAX, f32::min);
                    assert!(d >= 50.0, "glider {} passes {d:.0} m from the railway's wires at {}", g.id, g.pos);
                }
            }
        }
    }

    #[test]
    fn on_the_approach_they_clear_the_houses_and_the_trees_and_land_on_the_field() {
        let p = pg();
        let buildings = terrain::buildings();
        let trees = terrain::trees();
        for t in tracks() {
            for g in t.iter().filter(|g| g.phase == Phase::Approach && !p.field.contains(g.pos.xz(), 0.0)) {
                for b in buildings.iter().filter(|b| building_dist(b, g.pos.xz()) < 15.0) {
                    let roof = b.center.y + b.size.y / 2.0;
                    assert!(g.pos.y > roof + 12.0, "glider {} skims a roof at {}", g.id, g.pos);
                }
                for tr in trees.iter().filter(|tr| tr.pos.xz().distance(g.pos.xz()) < 8.0) {
                    assert!(g.pos.y > tr.pos.y + tr.height + 5.0, "glider {} skims a tree at {}", g.id, g.pos);
                }
            }
            let down = t.iter().find(|g| g.phase == Phase::Landed).expect("every flight lands");
            assert!(p.field.contains(down.pos.xz(), -5.0), "glider {} lands off the field at {}", down.id, down.pos);
            assert!(down.pos.xz().distance(p.circuit.target) < 25.0, "glider {} lands off the target", down.id);
        }
    }

    #[test]
    fn they_fly_like_paragliders() {
        for t in tracks() {
            let air: Vec<&Glider> = t.iter().filter(|g| matches!(g.phase, Phase::Thermal | Phase::Glide)).collect();
            assert!(air.len() as f32 * DT > 180.0, "a flight of only {} s", air.len() as f32 * DT);
            for g in &air {
                let speed = g.velocity.xz().length();
                assert!((8.5..=12.5).contains(&speed), "glider {} flies at {speed:.1} m/s", g.id);
                assert!(g.bank.abs() < 0.65, "glider {} banks {:.0} degrees", g.id, g.bank.to_degrees());
                assert!(g.velocity.y < 3.5 && g.velocity.y > -3.0, "glider {} climbs at {:.1} m/s", g.id, g.velocity.y);
            }
            let glide: Vec<f32> = air.iter().filter(|g| g.phase == Phase::Glide).map(|g| g.velocity.y).collect();
            let mean = glide.iter().sum::<f32>() / glide.len() as f32;
            assert!((-1.8..-0.5).contains(&mean), "gliding they sink {mean:.2} m/s");
            let thermal: Vec<f32> = air.iter().filter(|g| g.phase == Phase::Thermal).map(|g| g.velocity.y).collect();
            let climb = thermal.iter().sum::<f32>() / thermal.len() as f32;
            assert!(climb > 0.5, "they climb at only {climb:.2} m/s in the thermals");
        }
    }

    #[test]
    fn they_take_turns_and_fly_on_and_on_in_summer_only() {
        let p = pg();
        for k in 0..60 {
            let t = k as f32 * 37.0;
            let now = gliders_at(t, false);
            assert!((2..=GLIDERS).contains(&now.len()), "{} gliders at {t} s", now.len());
            assert!(now.iter().any(|g| g.airborne()), "nobody flies at {t} s");
            for g in &now {
                let again = gliders_at(t + p.flights[g.id].period, false);
                let same = again.iter().find(|a| a.id == g.id).expect("it flies again");
                assert!(same.pos.distance(g.pos) < 0.05, "glider {} flies the same way each time", g.id);
            }
            assert!(gliders_at(t, true).is_empty(), "nobody flies in winter");
        }
    }
}
