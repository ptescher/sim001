//! The outskirts of the ski town: farms on the valley floor round it, hay huts across the meadows
//! and up the lower slopes, a fenced pasture with cows in it, hay bales in a mown meadow, farm
//! tracks out to the town's streets and the road to the field, a chapel where the tracks meet and a
//! wayside cross where one joins the road. Laid out once, the same every time.
//!
//! The terrain keeps the forest out of the yards, the pasture and off the tracks ([`clearing`]) and
//! paints the tracks ([`track`]); the farmhouses are chalets like the town's (`terrain::buildings`,
//! drawn by the engine's houses), and the barns, the huts and the chapel are buildings the drone
//! can hit that the engine's `outskirts` module draws.

use crate::terrain::{self, Building, Look, Roof};
use crate::village::{self, Village};
use glam::{Vec2, Vec3, Vec3Swizzles};
use std::sync::OnceLock;

/// Half the width of a farm track (m).
pub const TRACK_HALF_WIDTH: f32 = 1.8;
/// A fence post every this many metres.
pub const POST_EVERY: f32 = 3.0;

/// What a building of the outskirts is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A farmhouse: a chalet under a shallow roof.
    Farmhouse,
    /// A big barn: dark weathered boards on a stone base, under a broad shallow roof.
    Barn,
    /// A hay hut (a Stadel): a small dark log hut on a stone base.
    Hut,
    /// A wayside chapel: white plaster under a steep roof, a little bell turret on its ridge.
    Chapel,
}

/// One building: its box (centred, `size` across, turned by `yaw` about +Y, its ridge along its
/// own x), its roof's pitch (deg), and how high its stone base stands above its foot (m). Its
/// door is in the gable end at its own +x.
#[derive(Clone, Copy, Debug)]
pub struct Shed {
    pub kind: Kind,
    pub center: Vec3,
    pub size: Vec3,
    pub yaw: f32,
    pub pitch: f32,
    pub plinth: f32,
}

impl Shed {
    /// From the shed's own frame (x along it, y across) to the ground's (x, z).
    pub fn to_world(&self, local: Vec2) -> Vec2 {
        rotate(self.center.xz(), self.yaw, local)
    }

    /// Whether `p` is inside the shed, or within `margin` of its walls.
    pub fn contains(&self, p: Vec2, margin: f32) -> bool {
        let local = unrotate(self.center.xz(), self.yaw, p);
        local.x.abs() < self.size.x / 2.0 + margin && local.y.abs() < self.size.z / 2.0 + margin
    }

    /// The foot of its walls (m).
    pub fn foot(&self) -> f32 {
        self.center.y - self.size.y / 2.0
    }

    /// Half its diagonal: the circle it stands in (m).
    pub fn reach(&self) -> f32 {
        0.5 * self.size.x.hypot(self.size.z)
    }
}

/// Something small set on the ground: where it stands, which way it faces (yaw about +Y, its
/// length along its own x), and which of a few versions it is.
#[derive(Clone, Copy, Debug)]
pub struct Placed {
    pub pos: Vec3,
    pub yaw: f32,
    pub pick: u8,
}

#[derive(Clone, Debug)]
pub struct Outskirts {
    /// The farmhouses, the barns, the huts and the chapel.
    pub sheds: Vec<Shed>,
    /// The farmyards, each a closed ring (x, z), fenced round.
    pub yards: Vec<Vec<Vec2>>,
    /// The cows' pasture, a closed ring, fenced round.
    pub pasture: Vec<Vec2>,
    /// The mown meadow where the bales lie, a closed ring (no fence).
    pub meadow: Vec<Vec2>,
    /// The farm tracks, each a polyline (x, z).
    pub tracks: Vec<Vec<Vec2>>,
    /// The rail fences: round the yards and the pasture and along the tracks, each a line of posts.
    pub fences: Vec<Vec<Vec2>>,
    pub cows: Vec<Placed>,
    pub bales: Vec<Placed>,
    pub tractors: Vec<Placed>,
    /// Stacks of firewood against the barns' walls (length along their x).
    pub woodpiles: Vec<Placed>,
    /// The wayside cross where a track meets the road.
    pub cross: Placed,
    /// The box round each track, to tell quickly that a point is far from it.
    bounds: Vec<(Vec2, Vec2)>,
}

static OUTSKIRTS: OnceLock<Outskirts> = OnceLock::new();

/// The outskirts, if this scene has the town.
pub fn outskirts() -> Option<&'static Outskirts> {
    let v = village::village()?;
    Some(OUTSKIRTS.get_or_init(|| terrain::laying_out(|| lay_out(v))))
}

fn rotate(centre: Vec2, yaw: f32, local: Vec2) -> Vec2 {
    let (s, c) = yaw.sin_cos();
    centre + Vec2::new(local.x * c + local.y * s, -local.x * s + local.y * c)
}

fn unrotate(centre: Vec2, yaw: f32, p: Vec2) -> Vec2 {
    let d = p - centre;
    let (s, c) = yaw.sin_cos();
    Vec2::new(d.x * c - d.y * s, d.x * s + d.y * c)
}

fn rnd(i: u32, k: u32) -> f32 {
    terrain::hash_pub(i as i32 * 6151 + 29, k as i32 * 92_821 - 41)
}

/// The yaw that turns a building's own +x to `dir`.
fn yaw_of(dir: Vec2) -> f32 {
    (-dir.y).atan2(dir.x)
}

fn seg_dist(p: Vec2, a: Vec2, b: Vec2) -> f32 {
    let ab = b - a;
    let t = ((p - a).dot(ab) / ab.length_squared().max(1e-6)).clamp(0.0, 1.0);
    p.distance(a + ab * t)
}

/// Whether `p` is inside the closed `ring`.
fn in_ring(ring: &[Vec2], p: Vec2) -> bool {
    let mut inside = false;
    for w in ring.windows(2) {
        let (a, b) = (w[0], w[1]);
        if (a.y > p.y) != (b.y > p.y) && p.x < a.x + (p.y - a.y) / (b.y - a.y) * (b.x - a.x) {
            inside = !inside;
        }
    }
    inside
}

/// How far `p` is from the line through `points` (m).
fn line_dist(points: &[Vec2], p: Vec2) -> f32 {
    points.windows(2).map(|w| seg_dist(p, w[0], w[1])).fold(f32::MAX, f32::min)
}

/// A cubic Bézier curve from `p0` to `p3`, as `n` + 1 points.
fn curve(p0: Vec2, p1: Vec2, p2: Vec2, p3: Vec2, n: usize) -> Vec<Vec2> {
    (0..=n)
        .map(|k| {
            let t = k as f32 / n as f32;
            let u = 1.0 - t;
            p0 * u * u * u + p1 * 3.0 * u * u * t + p2 * 3.0 * u * t * t + p3 * t * t * t
        })
        .collect()
}

/// A building's box standing on the ground: its foot at the lowest of its corners (sunk a
/// little), so it never floats, and its stone base `base` up past the highest.
fn standing(kind: Kind, at: Vec2, size: Vec3, yaw: f32, pitch: f32, base: f32) -> Shed {
    let corners = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]
        .map(|(a, b)| rotate(at, yaw, Vec2::new(a * size.x / 2.0, b * size.z / 2.0)))
        .map(|c| terrain::ground_height(c.x, c.y));
    let low = corners.iter().copied().fold(f32::MAX, f32::min);
    let high = corners.iter().copied().fold(f32::MIN, f32::max);
    let foot = low - 0.3;
    Shed { kind, center: Vec3::new(at.x, foot + size.y / 2.0, at.y), size, yaw, pitch, plinth: high - foot + base }
}

fn on_ground(p: Vec2, yaw: f32, pick: u8) -> Placed {
    Placed { pos: Vec3::new(p.x, terrain::ground_height(p.x, p.y), p.y), yaw, pick }
}

/// A rectangle in a farm's frame (`at(along, across)`), as a closed ring.
fn rect(at: impl Fn(f32, f32) -> Vec2, a: (f32, f32), b: (f32, f32)) -> Vec<Vec2> {
    vec![at(a.0, b.0), at(a.1, b.0), at(a.1, b.1), at(a.0, b.1), at(a.0, b.0)]
}

/// Where a farm stands: the middle of its yard, and the way its house and barn line up (the
/// house behind, the barn ahead). Its track leaves the yard to the right of that way (`-across`);
/// its pasture or its meadow lies to the left.
struct Site {
    centre: Vec2,
    dir: Vec2,
}

impl Site {
    fn across(&self) -> Vec2 {
        self.dir.perp()
    }

    fn at(&self, along: f32, across: f32) -> Vec2 {
        self.centre + self.dir * along + self.across() * across
    }

    /// Where its track starts, in the yard in front of the barn and the house.
    fn yard_end(&self) -> Vec2 {
        self.at(-5.0, -10.5)
    }

    /// A point out from the yard along its track, `d` m out.
    fn out(&self, d: f32) -> Vec2 {
        self.yard_end() - self.across() * d
    }
}

/// The farms (the middle of the yard, and the way the house and the barn line up): one in the
/// meadows west of the town, its track to the road to the field, and two south of the town, their
/// tracks meeting at a chapel on the way out of the cross street.
pub(crate) const WEST: (Vec2, Vec2) = (Vec2::new(-140.0, 830.0), Vec2::new(1.0, 0.1));
pub(crate) const SOUTH: (Vec2, Vec2) = (Vec2::new(610.0, 70.0), Vec2::new(-1.0, 0.1));
pub(crate) const EAST: (Vec2, Vec2) = (Vec2::new(830.0, 320.0), Vec2::new(-1.0, -0.6));
/// Where the west farm's track meets the road (near here), and how far out of the cross street the
/// chapel's junction is (m).
const WEST_JOINS: Vec2 = Vec2::new(215.0, 560.0);
const JUNCTION_OUT: f32 = 170.0;
/// How many hay huts are scattered over the meadows, and how far apart at the least (m).
const HUTS: usize = 24;
const HUTS_APART: f32 = 80.0;
const COWS: usize = 12;

fn sites() -> [Site; 3] {
    [WEST, SOUTH, EAST].map(|(centre, dir)| Site { centre, dir: dir.normalize() })
}

/// The farm tracks and where they meet the roads.
struct Tracks {
    tracks: Vec<Vec<Vec2>>,
    road: Vec<Vec2>,
    joins: Vec2,
    from_west: Vec2,
    junction: Vec2,
    out: Vec2,
    side: Vec2,
}

/// The tracks: the west farm's out to the road to the field, and from the end of the cross
/// street out to a junction where the south and the east farms' tracks part.
fn tracks_of(road_to_field: &[(Vec2, Vec2)], cross: (Vec2, Vec2), sites: &[Site; 3]) -> Tracks {
    let [west, south, east] = sites;
    let road: Vec<Vec2> = road_to_field.iter().map(|s| s.0).chain(road_to_field.last().map(|s| s.1)).collect();
    let joins = *road.iter().min_by(|a, b| a.distance(WEST_JOINS).total_cmp(&b.distance(WEST_JOINS))).unwrap();
    let from_west = (west.out(60.0) - joins).normalize();
    let to_road = curve(west.yard_end(), west.out(90.0), joins + from_west * 90.0, joins, 40);
    let (street_end, street_far) = cross;
    let out = (street_end - street_far).normalize();
    let junction = street_end + out * JUNCTION_OUT;
    let side = out.perp();
    let from_town = curve(street_end, street_end + out * 60.0, junction - out * 60.0 + side * 12.0, junction, 24);
    let to_farm = |s: &Site| curve(junction, junction + out * 40.0, s.out(70.0), s.yard_end(), 36);
    let tracks = vec![to_road, from_town, to_farm(south), to_farm(east)];
    Tracks { tracks, road, joins, from_west, junction, out, side }
}

/// The farms' ground plan, which the town keeps its houses off: the tracks (polylines) and the
/// yards, the pasture and the meadow (closed rings), from the town's road to the field and its
/// cross street, from which the tracks leave. The chapel stands beside the tracks' junction.
pub fn ground_plan(road_to_field: &[(Vec2, Vec2)], cross: (Vec2, Vec2)) -> (Vec<Vec<Vec2>>, Vec<Vec<Vec2>>) {
    let sites = sites();
    let [west, south, _] = &sites;
    let tracks = tracks_of(road_to_field, cross, &sites).tracks;
    let mut rings: Vec<Vec<Vec2>> =
        sites.iter().map(|s| rect(|a, b| s.at(a, b), (-26.0, 28.0), (-15.0, 13.5))).collect();
    rings.push(rect(|a, b| west.at(a, b), (-40.0, 50.0), (20.0, 85.0)));
    rings.push(rect(|a, b| south.at(a, b), (-45.0, 45.0), (22.0, 80.0)));
    (tracks, rings)
}

fn lay_out(v: &Village) -> Outskirts {
    let sites = sites();
    let mut sheds = vec![];
    let mut yards = vec![];
    let mut tractors = vec![];
    let mut woodpiles = vec![];
    for (n, s) in sites.iter().enumerate() {
        let n = n as u32;
        let yaw = yaw_of(s.dir);
        let house = Vec3::new(11.0 + 2.0 * rnd(n, 1), 8.5 + 1.5 * rnd(n, 2), 10.0 + rnd(n, 3));
        sheds.push(standing(Kind::Farmhouse, s.at(-13.0, -2.0), house, yaw, 24.0 + 4.0 * rnd(n, 4), 0.5));
        let barn = Vec3::new(22.0 + 4.0 * rnd(n, 5), 10.5 + 1.5 * rnd(n, 6), 14.0 + 2.0 * rnd(n, 7));
        sheds.push(standing(Kind::Barn, s.at(9.0, 0.0), barn, yaw, 19.0 + 4.0 * rnd(n, 8), 1.2));
        yards.push(rect(|a, b| s.at(a, b), (-26.0, 28.0), (-15.0, 13.5)));
        woodpiles.push(on_ground(s.at(12.0, -barn.z / 2.0 - 0.5), yaw, n as u8));
        if n != 2 {
            tractors.push(on_ground(s.at(7.0, -12.5), yaw + 0.3 * (rnd(n, 9) - 0.5), n as u8));
        }
    }
    let [west, south, east] = &sites;

    let Tracks { tracks, road, joins, from_west, junction, out, side } =
        tracks_of(&v.road_to_field, v.avenues[1], &sites);

    // A chapel beside the junction, away from the farms, its door to the tracks; a wayside cross
    // where the west farm's track meets the road.
    let away = if side.dot((south.centre + east.centre) / 2.0 - junction) > 0.0 { -side } else { side };
    let chapel_at = junction + away * 12.0 - out * 2.0;
    let face = (junction - chapel_at).normalize();
    sheds.push(standing(Kind::Chapel, chapel_at, Vec3::new(7.5, 9.0, 5.5), yaw_of(face), 48.0, 0.6));
    let along_road = {
        let i = road.iter().position(|&p| p == joins).unwrap();
        (road[(i + 1).min(road.len() - 1)] - road[i.saturating_sub(1)]).normalize()
    };
    let road_side = if along_road.perp().dot(from_west) > 0.0 { along_road.perp() } else { -along_road.perp() };
    let cross_at = joins + road_side * 7.0 + along_road * 7.0;
    let cross = on_ground(cross_at, yaw_of(-road_side), 0);

    // The cows' pasture beside the west farm, and the mown meadow beside the south farm.
    let pasture = rect(|a, b| west.at(a, b), (-40.0, 50.0), (20.0, 85.0));
    let meadow = rect(|a, b| south.at(a, b), (-45.0, 45.0), (22.0, 80.0));
    let mut cows: Vec<Placed> = vec![];
    for k in 0..400u32 {
        if cows.len() >= COWS {
            break;
        }
        let p = west.at(-36.0 + 82.0 * rnd(k, 40), 24.0 + 57.0 * rnd(k, 41));
        if cows.iter().all(|c| c.pos.xz().distance(p) > 4.5) {
            let pick = if rnd(k, 42) < 0.6 { 0 } else { 1 };
            cows.push(on_ground(p, rnd(k, 43) * std::f32::consts::TAU, pick));
        }
    }
    // The bales lie in the windrows the baler left, across the meadow.
    let mut bales = vec![];
    for (row, across) in [33.0, 50.0, 67.0].into_iter().enumerate() {
        let mut a = -40.0 + 6.0 * rnd(row as u32, 50);
        while a < 40.0 {
            let k = (row as u32) * 100 + (a + 50.0) as u32;
            if rnd(k, 51) > 0.25 {
                let p = south.at(a, across + 3.0 * (rnd(k, 52) - 0.5));
                bales.push(on_ground(p, yaw_of(south.dir) + 0.4 * (rnd(k, 53) - 0.5), (rnd(k, 54) * 2.0) as u8));
            }
            a += 9.0 + 6.0 * rnd(k, 55);
        }
    }

    let mut o = Outskirts {
        sheds,
        yards,
        pasture,
        meadow,
        tracks,
        fences: vec![],
        cows,
        bales,
        tractors,
        woodpiles,
        cross,
        bounds: vec![],
    };
    o.bounds = o.tracks.iter().map(|t| bounds(t)).collect();
    o.sheds.extend(huts(v, &o));
    o.fences = fences(v, &o);
    o
}

/// The corners of the box round `points`.
fn bounds(points: &[Vec2]) -> (Vec2, Vec2) {
    points.iter().fold((Vec2::MAX, Vec2::MIN), |(lo, hi), &p| (lo.min(p), hi.max(p)))
}

/// The hay huts: over the meadows of the valley floor and up the lower slopes, in the open, apart
/// from each other and from the farms, the town and the field. Each stands across the slope.
fn huts(v: &Village, o: &Outskirts) -> Vec<Shed> {
    let spacing = 50.0;
    let mut spots = vec![];
    for iz in -30..=30 {
        for ix in -30..=30 {
            let k = ((ix + 100) * 211 + iz + 100) as u32;
            let p = Vec2::new(ix as f32 + 0.8 * (rnd(k, 60) - 0.5), iz as f32 + 0.8 * (rnd(k, 61) - 0.5)) * spacing;
            spots.push((rnd(k, 62), k, p));
        }
    }
    spots.sort_by(|a, b| a.0.total_cmp(&b.0));
    let lift = (v.lift.bottom.xz(), v.lift.top.xz());
    let mut out: Vec<Shed> = vec![];
    for (_, k, p) in spots {
        if out.len() >= HUTS {
            break;
        }
        let r = p.length();
        let h = terrain::ground_height(p.x, p.y);
        let open = (280.0..1400.0).contains(&r)
            && !(p.x.abs() < 220.0 && p.y.abs() < 500.0)
            && terrain::lake_factor(p.x, p.y) > 1.8
            && p.distance(village::CENTRE) > village::RADIUS + 40.0
            && village::clearing(p.x, p.y) < 0.01
            && village::street(p.x, p.y) > 30.0
            && seg_dist(p, lift.0, lift.1) > 60.0
            && seg_dist(p, v.piste.0, v.piste.1) > 70.0
            && h < 150.0
            && terrain::wild_forest(p.x, p.y) < 0.1
            && v.structures.iter().all(|s| s.center.xz().distance(p) > 40.0)
            && o.sheds.iter().all(|s| s.center.xz().distance(p) > 60.0)
            && o.tracks.iter().all(|t| line_dist(t, p) > 20.0)
            && o.yards.iter().chain([&o.pasture, &o.meadow]).all(|y| !in_ring(y, p) && line_dist(y, p) > 15.0)
            && o.cross.pos.xz().distance(p) > 40.0
            && crate::stream::distance(p.x, p.y) > 30.0
            && crate::railway::across(p.x, p.y).is_none_or(|(d, _)| d.abs() > 30.0)
            && crate::recreation::clearing(p.x, p.y) == 0.0
            && out.iter().all(|s| s.center.xz().distance(p) > HUTS_APART);
        if !open {
            continue;
        }
        // Its ridge across the slope, its door at one end.
        let n = terrain::ground_normal(p.x, p.y);
        let down = Vec2::new(n.x, n.z);
        let contour = if down.length() > 0.02 { down.perp().normalize() } else { Vec2::X };
        let yaw = yaw_of(contour) + 0.3 * (rnd(k, 63) - 0.5);
        let size = Vec3::new(5.0 + 1.5 * rnd(k, 64), 4.6 + 1.0 * rnd(k, 65), 4.0 + 1.0 * rnd(k, 66));
        let hut = standing(Kind::Hut, p, size, yaw, 32.0 + 8.0 * rnd(k, 67), 0.6);
        if hut.plinth - 0.6 < 2.5 {
            out.push(hut);
        }
    }
    out
}

/// The rail fences: round the yards and the pasture, and along one side of each track, broken
/// where a track, a street, a building or a gate comes through.
fn fences(v: &Village, o: &Outskirts) -> Vec<Vec<Vec2>> {
    let clear = |p: Vec2| {
        track_dist(o, p, 10.0) > TRACK_HALF_WIDTH + 0.8
            && !o.sheds.iter().any(|s| s.contains(p, 0.8))
            && village::street(p.x, p.y) > village::STREET_HALF_WIDTH + 2.0
            && village::path(p.x, p.y) < 0.01
            && !village::indoors(p.x, p.y)
            && p.distance(village::CENTRE) > village::RADIUS - 20.0
            && o.cross.pos.xz().distance(p) > 2.0
            && terrain::lake_factor(p.x, p.y) > 1.3
            && crate::stream::distance(p.x, p.y) > 5.0
            && v.structures.iter().all(|s| s.center.xz().distance(p) > 0.5 * s.size.x.max(s.size.z) + 3.0)
    };
    let mut lines = vec![];
    for ring in o.yards.iter().chain([&o.pasture]) {
        lines.extend(split(&village::points_along(ring, POST_EVERY), clear));
    }
    let rings: Vec<&Vec<Vec2>> = o.yards.iter().chain([&o.pasture, &o.meadow]).collect();
    for t in &o.tracks {
        let posts = village::points_along(t, POST_EVERY);
        let length = posts.len() as f32 * POST_EVERY;
        let mut side = vec![];
        for (i, &p) in posts.iter().enumerate() {
            let ahead = posts[(i + 1).min(posts.len() - 1)] - posts[i.saturating_sub(1)];
            let q = p + ahead.normalize_or_zero().perp() * (TRACK_HALF_WIDTH + 1.6);
            let from_end = (i as f32 * POST_EVERY).min(length - i as f32 * POST_EVERY);
            let keep = from_end > 25.0 && clear(q) && rings.iter().all(|r| !in_ring(r, q) && line_dist(r, q) > 3.0);
            side.push(keep.then_some(q));
        }
        lines.extend(
            side.split(|q| q.is_none())
                .map(|run| run.iter().flatten().copied().collect::<Vec<_>>())
                .filter(|run| run.len() > 1),
        );
    }
    lines
}

/// The runs of `points` that are `clear`, each of two posts or more.
fn split(points: &[Vec2], clear: impl Fn(Vec2) -> bool) -> Vec<Vec<Vec2>> {
    points.split(|&p| !clear(p)).filter(|run| run.len() > 1).map(|run| run.to_vec()).collect()
}

/// How far `p` is from the middle of the nearest track (m), or `cap` if further.
fn track_dist(o: &Outskirts, p: Vec2, cap: f32) -> f32 {
    let mut d = cap;
    for (t, (lo, hi)) in o.tracks.iter().zip(&o.bounds) {
        if p.x < lo.x - cap || p.y < lo.y - cap || p.x > hi.x + cap || p.y > hi.y + cap {
            continue;
        }
        d = d.min(line_dist(t, p));
    }
    d
}

/// How much the farms keep the forest away from (x, z), 0 to 1: their buildings and the ground
/// round them, the yards, the pasture and the meadow, and the tracks.
pub fn clearing(x: f32, z: f32) -> f32 {
    let Some(o) = outskirts() else { return 0.0 };
    let p = Vec2::new(x, z);
    let mut c = 0.0f32;
    for s in &o.sheds {
        let r = s.reach();
        let d2 = p.distance_squared(s.center.xz());
        if d2 < (r + 14.0) * (r + 14.0) {
            c = c.max(1.0 - terrain::smoothstep(r + 4.0, r + 14.0, d2.sqrt()));
        }
    }
    for ring in o.yards.iter().chain([&o.pasture, &o.meadow]) {
        let (lo, hi) = bounds(ring);
        if p.x < lo.x - 10.0 || p.y < lo.y - 10.0 || p.x > hi.x + 10.0 || p.y > hi.y + 10.0 {
            continue;
        }
        if in_ring(ring, p) {
            return 1.0;
        }
        c = c.max(1.0 - terrain::smoothstep(3.0, 10.0, line_dist(ring, p)));
    }
    let d = track_dist(o, p, TRACK_HALF_WIDTH + 8.0);
    c.max(1.0 - terrain::smoothstep(TRACK_HALF_WIDTH + 2.0, TRACK_HALF_WIDTH + 7.0, d))
}

/// How much of (x, z) is farm track, 0 to 1: two bare wheel ruts, grass down the middle.
pub fn track(x: f32, z: f32) -> f32 {
    let Some(o) = outskirts() else { return 0.0 };
    let d = track_dist(o, Vec2::new(x, z), TRACK_HALF_WIDTH + 1.0);
    let edge = 1.0 - terrain::smoothstep(TRACK_HALF_WIDTH - 0.3, TRACK_HALF_WIDTH + 0.3, d);
    edge * (0.45 + 0.55 * terrain::smoothstep(0.25, 0.55, d))
}

/// Whether (x, z) is inside one of the outskirts' buildings (with `margin` to spare).
pub fn indoors(x: f32, z: f32) -> bool {
    outskirts().is_some_and(|o| o.sheds.iter().any(|s| s.contains(Vec2::new(x, z), 0.3)))
}

/// The outskirts' buildings: what the drone can hit. The farmhouses are drawn as chalets; the
/// others (`Roof::Other`) by the engine's own module.
pub fn buildings() -> Vec<Building> {
    outskirts()
        .map(|o| {
            o.sheds
                .iter()
                .map(|s| {
                    let (roof, look) = match s.kind {
                        Kind::Farmhouse => (Roof::Gable(s.pitch), Look::Chalet),
                        _ => (Roof::Other, Look::Plain),
                    };
                    Building { center: s.center, size: s.size, yaw: s.yaw, roof, look }
                })
                .collect()
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layout() -> Outskirts {
        lay_out(village::village().expect("the valley has its town"))
    }

    fn seg_dist(p: Vec2, a: Vec2, b: Vec2) -> f32 {
        let ab = b - a;
        let t = ((p - a).dot(ab) / ab.length_squared().max(1e-6)).clamp(0.0, 1.0);
        p.distance(a + ab * t)
    }

    fn along(line: &[Vec2], step: f32) -> Vec<Vec2> {
        village::points_along(line, step)
    }

    fn in_ring(ring: &[Vec2], p: Vec2) -> bool {
        let mut inside = false;
        for w in ring.windows(2) {
            let (a, b) = (w[0], w[1]);
            if (a.y > p.y) != (b.y > p.y) && p.x < a.x + (p.y - a.y) / (b.y - a.y) * (b.x - a.x) {
                inside = !inside;
            }
        }
        inside
    }

    /// The runway's approaches and climb-outs, along it to the north and the south.
    fn in_approach(p: Vec2, margin: f32) -> bool {
        p.x.abs() < 150.0 + margin && p.y.abs() < 400.0 + margin
    }

    /// Everything the outskirts set on the ground, for the checks that hold for all of it.
    fn everything(o: &Outskirts) -> Vec<Vec2> {
        let mut all: Vec<Vec2> = o.sheds.iter().map(|s| s.center.xz()).collect();
        all.extend(o.cows.iter().chain(&o.bales).chain(&o.tractors).chain(&o.woodpiles).map(|p| p.pos.xz()));
        all.extend(o.tracks.iter().flat_map(|t| along(t, 2.0)));
        all.extend(o.fences.iter().flat_map(|f| f.iter().copied()));
        all.push(o.cross.pos.xz());
        all
    }

    /// A few farmsteads stand on the valley floor outside the town: a farmhouse and a big barn
    /// in a fenced yard, and a track out from each.
    #[test]
    fn farmsteads_stand_round_the_town() {
        let o = layout();
        let houses: Vec<&Shed> = o.sheds.iter().filter(|s| s.kind == Kind::Farmhouse).collect();
        let barns: Vec<&Shed> = o.sheds.iter().filter(|s| s.kind == Kind::Barn).collect();
        assert!((2..=4).contains(&houses.len()), "{} farmhouses", houses.len());
        assert_eq!(barns.len(), houses.len(), "a barn to each farmhouse");
        assert_eq!(o.yards.len(), houses.len(), "a yard to each farm");
        for (h, b) in houses.iter().zip(&barns) {
            assert!(b.size.x * b.size.z > 2.0 * h.size.x * h.size.z, "the barn is the big building");
            assert!(b.pitch < 30.0, "a barn's roof is broad and shallow, not {}", b.pitch);
            assert!(h.center.xz().distance(b.center.xz()) < 40.0, "the barn stands by its house");
            let p = h.center.xz();
            assert!(p.distance(village::CENTRE) > village::RADIUS + 40.0, "a farm in the town at {p}");
            let yard = o.yards.iter().find(|y| in_ring(y, p)).expect("the house stands in its yard");
            assert!(in_ring(yard, b.center.xz()), "the barn stands in the yard");
            assert!(
                o.tracks.iter().any(|t| along(t, 2.0).iter().any(|&q| in_ring(yard, q))),
                "a track comes into the yard at {p}"
            );
        }
    }

    /// The tracks join the town's streets or the road to the field, or each other; a chapel
    /// stands where tracks meet, and a wayside cross where one meets the road.
    #[test]
    fn the_tracks_join_the_roads_and_a_chapel_stands_where_they_meet() {
        let o = layout();
        let v = village::village().unwrap();
        assert!(o.tracks.len() >= 3, "{} tracks", o.tracks.len());
        let on_street = |p: Vec2| village::street(p.x, p.y) < village::STREET_HALF_WIDTH;
        let on_track = |p: Vec2, me: usize| {
            o.tracks.iter().enumerate().any(|(i, t)| i != me && along(t, 1.0).iter().any(|q| q.distance(p) < 2.0))
        };
        let in_yard = |p: Vec2| o.yards.iter().any(|y| in_ring(y, p));
        for (i, t) in o.tracks.iter().enumerate() {
            let length: f32 = t.windows(2).map(|w| w[0].distance(w[1])).sum();
            assert!(length > 60.0, "a track {length:.0} m long");
            for end in [t[0], *t.last().unwrap()] {
                assert!(on_street(end) || on_track(end, i) || in_yard(end), "track {i} ends nowhere at {end}");
            }
        }
        assert!(o.tracks.iter().any(|t| on_street(t[0]) || on_street(*t.last().unwrap())), "no track joins a street");
        let chapel = o.sheds.iter().find(|s| s.kind == Kind::Chapel).expect("a chapel");
        let near = o
            .tracks
            .iter()
            .filter(|t| along(t, 2.0).iter().any(|q| q.distance(chapel.center.xz()) < chapel.reach() + 12.0))
            .count();
        assert!(near >= 2, "the chapel stands by {near} tracks");
        let door = chapel.to_world(Vec2::X * (chapel.size.x / 2.0 + 6.0));
        let nearest = o.tracks.iter().flat_map(|t| along(t, 1.0)).map(|q| q.distance(door)).fold(f32::MAX, f32::min);
        assert!(nearest < 10.0, "the chapel's door faces the tracks ({nearest:.0} m off)");
        let road = v.road_to_field.iter().map(|s| seg_dist(o.cross.pos.xz(), s.0, s.1)).fold(f32::MAX, f32::min);
        assert!((village::STREET_HALF_WIDTH + 0.5..12.0).contains(&road), "the cross stands {road:.1} m off the road");
    }

    /// Hay huts are scattered across the meadows and the lower slopes, apart from each other.
    #[test]
    fn hay_huts_are_scattered_over_the_meadows() {
        let o = layout();
        let huts: Vec<&Shed> = o.sheds.iter().filter(|s| s.kind == Kind::Hut).collect();
        assert!((15..=30).contains(&huts.len()), "{} huts", huts.len());
        for (i, a) in huts.iter().enumerate() {
            assert!(a.size.x < 8.0 && a.size.y < 7.0, "a hut is small");
            for b in &huts[i + 1..] {
                assert!(a.center.xz().distance(b.center.xz()) > 50.0, "huts crowd at {}", a.center);
            }
        }
        // Spread round the valley: in every quarter but one at least.
        let quarters = (0..4)
            .filter(|&q| {
                huts.iter().any(|h| (h.center.x > 400.0) == (q & 1 == 1) && (h.center.z > 600.0) == (q & 2 == 2))
            })
            .count();
        assert!(quarters >= 3, "the huts are in {quarters} quarters of the valley");
        let slope = huts.iter().filter(|h| terrain::ground_height(h.center.x, h.center.z) > 12.0).count();
        assert!(slope >= 3, "{slope} huts up the slopes");
    }

    /// The outskirts keep off the runway and its approaches, the lake, the town's streets and
    /// houses, the piste and the lift's line.
    #[test]
    fn the_outskirts_keep_off_the_field_the_lake_the_town_and_the_piste() {
        let o = layout();
        let v = village::village().unwrap();
        let lift = (v.lift.bottom.xz(), v.lift.top.xz());
        for p in everything(&o) {
            assert!(!in_approach(p, 0.0) && !terrain::is_runway(p.x, p.y), "on the runway's approach at {p}");
            assert!(terrain::lake_factor(p.x, p.y) > 1.3, "by the lake at {p}");
            assert!(!village::indoors(p.x, p.y), "in a house of the town at {p}");
            assert!(village::piste(p.x, p.y) == 0.0, "on the piste at {p}");
            assert!(seg_dist(p, lift.0, lift.1) > 25.0, "under the lift at {p}");
        }
        for s in &o.sheds {
            let p = s.center.xz();
            assert!(!in_approach(p, 60.0), "a building by the runway's approach at {p}");
            assert!(p.distance(village::CENTRE) > village::RADIUS, "a building in the town at {p}");
            assert!(
                village::street(p.x, p.y) > s.reach() + village::STREET_HALF_WIDTH,
                "a building on a street at {p}"
            );
            assert!(village::clearing(p.x, p.y) < 0.3, "a building in the town's gardens at {p}");
            for c in v.structures.iter() {
                assert!(c.center.xz().distance(p) > s.reach() + 10.0, "a building by the town's at {p}");
            }
        }
        // The tracks run through no house of the town and no building of their own.
        for q in o.tracks.iter().flat_map(|t| along(t, 1.0)) {
            for s in &o.sheds {
                assert!(!s.contains(q, TRACK_HALF_WIDTH - 0.3), "a track through a building at {q}");
            }
        }
    }

    /// Every building stands on the ground (its foot at the low side, so none floats), and none
    /// stands in another or in the trees.
    #[test]
    fn the_buildings_stand_on_the_ground_apart_and_out_of_the_trees() {
        let o = layout();
        for s in &o.sheds {
            let corners = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]
                .map(|(a, b)| s.to_world(Vec2::new(a * s.size.x / 2.0, b * s.size.z / 2.0)))
                .map(|c| terrain::ground_height(c.x, c.y));
            let low = corners.iter().copied().fold(f32::MAX, f32::min);
            let high = corners.iter().copied().fold(f32::MIN, f32::max);
            assert!(s.foot() <= low && s.foot() > low - 1.0, "a building floats or sinks at {}", s.center);
            assert!(s.foot() + s.plinth > high + 0.2, "the ground buries the stone base at {}", s.center);
            assert!(high - low < 3.5, "a building on a cliff at {}", s.center);
        }
        for (i, a) in o.sheds.iter().enumerate() {
            for b in &o.sheds[i + 1..] {
                let apart = a.center.xz().distance(b.center.xz());
                assert!(apart > 0.6 * (a.reach() + b.reach()), "buildings at {} and {} overlap", a.center, b.center);
            }
        }
        for t in terrain::trees() {
            for s in &o.sheds {
                assert!(!s.contains(t.pos.xz(), 2.5), "a tree in a building at {}", t.pos);
            }
            for q in o.tracks.iter().filter(|_| t.pos.xz().distance(o.cross.pos.xz()) < 5000.0) {
                let d = q.windows(2).map(|w| seg_dist(t.pos.xz(), w[0], w[1])).fold(f32::MAX, f32::min);
                assert!(d > TRACK_HALF_WIDTH + 0.5, "a tree on a track at {}", t.pos);
            }
        }
    }

    /// The barns, the huts and the chapel are buildings the drone can hit; the farmhouses are
    /// chalets.
    #[test]
    fn the_buildings_are_solid() {
        let o = layout();
        let all = terrain::buildings();
        for s in &o.sheds {
            let b = all.iter().find(|b| b.center.distance(s.center) < 0.01).expect("every building is solid");
            assert_eq!(b.size, s.size);
            let look = if s.kind == Kind::Farmhouse { Look::Chalet } else { Look::Plain };
            assert_eq!(b.look, look);
            assert_eq!(b.roof == Roof::Other, s.kind != Kind::Farmhouse, "only the farmhouses are drawn as houses");
        }
        let first = o.sheds.iter().find(|s| s.kind == Kind::Barn).unwrap();
        assert!(indoors(first.center.x, first.center.z));
    }

    /// Cows graze in a fenced pasture, apart from each other; bales lie in a mown meadow; a
    /// tractor and a stack of firewood stand at the farms. All on the ground.
    #[test]
    fn cows_graze_in_the_pasture_and_bales_lie_in_the_meadow() {
        let o = layout();
        assert!((8..=20).contains(&o.cows.len()), "{} cows", o.cows.len());
        for (i, c) in o.cows.iter().enumerate() {
            assert!(in_ring(&o.pasture, c.pos.xz()), "a cow out of the pasture at {}", c.pos);
            for d in &o.cows[i + 1..] {
                assert!(c.pos.xz().distance(d.pos.xz()) > 4.0, "cows on top of each other at {}", c.pos);
            }
        }
        // The pasture is fenced all round, but for its gate.
        let ring = along(&o.pasture, 1.0);
        let fenced = ring
            .iter()
            .filter(|&&q| o.fences.iter().any(|f| f.windows(2).any(|w| seg_dist(q, w[0], w[1]) < 0.5)))
            .count();
        assert!(fenced * 10 > ring.len() * 8, "{fenced} of {} m of the pasture fenced", ring.len());
        assert!(o.bales.len() >= 8, "{} bales", o.bales.len());
        for b in &o.bales {
            assert!(in_ring(&o.meadow, b.pos.xz()), "a bale out of the meadow at {}", b.pos);
        }
        assert!(!o.tractors.is_empty() && o.woodpiles.len() >= 2);
        for p in o.cows.iter().chain(&o.bales).chain(&o.tractors).chain(&o.woodpiles).chain([&o.cross]) {
            assert!((p.pos.y - terrain::ground_height(p.pos.x, p.pos.z)).abs() < 0.01, "floats at {}", p.pos);
            assert!(!o.sheds.iter().any(|s| s.contains(p.pos.xz(), 0.3)), "in a building at {}", p.pos);
        }
        for t in &o.tracks {
            for q in along(t, 1.0) {
                assert!(!in_ring(&o.pasture, q), "a track through the pasture at {q}");
                for p in o.cows.iter().chain(&o.bales) {
                    assert!(p.pos.xz().distance(q) > TRACK_HALF_WIDTH + 1.0, "on the track at {}", p.pos);
                }
            }
        }
    }

    /// The fences cross no track, no street and no building, and rails run along the tracks.
    #[test]
    fn fences_go_round_the_yards_and_along_the_tracks() {
        let o = layout();
        let length: f32 = o.fences.iter().map(|f| f.windows(2).map(|w| w[0].distance(w[1])).sum::<f32>()).sum();
        assert!(length > 900.0, "{length:.0} m of fences");
        for f in &o.fences {
            for w in f.windows(2) {
                assert!(w[0].distance(w[1]) < POST_EVERY + 0.5, "posts {} m apart", w[0].distance(w[1]));
            }
            for q in along(f, 0.5) {
                assert!(track(q.x, q.y) == 0.0, "a fence across a track at {q}");
                assert!(village::street(q.x, q.y) > village::STREET_HALF_WIDTH + 0.5, "a fence across a street");
                assert!(!o.sheds.iter().any(|s| s.contains(q, 0.3)), "a fence through a building at {q}");
            }
        }
    }

    /// The tracks are painted on the ground, with grass down their middle, and the forest keeps
    /// off them and the yards.
    #[test]
    fn the_tracks_are_painted_and_cleared() {
        let o = layout();
        let t = &o.tracks[0];
        let (a, b) = (t[t.len() / 2], t[t.len() / 2 + 1]);
        let mid = (a + b) / 2.0;
        let side = (b - a).perp().normalize();
        let rut = mid + side * 0.9;
        assert!(track(rut.x, rut.y) > 0.9, "a wheel rut is bare");
        assert!((0.2..0.8).contains(&track(mid.x, mid.y)), "grass down the middle: {}", track(mid.x, mid.y));
        let off = mid + side * (TRACK_HALF_WIDTH + 1.0);
        assert!(track(off.x, off.y) == 0.0);
        assert!(clearing(mid.x, mid.y) > 0.99 && clearing(off.x, off.y) > 0.99);
        let yard = o.yards[0][0].lerp(o.yards[0][2], 0.5);
        assert!(clearing(yard.x, yard.y) > 0.99);
        assert!(clearing(-2000.0, 2000.0) == 0.0);
    }
}
