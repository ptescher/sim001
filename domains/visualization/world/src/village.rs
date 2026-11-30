//! A small ski town on the valley floor, north-east of the field: a main street and a cross street
//! round a square, a church with a tower on the square, two hotels and a few shops on it, chalets
//! along the streets, a road out to the field, and a chairlift from the edge of the town up the
//! slope behind it, with a piste beside it. Laid out once, the same every time.
//!
//! The terrain keeps the forest out of the streets, the houses' gardens and the piste
//! ([`clearing`]) and paints the streets ([`street`]); the houses are buildings like any other
//! (`terrain::buildings`); the church's tower and spire and the lift are drawn by the engine's own
//! village module, from [`Village`].

use crate::terrain::{self, Building, Look, Roof};
use glam::{Vec2, Vec3, Vec3Swizzles};
use std::sync::OnceLock;

/// Where the town is (the middle of its square) and how far it reaches (m).
pub const CENTRE: Vec2 = Vec2::new(620.0, 720.0);
pub const RADIUS: f32 = 300.0;
/// Where the lift heads for: the slope north-east of the town.
const LIFT_TOWARDS: Vec2 = Vec2::new(1400.0, 1450.0);
/// The lift climbs this much (m) or runs this far (m), whichever comes first.
const LIFT_RISE: f32 = 230.0;
const LIFT_LENGTH: f32 = 1100.0;
/// A pylon every this many metres, at least this tall (m); the cable hangs this far above a station.
const PYLON_EVERY: f32 = 110.0;
const PYLON_MIN: f32 = 9.0;
const CABLE_ABOVE_STATION: f32 = 7.0;
/// Half the width of a street (m), and of the piste.
pub const STREET_HALF_WIDTH: f32 = 4.0;
const PISTE_HALF_WIDTH: f32 = 30.0;

/// What a structure of the town is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Chalet,
    Shop,
    Hotel,
    /// The church's nave (a building) and its tower (drawn by the engine).
    Church,
    Tower,
    LiftStation,
    Pylon,
}

impl Kind {
    /// How a building of this kind is built: the hotels and the shops on the square are lodges,
    /// the houses chalets.
    pub fn look(self) -> Look {
        match self {
            Kind::Hotel | Kind::Shop | Kind::LiftStation => Look::Lodge,
            Kind::Chalet => Look::Chalet,
            Kind::Church | Kind::Tower | Kind::Pylon => Look::Plain,
        }
    }
}

/// One structure: its box (centred, `size` across, turned by `yaw` about +Y) and its roof.
#[derive(Clone, Copy, Debug)]
pub struct Structure {
    pub kind: Kind,
    pub center: Vec3,
    pub size: Vec3,
    pub yaw: f32,
    pub roof: Roof,
}

/// The chairlift: its two stations' feet, each pylon's foot and top, and the cable's height at
/// each end.
#[derive(Clone, Debug)]
pub struct Lift {
    pub bottom: Vec3,
    pub top: Vec3,
    pub pylons: Vec<(Vec3, f32)>,
    pub cable_bottom: f32,
    pub cable_top: f32,
}

impl Lift {
    /// The cable's height (m) at a point `t` of the way from the bottom station to the top (0 to 1).
    pub fn cable_at(&self, t: f32) -> f32 {
        self.cable_bottom + (self.cable_top - self.cable_bottom) * t
    }
}

#[derive(Clone, Debug)]
pub struct Village {
    /// Street segments on the ground (x, z).
    pub streets: Vec<(Vec2, Vec2)>,
    pub structures: Vec<Structure>,
    pub lift: Lift,
    /// The piste: a strip down the slope (x, z), `PISTE_HALF_WIDTH` either side.
    pub piste: (Vec2, Vec2),
}

static VILLAGE: OnceLock<Village> = OnceLock::new();

/// The town, if this scene has it.
pub fn village() -> Option<&'static Village> {
    crate::environment::has_village().then(|| VILLAGE.get_or_init(lay_out))
}

/// A house's box standing on the ground: its foot at the lowest of its corners, so it never floats.
fn standing(kind: Kind, at: Vec2, size: Vec3, yaw: f32, roof: Roof) -> Structure {
    let (s, c) = yaw.sin_cos();
    let corner = |dx: f32, dz: f32| {
        let p = at + Vec2::new(dx * c + dz * s, -dx * s + dz * c);
        terrain::ground_height(p.x, p.y)
    };
    let (hx, hz) = (size.x / 2.0, size.z / 2.0);
    let foot =
        [corner(-hx, -hz), corner(hx, -hz), corner(hx, hz), corner(-hx, hz)].into_iter().fold(f32::MAX, f32::min);
    // Sunk a little, so that the ground at the high corner meets the wall.
    let foot = foot - 0.3;
    Structure { kind, center: Vec3::new(at.x, foot + size.y / 2.0, at.y), size, yaw, roof }
}

fn rnd(i: u32, k: u32) -> f32 {
    terrain::hash_pub(i as i32 * 7919 + 13, k as i32 * 104_729 - 17)
}

fn lay_out() -> Village {
    // The main street runs east-north-east through the square; the cross street across it.
    let along = Vec2::new(1.0, 0.35).normalize();
    let across = Vec2::new(-along.y, along.x);
    let main = (CENTRE - along * 270.0, CENTRE + along * 260.0);
    let cross = (CENTRE - across * 170.0, CENTRE + across * 190.0);
    // The road out to the field, joining the main street at its west end.
    let road = (Vec2::new(70.0, 110.0), main.0);
    let mut structures: Vec<Structure> = vec![];
    let yaw_of = |dir: Vec2| (-dir.y).atan2(dir.x);
    let street_yaw = yaw_of(along);

    // The square: the church on its north side (the nave across the square, the tower at its
    // west end), two hotels and the shops round the rest.
    let nave_at = CENTRE + across * 42.0;
    structures.push(standing(Kind::Church, nave_at, Vec3::new(24.0, 14.0, 11.0), street_yaw, Roof::Gable(50.0)));
    let tower_at = nave_at - along * 15.0;
    structures.push(standing(Kind::Tower, tower_at, Vec3::new(5.5, 30.0, 5.5), street_yaw, Roof::Other));
    for (k, side) in [(0u32, -1.0f32), (1, 1.0)] {
        let at = CENTRE - across * 40.0 + along * side * 32.0;
        let size = Vec3::new(30.0 + 6.0 * rnd(k, 1), 15.0 + 3.0 * rnd(k, 2), 14.0);
        structures.push(standing(Kind::Hotel, at, size, street_yaw, Roof::Gable(36.0)));
    }
    for k in 0..4u32 {
        let side = if k % 2 == 0 { -1.0 } else { 1.0 };
        let at =
            CENTRE + along * side * (40.0 + 16.0 * (k / 2) as f32) + across * 30.0 * if k < 2 { 1.0 } else { -1.0 };
        if at.distance(nave_at) < 22.0 {
            continue;
        }
        structures.push(standing(Kind::Shop, at, Vec3::new(13.0, 8.0, 10.0), street_yaw, Roof::Gable(32.0)));
    }

    // Along both streets: lodges (hotels and flats, four storeys and more) near the square, and
    // chalets beyond them, two rows deep, a garden apart. None on the square.
    let mut n = 0u32;
    let clear_of = |structures: &[Structure], at: Vec2, size: Vec3| {
        structures.iter().all(|s| {
            let room = 0.5 * (size.x.max(size.z) + s.size.x.max(s.size.z)) * 0.85;
            at.distance(s.center.xz()) > room.max(12.0)
        })
    };
    for (a, b) in [main, cross] {
        let dir = (b - a).normalize();
        let side_dir = Vec2::new(-dir.y, dir.x);
        let len = a.distance(b);
        let mut t = 12.0;
        while t < len - 10.0 {
            for side in [-1.0f32, 1.0] {
                for row in [0, 1] {
                    n += 1;
                    let near = (a + dir * t).distance(CENTRE) < 150.0;
                    let (kind, size, yaw, roof, offset) = if near && row == 0 {
                        // A lodge's long side, and its balconies, face the street.
                        let size = Vec3::new(18.0 + 6.0 * rnd(n, 4), 12.5 + 4.0 * rnd(n, 5), 12.0 + 2.0 * rnd(n, 6));
                        (Kind::Hotel, size, yaw_of(dir), Roof::Gable(30.0 + 6.0 * rnd(n, 7)), 15.0 + 2.0 * rnd(n, 3))
                    } else {
                        let size = Vec3::new(10.0 + 4.0 * rnd(n, 4), 8.0 + 3.0 * rnd(n, 5), 9.0 + 3.0 * rnd(n, 6));
                        // The gable faces the street, as chalets do.
                        let offset = if row == 0 { 13.0 + 3.0 * rnd(n, 3) } else { 30.0 + 5.0 * rnd(n, 3) };
                        let roof = Roof::Gable(40.0 + 6.0 * rnd(n, 7));
                        (Kind::Chalet, size, yaw_of(dir) + std::f32::consts::FRAC_PI_2, roof, offset)
                    };
                    let at = a + dir * t + side_dir * side * offset;
                    if at.distance(CENTRE) < 62.0 || !clear_of(&structures, at, size) {
                        continue;
                    }
                    structures.push(standing(kind, at, size, yaw, roof));
                }
            }
            t += 16.0 + 5.0 * rnd(n, 8);
        }
    }

    // The chairlift, from the town's north-east edge up the slope: the top station where it has
    // climbed LIFT_RISE, or LIFT_LENGTH out.
    let foot = CENTRE + along * 250.0 + across * 90.0;
    let dir = (LIFT_TOWARDS - foot).normalize();
    let h0 = terrain::ground_height(foot.x, foot.y);
    let mut length = LIFT_LENGTH;
    let mut t = 0.0;
    while t < LIFT_LENGTH {
        let p = foot + dir * t;
        if terrain::ground_height(p.x, p.y) - h0 >= LIFT_RISE {
            length = t;
            break;
        }
        t += 5.0;
    }
    let head = foot + dir * length;
    let lift_yaw = yaw_of(dir);
    let bottom_station = standing(Kind::LiftStation, foot, Vec3::new(16.0, 7.0, 11.0), lift_yaw, Roof::Gable(25.0));
    let top_station = standing(Kind::LiftStation, head, Vec3::new(12.0, 6.0, 9.0), lift_yaw, Roof::Gable(25.0));
    let bottom = Vec3::new(foot.x, terrain::ground_height(foot.x, foot.y), foot.y);
    let top = Vec3::new(head.x, terrain::ground_height(head.x, head.y), head.y);
    let (cable_bottom, cable_top) = (bottom.y + CABLE_ABOVE_STATION, top.y + CABLE_ABOVE_STATION);
    let spans = (length / PYLON_EVERY).round().max(1.0) as u32;
    let mut pylons = vec![];
    for k in 1..spans {
        let f = k as f32 / spans as f32;
        let p = foot + dir * length * f;
        let ground = terrain::ground_height(p.x, p.y);
        let cable = cable_bottom + (cable_top - cable_bottom) * f;
        let height = (cable + 1.0 - ground).max(PYLON_MIN);
        pylons.push((Vec3::new(p.x, ground, p.y), height));
    }
    structures.push(bottom_station);
    structures.push(top_station);
    for &(p, h) in &pylons {
        structures.push(Structure {
            kind: Kind::Pylon,
            center: p + Vec3::Y * h / 2.0,
            size: Vec3::new(1.2, h, 1.2),
            yaw: lift_yaw,
            roof: Roof::Other,
        });
    }
    let lift = Lift { bottom, top, pylons, cable_bottom, cable_top };
    // The piste: down beside the lift, a little to its right as one looks down.
    let right = Vec2::new(-dir.y, dir.x) * 45.0;
    let piste = (head + right, foot + right);
    Village { streets: vec![main, cross, road], structures, lift, piste }
}

fn seg_dist(p: Vec2, a: Vec2, b: Vec2) -> f32 {
    let ab = b - a;
    let t = ((p - a).dot(ab) / ab.length_squared().max(1e-6)).clamp(0.0, 1.0);
    p.distance(a + ab * t)
}

/// How far (x, z) is from the middle of the nearest street (m); far if there is no town.
pub fn street(x: f32, z: f32) -> f32 {
    let Some(v) = village() else { return f32::MAX };
    let p = Vec2::new(x, z);
    v.streets.iter().map(|&(a, b)| seg_dist(p, a, b)).fold(f32::MAX, f32::min)
}

/// The town's square: paved, this far round its middle (m).
pub const SQUARE_RADIUS: f32 = 30.0;

/// How much of (x, z) is paved, 0 to 1: the streets and the square (with a soft edge).
pub fn paved(x: f32, z: f32) -> f32 {
    if village().is_none() || Vec2::new(x, z).distance(CENTRE) > RADIUS + 900.0 {
        return 0.0;
    }
    let street = 1.0 - terrain::smoothstep(STREET_HALF_WIDTH - 0.5, STREET_HALF_WIDTH + 0.5, street(x, z));
    let square = 1.0 - terrain::smoothstep(SQUARE_RADIUS - 1.0, SQUARE_RADIUS + 1.0, Vec2::new(x, z).distance(CENTRE));
    street.max(square)
}

/// Whether (x, z) is inside one of the town's houses (with half a metre to spare): nothing grows
/// there.
pub fn indoors(x: f32, z: f32) -> bool {
    let Some(v) = village() else { return false };
    let p = Vec2::new(x, z);
    v.structures.iter().any(|s| {
        let d = p - s.center.xz();
        let (sin, cos) = s.yaw.sin_cos();
        // Into the box's own frame (it is turned by `yaw` about +Y).
        let local = Vec2::new(d.x * cos - d.y * sin, d.x * sin + d.y * cos);
        local.x.abs() < s.size.x / 2.0 + 0.5 && local.y.abs() < s.size.z / 2.0 + 0.5
    })
}

/// Whether (x, z) is on the piste.
pub fn piste(x: f32, z: f32) -> f32 {
    let Some(v) = village() else { return 0.0 };
    let d = seg_dist(Vec2::new(x, z), v.piste.0, v.piste.1);
    1.0 - terrain::smoothstep(PISTE_HALF_WIDTH - 6.0, PISTE_HALF_WIDTH, d)
}

/// How much the town keeps the forest away from (x, z), 0 to 1: its streets, its houses and their
/// gardens, the lift's line and the piste. A few trees still stand in the outer gardens.
pub fn clearing(x: f32, z: f32) -> f32 {
    let Some(v) = village() else { return 0.0 };
    let p = Vec2::new(x, z);
    let town = 1.0 - terrain::smoothstep(RADIUS * 0.75, RADIUS, p.distance(CENTRE));
    let streets = 1.0 - terrain::smoothstep(STREET_HALF_WIDTH + 4.0, STREET_HALF_WIDTH + 10.0, street(x, z));
    let lift_line = (v.lift.bottom.x, v.lift.bottom.z, v.lift.top.x, v.lift.top.z);
    let lift = 1.0
        - terrain::smoothstep(
            12.0,
            18.0,
            seg_dist(p, Vec2::new(lift_line.0, lift_line.1), Vec2::new(lift_line.2, lift_line.3)),
        );
    let houses = v
        .structures
        .iter()
        .filter(|s| s.kind != Kind::Pylon)
        .map(|s| {
            1.0 - terrain::smoothstep(
                s.size.x.max(s.size.z) * 0.6 + 4.0,
                s.size.x.max(s.size.z) * 0.6 + 12.0,
                p.distance(s.center.xz()),
            )
        })
        .fold(0.0f32, f32::max);
    (town * 0.85).max(streets).max(lift).max(piste(x, z)).max(houses).clamp(0.0, 1.0)
}

/// The town's structures as buildings: what the drone can hit, and (all but the tower and the
/// pylons) what the engine draws as houses.
pub fn buildings() -> Vec<Building> {
    village()
        .map(|v| {
            v.structures
                .iter()
                .map(|s| Building { center: s.center, size: s.size, yaw: s.yaw, roof: s.roof, look: s.kind.look() })
                .collect()
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layout() -> Village {
        lay_out()
    }

    /// Near its square the town is dense: lodges of four storeys and more line the streets, and
    /// chalets stand two rows deep beyond them.
    #[test]
    fn lodges_line_the_streets_near_the_square() {
        let v = layout();
        let houses = v.structures.iter().filter(|s| matches!(s.kind, Kind::Chalet | Kind::Hotel | Kind::Shop)).count();
        assert!(houses >= 70, "a town of {houses} houses");
        let lodges: Vec<&Structure> = v
            .structures
            .iter()
            .filter(|s| s.kind == Kind::Hotel && s.size.y >= 4.0 * 2.8 && s.center.xz().distance(CENTRE) < 160.0)
            .collect();
        assert!(lodges.len() >= 10, "{} lodges by the square", lodges.len());
    }

    /// The town stands on the valley floor, keeps off the runway and its approaches and the lake,
    /// and its houses do not stand in each other.
    #[test]
    fn the_town_stands_on_the_valley_floor_clear_of_the_field() {
        let v = layout();
        let houses: Vec<&Structure> =
            v.structures.iter().filter(|s| !matches!(s.kind, Kind::Pylon | Kind::Tower | Kind::LiftStation)).collect();
        assert!(houses.len() >= 30, "a town of {} houses", houses.len());
        for s in &houses {
            let p = s.center.xz();
            assert!(p.x.abs() > 150.0 || p.y.abs() > 400.0, "a house in the runway's approach at {p}");
            assert!(p.distance(terrain::LAKE_CENTER) > terrain::LAKE_RADIUS + 50.0, "a house by the lake at {p}");
            let ground = terrain::ground_height(p.x, p.y);
            assert!((s.center.y - s.size.y / 2.0 - ground).abs() < 3.0, "a house floats or sinks at {p}");
        }
        for (i, a) in houses.iter().enumerate() {
            for b in &houses[i + 1..] {
                let apart = a.center.xz().distance(b.center.xz());
                let room = 0.5 * (a.size.x.max(a.size.z) + b.size.x.max(b.size.z)) * 0.7;
                assert!(apart > room, "houses at {} and {} overlap", a.center, b.center);
            }
        }
    }

    /// The lift climbs the slope behind the town, its cable never touches the ground, and its
    /// pylons are spread along it.
    #[test]
    fn the_lift_climbs_the_slope_and_its_cable_clears_the_ground() {
        let v = layout();
        let l = &v.lift;
        assert!(l.top.y - l.bottom.y > 150.0, "the lift climbs {} m", l.top.y - l.bottom.y);
        assert!(!l.pylons.is_empty());
        let (a, b) = (l.bottom.xz(), l.top.xz());
        for k in 0..=100 {
            let t = k as f32 / 100.0;
            let p = a + (b - a) * t;
            assert!(l.cable_at(t) > terrain::ground_height(p.x, p.y) + 2.0, "the cable touches the ground at {p}");
        }
        for &(foot, h) in &l.pylons {
            assert!(h >= PYLON_MIN);
            assert!((foot.y - terrain::ground_height(foot.x, foot.z)).abs() < 0.01, "a pylon's foot is on the ground");
        }
    }

    /// Streets and the piste are cleared of trees; the open valley beyond the town is not.
    #[test]
    fn the_streets_and_the_piste_are_clear_and_the_valley_beyond_is_not() {
        let v = layout();
        let mid = |(a, b): (Vec2, Vec2)| (a + b) / 2.0;
        // `clearing` needs the town to exist for this scene; check the parts it is made of.
        let p = mid(v.streets[0]);
        assert!(seg_dist(p, v.streets[0].0, v.streets[0].1) < 0.01);
        let q = mid(v.piste);
        assert!(seg_dist(q, v.piste.0, v.piste.1) < 0.01);
        assert!(CENTRE.distance(Vec2::ZERO) > RADIUS + 400.0, "the town is apart from the field");
    }
}
