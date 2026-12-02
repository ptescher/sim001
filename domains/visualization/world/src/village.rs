//! A ski town on the valley floor, north-east of the field: a main street and a cross street round
//! a square, a church with a tower on the square, two hotels and a few shops on it, lodges near it
//! and along the main street toward the lift, chalets along the streets and along two lanes that
//! carry on from the cross street's ends, holiday chalets up the lower slopes on drives of their
//! own, a road out to the field, and a chairlift from the edge of the town up the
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
/// A chair's seat hangs this far (m) below the haul rope, and comes round a station this far above
/// its deck: knee height, to sit down on.
pub const CHAIR_HANG: f32 = 2.62;
pub const SEAT_ABOVE_DECK: f32 = 0.55;
/// The rope sags this share of a span in the middle.
pub const CABLE_SAG: f32 = 0.012;
/// A station's deck, in the station's frame ([`Lift::at_station`]): from this far behind its
/// bullwheel to this far in front, toward the other station, and this far either side (m).
pub const DECK_OUT: (f32, f32) = (-6.0, 9.0);
pub const DECK_ACROSS: f32 = 5.5;
/// A terminal's roof over the bullwheel: from `TERMINAL_OUT.0` to `.1` along, `TERMINAL_ACROSS`
/// either side, its top this high over the deck (m).
pub const TERMINAL_OUT: (f32, f32) = (-5.0, 4.0);
pub const TERMINAL_ACROSS: f32 = 4.6;
pub const TERMINAL_HEIGHT: f32 = 6.2;
/// The queue at the bottom station: rows of posts and ropes across, the first this far behind the
/// bullwheel, then a lane's width apart, from `QUEUE_ACROSS.0` to `.1` (m).
pub const QUEUE_ROWS: usize = 5;
pub const QUEUE_FIRST: f32 = -7.5;
pub const QUEUE_LANE: f32 = 1.6;
pub const QUEUE_ACROSS: (f32, f32) = (-1.0, 6.5);
/// Half the width of a street (m), and of the piste.
pub const STREET_HALF_WIDTH: f32 = 4.0;
/// Half the width of a footpath (m).
pub const PATH_HALF_WIDTH: f32 = 1.3;
pub const PISTE_HALF_WIDTH: f32 = 30.0;
/// How many holiday chalets stand out on the lower slopes, beyond the streets.
const HOLIDAY_CHALETS: usize = 14;

/// What a structure of the town is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Chalet,
    Shop,
    Hotel,
    /// The church's nave (a building) and its tower (drawn by the engine).
    Church,
    Tower,
    /// The lift's hut at the bottom station and the restaurant at the top: houses.
    LiftStation,
    Pylon,
    /// A lift terminal's deck or the roof over its bullwheel, and the ticket hut: drawn by the
    /// engine (`piste`), solid to the drone.
    Terminal,
    Kiosk,
}

impl Kind {
    /// Whether it is set into the slope as a house is, on a terrace and a plinth: the houses, the
    /// church and its tower, and the lift's huts.
    pub fn terraced(self) -> bool {
        matches!(self, Kind::Chalet | Kind::Shop | Kind::Hotel | Kind::Church | Kind::Tower | Kind::LiftStation)
    }

    /// How a building of this kind is built: the hotels and the shops on the square are lodges,
    /// the houses chalets.
    pub fn look(self) -> Look {
        match self {
            Kind::Hotel | Kind::Shop | Kind::LiftStation => Look::Lodge,
            Kind::Chalet => Look::Chalet,
            Kind::Church | Kind::Tower | Kind::Pylon | Kind::Terminal | Kind::Kiosk => Look::Plain,
        }
    }
}

/// One structure: its box (centred, `size` across, turned by `yaw` about +Y) and its roof. A
/// house's box starts at its ground floor ([`Structure::floor`]); under it a stone plinth reaches
/// `plinth` metres down into the ground, the basement storey where the slope falls away. Its front,
/// the face it turns to the street (`front`, the way that face looks), stands at the street's level.
#[derive(Clone, Copy, Debug)]
pub struct Structure {
    pub kind: Kind,
    pub center: Vec3,
    pub size: Vec3,
    pub yaw: f32,
    pub roof: Roof,
    pub front: Vec2,
    pub plinth: f32,
}

impl Structure {
    /// The level of its ground floor: the bottom of its box (m).
    pub fn floor(&self) -> f32 {
        self.center.y - self.size.y / 2.0
    }

    /// From the box's own frame (x, z) to the ground's.
    pub fn to_world(&self, local: Vec2) -> Vec2 {
        let (s, c) = self.yaw.sin_cos();
        self.center.xz() + Vec2::new(local.x * c + local.y * s, -local.x * s + local.y * c)
    }

    /// From the ground's (x, z) into the box's own frame.
    pub fn to_local(&self, p: Vec2) -> Vec2 {
        let d = p - self.center.xz();
        let (s, c) = self.yaw.sin_cos();
        Vec2::new(d.x * c - d.y * s, d.x * s + d.y * c)
    }

    /// The middle of its front face (x, z), and half the face's length.
    pub fn front_face(&self) -> (Vec2, f32) {
        let l = self.to_local(self.center.xz() + self.front);
        let (hx, hz) = (self.size.x / 2.0, self.size.z / 2.0);
        if l.x.abs() > l.y.abs() {
            (self.to_world(Vec2::new(hx * l.x.signum(), 0.0)), hz)
        } else {
            (self.to_world(Vec2::new(0.0, hz * l.y.signum())), hx)
        }
    }
}

/// The chairlift: its two bullwheels' feet (on the ground), each pylon's foot and top, the cable's
/// height at each end, and the height of each station's deck (bottom, top), where the chairs come
/// round at knee height.
#[derive(Clone, Debug)]
pub struct Lift {
    pub bottom: Vec3,
    pub top: Vec3,
    pub pylons: Vec<(Vec3, f32)>,
    pub cable_bottom: f32,
    pub cable_top: f32,
    pub decks: [f32; 2],
}

impl Lift {
    /// Up the lift (x, z).
    pub fn dir(&self) -> Vec2 {
        (self.top.xz() - self.bottom.xz()).normalize()
    }

    /// To the right looking up the lift (x, z): the side the chairs go up.
    pub fn side(&self) -> Vec2 {
        self.dir().perp()
    }

    /// A point (x, z) of station `end` (0 the bottom, 1 the top): `out` from its bullwheel toward
    /// the other station and `across` to the right looking up the lift.
    pub fn at_station(&self, end: usize, out: f32, across: f32) -> Vec2 {
        station_point([self.bottom.xz(), self.top.xz()][end], self.dir(), end, out, across)
    }

    /// The posts of the queue at the bottom station, row by row (x, z): each row a rope from post
    /// to post, open at one end, the next row open at the other, so that the queue snakes.
    pub fn queue_rows(&self) -> Vec<Vec<Vec2>> {
        queue_rows_at(self.bottom.xz(), self.dir())
    }

    /// Where the queue at the bottom station starts (x, z).
    pub fn queue_entrance(&self) -> Vec2 {
        queue_entrance_at(self.bottom.xz(), self.dir())
    }

    /// The cable's supports: (share of the way up, height), from the bottom station's bullwheel and
    /// the sheaves at the front of its deck (which hold the rope level over the deck) over each
    /// pylon's top to the top station's.
    pub fn supports(&self) -> Vec<(f32, f32)> {
        let (a, b) = (self.bottom.xz(), self.top.xz());
        let length = a.distance(b);
        let front = DECK_OUT.1 / length;
        let mut out = vec![(0.0, self.cable_bottom), (front, self.cable_bottom)];
        out.extend(self.pylons.iter().map(|&(foot, h)| (foot.xz().distance(a) / length, foot.y + h)));
        out.push((1.0 - front, self.cable_top));
        out.push((1.0, self.cable_top));
        out
    }

    /// How far (m) the rope sags below the straight line from support to support at `t`: a parabola,
    /// `CABLE_SAG` of the span deep in its middle (none over the decks, where it is held level).
    pub fn sag_at(&self, t: f32) -> f32 {
        let s = self.supports();
        let length = self.bottom.xz().distance(self.top.xz());
        let i = s.partition_point(|&(f, _)| f <= t).clamp(1, s.len() - 1);
        let (f0, f1) = (s[i - 1].0, s[i].0);
        let span = (f1 - f0) * length;
        if span <= 2.0 * DECK_OUT.1 {
            return 0.0;
        }
        let u = ((t - f0) / (f1 - f0)).clamp(0.0, 1.0);
        4.0 * CABLE_SAG * span * u * (1.0 - u)
    }

    /// The cable's height (m) at a point `t` of the way from the bottom station to the top (0 to 1):
    /// straight from one support to the next (it sags below that by [`Lift::sag_at`]).
    pub fn cable_at(&self, t: f32) -> f32 {
        let s = self.supports();
        let i = s.partition_point(|&(f, _)| f <= t).clamp(1, s.len() - 1);
        let ((f0, h0), (f1, h1)) = (s[i - 1], s[i]);
        h0 + (h1 - h0) * ((t - f0) / (f1 - f0).max(1e-6)).clamp(0.0, 1.0)
    }
}

/// The top station's bench: where the slope is gentlest near the height the lift climbs to, a level
/// shelf cut into the mountainside (cut on the uphill side, filled on the downhill one, with banks
/// round it) for the terminal, the restaurant and its terrace, as real summit stations stand on a
/// shoulder of the slope. In the top station's frame ([`Lift::at_station`]) it is level from
/// `BENCH_OUT.0` to `.1` and `BENCH_ACROSS.0` to `.1`, and blends into the slope over `BENCH_BANK`.
#[derive(Clone, Copy, Debug)]
pub struct Bench {
    /// The lift's foot, its direction up the slope and its length (m), to the top bullwheel.
    pub foot: Vec2,
    pub dir: Vec2,
    pub length: f32,
    /// The level of the shelf (m).
    pub height: f32,
}

pub const BENCH_OUT: (f32, f32) = (-11.0, 31.0);
pub const BENCH_ACROSS: (f32, f32) = (-9.0, 15.0);
pub const BENCH_BANK: f32 = 24.0;

static BENCH: OnceLock<Bench> = OnceLock::new();

/// The lift's line, worked out on the ground as it lies (`terrain::natural_height`): from the
/// town's north-east edge toward the slope, the top where the land is gentlest among the places
/// that have climbed about `LIFT_RISE`, the bench at the natural ground's height there.
fn bench_of() -> Bench {
    *BENCH.get_or_init(|| {
        let along = Vec2::new(1.0, 0.35).normalize();
        let foot = CENTRE + along * 250.0 + along.perp() * 90.0;
        let dir = (LIFT_TOWARDS - foot).normalize();
        let natural = |p: Vec2| terrain::natural_height(p.x, p.y);
        let h0 = natural(foot);
        let at = |t: f32, out: f32, across: f32| station_point(foot + dir * t, dir, 1, out, across);
        // How much the ground rises and falls under the bench: what would have to be cut and filled.
        let spread = |t: f32| {
            let mut hs = vec![];
            for i in 0..=6 {
                for j in 0..=4 {
                    let out = BENCH_OUT.0 + (BENCH_OUT.1 - BENCH_OUT.0) * i as f32 / 6.0;
                    let across = BENCH_ACROSS.0 + (BENCH_ACROSS.1 - BENCH_ACROSS.0) * j as f32 / 4.0;
                    hs.push(natural(at(t, out, across)));
                }
            }
            hs.iter().fold(f32::MIN, |a, &b| a.max(b)) - hs.iter().fold(f32::MAX, |a, &b| a.min(b))
        };
        let mut best: Option<(f32, f32)> = None;
        let mut t = 300.0;
        // The highest the line has climbed so far: the top is never below a ridge it crossed.
        let mut highest = f32::MIN;
        while t < LIFT_LENGTH {
            let rise = natural(foot + dir * t) - h0;
            highest = highest.max(rise);
            if (LIFT_RISE - 40.0..LIFT_RISE + 40.0).contains(&rise) && rise > highest - 3.0 {
                let s = spread(t);
                if best.is_none_or(|(_, b)| s < b) {
                    best = Some((t, s));
                }
            }
            t += 5.0;
        }
        let length = best.map_or(LIFT_LENGTH, |b| b.0);
        let mid = at(length, (BENCH_OUT.0 + BENCH_OUT.1) / 2.0, (BENCH_ACROSS.0 + BENCH_ACROSS.1) / 2.0);
        Bench { foot, dir, length, height: natural(mid) }
    })
}

/// The ground at (x, z), `natural` as the land lies, with the top station's bench cut into it.
pub fn benched(x: f32, z: f32, natural: f32) -> f32 {
    if !crate::environment::has_village() {
        return natural;
    }
    let b = bench_of();
    let head = b.foot + b.dir * b.length;
    let d = Vec2::new(x, z) - head;
    // Out toward the bottom station, across to the right looking up.
    let (out, across) = (-d.dot(b.dir), d.dot(b.dir.perp()));
    let gap = |v: f32, (lo, hi): (f32, f32)| (lo - v).max(v - hi).max(0.0);
    let off = gap(out, BENCH_OUT).hypot(gap(across, BENCH_ACROSS));
    if off >= BENCH_BANK {
        return natural;
    }
    let w = 1.0 - terrain::smoothstep(0.0, BENCH_BANK, off);
    natural + (b.height - natural) * w
}

fn station_point(wheel: Vec2, dir: Vec2, end: usize, out: f32, across: f32) -> Vec2 {
    let toward = if end == 0 { dir } else { -dir };
    wheel + toward * out + dir.perp() * across
}

fn queue_rows_at(wheel: Vec2, dir: Vec2) -> Vec<Vec<Vec2>> {
    let (a, b) = QUEUE_ACROSS;
    let row = |k: usize| QUEUE_FIRST - QUEUE_LANE * k as f32;
    // Closed down the far end, and at the near end but for the way in and the way out.
    let sides = [(a, row(0), row(QUEUE_ROWS - 1)), (b, row(1), row(QUEUE_ROWS - 2))].map(|(across, o0, o1)| {
        let n = ((o0 - o1) / 2.0).ceil() as usize;
        (0..=n).map(|j| station_point(wheel, dir, 0, o0 + (o1 - o0) * j as f32 / n as f32, across)).collect()
    });
    let rows = (0..QUEUE_ROWS).map(|k| {
        let out = QUEUE_FIRST - QUEUE_LANE * k as f32;
        // The last row closes the queue; the others leave a gap at alternate ends.
        let (from, to) = match k {
            k if k == QUEUE_ROWS - 1 => (a, b),
            k if k % 2 == 0 => (a, b - 1.4),
            _ => (a + 1.4, b),
        };
        let n = ((to - from) / 2.0).ceil() as usize;
        (0..=n).map(|j| station_point(wheel, dir, 0, out, from + (to - from) * j as f32 / n as f32)).collect()
    });
    rows.chain(sides).collect()
}

fn queue_entrance_at(wheel: Vec2, dir: Vec2) -> Vec2 {
    let out = QUEUE_FIRST - QUEUE_LANE * (QUEUE_ROWS as f32 - 1.5);
    station_point(wheel, dir, 0, out, QUEUE_ACROSS.1 + 1.0)
}

/// The car park by the lift: a paved rectangle, `half` its half size along and across its own
/// axes, turned by `yaw` like a building.
#[derive(Clone, Copy, Debug, Default)]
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
    /// The residential lanes that carry on from the ends of the cross street, curving along the
    /// slope, as polylines (their segments are among the streets too).
    pub lanes: Vec<Vec<Vec2>>,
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
    /// The shops, cafés and hotel doors on the ground floors of the houses that front the square
    /// and the main street ([`Shopfront`]).
    pub shops: Vec<Shopfront>,
    /// The level shelves cut into the slope for the houses ([`Terrace`]), and the stone walls that
    /// hold the slope up behind the deep ones.
    pub terraces: Terraces,
    pub retaining_walls: Vec<RetainingWall>,
    pub churchyard: Churchyard,
}

/// What a ground floor on the square or the main street is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Trade {
    Bakery,
    Konditorei,
    Cafe,
    /// Ski hire and sports gear.
    Sport,
    Pharmacy,
    /// A hotel's front door and lobby.
    Hotel,
    Butcher,
    Books,
    /// Dirndls and loden.
    Costume,
    Cheese,
    Souvenirs,
    Florist,
}

impl Trade {
    /// Whether it puts tables out in front.
    pub fn terrace(self) -> bool {
        matches!(self, Trade::Cafe | Trade::Konditorei | Trade::Hotel)
    }

    /// Whether skiers leave their skis (in summer, cyclists their bikes) in a rack outside.
    pub fn rack(self) -> bool {
        matches!(self, Trade::Sport | Trade::Hotel)
    }
}

/// The names over the shops' doors, by trade: made-up alpine names, a row of the engine's
/// lettering each.
pub const SHOP_NAMES: [(Trade, &str); 36] = [
    (Trade::Bakery, "BÄCKEREI HUBER"),
    (Trade::Bakery, "BÄCKEREI MOSER"),
    (Trade::Bakery, "BROT & ZEIT"),
    (Trade::Bakery, "DORFBÄCKEREI"),
    (Trade::Konditorei, "KONDITOREI"),
    (Trade::Konditorei, "KONDITOREI STEINER"),
    (Trade::Cafe, "CAFÉ EDELWEISS"),
    (Trade::Cafe, "CAFÉ ZENTRAL"),
    (Trade::Cafe, "CAFÉ ALPENBLICK"),
    (Trade::Cafe, "WEINSTUBE"),
    (Trade::Cafe, "CAFÉ AM PLATZ"),
    (Trade::Sport, "SKIVERLEIH"),
    (Trade::Sport, "SPORT ALPIN"),
    (Trade::Sport, "BERGSPORT"),
    (Trade::Sport, "SKISCHULE"),
    (Trade::Sport, "SPORT HAUSER"),
    (Trade::Sport, "SKI & BIKE"),
    (Trade::Pharmacy, "APOTHEKE"),
    (Trade::Hotel, "HOTEL ALPENROSE"),
    (Trade::Hotel, "HOTEL KRONE"),
    (Trade::Hotel, "HOTEL ALPINA"),
    (Trade::Hotel, "HOTEL POST"),
    (Trade::Hotel, "GASTHOF LAMM"),
    (Trade::Hotel, "HOTEL BERGHOF"),
    (Trade::Butcher, "METZGEREI GRUBER"),
    (Trade::Butcher, "METZGEREI"),
    (Trade::Books, "BUCHHANDLUNG"),
    (Trade::Books, "BÜCHER & PAPIER"),
    (Trade::Costume, "TRACHTEN MODE"),
    (Trade::Costume, "LODEN & TRACHT"),
    (Trade::Cheese, "KÄSEREI"),
    (Trade::Cheese, "KÄSE & WEIN"),
    (Trade::Souvenirs, "SOUVENIRS"),
    (Trade::Souvenirs, "GESCHENKE"),
    (Trade::Florist, "BLUMEN"),
    (Trade::Florist, "BLUMENHAUS"),
];

/// A shop's front on the ground floor of a house facing the square or the main street: the
/// middle of its front `at` on the face of the house's box (x, z), `out` the way that face looks,
/// `half` its width either way along the face, and its door `door` metres along from `at` (to the
/// left looking at it, `out.perp()`, is positive). Its name is row `name` of [`SHOP_NAMES`].
#[derive(Clone, Copy, Debug)]
pub struct Shopfront {
    pub house: usize,
    pub trade: Trade,
    pub name: usize,
    pub at: Vec2,
    pub out: Vec2,
    pub half: f32,
    pub door: f32,
}

impl Shopfront {
    /// Along the front, to the left looking at it from the street.
    pub fn along(&self) -> Vec2 {
        -self.out.perp()
    }

    /// The point `x` along the front and `z` out from it.
    pub fn point(&self, x: f32, z: f32) -> Vec2 {
        self.at + self.along() * x + self.out * z
    }
}

/// How far out from a shop's front its frontage reaches (m): its terrace, its racks and the way
/// to its door. No path crosses it and no other house stands in it.
pub const FRONTAGE: f32 = 3.0;

static VILLAGE: OnceLock<Village> = OnceLock::new();

/// The town, if this scene has it.
pub fn village() -> Option<&'static Village> {
    crate::environment::has_village().then(|| VILLAGE.get_or_init(|| terrain::laying_out(lay_out)))
}

/// How far a house's floor stands above the ground at its street door: a step (m).
pub const DOOR_STEP: f32 = 0.15;
/// How far (m) the ground may stand over a house's floor at its walls: where a terrace may not be
/// cut deep enough, next to a street, the floor is raised to keep to it.
const BURIED_AT_MOST: f32 = 0.2;
/// Round a house, the level terrace cut for it reaches this far out from its walls (m); beyond, the
/// slope it was cut from comes back: over `TERRACE_BANK` where the cut is shallow, behind a stone
/// retaining wall `RETAINING_THICK` thick where it is deeper.
pub const TERRACE_APRON: f32 = 2.5;
pub const TERRACE_BANK: f32 = 3.0;
pub const RETAINING_THICK: f32 = 0.6;
/// A cut at least this deep (m) is held by a retaining wall.
const RETAINING_FROM: f32 = 0.35;
/// One retaining wall holds up at most this much ground (m): a deeper cut steps down in two walls
/// with a planted shelf `TERRACE_SHELF` wide between them, and the terrace's cut reaches at most
/// `TERRACE_REACH` out from the walls.
pub const RETAINING_STEP: f32 = 1.4;
pub const TERRACE_SHELF: f32 = 2.2;
pub const TERRACE_REACH: f32 = TERRACE_APRON + 2.0 * RETAINING_THICK + TERRACE_SHELF;

/// How far out from a house's walls its terrace's cut may reach (m): its shelf's second wall, or
/// the bank of a shallow cut.
fn terrace_reach() -> f32 {
    TERRACE_REACH.max(TERRACE_APRON + TERRACE_BANK)
}

/// A house's box set into the slope: its front, the face it turns to the nearest street, at the
/// level of that street. Its floor is a step above the ground at the middle of its front, and the
/// ground round it is cut down to that level ([`Terrace`]); next to a street, where the cut stops
/// short of the paving, the floor is raised as far as it must be for the ground there to stay
/// under it (the high end of a long front on a sloping street). Where the slope falls away from
/// it, its stone plinth goes down to the ground (worked out once the terraces are cut,
/// [`plinths_and_walls`]). A kiosk stands on its lowest corner.
fn standing(
    kind: Kind,
    at: Vec2,
    size: Vec3,
    yaw: f32,
    roof: Roof,
    streets: &[(Vec2, Vec2)],
    others: &[Structure],
) -> Structure {
    let front = front_of(at, size, yaw, streets, others);
    let mut s = Structure { kind, center: Vec3::new(at.x, 0.0, at.y), size, yaw, roof, front, plinth: 0.0 };
    let ground = |p: Vec2| terrain::ground_height(p.x, p.y);
    let (hx, hz) = (size.x / 2.0, size.z / 2.0);
    if !kind.terraced() {
        let corners = [(-hx, -hz), (hx, -hz), (hx, hz), (-hx, hz)].map(|(x, z)| ground(s.to_world(Vec2::new(x, z))));
        // Sunk a little, so that the ground at the high corner meets the wall.
        let foot = corners.into_iter().fold(f32::MAX, f32::min) - 0.3;
        s.center.y = foot + size.y / 2.0;
        return s;
    }
    let (face, _) = s.front_face();
    let mut floor = ground(face + front * 0.6) + DOOR_STEP;
    // The terrace's cut, `kept` short of the paving, leaves (1 - kept) of the ground's height over
    // its level standing.
    for p in walls_round(&s, 0.3, 1.0) {
        let left = 1.0 - kept(p, streets);
        if left > 0.0 {
            floor = floor.max(ground(p) + DOOR_STEP - (DOOR_STEP + BURIED_AT_MOST) / left);
        }
    }
    s.center.y = floor + size.y / 2.0;
    s
}

/// How much of a terrace's cut is made at `p`, 0 to 1: none on a street or the square, all of it a
/// metre or so off their edge.
fn kept(p: Vec2, streets: &[(Vec2, Vec2)]) -> f32 {
    let street = streets.iter().map(|&(a, b)| seg_dist(p, a, b)).fold(f32::MAX, f32::min);
    terrain::smoothstep(STREET_HALF_WIDTH + 0.3, STREET_HALF_WIDTH + 1.2, street)
        * terrain::smoothstep(SQUARE_RADIUS + 0.3, SQUARE_RADIUS + 1.2, p.distance(CENTRE))
}

/// Points round the walls of `s`'s box, `out` metres out from it, at most `step` apart.
fn walls_round(s: &Structure, out: f32, step: f32) -> Vec<Vec2> {
    let (hx, hz) = (s.size.x / 2.0 + out, s.size.z / 2.0 + out);
    let corners = [(-hx, -hz), (hx, -hz), (hx, hz), (-hx, hz), (-hx, -hz)].map(|(x, z)| s.to_world(Vec2::new(x, z)));
    points_along(&corners, step)
}

/// The way a house at `at`, `size` across and turned by `yaw`, looks to its street: the one of its
/// four faces most turned toward the nearest point of the nearest street that has room in front of
/// it for a door (no house of `others` standing a few metres before it).
fn front_of(at: Vec2, size: Vec3, yaw: f32, streets: &[(Vec2, Vec2)], others: &[Structure]) -> Vec2 {
    let to = streets
        .iter()
        .map(|&(a, b)| {
            let ab = b - a;
            a + ab * ((at - a).dot(ab) / ab.length_squared().max(1e-6)).clamp(0.0, 1.0)
        })
        .min_by(|a, b| a.distance(at).total_cmp(&b.distance(at)))
        .map_or(Vec2::X, |q| (q - at).normalize_or(Vec2::X));
    let (s, c) = yaw.sin_cos();
    let mut faces = [
        (Vec2::new(c, -s), size.x / 2.0),
        (Vec2::new(-c, s), size.x / 2.0),
        (Vec2::new(s, c), size.z / 2.0),
        (Vec2::new(-s, -c), size.z / 2.0),
    ];
    faces.sort_by(|a, b| b.0.dot(to).total_cmp(&a.0.dot(to)));
    let open = |(n, reach): (Vec2, f32)| {
        (1..=6).all(|k| {
            let p = at + n * (reach + 0.5 * k as f32);
            [-1.0, 0.0, 1.0].iter().all(|&x| others.iter().all(|o| !inside(o, p + n.perp() * x, 0.3)))
        })
    };
    faces.iter().copied().find(|&f| f.0.dot(to) > -0.3 && open(f)).unwrap_or(faces[0]).0
}

/// The level shelf cut into the slope for a house: its box's footprint (centred at `center`,
/// `half` either way in its own frame, turned by `yaw`), level at `level` out to
/// [`TERRACE_APRON`] beyond its walls. Only cut, never filled: where the slope falls away the
/// house's plinth carries it. The ground under a street or the square is not cut.
#[derive(Clone, Debug)]
pub struct Terrace {
    pub center: Vec2,
    pub yaw: f32,
    pub half: Vec2,
    pub level: f32,
    /// The streets near enough to it that the cut stops short of them.
    streets: Vec<(Vec2, Vec2)>,
}

impl Terrace {
    fn of(s: &Structure, streets: &[(Vec2, Vec2)]) -> Terrace {
        let (offset, half) = footprint(s);
        let center = s.to_world(offset);
        let reach = half.length() + terrace_reach() + STREET_HALF_WIDTH + 2.0;
        let near = streets.iter().copied().filter(|&(a, b)| seg_dist(center, a, b) < reach).collect();
        Terrace { center, yaw: s.yaw, half, level: s.floor() - DOOR_STEP, streets: near }
    }

    /// How far out beyond its walls `p` is (m, the larger of the two ways; inside, negative).
    fn off(&self, p: Vec2) -> f32 {
        let d = p - self.center;
        let (s, c) = self.yaw.sin_cos();
        let local = Vec2::new(d.x * c - d.y * s, d.x * s + d.y * c);
        (local.abs() - self.half).max_element()
    }

    /// How far (m) it cuts the ground at `p`, `ground` high there before it is cut.
    fn cut(&self, p: Vec2, ground: f32) -> f32 {
        let depth = ground - self.level;
        if depth <= 0.0 {
            return 0.0;
        }
        let off = self.off(p);
        // A gentle bank where the cut is shallow, a wall's thickness where it is deep.
        let width = TERRACE_BANK
            - (TERRACE_BANK - RETAINING_THICK) * terrain::smoothstep(RETAINING_FROM - 0.1, RETAINING_FROM + 0.3, depth);
        let w = 1.0 - terrain::smoothstep(TERRACE_APRON, TERRACE_APRON + width, off);
        // Where it is deeper than one wall holds, a shelf behind the first wall, cut half as deep,
        // and a second wall behind that: the shelf follows the slope at half its fall, a planted
        // bank between two low walls.
        let shelf = TERRACE_APRON + RETAINING_THICK + TERRACE_SHELF;
        let on_shelf = 1.0 - terrain::smoothstep(shelf, shelf + RETAINING_THICK, off);
        let half_cut = depth / 2.0 * terrain::smoothstep(0.8 * RETAINING_STEP, 1.2 * RETAINING_STEP, depth);
        let cut = (w * depth).max(on_shelf * half_cut);
        if cut <= 0.0 {
            return 0.0;
        }
        cut * kept(p, &self.streets)
    }
}

/// The box a structure's terrace is cut round, in its own frame (its middle and half its size
/// either way): its walls, or the church's churchyard ([`CHURCHYARD`]).
fn footprint(s: &Structure) -> (Vec2, Vec2) {
    if s.kind == Kind::Church {
        ((CHURCHYARD.0 + CHURCHYARD.1) / 2.0, (CHURCHYARD.1 - CHURCHYARD.0) / 2.0)
    } else {
        (Vec2::ZERO, Vec2::new(s.size.x, s.size.z) / 2.0)
    }
}

/// The town's terraces, by where they are on the ground: a grid of cells, each with the terraces
/// that reach into it.
#[derive(Clone, Debug, Default)]
pub struct Terraces {
    pub list: Vec<Terrace>,
    lo: Vec2,
    nx: i32,
    nz: i32,
    cells: Vec<Vec<u32>>,
}

impl Terraces {
    fn new(list: Vec<Terrace>) -> Terraces {
        if list.is_empty() {
            return Terraces::default();
        }
        let reach = |t: &Terrace| Vec2::splat(t.half.length() + terrace_reach());
        let (mut lo, mut hi) = (Vec2::MAX, Vec2::MIN);
        for t in &list {
            (lo, hi) = (lo.min(t.center - reach(t)), hi.max(t.center + reach(t)));
        }
        let (nx, nz) = (((hi.x - lo.x) / CELL).ceil() as i32, ((hi.y - lo.y) / CELL).ceil() as i32);
        let mut cells = vec![vec![]; (nx * nz) as usize];
        for (k, t) in list.iter().enumerate() {
            let (a, b) = (t.center - reach(t), t.center + reach(t));
            let (i0, j0) = (((a.x - lo.x) / CELL).floor() as i32, ((a.y - lo.y) / CELL).floor() as i32);
            let (i1, j1) = (((b.x - lo.x) / CELL).floor() as i32, ((b.y - lo.y) / CELL).floor() as i32);
            for j in j0.max(0)..=j1.min(nz - 1) {
                for i in i0.max(0)..=i1.min(nx - 1) {
                    cells[(j * nx + i) as usize].push(k as u32);
                }
            }
        }
        Terraces { list, lo, nx, nz, cells }
    }

    /// The ground at `p`, `ground` high before the terraces are cut into it: cut as deep as the
    /// deepest terrace there cuts it, but on the terrace of the house nearest it no deeper than
    /// that terrace's level (a neighbour's deeper terrace stops at a retaining wall round it, or
    /// halfway between the two houses).
    pub fn ground(&self, p: Vec2, ground: f32) -> f32 {
        if self.cells.is_empty() {
            return ground;
        }
        let (i, j) = (((p.x - self.lo.x) / CELL).floor() as i32, ((p.y - self.lo.y) / CELL).floor() as i32);
        if i < 0 || j < 0 || i >= self.nx || j >= self.nz {
            return ground;
        }
        let near = &self.cells[(j * self.nx + i) as usize];
        let cut = near.iter().map(|&k| self.list[k as usize].cut(p, ground)).fold(0.0, f32::max);
        let h = ground - cut;
        // The nearest house's terrace, and how much nearer it is than the next.
        let (mut first, mut second) = ((f32::MAX, 0usize), f32::MAX);
        for &k in near {
            let off = self.list[k as usize].off(p);
            if off < first.0 {
                (first, second) = ((off, k as usize), first.0);
            } else {
                second = second.min(off);
            }
        }
        let t = &self.list[first.1];
        let floor = ground.min(t.level);
        if floor <= h {
            return h;
        }
        let own = (1.0 - terrain::smoothstep(TERRACE_APRON, TERRACE_APRON + RETAINING_THICK, first.0))
            * terrain::smoothstep(0.0, 0.4, second - first.0);
        h + own * (floor - h)
    }
}

/// A stretch of stone retaining wall at the back of a terrace, holding up the slope it was cut
/// from: `length` along its own x (turned by `yaw` about +Y, as a building is), `thick` across,
/// from `foot` (in the ground) to `top` (a coping a little over the ground behind it).
#[derive(Clone, Copy, Debug)]
pub struct RetainingWall {
    pub center: Vec2,
    pub yaw: f32,
    pub length: f32,
    pub thick: f32,
    pub foot: f32,
    pub top: f32,
}

/// The churchyard round the church, as round a Tyrolean parish church: the church's terrace is
/// cut round it (not only round the church's walls), its graves stand in rows on the level ground
/// there, and a low wall goes round it where no retaining wall does. In the church's frame it
/// reaches from `CHURCHYARD.0` to `.1`, and [`TERRACE_APRON`] beyond.
#[derive(Clone, Debug, Default)]
pub struct Churchyard {
    /// The level ground of the churchyard, as a rectangle (x, z).
    pub area: CarPark,
    /// The church's door, at the front of its porch (x, z), and the way it looks out.
    pub door: Vec2,
    pub out: Vec2,
    pub graves: Vec<Grave>,
    /// Its low walls, where no retaining wall holds up the slope round it: as retaining walls are,
    /// from `foot` in the ground to `top`.
    pub walls: Vec<RetainingWall>,
}

/// In the church's frame, the box the churchyard's terrace is cut round: the church, its tower,
/// and the ground north of them for the graves (m).
pub const CHURCHYARD: (Vec2, Vec2) = (Vec2::new(-18.0, -5.5), Vec2::new(12.0, 9.0));
/// The church's porch, on its front: this deep, this far either side of the middle (m).
pub const PORCH_DEPTH: f32 = 2.6;
pub const PORCH_HALF: f32 = 2.1;
/// A grave is this long and this wide; its rows are this far apart, and the graves of a row this
/// far apart (m).
pub const GRAVE_LENGTH: f32 = 1.9;
pub const GRAVE_WIDTH: f32 = 0.8;
const GRAVE_ROWS: f32 = 2.8;
const GRAVE_APART: f32 = 1.25;
/// A churchyard wall stands this high over the ground on its higher side (m).
pub const YARD_WALL: f32 = 0.9;

/// A grave: its cross at its head, standing on the ground (`head`), and the grave along `facing`
/// from it, east, as a grave lies; the cross wrought iron or wood, and on a few a lantern.
#[derive(Clone, Copy, Debug)]
pub struct Grave {
    pub head: Vec3,
    pub facing: Vec2,
    pub iron: bool,
    pub lantern: bool,
}

impl Grave {
    /// The grave's outline on the ground (x, z): its head, its foot and its four corners.
    pub fn outline(&self) -> [Vec2; 6] {
        let (h, f, s) = (self.head.xz(), self.facing * GRAVE_LENGTH, self.facing.perp() * GRAVE_WIDTH / 2.0);
        [h, h + f, h + s, h - s, h + f + s, h + f - s]
    }
}

thread_local! {
    /// Set while this thread lays the town out: the ground it asks about then is the ground before
    /// the terraces are cut (they are cut for the houses it is placing).
    static LAYING_OUT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// The ground at (x, z), `ground` high as the land lies (with the stream and the lift's bench cut
/// into it), with the houses' terraces cut into it.
pub fn terraced(x: f32, z: f32, ground: f32) -> f32 {
    if LAYING_OUT.with(|l| l.get()) {
        return ground;
    }
    match village() {
        Some(v) => v.terraces.ground(Vec2::new(x, z), ground),
        None => ground,
    }
}

/// The ground at `p` of the town as laid out so far: its terraces cut.
fn ground_of(v: &Village, p: Vec2) -> f32 {
    v.terraces.ground(p, terrain::ground_untouched(p.x, p.y))
}

/// Each house's plinth, down from its floor to below the lowest ground round its walls, and the
/// retaining walls round its terrace where the cut is deep, each a short stretch at its own height,
/// as a wall steps up a slope. None across a street, a path or another house.
fn plinths_and_walls(v: &mut Village) {
    for i in 0..v.structures.len() {
        let s = v.structures[i];
        if !s.kind.terraced() {
            continue;
        }
        let lowest = walls_round(&s, 0.15, 1.0).iter().map(|&p| ground_of(v, p)).fold(f32::MAX, f32::min);
        v.structures[i].plinth = (s.floor() - lowest + 0.3).max(DOOR_STEP + 0.3);
    }
    let mut walls = vec![];
    const PIECE: f32 = 1.5;
    for (i, s) in v.structures.iter().enumerate() {
        if !s.kind.terraced() {
            continue;
        }
        let (offset, half) = footprint(s);
        // The wall at the terrace's edge, and where the cut is deep the one behind its shelf.
        let rings = [TERRACE_APRON, TERRACE_APRON + RETAINING_THICK + TERRACE_SHELF];
        for (ring, axis, sign) in rings.iter().flat_map(|&r| [(r, 0, 1.0f32), (r, 0, -1.0), (r, 1, 1.0), (r, 1, -1.0)])
        {
            // Out along `axis` (0: x, 1: z) of the house's frame, on the `sign` side.
            let (n, a) = if axis == 0 { (Vec2::X, Vec2::Y) } else { (Vec2::Y, Vec2::X) };
            let out_at = half[axis] + ring;
            let reach = half[1 - axis] + ring + RETAINING_THICK;
            let count = (2.0 * reach / PIECE).ceil() as usize;
            let len = 2.0 * reach / count as f32;
            for k in 0..count {
                let t = -reach + len * (k as f32 + 0.5);
                let local = |o: f32| offset + n * sign * o + a * t;
                let mid = s.to_world(local(out_at + RETAINING_THICK / 2.0));
                let (f, b) = (s.to_world(local(out_at - 0.3)), s.to_world(local(out_at + RETAINING_THICK + 0.3)));
                let (front, back) = (ground_of(v, f), ground_of(v, b));
                // The step the terraces made there: the slope cut back behind it, or a neighbour's
                // terrace cut below this one in front of it.
                let was = terrain::ground_untouched(b.x, b.y) - terrain::ground_untouched(f.x, f.y);
                if (back - front - was).abs() < RETAINING_FROM {
                    continue;
                }
                let blocked = street_of(v, mid) < STREET_HALF_WIDTH + 1.0
                    || mid.distance(CENTRE) < SQUARE_RADIUS + 1.0
                    || path_of(v, mid) < PATH_HALF_WIDTH + 0.4
                    || v.rink.contains(mid, 1.0)
                    || v.car_park.contains(mid, 1.0)
                    || v.structures.iter().enumerate().any(|(j, o)| j != i && inside(o, mid, 0.5))
                    // (Where two terraces meet, one wall holds the step between them.)
                    || walls.iter().any(|w: &RetainingWall| w.center.distance(mid) < 0.8);
                if blocked {
                    continue;
                }
                let along = s.to_world(a) - s.center.xz();
                walls.push(RetainingWall {
                    center: mid,
                    yaw: (-along.y).atan2(along.x),
                    length: len + 0.02,
                    thick: RETAINING_THICK,
                    foot: front.min(back) - 0.4,
                    top: front.max(back) + 0.2,
                });
            }
        }
    }
    v.retaining_walls = walls;
}

fn rnd(i: u32, k: u32) -> f32 {
    terrain::hash_pub(i as i32 * 7919 + 13, k as i32 * 104_729 - 17)
}

fn lay_out() -> Village {
    // The ground asked about while the town is laid out is the ground before its terraces are cut.
    struct Laying;
    impl Drop for Laying {
        fn drop(&mut self) {
            LAYING_OUT.with(|l| l.set(false));
        }
    }
    LAYING_OUT.with(|l| l.set(true));
    let _laying = Laying;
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
    // The residential lanes, carrying on from the cross street's two ends along the slope: north,
    // round toward the foot of the piste, and south, curving west into a quarter of its own
    // beyond the main street's houses.
    let polyline =
        |segs: Vec<(Vec2, Vec2)>| -> Vec<Vec2> { segs.iter().map(|s| s.0).chain([segs[segs.len() - 1].1]).collect() };
    let lanes = vec![
        polyline(bezier(cross.1, cross.1 + across * 60.0, Vec2::new(625.0, 1005.0), Vec2::new(735.0, 975.0), 16)),
        polyline(bezier(cross.0, cross.0 - across * 45.0, Vec2::new(590.0, 450.0), Vec2::new(470.0, 490.0), 18)),
    ];
    for lane in &lanes {
        streets.extend(lane.windows(2).map(|w| (w[0], w[1])));
    }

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
    // To the end of the queue at the bottom station.
    let end = queue_entrance_at(lift_foot, (LIFT_TOWARDS - lift_foot).normalize());
    let curve = bezier(start, start + along * 60.0 + across * 12.0, end - along * 70.0 - across * 6.0, end, 16);
    paths.push(Path { points: curve.iter().map(|s| s.0).chain([end]).collect(), lit: true });

    // The square: the church on its north side (the nave across the square, the tower at its
    // west end), two hotels and the shops round the rest.
    let nave_at = CENTRE + across * 42.0;
    structures.push(standing(
        Kind::Church,
        nave_at,
        Vec3::new(24.0, 14.0, 11.0),
        street_yaw,
        Roof::Gable(50.0),
        &streets,
        &structures,
    ));
    let tower_at = nave_at - along * 15.0;
    // The tower is built with the nave, on its floor.
    let mut tower = standing(Kind::Tower, tower_at, Vec3::new(5.5, 30.0, 5.5), street_yaw, Roof::Other, &streets, &[]);
    tower.center.y = structures[0].floor() + tower.size.y / 2.0;
    structures.push(tower);
    for (k, side) in [(0u32, -1.0f32), (1, 1.0)] {
        let at = CENTRE - across * 40.0 + along * side * 32.0;
        let size = Vec3::new(30.0 + 6.0 * rnd(k, 1), 15.0 + 3.0 * rnd(k, 2), 14.0);
        structures.push(standing(Kind::Hotel, at, size, street_yaw, Roof::Gable(36.0), &streets, &structures));
    }
    for k in 0..4u32 {
        let side = if k % 2 == 0 { -1.0 } else { 1.0 };
        let at =
            CENTRE + along * side * (40.0 + 16.0 * (k / 2) as f32) + across * 30.0 * if k < 2 { 1.0 } else { -1.0 };
        if at.distance(nave_at) < 22.0 {
            continue;
        }
        structures.push(standing(
            Kind::Shop,
            at,
            Vec3::new(13.0, 8.0, 10.0),
            street_yaw,
            Roof::Gable(32.0),
            &streets,
            &structures,
        ));
    }

    // Along both streets: lodges (hotels and flats, four storeys and more) near the square and
    // along the main street toward the lift, and chalets beyond them, two rows deep, a garden
    // apart. None on the square.
    let mut n = 0u32;
    // A house goes where it is clear of the paving (every street and the car park, a pavement's
    // width off) and of the houses there already, and off the farms, the piste and the lift's line.
    let paving: Vec<Vec2> = streets
        .iter()
        .flat_map(|&(a, b)| {
            let n = (a.distance(b) / 2.0).ceil().max(1.0) as usize;
            (0..=n).map(move |k| a.lerp(b, k as f32 / n as f32))
        })
        .collect();
    let walking: Vec<Vec2> = paths.iter().flat_map(|p| points_along(&p.points, 2.0)).collect();
    let bench = bench_of();
    let lift_line = (bench.foot, bench.foot + bench.dir * bench.length);
    let piste_line = (lift_line.1 + bench.dir.perp() * 45.0, lift_line.0 + bench.dir.perp() * 45.0);
    let (tracks, rings) = crate::farms::ground_plan(&road, cross);
    let keeps_off = |house: &Structure| {
        let (at, reach) = (house.center.xz(), 0.5 * house.size.x.hypot(house.size.z));
        seg_dist(at, piste_line.0, piste_line.1) > PISTE_HALF_WIDTH + reach + 6.0
            && seg_dist(at, lift_line.0, lift_line.1) > reach + 14.0
            && tracks.iter().all(|t| line_dist(t, at) > reach + 9.0)
            && rings.iter().all(|r| !in_ring(r, at) && line_dist(r, at) > reach + 6.0)
    };
    let clear_of = |structures: &[Structure], house: &Structure, apart: f32| {
        let at = house.center.xz();
        paving.iter().all(|&p| !inside(house, p, STREET_HALF_WIDTH + 1.0))
            && walking.iter().all(|&p| !inside(house, p, PATH_HALF_WIDTH + 1.5))
            && rink.corners().iter().chain([&rink.centre]).all(|&c| !inside(house, c, 3.0))
            && !rink.contains(at, 0.5 * house.size.x.max(house.size.z) + 2.0)
            && car_park.corners().iter().chain([&car_park.centre]).all(|&c| !inside(house, c, 3.0))
            && !car_park.contains(at, 0.5 * house.size.x.max(house.size.z) + 2.0)
            && keeps_off(house)
            && structures.iter().all(|s| {
                let room = 0.5 * (house.size.x.max(house.size.z) + s.size.x.max(s.size.z)) * 0.85;
                at.distance(s.center.xz()) > room.max(apart)
            })
    };
    // A lodge, its long side and its balconies to the street, or a chalet, its gable to it.
    let lodge = |n: u32, dir: Vec2, big: bool| {
        let size = if big {
            Vec3::new(18.0 + 6.0 * rnd(n, 4), 12.5 + 4.0 * rnd(n, 5), 12.0 + 2.0 * rnd(n, 6))
        } else {
            Vec3::new(15.0 + 4.0 * rnd(n, 4), 11.5 + 2.0 * rnd(n, 5), 11.0 + 2.0 * rnd(n, 6))
        };
        (Kind::Hotel, size, yaw_of(dir), Roof::Gable(30.0 + 6.0 * rnd(n, 7)), 15.0 + 2.0 * rnd(n, 3))
    };
    let chalet = |n: u32, dir: Vec2, row: u32| {
        let size = Vec3::new(10.0 + 4.0 * rnd(n, 4), 8.0 + 3.0 * rnd(n, 5), 9.0 + 3.0 * rnd(n, 6));
        let offset = if row == 0 { 13.0 + 3.0 * rnd(n, 3) } else { 30.0 + 5.0 * rnd(n, 3) };
        let roof = Roof::Gable(40.0 + 6.0 * rnd(n, 7));
        (Kind::Chalet, size, yaw_of(dir) + std::f32::consts::FRAC_PI_2, roof, offset)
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
                    let from_square = a + dir * t - CENTRE;
                    // Toward the lift the main street is lined with lodges too.
                    let toward_lift = (a, b) == main && from_square.dot(dir) > 0.0 && from_square.length() < 235.0;
                    let near = from_square.length() < 150.0 || toward_lift;
                    let mut kinds = vec![];
                    if near && row == 0 {
                        kinds.push(lodge(n, dir, true));
                    }
                    kinds.push(chalet(n, dir, row));
                    for (kind, size, yaw, roof, offset) in kinds {
                        let at = a + dir * t + side_dir * side * offset;
                        let house = standing(kind, at, size, yaw, roof, &streets, &structures);
                        if at.distance(CENTRE) >= 62.0 && clear_of(&structures, &house, 12.0) {
                            structures.push(house);
                            break;
                        }
                    }
                }
            }
            t += 16.0 + 5.0 * rnd(n, 8);
        }
    }
    // Along the lanes: chalets in their gardens, a second row here and there, and now and then a
    // block of flats by the lane.
    for lane in &lanes {
        let len = line_length(lane);
        let mut t = 14.0;
        while t < len - 6.0 {
            let (p, dir) = at_length(lane, t);
            for side in [-1.0f32, 1.0] {
                for row in [0, 1] {
                    n += 1;
                    if row == 1 && rnd(n, 10) > 0.12 {
                        continue;
                    }
                    let mut kinds = vec![];
                    if row == 0 && rnd(n, 9) < 0.2 {
                        kinds.push(lodge(n, dir, false));
                    }
                    kinds.push(chalet(n, dir, row));
                    for (kind, size, yaw, roof, offset) in kinds {
                        let house =
                            standing(kind, p + dir.perp() * side * offset, size, yaw, roof, &streets, &structures);
                        if clear_of(&structures, &house, 12.0) {
                            structures.push(house);
                            break;
                        }
                    }
                }
            }
            t += 22.0 + 8.0 * rnd(n, 8);
        }
    }
    // Holiday chalets up the lower slopes beyond the streets, each on ground gentle enough and
    // near enough a street for a short drive to it (`door_paths`), apart from one another.
    let floor = terrain::ground_height(CENTRE.x, CENTRE.y);
    let mut spots = vec![];
    for i in -22..=22 {
        for j in -22..=22 {
            let k = ((i + 50) * 101 + j + 50) as u32;
            let p = CENTRE + Vec2::new(i as f32 + rnd(k, 60) - 0.5, j as f32 + rnd(k, 61) - 0.5) * 20.0;
            spots.push((rnd(k, 62), k, p));
        }
    }
    spots.sort_by(|a, b| a.0.total_cmp(&b.0));
    let street_dist = |p: Vec2| streets.iter().map(|&(a, b)| seg_dist(p, a, b)).fold(f32::MAX, f32::min);
    let mut holiday = 0;
    for (_, k, p) in spots {
        if holiday >= HOLIDAY_CHALETS {
            break;
        }
        let r = p.distance(CENTRE);
        if !(180.0..420.0).contains(&r) || !(48.0..80.0).contains(&street_dist(p)) {
            continue;
        }
        let g = |q: Vec2| terrain::ground_height(q.x, q.y);
        let (lo, hi) = [p + Vec2::X * 8.0, p - Vec2::X * 8.0, p + Vec2::Y * 8.0, p - Vec2::Y * 8.0, p]
            .map(g)
            .iter()
            .fold((f32::MAX, f32::MIN), |(lo, hi), &h| (lo.min(h), hi.max(h)));
        // On the slopes, not the valley floor, and gentle enough to build on.
        if lo < floor + 4.0 || hi - lo > 3.0 {
            continue;
        }
        // Its ridge along the slope, its gable to the view down the valley.
        let normal = terrain::ground_normal(p.x, p.y);
        let down = Vec2::new(normal.x, normal.z).normalize_or(Vec2::X);
        let size = Vec3::new(11.0 + 4.0 * rnd(k, 64), 8.5 + 3.0 * rnd(k, 65), 9.5 + 3.0 * rnd(k, 66));
        let house =
            standing(Kind::Chalet, p, size, yaw_of(down), Roof::Gable(40.0 + 6.0 * rnd(k, 67)), &streets, &structures);
        if clear_of(&structures, &house, 30.0) {
            structures.push(house);
            holiday += 1;
        }
    }

    // The chairlift, from the town's north-east edge up the slope to its top station, on the bench
    // cut for it (`Bench`).
    let b = bench;
    let (foot, dir, length) = (b.foot, b.dir, b.length);
    let head = foot + dir * length;
    let lift_yaw = yaw_of(dir);
    let bottom = Vec3::new(foot.x, terrain::ground_height(foot.x, foot.y), foot.y);
    let top = Vec3::new(head.x, terrain::ground_height(head.x, head.y), head.y);
    // Each station's deck is level with the highest ground under it, so that the chairs come round
    // at knee height over it and nowhere scrape the snow; it stands on a low footing (the top one
    // on its bench).
    let wheels = [foot, head];
    let under_deck = |end: usize| {
        let mut hs = vec![];
        for i in 0..=15 {
            for j in 0..=11 {
                let out = DECK_OUT.0 + (DECK_OUT.1 - DECK_OUT.0) * i as f32 / 15.0;
                let across = DECK_ACROSS * (2.0 * j as f32 / 11.0 - 1.0);
                let p = station_point(wheels[end], dir, end, out, across);
                hs.push(terrain::ground_height(p.x, p.y));
            }
        }
        hs.iter().fold((f32::MAX, f32::MIN), |(lo, hi), &h| (lo.min(h), hi.max(h)))
    };
    let grounds = [under_deck(0), under_deck(1)];
    let decks = [grounds[0].1, grounds[1].1];
    let (cable_bottom, cable_top) = (decks[0] + SEAT_ABOVE_DECK + CHAIR_HANG, decks[1] + SEAT_ABOVE_DECK + CHAIR_HANG);
    // At each end the deck and the roof over the bullwheel, solid to the drone.
    let mut works = vec![];
    for end in 0..2 {
        let (low, deck) = (grounds[end].0 - 0.3, decks[end]);
        let mid = station_point(wheels[end], dir, end, (DECK_OUT.0 + DECK_OUT.1) / 2.0, 0.0);
        works.push(Structure {
            kind: Kind::Terminal,
            center: Vec3::new(mid.x, (low + deck) / 2.0, mid.y),
            size: Vec3::new(DECK_OUT.1 - DECK_OUT.0, deck - low, 2.0 * DECK_ACROSS),
            yaw: lift_yaw,
            roof: Roof::Other,
            front: Vec2::X,
            plinth: 0.0,
        });
        let mid = station_point(wheels[end], dir, end, (TERMINAL_OUT.0 + TERMINAL_OUT.1) / 2.0, 0.0);
        works.push(Structure {
            kind: Kind::Terminal,
            center: Vec3::new(mid.x, deck + TERMINAL_HEIGHT / 2.0, mid.y),
            size: Vec3::new(TERMINAL_OUT.1 - TERMINAL_OUT.0, TERMINAL_HEIGHT, 2.0 * TERMINAL_ACROSS),
            yaw: lift_yaw,
            roof: Roof::Other,
            front: Vec2::X,
            plinth: 0.0,
        });
    }
    // The lift's hut beside the bottom station, the ticket hut by the queue, and the restaurant
    // beside the top station, on a shelf of the slope.
    let at = |end: usize, out: f32, across: f32| station_point(wheels[end], dir, end, out, across);
    let bottom_station = standing(
        Kind::LiftStation,
        at(0, -1.0, -15.0),
        Vec3::new(12.0, 6.5, 8.0),
        lift_yaw,
        Roof::Gable(25.0),
        &streets,
        &structures,
    );
    let top_station = standing(
        Kind::LiftStation,
        at(1, 15.0, 9.0),
        Vec3::new(12.0, 6.5, 8.0),
        lift_yaw,
        Roof::Gable(25.0),
        &streets,
        &structures,
    );
    works.push(standing(
        Kind::Kiosk,
        at(0, -12.5, -5.0),
        Vec3::new(3.4, 2.9, 2.6),
        lift_yaw,
        Roof::Other,
        &streets,
        &structures,
    ));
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
        let lift = Lift { bottom, top, pylons: pylons.clone(), cable_bottom, cable_top, decks };
        let mut low = None;
        for k in 0..=200 {
            let t = k as f32 / 200.0;
            let p = foot + dir * length * t;
            // Lower by the stations, where the chairs come down to the skiers.
            let from_station = (t * length).min((1.0 - t) * length);
            let beyond_deck = (from_station - DECK_OUT.1).max(0.0);
            let clearance = (CHAIR_HANG + SEAT_ABOVE_DECK + beyond_deck * 0.12).min(CABLE_CLEARANCE);
            // Under either side of the rope, as it sags.
            let across = dir.perp() * 2.5;
            let ground = [p, p + across, p - across]
                .map(|q| terrain::ground_height(q.x, q.y))
                .into_iter()
                .fold(f32::MIN, f32::max);
            if lift.cable_at(t) - lift.sag_at(t) < ground + clearance - 0.01 {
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
        // (Near a station, where the rope comes down to the deck, the new pylon stands back from
        // it a little.)
        let room = 25.0 / length;
        if tall && after - before > 2.0 * room {
            let p = foot + dir * length * t.clamp(before + room, after - room);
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
    structures.extend(works);
    for &(p, h) in &pylons {
        structures.push(Structure {
            kind: Kind::Pylon,
            center: p + Vec3::Y * h / 2.0,
            size: Vec3::new(1.2, h, 1.2),
            yaw: lift_yaw,
            roof: Roof::Other,
            front: Vec2::X,
            plinth: 0.0,
        });
    }
    let lift = Lift { bottom, top, pylons, cable_bottom, cable_top, decks };
    // The piste: down beside the lift, a little to its right as one looks down.
    let right = Vec2::new(-dir.y, dir.x) * 45.0;
    let piste = (head + right, foot + right);
    let mut v = Village {
        avenues: [main, cross],
        streets,
        lanes,
        road_to_field: road,
        car_park,
        cars,
        rink,
        paths,
        fences: vec![],
        structures,
        lift,
        piste,
        shops: vec![],
        terraces: Terraces::default(),
        retaining_walls: vec![],
        churchyard: Churchyard::default(),
    };
    let walks = v.paths.len();
    v.paths.extend(door_paths(&v));
    // A chalet out on the slopes that no drive reaches is not built.
    let stranded = |v: &Village, s: &Structure| {
        s.kind == Kind::Chalet
            && street_of(v, s.center.xz()) > DRIVE_FROM
            && !v.paths[walks..].iter().any(|p| p.points.iter().any(|&q| inside(s, q, 1.0)))
    };
    let keep: Vec<bool> = v.structures.iter().map(|s| !stranded(&v, s)).collect();
    if keep.contains(&false) {
        let mut k = keep.iter();
        v.structures.retain(|_| *k.next().unwrap());
        v.paths.truncate(walks);
        v.paths.extend(door_paths(&v));
    }
    v.paths.extend(church_path(&v));
    let terraces = v.structures.iter().filter(|s| s.kind.terraced()).map(|s| Terrace::of(s, &v.streets)).collect();
    v.terraces = Terraces::new(terraces);
    plinths_and_walls(&mut v);
    v.fences = fences_of(&v);
    v.shops = shopfronts_of(&v);
    v.churchyard = churchyard_of(&v);
    v
}

/// The church's porch door (x, z), and the way it looks out: on the middle of its front.
fn church_door(church: &Structure) -> (Vec2, Vec2) {
    let (face, _) = church.front_face();
    (face + church.front * PORCH_DEPTH, church.front)
}

/// The path from the church's door, out through its porch, to the street in front.
fn church_path(v: &Village) -> Option<Path> {
    let church = v.structures.iter().find(|s| s.kind == Kind::Church)?;
    let (face, _) = church.front_face();
    let (door, out) = church_door(church);
    let (to, _) = nearest_street(v, door + out * 2.0)?;
    let kerb = to + (door - to).normalize_or_zero() * (STREET_HALF_WIDTH - 0.5);
    Some(Path { points: vec![face, door, kerb], lit: false })
}

/// The churchyard round the church: rows of graves on its level ground, facing east, wherever
/// they are clear of the church and its tower (a walk's width), the paths, the streets and the
/// square; and a low wall round its edge where no retaining wall stands, but across the streets,
/// the paths and the square.
fn churchyard_of(v: &Village) -> Churchyard {
    let Some(church) = v.structures.iter().find(|s| s.kind == Kind::Church) else { return Churchyard::default() };
    let terrace = Terrace::of(church, &v.streets);
    let (offset, half) = footprint(church);
    let reach = half + Vec2::splat(TERRACE_APRON);
    let area = CarPark { centre: church.to_world(offset), half: reach, yaw: church.yaw };
    let (door, out) = church_door(church);
    // East: along the church's axis, whichever way along it is east.
    let axis = church.to_world(Vec2::X) - church.center.xz();
    let sign = if axis.x >= 0.0 { 1.0 } else { -1.0 };
    let facing = axis * sign;
    let ground = |p: Vec2| ground_of(v, p);
    let clear = |p: Vec2| {
        terrace.off(p) < TERRACE_APRON - 0.7
            && (ground(p) - terrace.level).abs() < 0.08
            && street_of(v, p) > STREET_HALF_WIDTH + 1.5
            && path_of(v, p) > PATH_HALF_WIDTH + 0.7
            && p.distance(CENTRE) > SQUARE_RADIUS + 2.0
            && p.distance(door) > 3.0
            && v.structures.iter().all(|s| !inside(s, p, 1.4))
    };
    let mut graves = vec![];
    let mut n = 0u32;
    // Rows across the churchyard, from its west end; in each, graves side by side.
    let (x0, x1) = (offset.x - reach.x + 1.0, offset.x + reach.x - 1.0 - GRAVE_LENGTH);
    let (z0, z1) = (offset.y - reach.y + 0.8, offset.y + reach.y - 0.8);
    let mut x = x0;
    while x <= x1 {
        let mut z = z0;
        while z <= z1 {
            n += 1;
            // The head at the west end.
            let west = if sign > 0.0 { x } else { x + GRAVE_LENGTH };
            let head = church.to_world(Vec2::new(west, z));
            let grave = Grave {
                head: Vec3::new(head.x, ground(head), head.y),
                facing,
                iron: rnd(n, 90) < 0.5,
                lantern: rnd(n, 91) < 0.22,
            };
            if grave.outline().iter().all(|&p| clear(p)) {
                graves.push(grave);
            }
            z += GRAVE_APART;
        }
        x += GRAVE_ROWS;
    }
    // The wall: round the churchyard's edge, a piece at a time, where no other wall stands.
    let mut walls = vec![];
    const PIECE: f32 = 1.5;
    let c = area.corners();
    for k in 0..4 {
        let (a, b) = (c[k], c[(k + 1) % 4]);
        let along = (b - a).normalize();
        // Out of the churchyard.
        let outward = (((a + b) / 2.0) - area.centre).normalize();
        let count = (a.distance(b) / PIECE).ceil() as usize;
        let len = a.distance(b) / count as f32;
        for j in 0..count {
            let mid = a + along * len * (j as f32 + 0.5) + outward * (RETAINING_THICK / 2.0);
            let blocked = street_of(v, mid) < STREET_HALF_WIDTH + 1.0
                || mid.distance(CENTRE) < SQUARE_RADIUS + 1.0
                || path_of(v, mid) < PATH_HALF_WIDTH + 0.4
                || v.structures.iter().any(|o| inside(o, mid, 0.5))
                || v.retaining_walls.iter().any(|w| w.center.distance(mid) < 1.2);
            if blocked {
                continue;
            }
            let (inner, outer) = (ground(mid - outward * 0.6), ground(mid + outward * 0.6));
            walls.push(RetainingWall {
                center: mid,
                yaw: (-along.y).atan2(along.x),
                length: len + 0.02,
                thick: 0.45,
                foot: inner.min(outer) - 0.3,
                top: inner.max(outer) + YARD_WALL,
            });
        }
    }
    Churchyard { area, door, out, graves, walls }
}

/// How near the main street or the square a house's face must be for a shop (m, from the kerb or
/// the square's edge), and how far along the main street from the square shops go.
const SHOP_FROM_PUBLIC: f32 = 22.0;
const SHOPS_REACH: f32 = 180.0;
/// Within this far of the square every house on the street has shops (m); beyond, some.
const SHOPS_ALL_WITHIN: f32 = 110.0;
/// A shop is about this wide (m), at least `SHOP_NARROWEST`; a long front holds a few.
const SHOP_WIDTH: f32 = 7.0;
const SHOP_NARROWEST: f32 = 4.0;
/// A shop's floor is within this far (m) of the pavement in front of it, over it or under it: a
/// step or two up to its door.
pub const SHOP_STEP: f32 = 0.7;

/// How far (m) the face of house `i` at `at`, looking `out` and `half` either way, is from the main street or the
/// square, if it looks onto them: straight out from it, within [`SHOP_FROM_PUBLIC`], with no other
/// house in between.
fn looks_onto(v: &Village, i: usize, at: Vec2, out: Vec2, half: f32) -> Option<f32> {
    let main = v.avenues[0];
    // From the part of the face nearest the square.
    let along = out.perp();
    let at = at + along * (CENTRE - at).dot(along).clamp(-(half - 1.0).max(0.0), (half - 1.0).max(0.0));
    let to_main = {
        let d = (main.1 - main.0).normalize();
        // Across the street, if the face is turned to it.
        let off = (at - main.0).perp_dot(d);
        let facing = -off.signum() * out.perp_dot(d);
        (facing > 0.9).then(|| off.abs() / facing - STREET_HALF_WIDTH)
    };
    let to_square = {
        let t = (CENTRE - at).dot(out);
        let miss = (CENTRE - at).perp_dot(out).abs();
        (t > 0.0 && miss < SQUARE_RADIUS * 0.8).then(|| t - (SQUARE_RADIUS * SQUARE_RADIUS - miss * miss).sqrt())
    };
    let d = match (to_main, to_square) {
        (Some(a), Some(b)) => a.min(b),
        (a, b) => a.or(b)?,
    };
    let clear = (1..(d.max(0.0) / 1.5) as usize).all(|k| {
        let p = at + out * (k as f32 * 1.5);
        v.structures.iter().enumerate().all(|(j, o)| j == i || !inside(o, p, 0.5))
    });
    (d < SHOP_FROM_PUBLIC && clear).then_some(d)
}

/// The shopfronts: on every house (a lodge, a shop or a chalet) near the square or the main
/// street, on its face toward them, its front cut into shops of about [`SHOP_WIDTH`], each where
/// nothing (a path, another house) is in front of it. The two hotels on the square and some of the
/// lodges have their front door among them; the rest are given trades from a village's mix, the
/// shop nearest the lift a ski hire.
fn shopfronts_of(v: &Village) -> Vec<Shopfront> {
    // (house, face's middle, out, half its length, whether the house has a hotel)
    let mut fronts: Vec<(usize, Vec2, Vec2, f32, bool)> = vec![];
    for (i, s) in v.structures.iter().enumerate() {
        if !matches!(s.kind, Kind::Shop | Kind::Hotel | Kind::Chalet) || s.center.xz().distance(CENTRE) > SHOPS_REACH {
            continue;
        }
        let (sin, cos) = s.yaw.sin_cos();
        let world = |l: Vec2| Vec2::new(l.x * cos + l.y * sin, -l.x * sin + l.y * cos);
        let (hx, hz) = (s.size.x / 2.0, s.size.z / 2.0);
        let mut best: Option<(f32, Vec2, Vec2, f32)> = None;
        for (l, half) in [(Vec2::X * hx, hz), (-Vec2::X * hx, hz), (Vec2::Y * hz, hx), (-Vec2::Y * hz, hx)] {
            let out = world(l.normalize());
            let at = s.center.xz() + world(l);
            let Some(d) = looks_onto(v, i, at, out, half) else { continue };
            if best.is_none_or(|b| d < b.0) {
                best = Some((d, at, out, half));
            }
        }
        // Out along the main street, a shop in every other house.
        let far = s.center.xz().distance(CENTRE) > SHOPS_ALL_WITHIN && rnd(i as u32, 79) < 0.5;
        if let (Some((_, at, out, half)), false) = (best, far) {
            let hotel = s.kind == Kind::Hotel && (s.size.x.max(s.size.z) >= 30.0 || rnd(i as u32, 80) < 0.3);
            fronts.push((i, at, out, half, hotel));
        }
    }
    // Nearest the square first.
    fronts.sort_by(|a, b| a.1.distance(CENTRE).total_cmp(&b.1.distance(CENTRE)));
    let open = |house: usize, shop: &Shopfront| {
        // The pavement in front about level with the ground floor (where a long front stands along a
        // sloping street, its low end is too far over the pavement).
        let floor = v.structures[house].floor();
        let level = [-shop.half, 0.0, shop.half].map(|x| ground_of(v, shop.point(x, 0.6)));
        level.iter().all(|&h| (h - floor).abs() < SHOP_STEP)
            && (-10..=10).all(|x| {
                (0..=6).all(|z| {
                    let p = shop.point(shop.half * x as f32 / 10.0, FRONTAGE * z as f32 / 6.0 + 0.05);
                    path_of(v, p) > PATH_HALF_WIDTH + 0.6
                        && v.structures.iter().enumerate().all(|(k, o)| k == house || !inside(o, p, 0.4))
                })
            })
    };
    let mut out: Vec<Shopfront> = vec![];
    for (i, at, dir, half_len, hotel) in fronts {
        let usable = 2.0 * half_len - 1.2;
        let n = (usable / SHOP_WIDTH).round().clamp(1.0, 4.0) as usize;
        let width = usable / n as f32;
        if width < SHOP_NARROWEST {
            continue;
        }
        let first = out.len();
        for j in 0..n {
            let x = -usable / 2.0 + width * (j as f32 + 0.5);
            let mut shop = Shopfront {
                house: i,
                trade: Trade::Souvenirs,
                name: 0,
                at: at - dir.perp() * x,
                out: dir,
                half: width / 2.0 - 0.15,
                door: 0.0,
            };
            if open(i, &shop) {
                let side = if rnd(i as u32 * 5 + j as u32, 81) < 0.5 { -1.0 } else { 1.0 };
                shop.door = side * (shop.half - 1.1).min(1.6 + 0.8 * rnd(i as u32, 82));
                out.push(shop);
            }
        }
        // A hotel's door: its shop nearest the middle of the house.
        if hotel && out.len() > first {
            let c = v.structures[i].center.xz();
            let k =
                (first..out.len()).min_by(|&a, &b| out[a].at.distance(c).total_cmp(&out[b].at.distance(c))).unwrap();
            out[k].trade = Trade::Hotel;
            out[k].door = 0.0;
        }
    }
    // The ski hire nearest the lift; the rest from a village's mix, nearest the square first.
    let lift = v.lift.bottom.xz();
    if let Some(k) = (0..out.len())
        .filter(|&k| out[k].trade != Trade::Hotel)
        .min_by(|&a, &b| out[a].at.distance(lift).total_cmp(&out[b].at.distance(lift)))
    {
        out[k].trade = Trade::Sport;
    }
    const MIX: [Trade; 16] = [
        Trade::Cafe,
        Trade::Bakery,
        Trade::Sport,
        Trade::Pharmacy,
        Trade::Konditorei,
        Trade::Costume,
        Trade::Cafe,
        Trade::Butcher,
        Trade::Books,
        Trade::Sport,
        Trade::Cheese,
        Trade::Souvenirs,
        Trade::Florist,
        Trade::Bakery,
        Trade::Cafe,
        Trade::Sport,
    ];
    let skiverleih = SHOP_NAMES.iter().position(|n| n.1 == "SKIVERLEIH").unwrap();
    let mut deck = 0;
    let mut used: std::collections::HashMap<Trade, usize> = Default::default();
    for shop in out.iter_mut() {
        let hired = shop.trade == Trade::Sport;
        if shop.trade != Trade::Hotel && !hired {
            let mut t = MIX[deck % MIX.len()];
            deck += 1;
            // One chemist's in a village.
            if t == Trade::Pharmacy && deck > MIX.len() {
                t = MIX[deck % MIX.len()];
                deck += 1;
            }
            shop.trade = t;
        }
        if hired {
            shop.name = skiverleih;
            continue;
        }
        let names: Vec<usize> =
            (0..SHOP_NAMES.len()).filter(|&n| SHOP_NAMES[n].0 == shop.trade && n != skiverleih).collect();
        let u = used.entry(shop.trade).or_default();
        shop.name = names[*u % names.len()];
        *u += 1;
    }
    out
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

/// The nearest point of the nearest street to `p`, and the way that street runs there.
fn nearest_street(v: &Village, p: Vec2) -> Option<(Vec2, Vec2)> {
    v.streets
        .iter()
        .map(|&(a, b)| {
            let ab = b - a;
            (a + ab * ((p - a).dot(ab) / ab.length_squared().max(1e-6)).clamp(0.0, 1.0), ab.normalize_or_zero())
        })
        .min_by(|a, b| a.0.distance(p).total_cmp(&b.0.distance(p)))
}

/// How far a chalet stands from the street before its path is a drive of its own (m), and how
/// long a drive may be.
const DRIVE_FROM: f32 = 45.0;
const DRIVE_LONGEST: f32 = 85.0;

/// A path from the nearest street to the door of each chalet, where nothing stands in the way: a
/// garden path, or for a chalet out on the slopes a drive.
fn door_paths(v: &Village) -> Vec<Path> {
    let mut out = vec![];
    for (i, s) in v.structures.iter().enumerate().filter(|(_, s)| s.kind == Kind::Chalet) {
        let c = s.center.xz();
        // The nearest street, and the nearest point on it.
        let Some((q, along_street)) = nearest_street(v, c) else { continue };
        let longest = if q.distance(c) > DRIVE_FROM { DRIVE_LONGEST } else { 45.0 };
        // Straight to it if nothing is in the way, else slanting along the street, between the
        // houses in front.
        for slant in [0.0, 8.0, -8.0, 14.0, -14.0, 20.0, -20.0] {
            let Some((to, _)) = nearest_street(v, q + along_street * slant) else { continue };
            let dir = (to - c).normalize_or_zero();
            let mut t = 0.0;
            while inside(s, c + dir * t, 0.3) {
                t += 0.25;
            }
            let (door, kerb) = (c + dir * t, to - dir * (STREET_HALF_WIDTH - 0.5));
            if (kerb - c).dot(dir) <= t + 1.0 || door.distance(kerb) > longest {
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

/// How long a polyline is (m).
fn line_length(line: &[Vec2]) -> f32 {
    line.windows(2).map(|w| w[0].distance(w[1])).sum()
}

/// The point `s` metres along a polyline (clamped to its ends), and the way it runs there.
fn at_length(line: &[Vec2], s: f32) -> (Vec2, Vec2) {
    let mut left = s.max(0.0);
    for (i, w) in line.windows(2).enumerate() {
        let d = w[0].distance(w[1]);
        if left <= d || i + 2 == line.len() {
            return (w[0].lerp(w[1], (left / d.max(1e-6)).min(1.0)), (w[1] - w[0]).normalize_or(Vec2::X));
        }
        left -= d;
    }
    (line[0], Vec2::X)
}

/// How far `p` is from a polyline (m).
fn line_dist(line: &[Vec2], p: Vec2) -> f32 {
    line.windows(2).map(|w| seg_dist(p, w[0], w[1])).fold(f32::MAX, f32::min)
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

fn seg_dist(p: Vec2, a: Vec2, b: Vec2) -> f32 {
    let ab = b - a;
    let t = ((p - a).dot(ab) / ab.length_squared().max(1e-6)).clamp(0.0, 1.0);
    p.distance(a + ab * t)
}

/// How far (x, z) is from the middle of the nearest street (m), up to `STREET_FAR`: a point
/// further than that from every street is `STREET_FAR` off; far if there is no town.
pub fn street(x: f32, z: f32) -> f32 {
    let Some(ix) = index() else { return f32::MAX };
    let p = Vec2::new(x, z);
    ix.cell(p).map_or(STREET_FAR, |c| {
        ix.streets[c]
            .iter()
            .map(|&k| seg_dist(p, ix.segs[k as usize].0, ix.segs[k as usize].1))
            .fold(STREET_FAR, f32::min)
    })
}

/// How far from the streets [`street`] tells the distance exactly (m).
pub const STREET_FAR: f32 = 40.0;

/// The town's streets, paths and structures by where they are on the ground, so that the many
/// questions asked of every point of the terrain (`street`, `path`, `indoors`, `clearing`) look
/// only at what is near it: a grid of cells, each with what comes within reach of it.
struct Index {
    lo: Vec2,
    nx: i32,
    nz: i32,
    segs: Vec<(Vec2, Vec2)>,
    walks: Vec<(Vec2, Vec2)>,
    /// For each cell: the street segments within `STREET_FAR`, the path segments within a few
    /// metres, and the structures whose clearing reaches into it.
    streets: Vec<Vec<u32>>,
    paths: Vec<Vec<u32>>,
    houses: Vec<Vec<u32>>,
}

const CELL: f32 = 16.0;

/// How far round a structure the town keeps the forest back (m).
fn clearing_reach(s: &Structure) -> f32 {
    s.size.x.max(s.size.z) * 0.6 + 12.0
}

impl Index {
    fn new(v: &Village) -> Index {
        let walks: Vec<(Vec2, Vec2)> = v.paths.iter().flat_map(|p| p.points.windows(2).map(|w| (w[0], w[1]))).collect();
        let (mut lo, mut hi) = (Vec2::MAX, Vec2::MIN);
        for &(a, b) in v.streets.iter().chain(&walks) {
            (lo, hi) = (lo.min(a).min(b), hi.max(a).max(b));
        }
        for s in &v.structures {
            let r = Vec2::splat(clearing_reach(s));
            (lo, hi) = (lo.min(s.center.xz() - r), hi.max(s.center.xz() + r));
        }
        let lo = lo - Vec2::splat(STREET_FAR + CELL);
        let hi = hi + Vec2::splat(STREET_FAR + CELL);
        let (nx, nz) = (((hi.x - lo.x) / CELL).ceil() as i32, ((hi.y - lo.y) / CELL).ceil() as i32);
        let n = (nx * nz) as usize;
        let mut ix = Index {
            lo,
            nx,
            nz,
            segs: v.streets.clone(),
            walks,
            streets: vec![vec![]; n],
            paths: vec![vec![]; n],
            houses: vec![vec![]; n],
        };
        // Into every cell that comes within `reach` of the segment from a to b.
        let cells_near = |ix: &Index, a: Vec2, b: Vec2, reach: f32| -> Vec<usize> {
            let (l, h) = (a.min(b) - Vec2::splat(reach), a.max(b) + Vec2::splat(reach));
            let (i0, j0) = (((l.x - ix.lo.x) / CELL).floor() as i32, ((l.y - ix.lo.y) / CELL).floor() as i32);
            let (i1, j1) = (((h.x - ix.lo.x) / CELL).floor() as i32, ((h.y - ix.lo.y) / CELL).floor() as i32);
            let half = CELL * std::f32::consts::FRAC_1_SQRT_2;
            let mut out = vec![];
            for j in j0.max(0)..=j1.min(ix.nz - 1) {
                for i in i0.max(0)..=i1.min(ix.nx - 1) {
                    let mid = ix.lo + (Vec2::new(i as f32, j as f32) + 0.5) * CELL;
                    if seg_dist(mid, a, b) <= reach + half {
                        out.push((j * ix.nx + i) as usize);
                    }
                }
            }
            out
        };
        for k in 0..ix.segs.len() {
            for c in cells_near(&ix, ix.segs[k].0, ix.segs[k].1, STREET_FAR) {
                ix.streets[c].push(k as u32);
            }
        }
        for k in 0..ix.walks.len() {
            for c in cells_near(&ix, ix.walks[k].0, ix.walks[k].1, PATH_HALF_WIDTH + 2.0) {
                ix.paths[c].push(k as u32);
            }
        }
        for (k, s) in v.structures.iter().enumerate() {
            let at = s.center.xz();
            for c in cells_near(&ix, at, at, clearing_reach(s)) {
                ix.houses[c].push(k as u32);
            }
        }
        ix
    }

    /// The cell `p` is in, if it is in the grid.
    fn cell(&self, p: Vec2) -> Option<usize> {
        let (i, j) = (((p.x - self.lo.x) / CELL).floor() as i32, ((p.y - self.lo.y) / CELL).floor() as i32);
        (i >= 0 && j >= 0 && i < self.nx && j < self.nz).then_some((j * self.nx + i) as usize)
    }
}

static INDEX: OnceLock<Index> = OnceLock::new();

fn index() -> Option<&'static Index> {
    village().map(|v| INDEX.get_or_init(|| terrain::laying_out(|| Index::new(v))))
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
    let Some(ix) = index() else { return 0.0 };
    let Some(c) = ix.cell(p) else { return 0.0 };
    let d = ix.paths[c]
        .iter()
        .map(|&k| seg_dist(p, ix.walks[k as usize].0, ix.walks[k as usize].1))
        .fold(f32::MAX, f32::min);
    1.0 - terrain::smoothstep(PATH_HALF_WIDTH - 0.3, PATH_HALF_WIDTH + 0.3, d)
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
                let on_paving = street_of(v, p) < STREET_HALF_WIDTH + 1.5
                    || v.car_park.contains(p, 2.0)
                    || v.churchyard.area.contains(p, 1.5);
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
                && !v.churchyard.area.contains(p, 1.5)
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
    street.max(square).max(car_park).max(forecourt(Vec2::new(x, z)))
}

/// The paving in front of the shops: from under their balconies out to the street or the square,
/// as wide as their fronts, (middle, out, half width, how far out) each.
type Forecourt = (Vec2, Vec2, f32, f32);

static FORECOURTS: OnceLock<(Vec2, Vec2, Vec<Forecourt>)> = OnceLock::new();

/// How much of `p` is the paving in front of a shop, 0 to 1 (with a soft edge).
fn forecourt(p: Vec2) -> f32 {
    let Some(v) = village() else { return 0.0 };
    let (lo, hi, courts) = FORECOURTS.get_or_init(|| {
        terrain::laying_out(|| {
            let courts: Vec<Forecourt> = v
                .shops
                .iter()
                .map(|s| {
                    let mut reach = 0.0;
                    while reach < SHOP_FROM_PUBLIC + 6.0 && public_of(s.point(0.0, reach)) > 0.0 {
                        reach += 0.25;
                    }
                    (s.at, s.out, s.half + 0.15, reach + 1.0)
                })
                .collect();
            let (mut lo, mut hi) = (Vec2::MAX, Vec2::MIN);
            for &(at, _, half, reach) in &courts {
                let r = Vec2::splat(half.hypot(reach) + 3.0);
                (lo, hi) = (lo.min(at - r), hi.max(at + r));
            }
            (lo, hi, courts)
        })
    });
    if p.cmplt(*lo).any() || p.cmpgt(*hi).any() {
        return 0.0;
    }
    courts
        .iter()
        .map(|&(at, out, half, reach)| {
            let d = p - at;
            let (x, z) = (d.dot(out.perp()).abs(), d.dot(out));
            let edge = (x - half).max(z - reach).max(-2.0 - z);
            1.0 - terrain::smoothstep(-0.3, 0.3, edge)
        })
        .fold(0.0, f32::max)
}

/// How far `p` is from the edge of the nearest street or of the square (m; 0 on them).
pub fn public_of(p: Vec2) -> f32 {
    (street(p.x, p.y) - STREET_HALF_WIDTH).min(p.distance(CENTRE) - SQUARE_RADIUS).max(0.0)
}

/// Whether (x, z) is inside one of the town's houses (with half a metre to spare) or on the ice
/// rink: nothing grows there.
pub fn indoors(x: f32, z: f32) -> bool {
    let (Some(v), Some(ix)) = (village(), index()) else { return false };
    let p = Vec2::new(x, z);
    v.rink.contains(p, 1.0)
        || ix.cell(p).is_some_and(|c| ix.houses[c].iter().any(|&k| inside(&v.structures[k as usize], p, 0.5)))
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
    let (Some(v), Some(ix)) = (village(), index()) else { return 0.0 };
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
    let near: &[u32] = ix.cell(p).map_or(&[], |c| &ix.houses[c]);
    let houses = near
        .iter()
        .map(|&k| &v.structures[k as usize])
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
                .map(|s| {
                    // The church is drawn by the engine's own module, with its tower.
                    let roof = if s.kind == Kind::Church { Roof::Other } else { s.roof };
                    Building { center: s.center, size: s.size, yaw: s.yaw, roof, look: s.kind.look() }
                })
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
        let houses: Vec<&Structure> = v
            .structures
            .iter()
            .filter(|s| !matches!(s.kind, Kind::Pylon | Kind::Tower | Kind::LiftStation | Kind::Terminal))
            .collect();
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

    /// At each station the haul rope comes down to a bullwheel low over the deck, so that the
    /// chairs come round with their seats at knee height over it; nothing of the ground stands up
    /// through the deck.
    #[test]
    fn the_chairs_come_round_the_stations_at_knee_height() {
        let v = layout();
        let l = &v.lift;
        for (end, cable) in [(0, l.cable_bottom), (1, l.cable_top)] {
            let seat = cable - CHAIR_HANG - l.decks[end];
            assert!((0.3..0.9).contains(&seat), "station {end}: the seat passes {seat:.2} m over the deck");
            for i in 0..=30 {
                for j in 0..=22 {
                    let out = DECK_OUT.0 + (DECK_OUT.1 - DECK_OUT.0) * i as f32 / 30.0;
                    let across = DECK_ACROSS * (j as f32 / 11.0 - 1.0);
                    let p = l.at_station(end, out, across);
                    let g = terrain::ground_height(p.x, p.y);
                    assert!(
                        g < l.decks[end] + 0.05,
                        "station {end}: the ground {:.2} m over the deck at {p}",
                        g - l.decks[end]
                    );
                }
            }
            // The deck and the roof over the bullwheel are solid.
            let wheel = l.at_station(end, 0.0, 0.0);
            assert!(
                v.structures.iter().filter(|s| s.kind == Kind::Terminal && inside(s, wheel, 0.0)).count() == 2,
                "station {end} has its deck and its roof"
            );
        }
        // Up the side the chairs climb, and back from the loading line toward the other station.
        let (up, toward) = (l.at_station(0, 0.0, 1.0) - l.bottom.xz(), l.at_station(0, 1.0, 0.0) - l.bottom.xz());
        assert!(up.perp_dot(toward).abs() > 0.99 && toward.dot(l.dir()) > 0.99);
        assert!(l.at_station(1, 1.0, 0.0).distance(l.bottom.xz()) < l.top.xz().distance(l.bottom.xz()));
    }

    /// The top station stands on a level bench cut into the slope, as summit stations stand on a
    /// shoulder: the ground under the terminal, the restaurant and its terrace is gentle (under
    /// 15 degrees), and each station's deck is within two metres of the ground all over.
    #[test]
    fn the_top_station_stands_on_a_bench_and_the_decks_sit_low() {
        let v = layout();
        let l = &v.lift;
        let g = |p: Vec2| terrain::ground_height(p.x, p.y);
        for i in 0..=20 {
            for j in 0..=12 {
                let out = BENCH_OUT.0 + (BENCH_OUT.1 - BENCH_OUT.0) * i as f32 / 20.0;
                let across = BENCH_ACROSS.0 + (BENCH_ACROSS.1 - BENCH_ACROSS.0) * j as f32 / 12.0;
                let p = l.at_station(1, out, across);
                let slope = ((g(p + Vec2::X) - g(p - Vec2::X)) / 2.0).hypot((g(p + Vec2::Y) - g(p - Vec2::Y)) / 2.0);
                assert!(
                    slope.atan().to_degrees() < 15.0,
                    "the slope is {:.0} degrees at {out}, {across}",
                    slope.atan().to_degrees()
                );
            }
        }
        for end in 0..2 {
            for i in 0..=30 {
                for j in 0..=22 {
                    let out = DECK_OUT.0 + (DECK_OUT.1 - DECK_OUT.0) * i as f32 / 30.0;
                    let across = DECK_ACROSS * (j as f32 / 11.0 - 1.0);
                    let under = l.decks[end] - g(l.at_station(end, out, across));
                    assert!(under < 2.0, "station {end}'s deck is {under:.1} m over the ground at {out}, {across}");
                }
            }
        }
        // The piste still runs from the top station down to the town's edge.
        assert!(v.piste.0.distance(l.top.xz()) < 60.0 && v.piste.1.distance(l.bottom.xz()) < 60.0);
    }

    /// At the bottom station a queue snakes between posts and ropes to the gates, a walk from the
    /// town leads to its end, and a ticket hut stands beside it; none of it on the piste, in a
    /// house or in a street. At the top a restaurant stands beside the station, off the lift's line.
    #[test]
    fn a_queue_and_a_ticket_hut_stand_at_the_bottom_and_a_restaurant_at_the_top() {
        let v = layout();
        let l = &v.lift;
        let rows = l.queue_rows();
        assert_eq!(rows.len(), QUEUE_ROWS + 2, "{QUEUE_ROWS} rows and the two ends");
        let posts: Vec<Vec2> = rows.iter().flatten().copied().collect();
        assert!(posts.len() >= 20, "{} posts", posts.len());
        let off_piste = |p: Vec2| seg_dist(p, v.piste.0, v.piste.1) > PISTE_HALF_WIDTH + 2.0;
        let kiosks: Vec<&Structure> = v.structures.iter().filter(|s| s.kind == Kind::Kiosk).collect();
        assert_eq!(kiosks.len(), 1, "a ticket hut");
        for &p in &posts {
            assert!(off_piste(p), "a queue post on the piste at {p}");
            assert!(p.distance(l.bottom.xz()) < 25.0, "a queue post {:.0} m from the lift", p.distance(l.bottom.xz()));
            assert!(street_of(&v, p) > STREET_HALF_WIDTH + 1.0, "a queue post in the street at {p}");
            for s in v.structures.iter().filter(|s| s.kind != Kind::Pylon) {
                assert!(!inside(s, p, 0.4), "a queue post in a {:?} at {p}", s.kind);
            }
        }
        let k = kiosks[0];
        for c in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0), (0.0, 0.0)] {
            let (sin, cos) = k.yaw.sin_cos();
            let (dx, dz) = (c.0 * k.size.x / 2.0, c.1 * k.size.z / 2.0);
            let p = k.center.xz() + Vec2::new(dx * cos + dz * sin, -dx * sin + dz * cos);
            assert!(off_piste(p) && street_of(&v, p) > STREET_HALF_WIDTH + 1.0, "the ticket hut at {p}");
            assert!(path_of(&v, p) > PATH_HALF_WIDTH, "the ticket hut on a path at {p}");
            for s in v.structures.iter().filter(|s| !std::ptr::eq(*s, k)) {
                assert!(!inside(s, p, 1.0), "the ticket hut is in a {:?}", s.kind);
            }
        }
        assert!(k.center.xz().distance(l.bottom.xz()) < 25.0);
        let walk_ends: Vec<Vec2> = v.paths.iter().filter(|p| p.lit).map(|p| *p.points.last().unwrap()).collect();
        assert!(walk_ends.iter().any(|e| e.distance(l.queue_entrance()) < 0.5), "a walk leads to the queue");
        let restaurant = v
            .structures
            .iter()
            .filter(|s| s.kind == Kind::LiftStation)
            .min_by(|a, b| a.center.xz().distance(l.top.xz()).total_cmp(&b.center.xz().distance(l.top.xz())))
            .unwrap();
        let p = restaurant.center.xz();
        assert!(p.distance(l.top.xz()) < 30.0, "the restaurant is {:.0} m from the top", p.distance(l.top.xz()));
        assert!(
            seg_dist(p, l.bottom.xz(), l.top.xz()) > restaurant.size.z / 2.0 + 3.0,
            "the restaurant is on the lift's line"
        );
        assert!(off_piste(p));
    }

    /// From the air the town reads as a resort: a dense core of lodges round the square and along
    /// the main street toward the lift, chalets beyond, well over a hundred houses but not so many
    /// that drawing them costs the frame.
    #[test]
    fn the_town_is_a_resort_of_many_houses() {
        let v = layout();
        let houses = v.structures.iter().filter(|s| matches!(s.kind, Kind::Chalet | Kind::Hotel | Kind::Shop)).count();
        assert!((150..=185).contains(&houses), "a town of {houses} houses");
        let lodges = v.structures.iter().filter(|s| s.kind == Kind::Hotel).count();
        assert!(lodges >= 36, "{lodges} lodges");
        // Toward the lift the main street is lined with lodges too.
        let (a, b) = v.avenues[0];
        let toward_lift = v
            .structures
            .iter()
            .filter(|s| s.kind == Kind::Hotel)
            .filter(|s| (s.center.xz() - CENTRE).dot((b - a).normalize()) > 120.0)
            .count();
        assert!(toward_lift >= 4, "{toward_lift} lodges toward the lift");
    }

    /// Joined by their ends, the streets make one network out of the square: every street leads
    /// back to it, and where two meet outside it one carries on from the other (the traffic's lanes
    /// run out of the square and back).
    #[test]
    fn every_street_leads_back_to_the_square() {
        let v = layout();
        let (main_a, main_b) = v.avenues[0];
        // The main street runs through the square: two streets out of it.
        let mut segs = vec![];
        for &(a, b) in &v.streets {
            if (a, b) == (main_a, main_b) {
                segs.extend([(a, CENTRE), (CENTRE, b)]);
            } else {
                segs.push((a, b));
            }
        }
        let square = |p: Vec2| p.distance(CENTRE) < SQUARE_RADIUS + 1.0;
        let key = |p: Vec2| if square(p) { CENTRE } else { p };
        let mut nodes: Vec<(Vec2, usize)> = vec![];
        for &(a, b) in &segs {
            for p in [key(a), key(b)] {
                match nodes.iter_mut().find(|n| n.0.distance(p) < 0.5) {
                    Some(n) => n.1 += 1,
                    None => nodes.push((p, 1)),
                }
            }
        }
        for &(p, degree) in &nodes {
            assert!(square(p) || degree <= 2, "{degree} streets meet at {p}, outside the square");
        }
        let mut reached = vec![CENTRE];
        let mut done = vec![false; segs.len()];
        loop {
            let before = done.iter().filter(|d| **d).count();
            for (k, &(a, b)) in segs.iter().enumerate() {
                let (a, b) = (key(a), key(b));
                if !done[k] && reached.iter().any(|r| r.distance(a) < 0.5 || r.distance(b) < 0.5) {
                    done[k] = true;
                    reached.extend([a, b]);
                }
            }
            if done.iter().filter(|d| **d).count() == before {
                break;
            }
        }
        for (k, s) in segs.iter().enumerate() {
            assert!(done[k], "the street from {} to {} leads nowhere", s.0, s.1);
        }
    }

    /// Two residential lanes carry on from the ends of the cross street, curving along the slope:
    /// one north toward the lift, one into a quarter south of the main street. They are paved
    /// streets, lined with chalets (each with its path to the door) and a few apartment lodges.
    #[test]
    fn residential_lanes_curve_out_from_the_cross_street() {
        let v = layout();
        assert!(v.lanes.len() >= 2, "{} lanes", v.lanes.len());
        let (cross_a, cross_b) = v.avenues[1];
        for lane in &v.lanes {
            let (a, b) = (lane[0], *lane.last().unwrap());
            assert!(
                a.distance(cross_a) < 0.5 || a.distance(cross_b) < 0.5,
                "a lane starts at {a}, off the cross street"
            );
            let length: f32 = lane.windows(2).map(|w| w[0].distance(w[1])).sum();
            assert!(length > 150.0, "a lane {length:.0} m long");
            let off = lane.iter().map(|&p| seg_dist(p, a, b)).fold(0.0, f32::max);
            assert!(off > 15.0, "a lane bends {off:.0} m off a straight line");
            for w in lane.windows(2) {
                assert!(v.streets.iter().any(|&s| s == (w[0], w[1])), "a lane's stretch at {} is not paved", w[0]);
            }
            // Gentle enough to drive: under 12 % anywhere.
            for w in along(lane, 5.0).windows(2) {
                let rise = terrain::ground_height(w[1].x, w[1].y) - terrain::ground_height(w[0].x, w[0].y);
                assert!(
                    rise.abs() / w[0].distance(w[1]) < 0.12,
                    "a lane climbs {:.0} % at {}",
                    100.0 * rise.abs() / w[0].distance(w[1]),
                    w[0]
                );
            }
            // Lined with houses: one every 25 m of it or closer, on its two sides, each with a door
            // path from this lane.
            let near: Vec<&Structure> = v
                .structures
                .iter()
                .filter(|s| matches!(s.kind, Kind::Chalet | Kind::Hotel))
                .filter(|s| lane.windows(2).any(|w| seg_dist(s.center.xz(), w[0], w[1]) < 40.0))
                .collect();
            assert!(near.len() as f32 > length / 25.0, "{} houses along {length:.0} m of lane", near.len());
            let left = near.iter().filter(|s| side_of(lane, s.center.xz()) > 0.0).count();
            assert!(left > 3 && near.len() - left > 3, "{left} of {} houses on one side", near.len());
            let doors = v
                .paths
                .iter()
                .filter(|p| !p.lit)
                .filter(|p| {
                    p.points.iter().any(|&q| lane.windows(2).any(|w| seg_dist(q, w[0], w[1]) < STREET_HALF_WIDTH))
                })
                .count();
            assert!(doors * 2 > near.len(), "{doors} door paths off a lane of {} houses", near.len());
        }
    }

    /// Beyond the streets holiday chalets dot the lower slopes, each on a short drive of its own
    /// from a street, on ground gentle enough to build on.
    #[test]
    fn holiday_chalets_dot_the_lower_slopes() {
        let v = layout();
        let out: Vec<&Structure> =
            v.structures.iter().filter(|s| s.kind == Kind::Chalet && street_of(&v, s.center.xz()) > 45.0).collect();
        assert!(out.len() >= 12, "{} chalets out on the slopes", out.len());
        for s in &out {
            let c = s.center.xz();
            let drive = v.paths.iter().filter(|p| !p.lit).find(|p| p.points.iter().any(|&q| inside(s, q, 1.0)));
            let drive = drive.unwrap_or_else(|| panic!("a chalet at {c} with no drive"));
            assert!(drive.points.iter().any(|&q| street_of(&v, q) < STREET_HALF_WIDTH), "a drive at {c} ends nowhere");
            let length: f32 = drive.points.windows(2).map(|w| w[0].distance(w[1])).sum();
            assert!(length < 90.0, "a drive {length:.0} m long at {c}");
            let g = |p: Vec2| terrain::ground_height(p.x, p.y);
            let slope = ((g(c + Vec2::X * 5.0) - g(c - Vec2::X * 5.0)) / 10.0)
                .hypot((g(c + Vec2::Y * 5.0) - g(c - Vec2::Y * 5.0)) / 10.0)
                .atan()
                .to_degrees();
            assert!(slope < 14.0, "a chalet on a {slope:.0} degree slope at {c}");
        }
        // Up the slopes: some stand well above the valley floor at the square.
        let floor = terrain::ground_height(CENTRE.x, CENTRE.y);
        let up = out.iter().filter(|s| s.center.y - s.size.y / 2.0 > floor + 6.0).count();
        assert!(up >= 4, "{up} chalets up the slopes");
    }

    /// The houses keep off the farms (their yards, pasture, meadow and tracks), the piste, the
    /// lift's line and the walk to it, and the lake.
    #[test]
    fn the_houses_keep_off_the_farms_the_piste_and_the_lift() {
        let v = layout();
        let (tracks, rings) = crate::farms::ground_plan(&v.road_to_field, v.avenues[1]);
        let lift = (v.lift.bottom.xz(), v.lift.top.xz());
        for s in v.structures.iter().filter(|s| matches!(s.kind, Kind::Chalet | Kind::Hotel | Kind::Shop)) {
            let c = s.center.xz();
            let reach = 0.5 * s.size.x.hypot(s.size.z);
            assert!(seg_dist(c, v.piste.0, v.piste.1) > PISTE_HALF_WIDTH + reach + 5.0, "a house on the piste at {c}");
            assert!(seg_dist(c, lift.0, lift.1) > reach + 12.0, "a house under the lift at {c}");
            for t in &tracks {
                let d = t.windows(2).map(|w| seg_dist(c, w[0], w[1])).fold(f32::MAX, f32::min);
                assert!(d > reach + 8.0, "a house on a farm track at {c}");
            }
            for r in &rings {
                let d = r.windows(2).map(|w| seg_dist(c, w[0], w[1])).fold(f32::MAX, f32::min);
                assert!(!in_ring(r, c) && d > reach + 5.0, "a house in a farm's yard or field at {c}");
            }
            assert!(c.distance(terrain::LAKE_CENTER) > terrain::LAKE_RADIUS + 100.0);
        }
    }

    /// The grid the terrain asks its questions through answers as looking at everything would.
    #[test]
    fn the_index_answers_as_the_whole_town_does() {
        let v = village().unwrap();
        let mut x = CENTRE.x - 700.0;
        while x < CENTRE.x + 700.0 {
            let mut z = CENTRE.y - 700.0;
            while z < CENTRE.y + 700.0 {
                let p = Vec2::new(x, z);
                let want = street_of(v, p).min(STREET_FAR);
                assert!((street(x, z) - want).abs() < 1e-3, "street at {p}: {} not {want}", street(x, z));
                let walk = 1.0 - terrain::smoothstep(PATH_HALF_WIDTH - 0.3, PATH_HALF_WIDTH + 0.3, path_of(v, p));
                assert!((path(x, z) - walk).abs() < 1e-4, "path at {p}");
                let inn = v.rink.contains(p, 1.0) || v.structures.iter().any(|s| inside(s, p, 0.5));
                assert_eq!(indoors(x, z), inn, "indoors at {p}");
                let houses = v
                    .structures
                    .iter()
                    .filter(|s| s.kind != Kind::Pylon)
                    .map(|s| {
                        let m = s.size.x.max(s.size.z) * 0.6;
                        1.0 - terrain::smoothstep(m + 4.0, m + 12.0, p.distance(s.center.xz()))
                    })
                    .fold(0.0f32, f32::max);
                assert!(clearing(x, z) >= houses - 1e-4, "clearing at {p}");
                z += 3.7;
            }
            x += 3.7;
        }
    }

    /// The ground floors round the square and along the main street are shops, cafés and hotel
    /// doors: each on the face of its house that looks at the street or the square, near it, with
    /// its door in its front, and none where a path or another house is in front of it.
    #[test]
    fn shops_front_the_square_and_the_main_street() {
        let v = layout();
        let main = v.avenues[0];
        assert!(v.shops.len() >= 36, "{} shopfronts", v.shops.len());
        for shop in &v.shops {
            let s = &v.structures[shop.house];
            assert!(matches!(s.kind, Kind::Shop | Kind::Hotel | Kind::Chalet), "a shop in a {:?}", s.kind);
            let at = shop.at;
            // On a face of its house's box, looking out of it.
            let d = at - s.center.xz();
            let (sin, cos) = s.yaw.sin_cos();
            let local = Vec2::new(d.x * cos - d.y * sin, d.x * sin + d.y * cos);
            let off = (local.abs() - Vec2::new(s.size.x, s.size.z) / 2.0).max_element();
            assert!(off.abs() < 0.05, "a shop {off:.2} m off its house's face at {at}");
            assert!(!inside(s, at + shop.out * 0.2, 0.0) && inside(s, at - shop.out * 0.2, 0.0), "a shop faces in");
            // Within that face, its door within its front.
            for end in [-1.0, 1.0] {
                assert!(inside(s, at + shop.along() * end * shop.half, 0.05), "a shop runs off its wall at {at}");
            }
            assert!(shop.door.abs() < shop.half - 0.5, "a door at the corner of the shop at {at}");
            // Facing the main street or the square, near it.
            let street = seg_dist(at, main.0, main.1) - STREET_HALF_WIDTH;
            let square = at.distance(CENTRE) - SQUARE_RADIUS;
            let ab = main.1 - main.0;
            let q = main.0 + ab * ((at - main.0).dot(ab) / ab.length_squared()).clamp(0.0, 1.0);
            let on_main = street < 26.0 && shop.out.dot((q - at).normalize()) > 0.85;
            let on_square = square < 26.0 && shop.out.dot((CENTRE - at).normalize()) > 0.6;
            assert!(on_main || on_square, "a shop at {at} looks onto neither the main street nor the square");
            // Its floor level with the pavement.
            for x in [-shop.half, 0.0, shop.half] {
                let p = shop.point(x, 0.6);
                let step = terrain::ground_height(p.x, p.y) - s.floor();
                assert!(step.abs() < SHOP_STEP, "a shop {step:.2} m off its pavement at {at}");
            }
            // Nothing in front of it: no path, no other house.
            for x in -10..=10 {
                for z in 0..=6 {
                    let p = shop.point(shop.half * x as f32 / 10.0, FRONTAGE * z as f32 / 6.0 + 0.05);
                    assert!(path_of(&v, p) > PATH_HALF_WIDTH + 0.5, "a path in front of the shop at {at}");
                    for (k, o) in v.structures.iter().enumerate() {
                        assert!(k == shop.house || !inside(o, p, 0.3), "a house in front of the shop at {at}");
                    }
                }
            }
        }
        // The shops of one house stand side by side, apart.
        for (k, a) in v.shops.iter().enumerate() {
            for b in &v.shops[k + 1..] {
                if a.house == b.house && a.out.dot(b.out) > 0.99 {
                    let gap = (a.at - b.at).dot(a.along()).abs() - a.half - b.half;
                    assert!(gap > -0.01, "two shops overlap at {}", a.at);
                }
            }
        }
        // A real village's trades: bakeries, cafés, hotels, sports shops (one of them toward the
        // lift), one chemist's; each named for its trade.
        let count = |t: Trade| v.shops.iter().filter(|s| s.trade == t).count();
        assert!(count(Trade::Bakery) >= 1 && count(Trade::Pharmacy) == 1);
        assert!(count(Trade::Cafe) >= 2 && count(Trade::Hotel) >= 2 && count(Trade::Sport) >= 2);
        let lift_way = (v.lift.bottom.xz() - CENTRE).normalize();
        assert!(
            v.shops.iter().any(|s| s.trade == Trade::Sport && (s.at - CENTRE).dot(lift_way) > 40.0),
            "no sports shop on the way to the lift"
        );
        for s in &v.shops {
            assert_eq!(SHOP_NAMES[s.name].0, s.trade, "{} is not a {:?}", SHOP_NAMES[s.name].1, s.trade);
        }
        // Laid out the same every time.
        let again = layout();
        assert_eq!(again.shops.len(), v.shops.len());
        assert!(again.shops.iter().zip(&v.shops).all(|(a, b)| a.at == b.at && a.trade == b.trade && a.name == b.name));
    }

    /// In front of every shop the ground is paved, from its front out to the street or the square.
    #[test]
    fn the_shops_fronts_are_paved_out_to_the_street() {
        let v = village().unwrap();
        for shop in &v.shops {
            let mut z = 0.3;
            while public_of(shop.point(0.0, z)) > 0.0 {
                for x in [-shop.half + 0.3, 0.0, shop.half - 0.3] {
                    let p = shop.point(x, z);
                    assert!(paved(p.x, p.y) > 0.9, "unpaved in front of {} at {p}", SHOP_NAMES[shop.name].1);
                }
                z += 0.5;
            }
        }
    }

    /// The houses that stand on the ground as a house does: on a floor, behind a door.
    fn houses(v: &Village) -> Vec<(usize, &Structure)> {
        v.structures
            .iter()
            .enumerate()
            .filter(|(_, s)| {
                matches!(s.kind, Kind::Chalet | Kind::Hotel | Kind::Shop | Kind::Church | Kind::LiftStation)
            })
            .collect()
    }

    /// Points round the walls of house `i`, `out` metres out from its box, about a metre apart:
    /// those in the open (not where a neighbour's walls stand against them, within half a metre).
    fn round_the_walls(v: &Village, i: usize, out: f32) -> Vec<Vec2> {
        walls_round(&v.structures[i], out, 1.0)
            .into_iter()
            .filter(|&p| {
                v.structures.iter().enumerate().all(|(j, o)| j == i || o.kind == Kind::Pylon || !inside(o, p, 0.5))
            })
            .collect()
    }

    /// Every house's ground floor is at the level of its street: at the door in the face it turns
    /// to the street (and at the top of the path to it), the ground is at most a step below the
    /// floor and never above it.
    #[test]
    fn every_house_floor_meets_the_ground_at_its_street_door() {
        let v = village().unwrap();
        let mut bad = vec![];
        for (i, s) in houses(v) {
            let (face, _) = s.front_face();
            let mut doors = vec![("front", face + s.front * 0.6)];
            doors.extend(v.paths.iter().filter(|p| !p.lit && inside(s, p.points[0], 0.05)).map(|p| {
                let out = (p.points[1] - p.points[0]).normalize();
                ("path", p.points[0] + out * 0.6)
            }));
            for (what, door) in doors {
                let step = s.floor() - terrain::ground_height(door.x, door.y);
                if !(-0.05..=0.5).contains(&step) {
                    bad.push(format!("{:?} {i} at {door} ({what}): floor {step:+.2} m over its door's ground", s.kind));
                }
            }
        }
        assert!(bad.is_empty(), "{} doors off the floor:\n{}", bad.len(), bad.join("\n"));
    }

    /// No house's walls are buried: round every house the ground is no higher than its floor
    /// (but for a little).
    #[test]
    fn no_wall_is_buried() {
        let v = village().unwrap();
        let mut bad = vec![];
        for (i, s) in houses(v) {
            let worst = round_the_walls(v, i, 0.3)
                .iter()
                .map(|p| terrain::ground_height(p.x, p.y) - s.floor())
                .fold(f32::MIN, f32::max);
            if worst > 0.2 {
                bad.push(format!("{:?} {i} at {}: buried {worst:.2} m", s.kind, s.center.xz()));
            }
        }
        assert!(bad.is_empty(), "{} houses buried:\n{}", bad.len(), bad.join("\n"));
    }

    /// A deep cut into the slope steps down in low walls with a planted shelf between them, as
    /// alpine terraces do: no retaining wall holds up more than [`RETAINING_STEP`] of ground, so a
    /// terrace never reads as a walled pit (the church's, cut into the rise west of it, was 2.8 m).
    #[test]
    fn deep_cuts_step_down_in_low_walls() {
        let v = village().unwrap();
        let mut worst = (0.0f32, Vec2::ZERO);
        for w in &v.retaining_walls {
            let (s, c) = w.yaw.sin_cos();
            let across = Vec2::new(s, c);
            let (a, b) = (w.center + across * (w.thick / 2.0 + 0.3), w.center - across * (w.thick / 2.0 + 0.3));
            let face = (terrain::ground_height(a.x, a.y) - terrain::ground_height(b.x, b.y)).abs();
            if face > worst.0 {
                worst = (face, w.center);
            }
        }
        assert!(worst.0 < RETAINING_STEP + 0.25, "a wall {:.2} m high at {}", worst.0, worst.1);
        // The church's terrace is stepped: walls at two levels behind it.
        let (i, church) = v.structures.iter().enumerate().find(|(_, s)| s.kind == Kind::Church).unwrap();
        let outer = v.retaining_walls.iter().filter(|w| {
            let off = Terrace::of(church, &[]).off(w.center);
            off > TERRACE_APRON + RETAINING_THICK + 0.5 && off < TERRACE_REACH
        });
        assert!(outer.count() >= 3, "the church's terrace {i} is not stepped");
    }

    /// Where the ground falls away under a house, a stone plinth (its basement storey) carries it
    /// down into the ground: no floor floats.
    #[test]
    fn no_floor_floats_without_a_plinth() {
        let v = village().unwrap();
        let mut bad = vec![];
        for (i, s) in houses(v) {
            let lowest =
                round_the_walls(v, i, 0.15).iter().map(|p| terrain::ground_height(p.x, p.y)).fold(f32::MAX, f32::min);
            let gap = s.floor() - lowest;
            if gap > 0.5 && s.floor() - s.plinth > lowest - 0.1 {
                bad.push(format!("{:?} {i} at {}: floats {gap:.2} m, plinth {:.2}", s.kind, s.center.xz(), s.plinth));
            }
        }
        assert!(bad.is_empty(), "{} houses float:\n{}", bad.len(), bad.join("\n"));
    }

    /// A churchyard lies round the church on its terrace, as round a Tyrolean parish church: graves
    /// on the level ground, none on a street, a path or the square, nor in front of the church's
    /// door, to which a path leads from the street.
    #[test]
    fn a_churchyard_of_graves_lies_on_the_church_terrace() {
        let v = village().unwrap();
        let church = v.structures.iter().find(|s| s.kind == Kind::Church).unwrap();
        let yard = &v.churchyard;
        assert!(yard.graves.len() >= 24, "{} graves", yard.graves.len());
        let terrace = Terrace::of(church, &v.streets);
        let mut bad = vec![];
        for g in &yard.graves {
            for p in g.outline() {
                let level = terrain::ground_height(p.x, p.y) - terrace.level;
                let why = if terrace.off(p) > TERRACE_APRON - 0.5 {
                    "off the terrace"
                } else if level.abs() > 0.12 {
                    "not on the level"
                } else if street_of(v, p) < STREET_HALF_WIDTH + 1.0 {
                    "on the street"
                } else if path_of(v, p) < PATH_HALF_WIDTH + 0.5 {
                    "on a path"
                } else if p.distance(CENTRE) < SQUARE_RADIUS + 1.0 {
                    "on the square"
                } else if p.distance(yard.door) < 2.5 {
                    "at the door"
                } else if v.structures.iter().any(|s| inside(s, p, 1.0)) {
                    "against a wall"
                } else {
                    continue;
                };
                bad.push(format!("a grave at {p} is {why} ({level:+.2} m)"));
            }
        }
        assert!(bad.is_empty(), "{}", bad.join("\n"));
        // The door is at the front of the porch, on the church's front, and a path leads to it.
        let (face, _) = church.front_face();
        assert!((yard.door - face).dot(church.front) > 1.5, "the porch stands out from the front");
        let to_door = v.paths.iter().any(|p| {
            p.points.iter().any(|q| q.distance(yard.door) < 0.5)
                && p.points.iter().any(|q| street_of(v, *q) < STREET_HALF_WIDTH)
        });
        assert!(to_door, "no path from the street to the church's door");
    }

    /// The graves stand in rows, each facing east (its cross at its head, to the west), crosses of
    /// wrought iron and of wood, a few with a lantern.
    #[test]
    fn the_graves_stand_in_rows_facing_east() {
        let v = village().unwrap();
        let graves = &v.churchyard.graves;
        let facing = graves[0].facing;
        assert!(facing.x > 0.9, "they face {facing}, not east");
        assert!(graves.iter().all(|g| g.facing.abs_diff_eq(facing, 1e-4)), "all alike");
        // By rows: graves side by side across the way they face.
        let mut rows: std::collections::BTreeMap<i32, Vec<&Grave>> = Default::default();
        for g in graves {
            rows.entry((g.head.xz().dot(facing) / 0.25).round() as i32).or_default().push(g);
        }
        let full = rows.values().filter(|r| r.len() >= 3).count();
        assert!(full >= 4, "{full} rows of three or more, of {} rows", rows.len());
        for r in rows.values() {
            for (a, b) in r.iter().zip(r.iter().skip(1)) {
                let gap = (a.head.xz() - b.head.xz()).dot(facing.perp()).abs();
                assert!(gap > 1.0 || a.head.xz().distance(b.head.xz()) > 1.0, "graves {gap:.2} m apart");
            }
        }
        // No grave lies on another.
        for (i, a) in graves.iter().enumerate() {
            for b in &graves[i + 1..] {
                let d = b.head.xz() - a.head.xz();
                let overlap = d.dot(facing).abs() < GRAVE_LENGTH + 0.4 && d.dot(facing.perp()).abs() < 1.0;
                assert!(!overlap, "graves at {} and {} overlap", a.head, b.head);
            }
        }
        let iron = graves.iter().filter(|g| g.iron).count();
        assert!(iron > graves.len() / 4 && iron < graves.len() * 3 / 4, "{iron} iron crosses of {}", graves.len());
        let lit = graves.iter().filter(|g| g.lantern).count();
        assert!(lit >= 3 && lit * 3 < graves.len(), "{lit} lanterns on {} graves", graves.len());
    }

    /// A low wall closes the churchyard: round its edge, wherever no street, path or the square
    /// comes in, there is a wall (its own, or a retaining wall holding up the slope).
    #[test]
    fn a_low_wall_closes_the_churchyard() {
        let v = village().unwrap();
        let yard = &v.churchyard;
        assert!(!yard.walls.is_empty());
        let c = yard.area.corners();
        let ring = points_along(&[c[0], c[1], c[2], c[3], c[0]], 1.0);
        let open = |p: Vec2| {
            street_of(v, p) < STREET_HALF_WIDTH + 2.0
                || path_of(v, p) < PATH_HALF_WIDTH + 1.5
                || p.distance(CENTRE) < SQUARE_RADIUS + 2.0
        };
        let walled = |p: Vec2| {
            v.retaining_walls.iter().chain(&yard.walls).any(|w| {
                let (s, c) = w.yaw.sin_cos();
                let d = p - w.center;
                let (along, across) = (d.dot(Vec2::new(c, -s)), d.dot(Vec2::new(s, c)));
                along.abs() < w.length / 2.0 + 0.3 && across.abs() < w.thick / 2.0 + 0.8
            })
        };
        let edge: Vec<Vec2> = ring.into_iter().filter(|&p| !open(p)).collect();
        let gaps: Vec<Vec2> = edge.iter().copied().filter(|&p| !walled(p)).collect();
        assert!(gaps.len() * 8 < edge.len(), "{} of {} m of the edge unwalled: {gaps:?}", gaps.len(), edge.len());
        for w in &yard.walls {
            let p = w.center;
            let across = street_of(v, p) < STREET_HALF_WIDTH + 0.5
                || path_of(v, p) < PATH_HALF_WIDTH + 0.3
                || p.distance(CENTRE) < SQUARE_RADIUS + 0.5;
            assert!(!across, "a wall across the way at {p}");
            assert!(w.top - w.foot > 0.8, "a wall {:.2} m high", w.top - w.foot);
        }
    }

    /// Which side of `line` `p` is on: positive on the left.
    fn side_of(line: &[Vec2], p: Vec2) -> f32 {
        let w = line.windows(2).min_by(|a, b| seg_dist(p, a[0], a[1]).total_cmp(&seg_dist(p, b[0], b[1]))).unwrap();
        (w[1] - w[0]).perp_dot(p - w[0])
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
