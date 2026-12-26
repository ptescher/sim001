//! The Alpine Valley's wild animals and birds. In summer red deer graze a meadow at the edge of the
//! woods, chamois pick over a steep slope high up, marmots sit by their burrows on a high pasture, a
//! fox goes its round and ducks swim on the lake. In winter the marmots sleep and the ducks have
//! gone from the ice, and white hares are out on the snow. All year a pair of eagles soars over the
//! ridges, choughs wheel round a crag and small birds dash about over the treetops.
//!
//! Where each one is is a function of the time alone ([`Creature::at`]), as for the skiers and the
//! paragliders, so anything can ask. The animals live on wild ground: off the town, the farms, the
//! roads, the railway, the trails, the runs, the water and the drone's airfield, and clear of the
//! trunks. They are only drawn: the drone flies through them.

use crate::terrain;
use glam::{Vec2, Vec3};
use std::f32::consts::{PI, TAU};
use std::sync::OnceLock;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Stag,
    Hind,
    Chamois,
    Marmot,
    Fox,
    Hare,
    Eagle,
    Chough,
    /// A small bird of the woods.
    Finch,
    Duck,
}

impl Kind {
    pub const ALL: [Kind; 10] = [
        Kind::Stag,
        Kind::Hind,
        Kind::Chamois,
        Kind::Marmot,
        Kind::Fox,
        Kind::Hare,
        Kind::Eagle,
        Kind::Chough,
        Kind::Finch,
        Kind::Duck,
    ];

    pub fn flies(self) -> bool {
        matches!(self, Kind::Eagle | Kind::Chough | Kind::Finch)
    }

    /// How fast it goes from spot to spot (m/s), and how far a step (or a hop) takes it (m).
    pub fn gait(self) -> (f32, f32) {
        match self {
            Kind::Stag | Kind::Hind => (1.0, 1.5),
            Kind::Chamois => (0.9, 1.0),
            Kind::Marmot => (0.7, 0.4),
            Kind::Fox => (2.2, 0.9),
            Kind::Hare => (2.5, 1.1),
            _ => (0.0, 1.0),
        }
    }
}

/// What a creature is doing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Doing {
    /// Standing: its head up at 0, down in the grass (for a marmot, down on all fours) at 1.
    Stand {
        down: f32,
    },
    /// Walking, or hopping: where it is in its step (rad).
    Walk {
        step: f32,
    },
    /// Flying: how far up its wings are (rad; below 0 down).
    Fly {
        wings: f32,
    },
    Swim,
}

#[derive(Clone, Copy, Debug)]
pub struct Pose {
    /// An animal's feet, a bird's middle (a duck's waterline).
    pub pos: Vec3,
    /// About +Y; its own +x is ahead.
    pub yaw: f32,
    /// Nose up (rad).
    pub pitch: f32,
    /// Leaning to its right (rad).
    pub bank: f32,
    pub doing: Doing,
}

/// The way a creature goes.
#[derive(Clone, Debug)]
enum Way {
    /// From spot to spot and back to the first, standing a while at each: the spots, how long it
    /// stands at each (s), and when it sets off from each, counted from the start of the round.
    Rounds { spots: Vec<Vec2>, stay: Vec<f32>, leave: Vec<f32>, round: f32 },
    /// Soaring in circles whose middle drifts round: the middle, the circle's radius (m), the height
    /// (world Y), the speed (m/s).
    Soar { middle: Vec2, radius: f32, height: f32, speed: f32 },
    /// One of a flock that goes round `middle` (world, m), `reach` from it, wandering this much from
    /// the flock's own middle.
    Flock { middle: Vec3, reach: Vec2, speed: f32, loose: f32 },
    /// Paddling slowly round a spot on the water.
    Paddle { middle: Vec2, radius: f32 },
}

#[derive(Clone, Debug)]
pub struct Creature {
    pub kind: Kind,
    /// Tells it from the others of its kind.
    pub id: u32,
    /// A marmot's burrow, the middle of the mound of earth it dug out ([`mound`]).
    pub burrow: Option<Vec2>,
    way: Way,
}

/// A marmot's mound: how far it reaches from the burrow and how high it is (m).
pub const MOUND: (f32, f32) = (3.0, 0.6);

/// How high a mound is over the ground `d` metres from its middle.
pub fn mound(d: f32) -> f32 {
    MOUND.1 * (1.0 - (d / MOUND.0).powi(2)).max(0.0).powi(2)
}

/// How long a turn on the spot takes, before setting off (s).
const TURN: f32 = 1.5;

fn rnd(i: u32, k: u32) -> f32 {
    terrain::hash_pub(i as i32 * 5381 + 17, k as i32 * 70_001 - 23)
}

fn yaw_of(d: Vec2) -> f32 {
    (-d.y).atan2(d.x)
}

fn unit(a: f32) -> Vec2 {
    Vec2::new(a.cos(), a.sin())
}

fn wrap(a: f32) -> f32 {
    (a + PI).rem_euclid(TAU) - PI
}

impl Creature {
    pub fn at(&self, t: f32) -> Pose {
        match &self.way {
            Way::Rounds { spots, stay, leave, round } => self.on_foot(spots, stay, leave, *round, t),
            Way::Paddle { middle, radius } => {
                let place = |t: f32| {
                    let a = 0.25 / radius * t + rnd(self.id, 71) * TAU;
                    *middle + unit(a) * *radius * (1.0 + 0.2 * (3.0 * a).sin())
                };
                let p = place(t);
                Pose {
                    pos: Vec3::new(p.x, terrain::WATER_LEVEL, p.y),
                    yaw: yaw_of(place(t + 0.2) - place(t - 0.2)),
                    pitch: 0.0,
                    bank: 0.03 * (1.3 * t + self.id as f32).sin(),
                    doing: Doing::Swim,
                }
            }
            _ => self.in_the_air(t),
        }
    }

    fn on_foot(&self, spots: &[Vec2], stay: &[f32], leave: &[f32], round: f32, t: f32) -> Pose {
        let n = spots.len();
        let now = (t + rnd(self.id, 3) * round).rem_euclid(round);
        // The last leg it has set off on, or the end of the round before.
        let k = leave.partition_point(|&l| l <= now);
        let (from, since) = if k == 0 { (n - 1, now + round - leave[n - 1]) } else { (k - 1, now - leave[k - 1]) };
        let to = (from + 1) % n;
        let (a, b) = (spots[from], spots[to]);
        let (speed, stride) = self.kind.gait();
        let far = a.distance(b);
        let takes = far / speed;
        let ahead = yaw_of(b - a);
        let (p, yaw, doing, hop) = if since < takes {
            let walked = far * terrain::smoothstep(0.0, 1.0, since / takes);
            let step = walked / stride * TAU;
            let hop = if self.kind == Kind::Hare { 0.18 * (0.5 * step).sin().abs() } else { 0.0 };
            (a.lerp(b, walked / far), ahead, Doing::Walk { step }, hop)
        } else {
            // Standing: down to feed, up now and then to look about, then round to face the next leg.
            let stood = since - takes;
            let left = stay[to] - stood;
            let next = yaw_of(spots[(to + 1) % n] - b);
            let yaw = ahead + wrap(next - ahead) * terrain::smoothstep(TURN, 0.0, left);
            let looks = terrain::smoothstep(-0.2, 0.2, (0.35 * t + rnd(self.id, 9) * TAU).sin() + 0.25);
            let settled = terrain::smoothstep(0.0, 1.5, stood) * terrain::smoothstep(0.0, 1.5, left);
            (b, yaw, Doing::Stand { down: looks * settled }, 0.0)
        };
        let foot = terrain::ground_height(p.x, p.y) + self.burrow.map_or(0.0, |b| mound(b.distance(p)));
        let d = Vec2::new(yaw.cos(), -yaw.sin()) * 0.4;
        let rise = terrain::ground_height(p.x + d.x, p.y + d.y) - terrain::ground_height(p.x - d.x, p.y - d.y);
        Pose { pos: Vec3::new(p.x, foot + hop, p.y), yaw, pitch: (rise / 0.8).atan(), bank: 0.0, doing }
    }

    /// Where a bird is at `t`.
    fn place(&self, t: f32) -> Vec3 {
        let f = |k: u32| rnd(self.id, k) * TAU;
        match self.way {
            Way::Soar { middle, radius, height, speed } => {
                let drift = 60.0 * Vec2::new((0.013 * t + f(21)).sin(), (0.017 * t + f(22)).cos());
                let p = middle + drift + unit(speed / radius * t + f(23)) * radius;
                Vec3::new(p.x, height + 12.0 * (0.03 * t + f(24)).sin(), p.y)
            }
            Way::Flock { middle, reach, speed, loose } => {
                // The flock's round, and the bird's own way about in it.
                let a = speed / (0.5 * (reach.x + reach.y)) * t;
                let p =
                    Vec3::new(a.cos() * reach.x, 5.0 * (2.3 * a).sin(), (a + 0.3 * (2.0 * a).sin()).sin() * reach.y);
                // (Its own way is always slower than the flock's, so it never stops in the air.)
                let rate = 0.3 * speed / loose;
                let w = |r: f32, k: u32| ((0.5 + 0.5 * rnd(self.id, k)) * r * rate * t + f(k + 1)).sin();
                middle + p + loose * Vec3::new(w(1.0, 31), 0.5 * w(1.3, 33), w(1.0, 35))
            }
            _ => Vec3::ZERO,
        }
    }

    fn in_the_air(&self, t: f32) -> Pose {
        const H: f32 = 0.1;
        let (before, pos, after) = (self.place(t - H), self.place(t), self.place(t + H));
        let vel = (after - before) / (2.0 * H);
        let accel = (after - 2.0 * pos + before) / (H * H);
        let level = Vec2::new(vel.x, vel.z);
        let ahead = level.normalize_or(Vec2::X);
        // It leans into its turn, as far as its wings must to pull it round.
        let right = ahead.perp();
        let bank = (Vec2::new(accel.x, accel.z).dot(right) / 9.81).atan().clamp(-1.0, 1.0);
        let i = self.id as f32;
        let wings = match self.kind {
            // Long glides on raised wings, and a few slow beats now and then.
            Kind::Eagle => {
                let beats = terrain::smoothstep(0.8, 0.95, (0.21 * t + i).sin());
                0.12 + beats * 0.5 * (TAU * 2.2 * t).sin()
            }
            Kind::Chough => {
                let beats = terrain::smoothstep(-0.3, 0.1, (0.9 * t + 1.7 * i).sin());
                0.1 + beats * 0.6 * (TAU * 3.5 * t + i).sin()
            }
            // A burst of beats, then a dip with the wings shut.
            _ => (TAU * 1.4 * t + i).sin().max(0.0).sqrt() * 0.9 * (TAU * 11.0 * t + i).sin(),
        };
        Pose { pos, yaw: yaw_of(ahead), pitch: vel.y.atan2(level.length()), bank, doing: Doing::Fly { wings } }
    }
}

/// How much is built or laid out at (x, z), as far as it keeps the forest back, 0 to 1.
fn built(x: f32, z: f32) -> f32 {
    [
        crate::village::clearing,
        crate::farms::clearing,
        crate::trails::clearing,
        crate::stream::clearing,
        crate::recreation::clearing,
        crate::railway::clearing,
        crate::runs::clearing,
        crate::paragliding::clearing,
        crate::lakeside::clearing,
    ]
    .iter()
    .fold(0.0, |a, f| a.max(f(x, z)))
}

/// Whether an animal may stand at `p`: wild ground, away from the airfield, with no trunk there.
pub fn wild(p: Vec2) -> bool {
    p.length() > 210.0
        && terrain::lake_factor(p.x, p.y) > 1.35
        && terrain::canopy(p.x, p.y) < 0.6
        && built(p.x, p.y) < 0.02
        && !terrain::is_water(p.x, p.y)
}

fn under_a_tree(p: Vec2) -> bool {
    terrain::canopy(p.x, p.y) > 0.1
}

fn slope(p: Vec2) -> f32 {
    let n = terrain::ground_normal(p.x, p.y);
    n.x.hypot(n.z) / n.y
}

/// Whether the ground is wild all over a circle round `p`.
fn wild_round(p: Vec2, radius: f32) -> bool {
    wild(p) && [0.5, 1.0].iter().all(|r| (0..8).all(|k| wild(p + unit(k as f32 * TAU / 8.0) * radius * *r)))
}

/// The best of many spots `near` to `far` from the middle of the valley: the nearest to `to` that is
/// `good`.
fn find(seed: u32, near: f32, far: f32, to: Vec2, good: impl Fn(Vec2) -> bool) -> Option<Vec2> {
    let mut spots: Vec<Vec2> = (0..6000)
        .map(|k| {
            let r = (near * near + (far * far - near * near) * rnd(k, seed)).sqrt();
            unit(rnd(k, seed + 1) * TAU) * r
        })
        .collect();
    spots.sort_by(|a, b| a.distance_squared(to).total_cmp(&b.distance_squared(to)));
    spots.into_iter().find(|&p| good(p))
}

/// Homes for `n` animals round `at`, `apart` metres from each other, no further than `spread`.
fn homes(seed: u32, at: Vec2, n: usize, apart: f32, spread: f32, wander: f32) -> Vec<Vec2> {
    let mut out: Vec<Vec2> = vec![];
    for k in 0..600 {
        let p = at + unit(rnd(k, seed) * TAU) * spread * rnd(k, seed + 1).sqrt();
        if out.len() < n && out.iter().all(|q| q.distance(p) > apart) && wild_round(p, wander) {
            out.push(p);
        }
    }
    out
}

/// A round of `spots`, standing `stay` seconds or so at each.
fn round(kind: Kind, id: u32, spots: Vec<Vec2>, stay: f32) -> Creature {
    let n = spots.len();
    let stay: Vec<f32> = (0..n as u32).map(|k| stay * (0.6 + 0.8 * rnd(id, 50 + k))).collect();
    let (mut now, mut leave) = (0.0, vec![]);
    for k in 0..n {
        // It stands at spot k, then goes on to the next.
        now += stay[k];
        leave.push(now);
        now += spots[k].distance(spots[(k + 1) % n]) / kind.gait().0;
    }
    Creature { kind, id, burrow: None, way: Way::Rounds { spots, stay, leave, round: now } }
}

/// An animal that potters about its `home`, no further than `wander` m from it.
fn potter(kind: Kind, id: u32, home: Vec2, wander: f32, stay: f32) -> Creature {
    let turn = rnd(id, 60) * TAU;
    let spots = (0..5)
        .map(|k| home + unit(turn + k as f32 * 2.0 * TAU / 5.0) * wander * (0.5 + 0.5 * rnd(id, 61 + k)))
        .collect();
    round(kind, id, spots, stay)
}

/// Lays out the creatures of a season.
pub fn lay_out(winter: bool) -> Vec<Creature> {
    let mut out = vec![];
    let mut id = 0;
    let mut next = || {
        id += 1;
        id
    };
    let pilot = Vec2::new(terrain::pilot_pos().x, terrain::pilot_pos().z);
    let height = |p: Vec2| terrain::ground_height(p.x, p.y);
    let trees_near = |p: Vec2| (0..12).any(|k| under_a_tree(p + unit(k as f32 * TAU / 12.0) * 32.0));

    // Red deer: a stag and his hinds, on open ground at the edge of the woods.
    let glade = find(100, 230.0, 1100.0, pilot, |p| slope(p) < 0.25 && trees_near(p) && wild_round(p, 13.0));
    if let Some(p) = glade {
        for (i, home) in homes(110, p, 8, 6.5, 20.0, 2.5).into_iter().enumerate() {
            let kind = if i == 0 { Kind::Stag } else { Kind::Hind };
            out.push(potter(kind, next(), home, 2.5, 22.0));
        }
    }
    // Chamois, high up where it is steep.
    let crag = find(120, 700.0, 2300.0, pilot, |p| {
        height(p) > 120.0 && (0.35..0.8).contains(&slope(p)) && wild_round(p, 12.0)
    });
    if let Some(p) = crag {
        for home in homes(130, p, 7, 5.5, 18.0, 2.0) {
            out.push(potter(Kind::Chamois, next(), home, 2.0, 16.0));
        }
    }
    if winter {
        // White hares, here and there on the open snow.
        for k in 0..4 {
            let to = unit(k as f32 * TAU / 4.0 + 0.6) * 300.0;
            if let Some(p) = find(140 + 2 * k, 215.0, 900.0, to, |p| slope(p) < 0.3 && wild_round(p, 9.0)) {
                out.push(potter(Kind::Hare, next(), p, 9.0, 12.0));
            }
        }
    } else {
        // Marmots on a high pasture.
        let alp = find(150, 500.0, 2000.0, pilot, |p| {
            height(p) > 60.0 && slope(p) < 0.4 && wild_round(p, 12.0) && crag.is_none_or(|c| c.distance(p) > 80.0)
        });
        if let Some(p) = alp {
            for home in homes(160, p, 6, 6.5, 18.0, 3.0) {
                out.push(Creature { burrow: Some(home), ..potter(Kind::Marmot, next(), home, 2.0, 20.0) });
            }
        }
        // Ducks on the lake, out from the lakeside's boats and swimmers on its south shore.
        for k in 0..7u32 {
            let middle = terrain::LAKE_CENTER + Vec2::new(-34.0, -30.0) + unit(k as f32 * 2.4) * (3.0 + 2.5 * k as f32);
            out.push(Creature {
                kind: Kind::Duck,
                id: next(),
                burrow: None,
                way: Way::Paddle { middle, radius: 2.0 + 0.4 * k as f32 },
            });
        }
    }
    // The fox's round, some hundred metres across.
    let den =
        find(170, 260.0, 1000.0, pilot, |p| slope(p) < 0.35 && wild(p) && glade.is_none_or(|g| g.distance(p) > 90.0));
    if let Some(p) = den {
        let mut spots = vec![p];
        for k in 0..400 {
            let from = *spots.last().unwrap();
            let q = p + unit(rnd(k, 180) * TAU) * 45.0 * rnd(k, 181).sqrt();
            let clear = |a: Vec2, b: Vec2| (0..=20).all(|i| wild(a.lerp(b, i as f32 / 20.0)));
            if spots.len() < 7 && from.distance(q) > 12.0 && clear(from, q) && clear(q, p) {
                spots.push(q);
            }
        }
        if spots.len() > 2 {
            out.push(round(Kind::Fox, next(), spots, 5.0));
        }
    }

    // The birds. Each keeps over the highest ground under its way.
    let over = |p: Vec2, reach: f32| {
        (0..=4)
            .flat_map(|r| (0..12).map(move |k| p + unit(k as f32 * TAU / 12.0) * reach * r as f32 / 4.0))
            .map(height)
            .fold(f32::MIN, f32::max)
    };
    for (k, to) in [Vec2::new(-350.0, -450.0), Vec2::new(500.0, -500.0)].into_iter().enumerate() {
        let (radius, speed) = (42.0 + 12.0 * k as f32, 11.0);
        let height = over(to, radius + 90.0) + 75.0 + 25.0 * k as f32;
        out.push(Creature {
            kind: Kind::Eagle,
            id: next(),
            burrow: None,
            way: Way::Soar { middle: to, radius, height, speed },
        });
    }
    let rock = crag.unwrap_or(Vec2::new(-700.0, -700.0));
    let mut flock = |kind: Kind, n: u32, p: Vec2, up: f32, reach: Vec2, speed: f32, loose: f32| {
        let middle = Vec3::new(p.x, over(p, reach.max_element() + loose) + up, p.y);
        for _ in 0..n {
            out.push(Creature { kind, id: next(), burrow: None, way: Way::Flock { middle, reach, speed, loose } });
        }
    };
    flock(Kind::Chough, 14, rock, 28.0, Vec2::new(65.0, 45.0), 10.0, 11.0);
    // Choughs come down into the valley too, for what the pilots leave: a few by the airfield.
    flock(Kind::Chough, 7, Vec2::new(-70.0, -50.0), 24.0, Vec2::new(50.0, 38.0), 9.0, 8.0);
    let woods = |to: Vec2, seed: u32| {
        find(seed, 170.0, 700.0, to, |p| (0..8).all(|k| under_a_tree(p + unit(k as f32 * TAU / 8.0) * 9.0)))
    };
    for (to, seed) in [(Vec2::new(170.0, 60.0), 190), (Vec2::new(-190.0, 120.0), 192)] {
        if let Some(p) = woods(to, seed) {
            flock(Kind::Finch, 12, p, 38.0, Vec2::new(38.0, 24.0), 8.0, 4.0);
        }
    }
    out
}

/// The creatures of the scene being flown: none but in the Alpine Valley.
pub fn wildlife() -> &'static [Creature] {
    static ALL: OnceLock<Vec<Creature>> = OnceLock::new();
    if !terrain::alpine() {
        return &[];
    }
    ALL.get_or_init(|| lay_out(crate::environment::winter()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn count(all: &[Creature], k: Kind) -> usize {
        all.iter().filter(|c| c.kind == k).count()
    }

    #[test]
    fn each_season_has_its_animals_and_birds() {
        let (summer, winter) = (lay_out(false), lay_out(true));
        for all in [&summer, &winter] {
            assert_eq!(count(all, Kind::Stag), 1);
            assert!(count(all, Kind::Hind) >= 4, "{} hinds", count(all, Kind::Hind));
            assert!(count(all, Kind::Chamois) >= 4, "{} chamois", count(all, Kind::Chamois));
            assert_eq!((count(all, Kind::Fox), count(all, Kind::Eagle), count(all, Kind::Chough)), (1, 2, 21));
            assert_eq!(count(all, Kind::Finch), 24);
        }
        assert!(
            count(&summer, Kind::Marmot) >= 4 && count(&summer, Kind::Duck) == 7 && count(&summer, Kind::Hare) == 0
        );
        assert!(count(&winter, Kind::Hare) >= 3, "{} hares", count(&winter, Kind::Hare));
        assert_eq!((count(&winter, Kind::Marmot), count(&winter, Kind::Duck)), (0, 0), "asleep, and the lake is ice");
    }

    #[test]
    fn the_animals_walk_on_wild_ground_and_the_birds_stay_above_the_trees() {
        for all in [lay_out(false), lay_out(true)] {
            for c in &all {
                for k in 0..150 {
                    let p = c.at(k as f32 * 7.3);
                    let at = Vec2::new(p.pos.x, p.pos.z);
                    let up = p.pos.y - terrain::ground_height(at.x, at.y);
                    match c.kind {
                        Kind::Duck => {
                            assert!(terrain::lake_factor(at.x, at.y) < 0.85, "a duck ashore at {at}");
                            assert!(at.y < terrain::LAKE_CENTER.y, "a duck among the boats at {at}");
                        }
                        Kind::Eagle => assert!(up > 50.0, "an eagle {up:.0} m up"),
                        Kind::Chough => assert!(up > 10.0, "a chough {up:.0} m up"),
                        Kind::Finch => assert!(up > 20.0, "{up:.0} m up, in the trees"),
                        _ => {
                            let up = up - c.burrow.map_or(0.0, |b| mound(b.distance(at)));
                            assert!((-0.01..0.25).contains(&up), "{:?} {up:.2} m over the ground", c.kind);
                            assert!(wild(at), "{:?} at {at}, not on wild ground", c.kind);
                        }
                    }
                }
            }
        }
    }

    /// No jumps, no faster than it can go, and it faces the way it goes.
    #[test]
    fn they_move_smoothly_the_way_they_face() {
        const DT: f32 = 1.0 / 30.0;
        for c in lay_out(false).iter().chain(&lay_out(true)) {
            let fastest = if c.kind.flies() { 26.0 } else { 1.8 * c.kind.gait().0.max(0.4) };
            let mut last = c.at(40.0);
            for k in 1..3000 {
                let p = c.at(40.0 + k as f32 * DT);
                let v = (p.pos - last.pos) / DT;
                let level = Vec2::new(v.x, v.z);
                assert!(level.length() < fastest, "{:?} at {:.1} m/s", c.kind, level.length());
                if level.length() > 0.3 {
                    let off = wrap(yaw_of(level) - p.yaw).abs();
                    assert!(off < 0.35, "{:?} goes {off:.2} rad off the way it faces", c.kind);
                }
                assert!(wrap(p.yaw - last.yaw).abs() < 0.35, "{:?} spins round", c.kind);
                last = p;
            }
        }
    }

    #[test]
    fn a_herd_keeps_its_distance() {
        let all = lay_out(false);
        for t in 0..60 {
            let on_foot: Vec<Vec3> = all
                .iter()
                .filter(|c| matches!(c.kind, Kind::Stag | Kind::Hind | Kind::Chamois | Kind::Marmot))
                .map(|c| c.at(t as f32 * 11.0).pos)
                .collect();
            for (i, a) in on_foot.iter().enumerate() {
                assert!(on_foot[i + 1..].iter().all(|b| a.distance(*b) > 0.9), "two in one place at {a}");
            }
        }
    }
}
