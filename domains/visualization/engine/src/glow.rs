//! Light on the snow: at dusk in the winter village (`festive`) the lamp posts, the low lamps along
//! the walks, the lit windows, the market's huts, the barns' lanterns and the square's tree throw
//! warm pools of light on the snow round them, as the streets of a ski town glow orange in aerial
//! pictures at blue hour.
//!
//! Hundreds of real lights would cost too much, so the light is baked: each terrain chunk the
//! light reaches gets an emissive texture (`terrain_render`), the ground's albedo times the warm
//! light falling on it. Emissive is not lit by the sun, so a pool glows in the mountain's shadow as
//! it does in the open. A lamp's light falls off as a point light's does on the ground below it
//! (cosine over distance squared), to nothing at its reach, and the houses stop it: a lamp lights
//! the street, not the garden behind the house across it. A lit wall lights a strip of the ground
//! in front of it, brightest a metre or two out where the light through the windows lands, as
//! brightly as the house has rooms lit (`facade`).
//!
//! The ray tracer sees the emissive lamps as lights and lights the snow with them, so it gets
//! no baked glow.

use bevy::prelude::*;
use std::collections::HashMap;
use std::sync::OnceLock;

/// A light high up at a point: a lamp, a lantern, a lit hut, the square's tree.
#[derive(Clone, Copy, Debug)]
pub struct Lamp {
    /// Where it stands, on the ground (x, z).
    pub at: Vec2,
    /// How high it hangs above the ground (m).
    pub high: f32,
    /// The light on the ground right under it, 1 for a lamp post.
    pub power: f32,
    /// How far its light reaches on the ground (m): none past this.
    pub reach: f32,
    /// Its light's colour (linear).
    pub colour: [f32; 3],
}

/// A lit wall: windows along the ground from `a` to `b`, shining out towards `out`.
#[derive(Clone, Copy, Debug)]
pub struct Wall {
    pub a: Vec2,
    pub b: Vec2,
    /// The unit normal out of the wall, on the ground.
    pub out: Vec2,
    /// The light on the ground where the windows' light lands brightest.
    pub power: f32,
}

/// A house's footprint, which stops a lamp's light.
#[derive(Clone, Copy, Debug)]
pub struct Block {
    pub center: Vec2,
    pub half: Vec2,
    pub yaw: f32,
}

/// The colour of a street lamp's light: warm, a little orange.
pub const LAMP_LIGHT: [f32; 3] = [1.0, 0.46, 0.16];
/// The windows' light on the snow: the lit rooms' amber.
pub const ROOM_LIGHT: [f32; 3] = [1.0, 0.40, 0.11];
/// How far the windows' light lands from the wall (m), and where it is brightest.
const WALL_REACH: f32 = 6.0;
const WALL_PEAK: f32 = 1.5;
/// The grid the lights are filed on (m).
const CELL: f32 = 16.0;

/// Every light of the village, filed on a grid for quick lookup.
#[derive(Default)]
pub struct Lights {
    lamps: Vec<Lamp>,
    walls: Vec<Wall>,
    blocks: Vec<Block>,
    /// For each lamp, the blocks within its reach (which may stop its light).
    near: Vec<Vec<u32>>,
    /// For each grid cell: the lamps and walls whose light reaches into it.
    grid: HashMap<(i32, i32), Cell>,
}

#[derive(Default)]
struct Cell {
    lamps: Vec<u32>,
    walls: Vec<u32>,
}

fn cells(min: Vec2, max: Vec2) -> impl Iterator<Item = (i32, i32)> {
    let (i0, j0) = ((min.x / CELL).floor() as i32, (min.y / CELL).floor() as i32);
    let (i1, j1) = ((max.x / CELL).floor() as i32, (max.y / CELL).floor() as i32);
    (j0..=j1).flat_map(move |j| (i0..=i1).map(move |i| (i, j)))
}

impl Block {
    /// The block's corners, round it.
    fn corners(&self) -> [Vec2; 4] {
        let (sin, cos) = self.yaw.sin_cos();
        // Its own x and z axes on the ground (turned by `yaw` about +Y, as a house is).
        let (ax, az) = (Vec2::new(cos, -sin) * self.half.x, Vec2::new(sin, cos) * self.half.y);
        let c = self.center;
        [c - ax - az, c + ax - az, c + ax + az, c - ax + az]
    }

    /// Whether the segment from `p` to `q` passes through the block.
    fn blocks(&self, p: Vec2, q: Vec2) -> bool {
        let (sin, cos) = self.yaw.sin_cos();
        let local = |w: Vec2| {
            let d = w - self.center;
            Vec2::new(d.x * cos - d.y * sin, d.x * sin + d.y * cos)
        };
        let (p, q) = (local(p), local(q));
        let d = q - p;
        let (mut t0, mut t1) = (0.0f32, 1.0f32);
        for (o, dd, h) in [(p.x, d.x, self.half.x), (p.y, d.y, self.half.y)] {
            if dd.abs() < 1e-6 {
                if o.abs() > h {
                    return false;
                }
                continue;
            }
            let (a, b) = ((-h - o) / dd, (h - o) / dd);
            t0 = t0.max(a.min(b));
            t1 = t1.min(a.max(b));
            if t0 > t1 {
                return false;
            }
        }
        true
    }
}

/// A lamp's light on the ground at `p`: a point light's (cosine over distance squared, 1 straight
/// under it), fading to nothing at its reach.
pub fn lamp_light(l: &Lamp, p: Vec2) -> f32 {
    let d2 = l.at.distance_squared(p);
    let r2 = l.reach * l.reach;
    if d2 >= r2 {
        return 0.0;
    }
    let h2 = l.high * l.high;
    let fall = (h2 / (d2 + h2)).powf(1.5);
    let edge = (1.0 - d2 / r2).powi(2);
    l.power * fall * edge
}

/// A lit wall's light on the ground at `p`: a strip in front of it, brightest `WALL_PEAK` out,
/// gone by `WALL_REACH`, fading off past its ends, and nothing behind it.
pub fn wall_light(w: &Wall, p: Vec2) -> f32 {
    let along = w.b - w.a;
    let len = along.length();
    if len < 1e-3 {
        return 0.0;
    }
    let dir = along / len;
    let (t, d) = ((p - w.a).dot(dir), (p - w.a).dot(w.out));
    if d <= 0.0 || d >= WALL_REACH {
        return 0.0;
    }
    // Past the ends the light fades over a metre.
    let ends = (t.min(len - t) + 1.0).clamp(0.0, 1.0);
    // Out from the wall: rising to its peak, then falling to nothing.
    let out = if d < WALL_PEAK {
        smoothstep(0.0, WALL_PEAK, d)
    } else {
        (1.0 - (d - WALL_PEAK) / (WALL_REACH - WALL_PEAK)).powi(2)
    };
    w.power * ends * out
}

fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

impl Lights {
    pub fn new(lamps: Vec<Lamp>, walls: Vec<Wall>, blocks: Vec<Block>) -> Self {
        let mut grid: HashMap<(i32, i32), Cell> = HashMap::new();
        for (k, l) in lamps.iter().enumerate() {
            for c in cells(l.at - Vec2::splat(l.reach), l.at + Vec2::splat(l.reach)) {
                grid.entry(c).or_default().lamps.push(k as u32);
            }
        }
        for (k, w) in walls.iter().enumerate() {
            let r = Vec2::splat(WALL_REACH + 1.0);
            for c in cells(w.a.min(w.b) - r, w.a.max(w.b) + r) {
                grid.entry(c).or_default().walls.push(k as u32);
            }
        }
        let near = lamps
            .iter()
            .map(|l| {
                let r = l.reach + 0.5;
                (0..blocks.len() as u32)
                    .filter(|&b| {
                        let b = &blocks[b as usize];
                        b.center.distance(l.at) < r + b.half.length()
                    })
                    .collect()
            })
            .collect();
        Self { lamps, walls, blocks, near, grid }
    }

    /// Whether any light falls between `min` and `max` (x, z).
    pub fn touches(&self, min: Vec2, max: Vec2) -> bool {
        cells(min, max).any(|c| self.grid.get(&c).is_some_and(|c| !c.lamps.is_empty() || !c.walls.is_empty()))
    }

    /// Whether a house stands between lamp `k` and the ground at `to`.
    fn shaded(&self, k: usize, to: Vec2) -> bool {
        let from = self.lamps[k].at;
        self.near[k].iter().any(|&b| self.blocks[b as usize].blocks(from, to))
    }

    /// The warm light falling on the ground at `p` (x, z), linear, 1 under a lamp post; black far
    /// from every light.
    pub fn at(&self, p: Vec2) -> [f32; 3] {
        let Some(cell) = self.grid.get(&((p.x / CELL).floor() as i32, (p.y / CELL).floor() as i32)) else {
            return [0.0; 3];
        };
        let mut sum = [0.0f32; 3];
        let mut add = |c: [f32; 3], e: f32| {
            for i in 0..3 {
                sum[i] += c[i] * e;
            }
        };
        for &k in &cell.lamps {
            let l = &self.lamps[k as usize];
            let e = lamp_light(l, p);
            if e > 1e-3 && !self.shaded(k as usize, p) {
                add(l.colour, e);
            }
        }
        for &k in &cell.walls {
            add(ROOM_LIGHT, wall_light(&self.walls[k as usize], p));
        }
        sum
    }
}

/// How bright the glow is, for white ground right under a lamp post (emissive is not scaled by the
/// camera's exposure, only by the blue hour's grading, `camera::BLUE_HOUR_EXPOSURE`, which takes
/// it down by about five: in the picture the pool under a lamp comes out at about 2, the snow in
/// the mountain's shadow at about 0.5).
pub const GLOW: f32 = 10.0;

/// The village's lights, when it is dressed for the holidays (none in summer, or in the ray
/// tracer: see the module's notes, and `terrain_render`).
pub fn lights() -> Option<&'static Lights> {
    static LIGHTS: OnceLock<Option<Lights>> = OnceLock::new();
    // `SIM001_GLOW=0` leaves it out, to compare.
    let on = || crate::festive::festive() && std::env::var("SIM001_GLOW").map_or(true, |v| v != "0");
    LIGHTS.get_or_init(|| on().then(gather)).as_ref()
}

/// The lights of the dressed village: the lamp posts, the lamps along the walks, the market's huts,
/// the square's tree, the barns' lanterns and every house's lit walls.
fn gather() -> Lights {
    let mut lamps = vec![];
    for (foot, _) in crate::festive::lamp_posts() {
        lamps.push(Lamp {
            at: foot.xz(),
            high: crate::festive::LAMP_HEIGHT,
            power: 1.0,
            reach: 18.0,
            colour: LAMP_LIGHT,
        });
    }
    if let Some(v) = visualization_world::village::village() {
        for b in crate::streetscape::bollards(v) {
            lamps.push(Lamp { at: b.xz(), high: 1.0, power: 0.7, reach: 5.0, colour: LAMP_LIGHT });
        }
        for i in crate::furniture::layout(v).iter().filter(|i| i.what == crate::furniture::What::Stall) {
            // A hut's open front, lit inside.
            let front = Vec2::new(i.yaw.sin(), i.yaw.cos());
            lamps.push(Lamp {
                at: i.at.xz() + front * (i.half.y + 0.3),
                high: 1.6,
                power: 0.9,
                reach: 8.0,
                colour: ROOM_LIGHT,
            });
        }
    }
    // The station's lamps along its platform and its lantern by the door.
    if let Some(r) = visualization_world::railway::railway() {
        for l in crate::railway::station_lamps(r) {
            let high = l.y - crate::terrain::ground_height(l.x, l.z);
            lamps.push(Lamp { at: l.xz(), high, power: 0.9, reach: 14.0, colour: LAMP_LIGHT });
        }
    }
    // The ski area's floodlights: warm-white pools down the lit runs, and down the lower half of
    // the town's piste, in front of its masts.
    lamps.extend(crate::piste::runs::glow_lamps());
    if let Some(v) = visualization_world::village::village() {
        let (top, foot) = v.piste;
        let right = (foot - top).normalize().perp();
        let down = (foot - top).normalize();
        for mast in crate::piste::floodlights() {
            // Each mast's two lamps light the run up and down from it.
            for along in [-19.0, 19.0] {
                lamps.push(Lamp {
                    at: mast.xz() + right * 14.0 + down * along,
                    high: 14.0,
                    power: 0.38,
                    reach: 36.0,
                    colour: crate::piste::runs::FLOOD_LIGHT,
                });
            }
        }
    }
    let tree = crate::festive::tree_foot();
    lamps.push(Lamp { at: tree.xz(), high: 7.0, power: 0.8, reach: 20.0, colour: LAMP_LIGHT });
    if let Some(o) = visualization_world::farms::outskirts() {
        use visualization_world::farms::Kind;
        for s in o.sheds.iter().filter(|s| matches!(s.kind, Kind::Barn | Kind::Chapel)) {
            let at = crate::outskirts::barn_lantern(s);
            let high = at.y - crate::terrain::ground_height(at.x, at.z);
            lamps.push(Lamp { at: at.xz(), high, power: 0.6, reach: 8.0, colour: LAMP_LIGHT });
        }
    }
    let mut walls = vec![];
    let mut blocks = vec![];
    for b in crate::terrain::buildings() {
        let half = b.size.xz() / 2.0;
        let block = Block { center: b.center.xz(), half, yaw: b.yaw };
        blocks.push(block);
        if crate::clubhouse::is_it(&b) {
            walls.extend(walls_of(&block, 0.35));
        }
        if matches!(b.roof, crate::terrain::Roof::Other) {
            continue;
        }
        let power = if b.look == crate::terrain::Look::Lodge { 0.45 } else { 0.32 };
        walls.extend(walls_of(&block, power * lit_share(&b) / TYPICAL_LIT));
    }
    Lights::new(lamps, walls, blocks)
}

/// The share of a house's windows lit at dusk, about this on the average house.
const TYPICAL_LIT: f32 = 0.55;

/// The share of house `b`'s windows whose rooms are lit at dusk, as its facade is dressed
/// (`facade`): a house with most rooms dark throws less light on the snow round it.
pub fn lit_share(b: &crate::terrain::Building) -> f32 {
    let pitch = match b.roof {
        crate::terrain::Roof::Gable(p) => p,
        _ => crate::building::PITCH,
    };
    let seed = crate::facade::house_seed(b.center);
    let h = crate::building::house_dressed(b.size, pitch, b.look, false, seed);
    let windows = h.cells.iter().filter(|c| c.kind.window()).count();
    let lit = h.cells.iter().filter(|c| c.kind.lit()).count();
    if windows == 0 { 0.0 } else { lit as f32 / windows as f32 }
}

/// A house's four lit walls, each shining out.
fn walls_of(b: &Block, power: f32) -> [Wall; 4] {
    let c = b.corners();
    std::array::from_fn(|k| {
        let (a, e) = (c[k], c[(k + 1) % 4]);
        let mid = (a + e) / 2.0;
        Wall {
            a,
            b: e,
            out: (mid - b.center).normalize_or_zero().project_onto((e - a).perp()).normalize_or_zero(),
            power,
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lamp(at: Vec2) -> Lamp {
        Lamp { at, high: 4.4, power: 1.0, reach: 18.0, colour: [1.0; 3] }
    }

    #[test]
    fn a_lamp_lights_the_ground_under_it_and_fades_with_distance() {
        let l = lamp(Vec2::ZERO);
        assert!((lamp_light(&l, Vec2::ZERO) - 1.0).abs() < 1e-5, "full light right under a lamp");
        let mut last = 1.0;
        for d in [2.0, 4.0, 8.0, 12.0, 16.0] {
            let e = lamp_light(&l, Vec2::new(d, 0.0));
            assert!(e < last && e > 0.0, "light {e} at {d} m");
            last = e;
        }
        assert_eq!(lamp_light(&l, Vec2::new(18.5, 0.0)), 0.0, "nothing past the lamp's reach");
        assert!(lamp_light(&l, Vec2::new(4.4, 0.0)) > 0.3, "a wide pool, not a spot");
    }

    #[test]
    fn a_lit_wall_lights_a_strip_in_front_and_nothing_behind() {
        let w = Wall { a: Vec2::ZERO, b: Vec2::new(10.0, 0.0), out: Vec2::Y, power: 0.3 };
        assert_eq!(wall_light(&w, Vec2::new(5.0, -1.0)), 0.0, "behind the wall (indoors)");
        let peak = wall_light(&w, Vec2::new(5.0, WALL_PEAK));
        assert!((peak - 0.3).abs() < 1e-5);
        assert!(wall_light(&w, Vec2::new(5.0, 0.3)) < peak, "dimmer at the wall's foot");
        assert!(wall_light(&w, Vec2::new(5.0, 4.0)) < peak);
        assert_eq!(wall_light(&w, Vec2::new(5.0, 7.0)), 0.0, "gone a few metres out");
        assert_eq!(wall_light(&w, Vec2::new(12.0, 1.5)), 0.0, "gone past the wall's end");
    }

    #[test]
    fn the_lights_add_up_and_are_black_far_away() {
        let lights = Lights::new(vec![lamp(Vec2::ZERO), lamp(Vec2::new(10.0, 0.0))], vec![], vec![]);
        let mid = lights.at(Vec2::new(5.0, 0.0))[0];
        assert!((mid - 2.0 * lamp_light(&lamp(Vec2::ZERO), Vec2::new(5.0, 0.0))).abs() < 1e-5, "both lamps");
        assert_eq!(lights.at(Vec2::new(200.0, 50.0)), [0.0; 3]);
        assert!(lights.touches(Vec2::new(-5.0, -5.0), Vec2::new(5.0, 5.0)));
        assert!(!lights.touches(Vec2::new(100.0, 100.0), Vec2::new(150.0, 150.0)));
    }

    #[test]
    fn a_house_stops_a_lamps_light() {
        let house = Block { center: Vec2::new(8.0, 0.0), half: Vec2::new(2.0, 4.0), yaw: 0.6 };
        let lights = Lights::new(vec![lamp(Vec2::ZERO)], vec![], vec![house]);
        assert!(lights.at(Vec2::new(-4.0, 0.0))[0] > 0.0, "the street side is lit");
        assert_eq!(lights.at(Vec2::new(13.0, 0.0))[0], 0.0, "the garden behind the house is dark");
        assert!(lights.at(Vec2::new(0.0, 9.0))[0] > 0.0, "beside the house is lit");
    }

    #[test]
    fn a_houses_walls_shine_outwards() {
        let b = Block { center: Vec2::new(3.0, -2.0), half: Vec2::new(5.0, 3.0), yaw: 0.4 };
        for w in walls_of(&b, 0.3) {
            let mid = (w.a + w.b) / 2.0;
            assert!((mid + w.out * 2.0).distance(b.center) > mid.distance(b.center), "{w:?} shines in");
            assert!(w.out.dot(w.b - w.a).abs() < 1e-4);
        }
    }

    /// The light on the snow round a house follows its windows: about the typical share of them
    /// lit on the average house, more round a house with most rooms lit, none round a dark one.
    #[test]
    fn a_houses_light_on_the_snow_follows_its_lit_windows() {
        let shares: Vec<f32> = crate::terrain::buildings()
            .iter()
            .filter(|b| b.look != crate::terrain::Look::Plain && !matches!(b.roof, crate::terrain::Roof::Other))
            .map(lit_share)
            .collect();
        assert!(shares.len() > 50, "{} houses", shares.len());
        let mean = shares.iter().sum::<f32>() / shares.len() as f32;
        assert!((mean - TYPICAL_LIT).abs() < 0.1, "on average {mean:.2} of the windows are lit");
        let (lo, hi) = shares.iter().fold((1.0f32, 0.0f32), |(a, b), s| (a.min(*s), b.max(*s)));
        assert!(hi - lo > 0.3, "every house about as lit: {lo:.2} to {hi:.2}");
    }

    #[test]
    fn no_glow_in_summer() {
        // The tests run in the summer valley (no scene chosen).
        assert!(lights().is_none());
    }
}
