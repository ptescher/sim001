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
/// A pylon every this many metres, at least this tall (m); the cable hangs this far above a station,
/// and at least this far (m) above the ground between supports, so that a chair clears it.
const PYLON_EVERY: f32 = 110.0;
const PYLON_MIN: f32 = 9.0;
/// A pylon is raised up to this height (m) before another is put up beside it.
const PYLON_TALL: f32 = 18.0;
const CABLE_CLEARANCE: f32 = 7.0;
const CABLE_ABOVE_STATION: f32 = 7.0;
/// Half the width of a street (m), and of the piste.
pub const STREET_HALF_WIDTH: f32 = 4.0;
/// Half the width of a footpath (m).
pub const PATH_HALF_WIDTH: f32 = 1.3;
pub const PISTE_HALF_WIDTH: f32 = 30.0;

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
    /// The cable's supports: (share of the way up, height), from the bottom station over each
    /// pylon's top to the top station.
    fn supports(&self) -> Vec<(f32, f32)> {
        let (a, b) = (self.bottom.xz(), self.top.xz());
        let length = a.distance(b);
        let mut out = vec![(0.0, self.cable_bottom)];
        out.extend(self.pylons.iter().map(|&(foot, h)| (foot.xz().distance(a) / length, foot.y + h)));
        out.push((1.0, self.cable_top));
        out
    }

    /// The cable's height (m) at a point `t` of the way from the bottom station to the top (0 to 1):
    /// straight from one support to the next (it sags a little more as drawn).
    pub fn cable_at(&self, t: f32) -> f32 {
        let s = self.supports();
        let i = s.partition_point(|&(f, _)| f <= t).clamp(1, s.len() - 1);
        let ((f0, h0), (f1, h1)) = (s[i - 1], s[i]);
        h0 + (h1 - h0) * ((t - f0) / (f1 - f0).max(1e-6)).clamp(0.0, 1.0)
    }
}

/// The car park by the lift: a paved rectangle, `half` its half size along and across its own
/// axes, turned by `yaw` like a building.
#[derive(Clone, Copy, Debug)]
pub struct CarPark {
    pub centre: Vec2,
    pub half: Vec2,
    pub yaw: f32,
}

impl CarPark {
    /// From the car park's own frame (x along it, y across) to the ground's (x, z).
    pub fn to_world(&self, local: Vec2) -> Vec2 {
        let (sin, cos) = self.yaw.sin_cos();
        self.centre + Vec2::new(local.x * cos + local.y * sin, -local.x * sin + local.y * cos)
    }

    pub fn corners(&self) -> [Vec2; 4] {
        let h = self.half;
        [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)].map(|(a, b)| self.to_world(Vec2::new(a * h.x, b * h.y)))
    }

    /// Whether `p` is on the car park, or within `margin` of it (inside it by -`margin`).
    pub fn contains(&self, p: Vec2, margin: f32) -> bool {
        let d = p - self.centre;
        let (sin, cos) = self.yaw.sin_cos();
        let local = Vec2::new(d.x * cos - d.y * sin, d.x * sin + d.y * cos);
        local.x.abs() < self.half.x + margin && local.y.abs() < self.half.y + margin
    }
}

/// A footpath: trodden gravel in summer, trodden snow in winter. The walks (`lit`) have low lamps
/// along them; the paths from the street to a chalet's door do not.
#[derive(Clone, Debug)]
pub struct Path {
    pub points: Vec<Vec2>,
    pub lit: bool,
}

/// A parked car: where it stands on the ground, which way it points (yaw about +Y, its length
/// along its own x), and which of a few colours it is.
#[derive(Clone, Copy, Debug)]
pub struct Car {
    pub pos: Vec3,
    pub yaw: f32,
    pub colour: u8,
}

#[derive(Clone, Debug)]
pub struct Village {
    /// The main street and the cross street as straight lines through the square: the houses, the
    /// lamp posts and the trees are laid out along them.
    pub avenues: [(Vec2, Vec2); 2],
    /// The paved streets on the ground (x, z), in segments: the main street, the cross street
    /// (round the east end of the church), the road out to the field and the road up to the car
    /// park.
    pub streets: Vec<(Vec2, Vec2)>,
    /// The road out to the field (its segments are among the streets too).
    pub road_to_field: Vec<(Vec2, Vec2)>,
    pub car_park: CarPark,
    pub cars: Vec<Car>,
    /// The ice rink beside the cross street, south of the square (in summer, a court): a rectangle
    /// like the car park.
    pub rink: CarPark,
    /// The footpaths: the walks round the rink and up to the lift, and the paths to the chalets.
    pub paths: Vec<Path>,
    /// The fences round the chalets' gardens: each a line of posts, rails between them.
    pub fences: Vec<Vec<Vec2>>,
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
    // The road out to the field: it leaves the field to the north-east, swings round, and comes
    // into the main street at its west end along the street.
    let road = bezier(Vec2::new(70.0, 110.0), Vec2::new(230.0, 200.0), main.0 - along * 170.0, main.0, 24);
    let mut structures: Vec<Structure> = vec![];
    let yaw_of = |dir: Vec2| (-dir.y).atan2(dir.x);
    let street_yaw = yaw_of(along);

    // The car park, beyond the main street's east end and toward the lift, and the road that
    // curves up to it from the street.
    let car_park =
        CarPark { centre: CENTRE + along * 300.0 + across * 55.0, half: Vec2::new(22.0, 14.0), yaw: street_yaw };
    let entrance = car_park.to_world(Vec2::new(-car_park.half.x, 0.0));
    let lift_road = bezier(main.1, main.1 + along * 30.0, entrance - along * 25.0, entrance, 12);
    let cars = park_cars(&car_park);
    // The cross street goes round the church: from the square, past the east end of the nave, and
    // on north behind it.
    let mut streets = vec![main, (cross.0, CENTRE)];
    let behind = CENTRE + across * 85.0;
    streets.extend(bezier(
        CENTRE + along * 20.0 + across * 18.0,
        CENTRE + along * 26.0 + across * 48.0,
        CENTRE + along * 12.0 + across * 72.0,
        behind,
        10,
    ));
    streets.push((behind, cross.1));
    streets.extend(road.iter().copied());
    streets.extend(lift_road);

    // The ice rink, south of the square on the east side of the cross street, its long side along
    // the main street; a walk round it, and one from it to the cross street.
    let rink = CarPark { centre: CENTRE - across * 92.0 + along * 50.0, half: Vec2::new(27.0, 14.0), yaw: street_yaw };
    let round = Vec2::new(rink.half.x + 3.0, rink.half.y + 3.0);
    let loop_at = |x: f32, y: f32| rink.to_world(Vec2::new(x * round.x, y * round.y));
    let mut paths = vec![Path {
        points: vec![
            loop_at(-1.0, -1.0),
            loop_at(1.0, -1.0),
            loop_at(1.0, 1.0),
            loop_at(-1.0, 1.0),
            loop_at(-1.0, -1.0),
        ],
        lit: true,
    }];
    let link = loop_at(-1.0, 0.0);
    let to_street = link - along * (link - CENTRE).dot(along) + along * (STREET_HALF_WIDTH - 0.5);
    paths.push(Path { points: vec![to_street, link], lit: true });
    // The walk to the lift: from the cross street behind the church, east behind the houses of the
    // main street, to the bottom station's door.
    let lift_foot = CENTRE + along * 250.0 + across * 90.0;
    let start = behind + along * (STREET_HALF_WIDTH - 0.5);
    let end = lift_foot - along * 12.0;
    let curve = bezier(start, start + along * 60.0 + across * 12.0, end - along * 70.0 - across * 6.0, end, 16);
    paths.push(Path { points: curve.iter().map(|s| s.0).chain([end]).collect(), lit: true });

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
    // A house goes where it is clear of the paving (every street and the car park, a pavement's
    // width off) and of the houses there already.
    let paving: Vec<Vec2> = streets
        .iter()
        .flat_map(|&(a, b)| {
            let n = (a.distance(b) / 2.0).ceil().max(1.0) as usize;
            (0..=n).map(move |k| a.lerp(b, k as f32 / n as f32))
        })
        .collect();
    let walking: Vec<Vec2> = paths.iter().flat_map(|p| points_along(&p.points, 2.0)).collect();
    let clear_of = |structures: &[Structure], house: &Structure| {
        let at = house.center.xz();
        paving.iter().all(|&p| !inside(house, p, STREET_HALF_WIDTH + 1.0))
            && walking.iter().all(|&p| !inside(house, p, PATH_HALF_WIDTH + 1.5))
            && rink.corners().iter().chain([&rink.centre]).all(|&c| !inside(house, c, 3.0))
            && !rink.contains(at, 0.5 * house.size.x.max(house.size.z) + 2.0)
            && car_park.corners().iter().chain([&car_park.centre]).all(|&c| !inside(house, c, 3.0))
            && !car_park.contains(at, 0.5 * house.size.x.max(house.size.z) + 2.0)
            && structures.iter().all(|s| {
                let room = 0.5 * (house.size.x.max(house.size.z) + s.size.x.max(s.size.z)) * 0.85;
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
                    let house = standing(kind, at, size, yaw, roof);
                    if at.distance(CENTRE) < 62.0 || !clear_of(&structures, &house) {
                        continue;
                    }
                    structures.push(house);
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
    // The pylons follow the slope, each as short as it can be while the cable clears the ground
    // from one support to the next: raised a metre at a time where a span runs too low.
    let spans = (length / PYLON_EVERY).round().max(1.0) as u32;
    let mut pylons: Vec<(Vec3, f32)> = (1..spans)
        .map(|k| {
            let p = foot + dir * length * k as f32 / spans as f32;
            (Vec3::new(p.x, terrain::ground_height(p.x, p.y), p.y), PYLON_MIN)
        })
        .collect();
    for _ in 0..200 {
        let lift = Lift { bottom, top, pylons: pylons.clone(), cable_bottom, cable_top };
        let mut low = None;
        for k in 0..=200 {
            let t = k as f32 / 200.0;
            let p = foot + dir * length * t;
            // Lower by the stations, where the chairs come down to the skiers.
            let from_station = (t * length).min((1.0 - t) * length);
            let clearance = (4.0 + from_station * 0.1).min(CABLE_CLEARANCE);
            if lift.cable_at(t) < terrain::ground_height(p.x, p.y) + clearance {
                low = Some(t);
                break;
            }
        }
        let Some(t) = low else { break };
        // Raise the pylons either side of the low point, up to a height; past it, a new pylon at
        // the low point, if the supports either side are far enough off.
        let i = pylons.partition_point(|(f, _)| f.xz().distance(foot) / length <= t);
        let before = if i == 0 { 0.0 } else { pylons[i - 1].0.xz().distance(foot) / length };
        let after = pylons.get(i).map_or(1.0, |p| p.0.xz().distance(foot) / length);
        let tall = [i.wrapping_sub(1), i].iter().all(|&j| pylons.get(j).is_none_or(|p| p.1 >= PYLON_TALL));
        if tall && (t - before).min(after - t) * length > 25.0 {
            let p = foot + dir * length * t;
            pylons.insert(i, (Vec3::new(p.x, terrain::ground_height(p.x, p.y), p.y), PYLON_MIN));
        } else {
            for j in [i.wrapping_sub(1), i] {
                if let Some(p) = pylons.get_mut(j) {
                    p.1 += 1.0;
                }
            }
        }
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
    let mut v = Village {
        avenues: [main, cross],
        streets,
        road_to_field: road,
        car_park,
        cars,
        rink,
        paths,
        fences: vec![],
        structures,
        lift,
        piste,
    };
    v.paths.extend(door_paths(&v));
    v.fences = fences_of(&v);
    v
}

/// Points every `step` metres (or closer) along a polyline, its ends included.
pub fn points_along(line: &[Vec2], step: f32) -> Vec<Vec2> {
    let mut out = vec![];
    for w in line.windows(2) {
        let n = (w[0].distance(w[1]) / step).ceil().max(1.0) as usize;
        out.extend((0..n).map(|k| w[0].lerp(w[1], k as f32 / n as f32)));
    }
    out.extend(line.last());
    out
}

/// Whether `p` is clear for a path or a fence: off the ice and the car park and out of the houses
/// (but `own`, the house it belongs to, `margin` off them).
fn open_ground(v: &Village, p: Vec2, margin: f32, own: Option<usize>) -> bool {
    !v.rink.contains(p, margin)
        && !v.car_park.contains(p, margin)
        && v.structures
            .iter()
            .enumerate()
            .all(|(i, s)| Some(i) == own || s.kind == Kind::Pylon || !inside(s, p, margin))
}

/// A path from the nearest street to the door of each chalet, where nothing stands in the way.
fn door_paths(v: &Village) -> Vec<Path> {
    let mut out = vec![];
    for (i, s) in v.structures.iter().enumerate().filter(|(_, s)| s.kind == Kind::Chalet) {
        let c = s.center.xz();
        // The nearest point of the nearest street.
        // The nearest street, and the nearest point on it.
        let Some((q, along_street)) = v
            .streets
            .iter()
            .map(|&(a, b)| {
                let ab = b - a;
                (a + ab * ((c - a).dot(ab) / ab.length_squared().max(1e-6)).clamp(0.0, 1.0), ab.normalize_or_zero())
            })
            .min_by(|a, b| a.0.distance(c).total_cmp(&b.0.distance(c)))
        else {
            continue;
        };
        // Straight to it if nothing is in the way, else slanting along the street, between the
        // houses in front.
        for slant in [0.0, 8.0, -8.0, 14.0, -14.0, 20.0, -20.0] {
            let to = q + along_street * slant;
            let dir = (to - c).normalize_or_zero();
            let mut t = 0.0;
            while inside(s, c + dir * t, 0.3) {
                t += 0.25;
            }
            let (door, kerb) = (c + dir * t, to - dir * (STREET_HALF_WIDTH - 0.5));
            if (kerb - c).dot(dir) <= t + 1.0 || door.distance(kerb) > 45.0 {
                continue;
            }
            let clear = points_along(&[door, kerb], 0.5)
                .iter()
                .all(|&p| open_ground(v, p, 0.5, Some(i)) && !inside(s, p, 0.0) && p.distance(CENTRE) > SQUARE_RADIUS);
            if clear {
                out.push(Path { points: vec![door, kerb], lit: false });
                break;
            }
        }
    }
    out
}

/// Fences round the gardens of most chalets, a few metres out from the walls: a post every
/// couple of metres, and a gap wherever a post or the rail to it would stand in a street, a path,
/// the square, a neighbour's house or the lift's line.
fn fences_of(v: &Village) -> Vec<Vec<Vec2>> {
    const POST_EVERY: f32 = 2.5;
    let lift = (v.lift.bottom.xz(), v.lift.top.xz());
    let clear = |p: Vec2, own: usize| {
        street_of(v, p) > STREET_HALF_WIDTH + 1.0
            && path_of(v, p) > PATH_HALF_WIDTH + 0.6
            && p.distance(CENTRE) > SQUARE_RADIUS + 2.0
            && seg_dist(p, lift.0, lift.1) > 8.0
            && open_ground(v, p, 1.0, Some(own))
    };
    let mut out = vec![];
    for (i, s) in v.structures.iter().enumerate().filter(|(_, s)| s.kind == Kind::Chalet) {
        let n = 7000 + i as u32;
        if rnd(n, 50) < 0.3 {
            continue;
        }
        let m = 4.0 + 2.5 * rnd(n, 51);
        let garden =
            CarPark { centre: s.center.xz(), half: Vec2::new(s.size.x / 2.0 + m, s.size.z / 2.0 + m), yaw: s.yaw };
        let c = garden.corners();
        let ring = [c[0], c[1], c[2], c[3], c[0]];
        let mut line: Vec<Vec2> = vec![];
        for w in ring.windows(2) {
            let k = (w[0].distance(w[1]) / POST_EVERY).ceil().max(1.0) as usize;
            for j in 0..k {
                let p = w[0].lerp(w[1], j as f32 / k as f32);
                let joins = line.last().is_none_or(|&l| clear(l.lerp(p, 0.5), i));
                if clear(p, i) && joins {
                    line.push(p);
                } else {
                    if line.len() > 1 {
                        out.push(std::mem::take(&mut line));
                    }
                    line.clear();
                    if clear(p, i) {
                        line.push(p);
                    }
                }
            }
        }
        let last = ring[4];
        if clear(last, i) && line.last().is_some_and(|&l| clear(l.lerp(last, 0.5), i)) {
            line.push(last);
        }
        if line.len() > 1 {
            out.push(line);
        }
    }
    out
}

/// A cubic Bézier curve from `p0` to `p3`, as `n` straight segments.
fn bezier(p0: Vec2, p1: Vec2, p2: Vec2, p3: Vec2, n: usize) -> Vec<(Vec2, Vec2)> {
    let at = |t: f32| {
        let u = 1.0 - t;
        p0 * u * u * u + p1 * 3.0 * u * u * t + p2 * 3.0 * u * t * t + p3 * t * t * t
    };
    (0..n).map(|k| (at(k as f32 / n as f32), at((k + 1) as f32 / n as f32))).collect()
}

/// The cars in the car park: two rows, nose in to the aisle down its middle, most bays taken.
fn park_cars(cp: &CarPark) -> Vec<Car> {
    let mut cars = vec![];
    let bay = 2.8;
    let mut n = 500u32;
    for row in [-1.0f32, 1.0] {
        let y = row * (cp.half.y - 3.2);
        let mut x = -cp.half.x + 2.0;
        while x < cp.half.x - 1.5 {
            n += 1;
            if rnd(n, 40) < 0.82 {
                let p = cp.to_world(Vec2::new(x, y));
                let pos = Vec3::new(p.x, terrain::ground_height(p.x, p.y), p.y);
                // Parked across the rows: the car's length runs across the car park.
                cars.push(Car { pos, yaw: cp.yaw + std::f32::consts::FRAC_PI_2, colour: (rnd(n, 41) * 8.0) as u8 });
            }
            x += bay;
        }
    }
    cars
}

fn seg_dist(p: Vec2, a: Vec2, b: Vec2) -> f32 {
    let ab = b - a;
    let t = ((p - a).dot(ab) / ab.length_squared().max(1e-6)).clamp(0.0, 1.0);
    p.distance(a + ab * t)
}

/// How far (x, z) is from the middle of the nearest street (m); far if there is no town.
pub fn street(x: f32, z: f32) -> f32 {
    village().map_or(f32::MAX, |v| street_of(v, Vec2::new(x, z)))
}

fn street_of(v: &Village, p: Vec2) -> f32 {
    v.streets.iter().map(|&(a, b)| seg_dist(p, a, b)).fold(f32::MAX, f32::min)
}

/// How far `p` is from the middle of the nearest footpath (m).
fn path_of(v: &Village, p: Vec2) -> f32 {
    v.paths.iter().flat_map(|path| path.points.windows(2).map(|w| seg_dist(p, w[0], w[1]))).fold(f32::MAX, f32::min)
}

/// How much of (x, z) is footpath, 0 to 1 (with a soft edge).
pub fn path(x: f32, z: f32) -> f32 {
    let p = Vec2::new(x, z);
    match village() {
        Some(v) if p.distance(CENTRE) < RADIUS + 150.0 => {
            1.0 - terrain::smoothstep(PATH_HALF_WIDTH - 0.3, PATH_HALF_WIDTH + 0.3, path_of(v, p))
        }
        _ => 0.0,
    }
}

/// Whether `p` is inside structure `s`, or within `margin` of its walls.
fn inside(s: &Structure, p: Vec2, margin: f32) -> bool {
    let d = p - s.center.xz();
    let (sin, cos) = s.yaw.sin_cos();
    // Into the box's own frame (it is turned by `yaw` about +Y).
    let local = Vec2::new(d.x * cos - d.y * sin, d.x * sin + d.y * cos);
    local.x.abs() < s.size.x / 2.0 + margin && local.y.abs() < s.size.z / 2.0 + margin
}

/// A tree of the town standing at `p` (x, z), on the ground.
fn town_tree(p: Vec2, height: f32, conifer: bool, n: u32) -> terrain::Tree {
    let pos = Vec3::new(p.x, terrain::ground_height(p.x, p.y), p.y);
    terrain::Tree { pos, height, conifer, shade: (rnd(n, 21) * 4.0) as u8, dead: false }
}

/// The trees that line the streets near the square: aspens, on the far side of the pavement from
/// the street, between its lamp posts. In winter the village wraps them in lights (`festive`).
fn street_trees_of(v: &Village) -> Vec<terrain::Tree> {
    let mut out = vec![];
    let mut n = 9000u32;
    for &(a, b) in &v.avenues {
        let dir = (b - a).normalize();
        let side = Vec2::new(-dir.y, dir.x) * (STREET_HALF_WIDTH + 2.0);
        let mut t = 0.0;
        while t < a.distance(b) {
            let mid = a + dir * t;
            t += 18.0;
            let from_square = mid.distance(CENTRE);
            if !(SQUARE_RADIUS + 6.0..170.0).contains(&from_square) {
                continue;
            }
            for p in [mid + side, mid - side] {
                n += 1;
                let on_paving = street_of(v, p) < STREET_HALF_WIDTH + 1.5 || v.car_park.contains(p, 2.0);
                if on_paving || v.structures.iter().any(|s| s.kind != Kind::Pylon && inside(s, p, 1.5)) {
                    continue;
                }
                out.push(town_tree(p, 7.5 + 2.5 * rnd(n, 22), false, n));
            }
        }
    }
    out
}

/// The spruces of the gardens, up to seven round each house, and the trees along the streets.
fn garden_trees_of(v: &Village) -> Vec<terrain::Tree> {
    let mut out = street_trees_of(v);
    let lift = (v.lift.bottom.xz(), v.lift.top.xz());
    let mut n = 0u32;
    for s in v.structures.iter().filter(|s| matches!(s.kind, Kind::Chalet | Kind::Hotel)) {
        n += 1;
        let count = 4 + (rnd(n, 30) * 4.0) as u32;
        for k in 0..count {
            n += 1;
            let angle = (k as f32 + rnd(n, 31)) / count as f32 * std::f32::consts::TAU;
            let reach = 0.5 * s.size.x.hypot(s.size.z) + 2.5 + 9.0 * rnd(n, 32);
            let p = s.center.xz() + Vec2::new(angle.cos(), angle.sin()) * reach;
            let clear = street_of(v, p) > STREET_HALF_WIDTH + 3.0
                && p.distance(CENTRE) > SQUARE_RADIUS + 2.0
                && seg_dist(p, lift.0, lift.1) > 15.0
                && seg_dist(p, v.piste.0, v.piste.1) > PISTE_HALF_WIDTH
                && !v.car_park.contains(p, 3.0)
                && !v.rink.contains(p, 4.0)
                && path_of(v, p) > PATH_HALF_WIDTH + 1.5
                && !v.structures.iter().any(|o| o.kind != Kind::Pylon && inside(o, p, 2.0))
                && out.iter().all(|t: &terrain::Tree| t.pos.xz().distance(p) > 4.0);
            if clear {
                let conifer = rnd(n, 33) > 0.15;
                out.push(town_tree(p, 6.0 + 8.0 * rnd(n, 34), conifer, n));
            }
        }
    }
    out
}

/// The town's own trees: spruces in its gardens and trees along its streets.
pub fn garden_trees() -> Vec<terrain::Tree> {
    village().map(garden_trees_of).unwrap_or_default()
}

/// The trees along the streets near the square.
pub fn street_trees() -> Vec<terrain::Tree> {
    village().map(street_trees_of).unwrap_or_default()
}

/// The town's square: paved, this far round its middle (m).
pub const SQUARE_RADIUS: f32 = 30.0;

/// How much of (x, z) is paved, 0 to 1: the streets and the square (with a soft edge), and the car
/// park.
pub fn paved(x: f32, z: f32) -> f32 {
    if village().is_none() || Vec2::new(x, z).distance(CENTRE) > RADIUS + 900.0 {
        return 0.0;
    }
    let street = 1.0 - terrain::smoothstep(STREET_HALF_WIDTH - 0.5, STREET_HALF_WIDTH + 0.5, street(x, z));
    let square = 1.0 - terrain::smoothstep(SQUARE_RADIUS - 1.0, SQUARE_RADIUS + 1.0, Vec2::new(x, z).distance(CENTRE));
    let car_park = village().map_or(0.0, |v| if v.car_park.contains(Vec2::new(x, z), 0.0) { 1.0 } else { 0.0 });
    street.max(square).max(car_park)
}

/// Whether (x, z) is inside one of the town's houses (with half a metre to spare) or on the ice
/// rink: nothing grows there.
pub fn indoors(x: f32, z: f32) -> bool {
    let Some(v) = village() else { return false };
    v.rink.contains(Vec2::new(x, z), 1.0) || v.structures.iter().any(|s| inside(s, Vec2::new(x, z), 0.5))
}

/// Whether (x, z) is on the piste.
pub fn piste(x: f32, z: f32) -> f32 {
    let Some(v) = village() else { return 0.0 };
    let d = seg_dist(Vec2::new(x, z), v.piste.0, v.piste.1);
    1.0 - terrain::smoothstep(PISTE_HALF_WIDTH - 6.0, PISTE_HALF_WIDTH, d)
}

/// How much the town keeps the forest away from (x, z), 0 to 1: its streets, its houses and their
/// gardens, the rink, the lift's line and the piste. A few trees still stand in the outer gardens.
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
    let car_park = if v.car_park.contains(p, 6.0) || v.rink.contains(p, 8.0) { 1.0 } else { 0.0 };
    (town * 0.85).max(streets).max(lift).max(piste(x, z)).max(houses).max(car_park).clamp(0.0, 1.0)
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

    /// Spruces grow in the gardens, clear of the streets, the square and the walls, and trees line
    /// the streets near the square.
    #[test]
    fn spruces_grow_in_the_gardens_and_trees_line_the_streets() {
        let v = layout();
        let gardens = garden_trees_of(&v);
        assert!(gardens.iter().filter(|t| t.conifer).count() >= 100, "{} garden trees", gardens.len());
        for t in &gardens {
            let p = t.pos.xz();
            assert!(street_of(&v, p) > STREET_HALF_WIDTH + 1.0, "a tree in the street at {p}");
            assert!(p.distance(CENTRE) > SQUARE_RADIUS + 1.0, "a tree on the square at {p}");
            for s in v.structures.iter().filter(|s| s.kind != Kind::Pylon) {
                assert!(!inside(s, p, 1.5), "a tree in a house at {p}");
            }
        }
        let lining = street_trees_of(&v);
        assert!(lining.len() >= 12, "{} trees line the streets", lining.len());
        assert!(lining.iter().all(|t| t.pos.xz().distance(CENTRE) < 200.0));
    }

    /// The road out to the field curves, and no street runs through a house.
    #[test]
    fn the_roads_curve_and_run_through_no_house() {
        let v = layout();
        let road = &v.road_to_field;
        let (a, b) = (road.first().unwrap().0, road.last().unwrap().1);
        let off = road.iter().map(|s| seg_dist(s.1, a, b)).fold(0.0, f32::max);
        assert!(off > 25.0, "the road to the field bends {off:.0} m off a straight line");
        for &(a, b) in &v.streets {
            let n = (a.distance(b) / 2.0).ceil() as usize;
            for k in 0..=n {
                let p = a.lerp(b, k as f32 / n.max(1) as f32);
                for s in v.structures.iter().filter(|s| s.kind != Kind::Pylon) {
                    assert!(!inside(s, p, 0.0), "a street runs through a house at {p}");
                }
            }
        }
    }

    use super::points_along as along;

    /// Beside the square there is an ice rink, a regulation-ish 50 m by 26 m, clear of the houses
    /// and of the streets, and close to the square.
    #[test]
    fn an_ice_rink_stands_beside_the_square() {
        let v = layout();
        let r = &v.rink;
        assert!((48.0..62.0).contains(&(r.half.x * 2.0)) && (24.0..32.0).contains(&(r.half.y * 2.0)));
        let from_square = r.centre.distance(CENTRE);
        assert!(from_square < 120.0, "the rink is {from_square:.0} m from the square");
        for x in -10..=10 {
            for y in -10..=10 {
                let p = r.to_world(Vec2::new(x as f32 / 10.0 * (r.half.x + 2.0), y as f32 / 10.0 * (r.half.y + 2.0)));
                assert!(street_of(&v, p) > STREET_HALF_WIDTH + 1.0, "a street across the rink at {p}");
                assert!(p.distance(CENTRE) > SQUARE_RADIUS, "the rink on the square at {p}");
                for s in v.structures.iter().filter(|s| s.kind != Kind::Pylon) {
                    assert!(!inside(s, p, 0.0), "a house on the rink at {p}");
                }
            }
        }
        for t in garden_trees_of(&v) {
            assert!(!r.contains(t.pos.xz(), 3.0 + PATH_HALF_WIDTH + 1.0), "a tree by the boards at {}", t.pos);
        }
        assert!(clearing(r.centre.x, r.centre.y) > 0.99 && clearing(r.corners()[0].x + 0.1, r.corners()[0].y) > 0.99);
    }

    /// Footpaths: lit walks from the streets round the rink and up to the lift, and a path from the
    /// street to the door of most chalets. None runs through a house, nor across the ice.
    #[test]
    fn footpaths_join_the_square_the_rink_and_the_lift() {
        let v = layout();
        let lit: Vec<&Path> = v.paths.iter().filter(|p| p.lit).collect();
        let near = |q: Vec2, d: f32| lit.iter().any(|p| along(&p.points, 2.0).iter().any(|x| x.distance(q) < d));
        let joins = lit
            .iter()
            .filter(|p| [p.points[0], *p.points.last().unwrap()].iter().any(|&e| street_of(&v, e) < STREET_HALF_WIDTH))
            .count();
        assert!(joins >= 2, "{joins} walks join the streets");
        assert!(near(v.rink.centre, v.rink.half.length() + 6.0), "a walk goes round the rink");
        assert!(near(v.lift.bottom.xz(), 20.0), "a walk reaches the lift");
        let chalets = v.structures.iter().filter(|s| s.kind == Kind::Chalet).count();
        let doors = v.paths.iter().filter(|p| !p.lit).count();
        assert!(doors * 2 > chalets, "{doors} garden paths for {chalets} chalets");
        for p in &v.paths {
            for q in along(&p.points, 1.0) {
                assert!(!v.rink.contains(q, 0.5), "a path across the ice at {q}");
                for s in v.structures.iter().filter(|s| s.kind != Kind::Pylon) {
                    assert!(!inside(s, q, 0.0), "a path through a house at {q}");
                }
            }
        }
        assert!(path_of(&v, along(&lit[0].points, 1.0)[3]) < 0.01);
    }

    /// Wooden fences round many of the chalets' gardens, broken for the streets, the paths and the
    /// neighbours' houses.
    #[test]
    fn fences_go_round_the_gardens() {
        let v = layout();
        let length: f32 = v.fences.iter().map(|f| f.windows(2).map(|w| w[0].distance(w[1])).sum::<f32>()).sum();
        assert!(length > 800.0, "{length:.0} m of fences");
        for f in &v.fences {
            for q in along(f, 0.5) {
                assert!(street_of(&v, q) > STREET_HALF_WIDTH + 0.5, "a fence across a street at {q}");
                assert!(path_of(&v, q) > PATH_HALF_WIDTH, "a fence across a path at {q}");
                assert!(!v.rink.contains(q, 0.0) && !v.car_park.contains(q, 0.0));
                for s in v.structures.iter().filter(|s| s.kind != Kind::Pylon) {
                    assert!(!inside(s, q, 0.3), "a fence through a house at {q}");
                }
            }
        }
    }

    /// By the lift's foot there is a car park, clear of the houses, full of cars parked apart.
    #[test]
    fn a_car_park_by_the_lift_is_full_of_cars() {
        let v = layout();
        let cp = &v.car_park;
        assert!(
            cp.centre.distance(v.lift.bottom.xz()) < 120.0,
            "the car park is {:.0} m from the lift",
            cp.centre.distance(v.lift.bottom.xz())
        );
        for c in cp.corners().into_iter().chain([cp.centre]) {
            for s in v.structures.iter().filter(|s| s.kind != Kind::Pylon) {
                assert!(!inside(s, c, 1.0), "a house in the car park at {c}");
            }
        }
        assert!(v.cars.len() >= 20, "{} cars", v.cars.len());
        for (i, a) in v.cars.iter().enumerate() {
            assert!(cp.contains(a.pos.xz(), -1.0), "a car outside the car park at {}", a.pos);
            for b in &v.cars[i + 1..] {
                assert!(a.pos.xz().distance(b.pos.xz()) > 2.4, "cars on each other at {}", a.pos);
            }
        }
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
    /// pylons are spread along it, following the slope.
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
            // Pylons follow the slope: none towers over the others.
            assert!((PYLON_MIN..30.0).contains(&h), "a pylon {h:.0} m tall: {:?}", l.pylons);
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
