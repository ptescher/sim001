//! The small things that make the ski town look lived-in: on the square a stone fountain (boarded
//! over in winter), benches and the huts of a market (a Christmas market, lit, in winter);
//! firewood stacked against the chalets' side walls; geraniums in boxes under the windows and
//! along the lodges' balconies (fir in winter); the shops' striped awnings and signs and the
//! hotels' names; the shops, cafés and hotel doors on the ground floors round the square and along
//! the main street, with their terraces, racks and planters (`shops`); a bus shelter on the main street, yellow signposts for walkers where the walks
//! and streets leave the town, a ski rack by the lift, benches and bins along the walks, and in
//! winter a few snowmen.
//!
//! Laid out once from the [`Village`], clear of its streets, paths, houses, lamps, fences and
//! trees. Everything of a material is one mesh in the world's frame.

use crate::building::{BALCONY, BAY, FLAT_ABOVE, MIN_EAVES, PITCH, STOREY};
use crate::festive::{Bulbs, Palette};
use crate::mesh_util::{GeoBuilder, texture};

use crate::terrain::{Roof, ground_height, hash_pub};
use bevy::light::NotShadowCaster;
use bevy::prelude::*;
use std::f32::consts::{FRAC_PI_2, PI, TAU};
use visualization_world::village::{self, CENTRE, Kind, PATH_HALF_WIDTH, STREET_HALF_WIDTH, Structure, Village};

mod shops;

/// What a piece of street furniture is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum What {
    Fountain,
    Bench,
    Bin,
    /// A market hut.
    Stall,
    BusShelter,
    Signpost,
    SkiRack,
    Snowman,
    WoodPile,
    /// Hung on a wall or a balcony's railing.
    FlowerBox,
    HotelSign,
    /// The ground floor of a shop (`village::Shopfront`, number `pick`): its windows and door, its
    /// name, its awning and its hanging sign. `half` is its half width and how far its wall stands
    /// back behind its house's box (under the balconies), `tall` the height of the balconies'
    /// underside above its pavement (`at`).
    Shopfront,
    /// A café table with its chairs (and a parasol in summer, blankets in winter).
    Table,
    /// A patio heater.
    Heater,
    /// A rack of skis and snowboards (in summer, of bikes) outside a sports shop or a hotel.
    GearRack,
    /// A tub by a shop's door: a little fir in winter, geraniums in summer.
    Planter,
    /// A café's chalkboard on the pavement.
    Chalkboard,
}

/// One piece of furniture: its footprint is `half` either way of `at` along its own x and z (its
/// front is its +z), turned by `yaw` about +Y like a house. A thing on the ground has `at` on the
/// ground; a thing on a wall has `at` on the wall's face, at its foot, and faces out.
#[derive(Clone, Copy, Debug)]
pub struct Item {
    pub what: What,
    pub at: Vec3,
    pub yaw: f32,
    pub half: Vec2,
    /// How tall it is, where that varies (a woodpile, a sign's board).
    pub tall: f32,
    /// Which of a few looks (a colour, a sign's words).
    pub pick: u32,
    /// The house it leans on or hangs from (an index into the village's structures).
    pub house: Option<usize>,
}

impl Item {
    fn new(what: What, at: Vec3, yaw: f32, half: Vec2) -> Self {
        Item { what, at, yaw, half, tall: 0.0, pick: 0, house: None }
    }
}

/// A turned frame: local x along, z out (the front), y up.
#[derive(Clone, Copy, Debug)]
struct F {
    o: Vec3,
    yaw: f32,
}

impl F {
    fn dir(&self, l: Vec3) -> Vec3 {
        let (s, c) = self.yaw.sin_cos();
        Vec3::new(l.x * c + l.z * s, l.y, -l.x * s + l.z * c)
    }
    fn at(&self, l: Vec3) -> Vec3 {
        self.o + self.dir(l)
    }
    /// A frame at `l` in this one, turned by `turn` more.
    fn sub(&self, l: Vec3, turn: f32) -> F {
        F { o: self.at(l), yaw: self.yaw + turn }
    }
}

/// Turn a local (x, z) by `yaw` into the ground's frame, and back.
fn turn(l: Vec2, yaw: f32) -> Vec2 {
    let (s, c) = yaw.sin_cos();
    Vec2::new(l.x * c + l.y * s, -l.x * s + l.y * c)
}
fn untwist(d: Vec2, yaw: f32) -> Vec2 {
    let (s, c) = yaw.sin_cos();
    Vec2::new(d.x * c - d.y * s, d.x * s + d.y * c)
}
/// The yaw that turns an item's front (+z) toward `d`.
fn facing(d: Vec2) -> f32 {
    d.x.atan2(d.y)
}

fn rnd(i: u32, k: u32) -> f32 {
    hash_pub(i as i32 * 7907 + 31, k as i32 * 15_401 - 3)
}

/// Whether `p` is inside structure `s`, or within `margin` of its walls.
fn inside(s: &Structure, p: Vec2, margin: f32) -> bool {
    let l = untwist(p - s.center.xz(), s.yaw);
    l.x.abs() < s.size.x / 2.0 + margin && l.y.abs() < s.size.z / 2.0 + margin
}

/// How far `p` is from the footprint of a thing at `c`, `half` either way, turned by `yaw`.
fn rect_dist(c: Vec2, yaw: f32, half: Vec2, p: Vec2) -> f32 {
    (untwist(p - c, yaw).abs() - half).max(Vec2::ZERO).length()
}

/// What is already there: the lamps, the trees and the fences (each a point and how far to keep
/// from it), and the furniture placed so far.
struct Site<'a> {
    v: &'a Village,
    points: Vec<(Vec2, f32)>,
    placed: Vec<Item>,
}

/// How far apart two things on the ground stand at least (m).
const GAP: f32 = 0.4;

impl<'a> Site<'a> {
    fn new(v: &'a Village) -> Self {
        let mut points: Vec<(Vec2, f32)> = vec![];
        points.extend(crate::festive::lamp_posts().iter().map(|p| (p.0.xz(), 0.5)));
        points.extend(crate::streetscape::bollards(v).iter().map(|b| (b.xz(), 0.5)));
        for t in village::garden_trees() {
            // A spruce's lowest boughs reach out a fifth of its height; under a broadleaf there
            // is only the trunk.
            points.push((t.pos.xz(), if t.conifer { (0.2 * t.height).max(0.8) } else { 0.7 }));
        }
        for f in &v.fences {
            points.extend(village::points_along(f, 0.25).into_iter().map(|q| (q, 0.25)));
        }
        // The square's tree, in winter.
        points.push((CENTRE, 4.6 + 0.6));
        Site { v, points, placed: vec![] }
    }

    /// Whether a thing at `c`, `half` either way and turned by `yaw`, has room: off the streets,
    /// paths, ice and car park, out of the houses (but against `own`'s wall), and clear of what is
    /// there already.
    fn clear(&self, c: Vec2, yaw: f32, half: Vec2, own: Option<usize>) -> bool {
        let (nx, nz) = ((half.x / 0.2).ceil().max(1.0) as i32, (half.y / 0.2).ceil().max(1.0) as i32);
        for a in -nx..=nx {
            for b in -nz..=nz {
                let l = Vec2::new(half.x * a as f32 / nx as f32, half.y * b as f32 / nz as f32);
                let p = c + turn(l, yaw);
                if village::street(p.x, p.y) < STREET_HALF_WIDTH + 0.5
                    || village::path(p.x, p.y) > 0.005
                    || self.v.car_park.contains(p, 0.5)
                    || self.v.rink.contains(p, 1.0)
                {
                    return false;
                }
                let houses = self.v.structures.iter().enumerate();
                let blocked = |(k, s): (usize, &Structure)| {
                    if Some(k) == own { inside(s, p, -0.02) && !arcade(s, p) } else { inside(s, p, 0.5) }
                };
                if houses.into_iter().any(blocked) {
                    return false;
                }
                if self.placed.iter().any(|i| rect_dist(i.at.xz(), i.yaw, i.half, p) < GAP) {
                    return false;
                }
            }
        }
        let reach = half.length();
        self.points.iter().all(|&(q, r)| q.distance(c) > reach + r || rect_dist(c, yaw, half, q) > r)
    }

    /// Places `item` if it has room; whether it did.
    fn try_place(&mut self, item: Item) -> bool {
        let ok = self.clear(item.at.xz(), item.yaw, item.half, item.house);
        if ok {
            self.placed.push(item);
        }
        ok
    }
}

/// Whether `p` is under the balconies of lodge `s`, in front of its ground floor's wall: inside its
/// box, but open to the street (`building` stands a lodge's long walls back behind its balconies).
pub(crate) fn arcade(s: &Structure, p: Vec2) -> bool {
    let f = frame(s);
    let balconies = s.kind.look() == crate::terrain::Look::Lodge && 2.0 * f.lc > 3.0 * BALCONY;
    let d = p - s.center.xz();
    balconies && d.dot(f.c).abs() > f.lc - BALCONY + 0.02 && d.dot(f.a).abs() < f.la - 0.05
}

/// The ground under a footprint: its lowest point, so that nothing floats.
fn foot(c: Vec2, yaw: f32, half: Vec2) -> Vec3 {
    let corners = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0), (0.0, 0.0)];
    let y = corners
        .iter()
        .map(|&(a, b)| {
            let p = c + turn(Vec2::new(a * half.x, b * half.y), yaw);
            ground_height(p.x, p.y)
        })
        .fold(f32::MAX, f32::min);
    Vec3::new(c.x, y - 0.03, c.y)
}

/// A thing on the ground at `c`, facing `yaw`.
fn grounded(what: What, c: Vec2, yaw: f32, half: Vec2) -> Item {
    Item::new(what, foot(c, yaw, half), yaw, half)
}

const BENCH: Vec2 = Vec2::new(0.95, 0.35);
const BIN: Vec2 = Vec2::new(0.25, 0.25);
const STALL: Vec2 = Vec2::new(1.6, 1.25);
const FOUNTAIN: Vec2 = Vec2::new(2.45, 2.45);
const SNOWMAN: Vec2 = Vec2::new(0.5, 0.5);
const SHELTER: Vec2 = Vec2::new(2.5, 0.8);
const SIGNPOST: Vec2 = Vec2::new(0.3, 0.3);
const RACK: Vec2 = Vec2::new(1.7, 0.6);

/// A balcony's railing, this high (m), as `building` draws it.
const RAIL: f32 = 1.0;

/// The town's furniture, in every season (the snowmen are left out of summer when drawn).
pub fn layout(v: &Village) -> Vec<Item> {
    let mut site = Site::new(v);
    let (a, b) = v.avenues[0];
    let along = (b - a).normalize();
    let across = along.perp();
    square(&mut site, along, across);
    bus_stop(&mut site);
    ski_rack(&mut site);
    let fronts = shops::shops(&mut site);
    signposts(&mut site);
    walk_benches(&mut site);
    wood_piles(&mut site);
    garden_snowmen(&mut site);
    let mut out = site.placed;
    out.extend(fronts);
    out.extend(wall_things(v));
    out
}

/// A bin beside `bench`, at its right or left end, if there is room.
fn bin_by(site: &mut Site, bench: &Item) {
    for side in [1.0f32, -1.0] {
        let c = bench.at.xz() + turn(Vec2::new(side * (BENCH.x + BIN.x + GAP + 0.15), 0.0), bench.yaw);
        if site.try_place(grounded(What::Bin, c, bench.yaw, BIN)) {
            return;
        }
    }
}

/// The square: the fountain in its north-west quarter (whichever quarter has room), four
/// benches round it, the market's huts in a ring facing in, benches round the edge, and a
/// snowman.
fn square(site: &mut Site, along: Vec2, across: Vec2) {
    let mut fountain = None;
    'f: for r in [15.0, 13.0, 17.0] {
        for d in [-along + across, along + across, -along - across, along - across] {
            let c = CENTRE + d.normalize() * r;
            if site.try_place(grounded(What::Fountain, c, facing(along), FOUNTAIN)) {
                fountain = Some(c);
                break 'f;
            }
        }
    }
    if let Some(f) = fountain {
        for k in 0..4 {
            let a = (k as f32 + 0.5) * FRAC_PI_2 + facing(along);
            let d = Vec2::new(a.sin(), a.cos());
            site.try_place(grounded(What::Bench, f + d * 4.7, facing(-d), BENCH));
        }
    }
    // The market: huts side by side in a ring, from the south round both ways.
    let south = facing(-across);
    let mut huts = 0;
    for k in 0..26 {
        let off = (k as f32 / 2.0).ceil() * if k % 2 == 0 { 1.0 } else { -1.0 } * 9.5f32.to_radians();
        let a = south + off;
        let d = Vec2::new(a.sin(), a.cos());
        let mut hut = grounded(What::Stall, CENTRE + d * 24.0, facing(-d), STALL);
        hut.pick = k;
        if huts < 8 && site.try_place(hut) {
            huts += 1;
        }
    }
    // Benches round the edge, facing in, a few metres apart and not in front of a hut.
    let mut last: Vec<Vec2> = vec![];
    for k in 0..40 {
        let a = k as f32 / 40.0 * TAU;
        let d = Vec2::new(a.sin(), a.cos());
        let c = CENTRE + d * 27.3;
        let near_hut = site.placed.iter().any(|i| i.what == What::Stall && i.at.xz().distance(c) < 5.0);
        if near_hut || last.iter().any(|l| l.distance(c) < 8.0) {
            continue;
        }
        let bench = grounded(What::Bench, c, facing(-d), BENCH);
        if site.try_place(bench) {
            last.push(c);
            if last.len().is_multiple_of(2) {
                bin_by(site, &bench);
            }
        }
    }
    // A snowman (in winter) between the tree and the fountain.
    'm: for r in [10.0f32, 12.0, 8.5] {
        for k in 0..18 {
            let a = k as f32 / 18.0 * TAU;
            let c = CENTRE + Vec2::new(a.sin(), a.cos()) * r;
            if site.try_place(grounded(What::Snowman, c, facing(CENTRE - c) + 0.6, SNOWMAN)) {
                break 'm;
            }
        }
    }
}

/// A bus shelter beside the main street, west of the square, its open side to the street.
fn bus_stop(site: &mut Site) {
    let (a, b) = site.v.avenues[0];
    let dir = (b - a).normalize();
    let to_square = (CENTRE - a).dot(dir);
    for k in 0..60 {
        let t = to_square - 45.0 - k as f32 * 2.0;
        for side in [-1.0f32, 1.0] {
            let out = dir.perp() * side;
            let c = a + dir * t + out * (STREET_HALF_WIDTH + 0.6 + SHELTER.y);
            if site.try_place(grounded(What::BusShelter, c, facing(-out), SHELTER)) {
                return;
            }
        }
    }
}

/// A ski rack by the lift's bottom station.
fn ski_rack(site: &mut Site) {
    let bottom = site.v.lift.bottom.xz();
    let Some(station) = site
        .v
        .structures
        .iter()
        .filter(|s| s.kind == Kind::LiftStation)
        .min_by(|a, b| a.center.xz().distance(bottom).total_cmp(&b.center.xz().distance(bottom)))
    else {
        return;
    };
    let (hx, hz) = (station.size.x / 2.0, station.size.z / 2.0);
    let spots =
        [(-hx - 3.0, 0.0), (0.0, -hz - 3.0), (0.0, hz + 3.0), (hx + 3.0, 0.0), (-hx - 3.0, -hz), (-hx - 3.0, hz)];
    for walk in [3.0f32, 5.0, 7.0] {
        for &(x, z) in &spots {
            let l = Vec2::new(x, z);
            let l = l + l.normalize() * (walk - 3.0);
            let c = station.center.xz() + turn(l, station.yaw);
            let d = (c - station.center.xz()).normalize();
            if site.try_place(grounded(What::SkiRack, c, facing(d), RACK)) {
                return;
            }
        }
    }
}

/// Yellow signposts where the streets and the lit walks leave the town.
fn signposts(site: &mut Site) {
    let mut ends: Vec<(Vec2, Vec2)> = vec![];
    for &(a, b) in &site.v.avenues {
        let d = (b - a).normalize();
        ends.push((a, d));
        ends.push((b, -d));
    }
    for p in site.v.paths.iter().filter(|p| p.lit) {
        let n = p.points.len();
        ends.push((p.points[0], (p.points[1] - p.points[0]).normalize()));
        ends.push((p.points[n - 1], (p.points[n - 2] - p.points[n - 1]).normalize()));
    }
    let mut posts: Vec<Vec2> = vec![];
    for (end, inward) in ends {
        if end.distance(CENTRE) < 70.0 || posts.iter().any(|p| p.distance(end) < 30.0) {
            continue;
        }
        'spot: for k in [3.0f32, 6.0, 9.0, 12.0] {
            for side in [1.0f32, -1.0] {
                for out in [STREET_HALF_WIDTH + 1.3, PATH_HALF_WIDTH + 1.0, STREET_HALF_WIDTH + 2.5] {
                    let c = end + inward * k + inward.perp() * side * out;
                    let mut post = grounded(What::Signpost, c, facing(CENTRE - c), SIGNPOST);
                    post.pick = posts.len() as u32;
                    if site.try_place(post) {
                        posts.push(end);
                        break 'spot;
                    }
                }
            }
        }
    }
}

/// Benches along the lit walks, every so often, facing the walk; a bin by every other one.
fn walk_benches(site: &mut Site) {
    let walks: Vec<Vec<Vec2>> = site.v.paths.iter().filter(|p| p.lit).map(|p| p.points.clone()).collect();
    let mut n = 0u32;
    for walk in walks {
        let mut carry = 12.0;
        for w in walk.windows(2) {
            let (a, b) = (w[0], w[1]);
            let d = (b - a).normalize_or_zero();
            let mut t = carry;
            while t < a.distance(b) {
                let mut done = false;
                for side in [1.0f32, -1.0] {
                    let out = d.perp() * side;
                    let c = a + d * t + out * (PATH_HALF_WIDTH + 1.15);
                    let bench = grounded(What::Bench, c, facing(-out), BENCH);
                    if site.try_place(bench) {
                        n += 1;
                        if n.is_multiple_of(2) {
                            bin_by(site, &bench);
                        }
                        done = true;
                        break;
                    }
                }
                t += if done { 32.0 } else { 3.0 };
            }
            carry = t - a.distance(b);
        }
    }
}

/// A house's own frame: the world's directions of its ridge (a) and across it (c), the half
/// lengths of the walls along them, and the roof's rise (m).
struct Frame {
    a: Vec2,
    c: Vec2,
    la: f32,
    lc: f32,
    rise: f32,
    flat: bool,
}

fn frame(s: &Structure) -> Frame {
    let (x, z) = (turn(Vec2::X, s.yaw), turn(Vec2::Y, s.yaw));
    let along_x = s.size.x >= s.size.z;
    let (a, c, la, lc) =
        if along_x { (x, z, s.size.x / 2.0, s.size.z / 2.0) } else { (z, x, s.size.z / 2.0, s.size.x / 2.0) };
    let pitch = match s.roof {
        Roof::Gable(p) => p,
        _ => PITCH,
    };
    let flat = 2.0 * lc > FLAT_ABOVE;
    let rise =
        if flat { 0.3 } else { (lc * pitch.to_radians().tan()).min(s.size.y - MIN_EAVES.min(s.size.y)).max(0.0) };
    Frame { a, c, la, lc, rise, flat }
}

/// Firewood against one of the long walls of most chalets, toward one end.
fn wood_piles(site: &mut Site) {
    let chalets: Vec<(usize, Structure)> =
        site.v.structures.iter().copied().enumerate().filter(|(_, s)| s.kind == Kind::Chalet).collect();
    for (i, s) in chalets {
        let n = i as u32;
        if rnd(n, 60) > 0.85 {
            continue;
        }
        let f = frame(&s);
        let length = (2.4 + 2.2 * rnd(n, 61)).min(f.la * 1.2);
        let tall = 1.3 + 0.55 * rnd(n, 62);
        let first = if rnd(n, 63) < 0.5 { 1.0 } else { -1.0 };
        'p: for side in [first, -first] {
            for end in [1.0f32, -1.0, 0.0] {
                let half = Vec2::new(length / 2.0, 0.3);
                let along = end * (f.la - half.x - 0.5);
                let c = s.center.xz() + f.a * along + f.c * side * (f.lc + 0.03 + half.y);
                let mut pile = grounded(What::WoodPile, c, facing(f.c * side), half);
                pile.tall = tall;
                pile.house = Some(i);
                pile.pick = n;
                if site.try_place(pile) {
                    break 'p;
                }
            }
        }
    }
}

/// Snowmen in a few chalets' gardens, on the level terrace round the house (off the bank or the
/// retaining wall at its edge).
fn garden_snowmen(site: &mut Site) {
    let chalets: Vec<(usize, Structure)> =
        site.v.structures.iter().copied().enumerate().filter(|(_, s)| s.kind == Kind::Chalet).collect();
    for (i, s) in chalets {
        if rnd(i as u32, 64) > 0.14 {
            continue;
        }
        let (hx, hz) = (s.size.x / 2.0 + 1.6, s.size.z / 2.0 + 1.6);
        for (x, z) in [(hx, hz), (-hx, hz), (hx, -hz), (-hx, -hz), (hx + 0.2, 0.0), (-hx - 0.2, 0.0)] {
            let c = s.center.xz() + turn(Vec2::new(x, z), s.yaw);
            let out = (c - s.center.xz()).normalize();
            if site.try_place(grounded(What::Snowman, c, facing(out) + 0.5, SNOWMAN)) {
                break;
            }
        }
    }
}

/// The side of a house toward its nearest street: +1 or -1 along its `c` (across the ridge).
fn street_side(s: &Structure, f: &Frame) -> f32 {
    let face = |side: f32| s.center.xz() + f.c * side * f.lc;
    if public(face(1.0)) <= public(face(-1.0)) { 1.0 } else { -1.0 }
}

/// How far `p` is from the street or the square (m).
pub fn public(p: Vec2) -> f32 {
    village::street(p.x, p.y).min(p.distance(CENTRE) - village::SQUARE_RADIUS)
}

/// A flower box hung on a face of house `i`: its back's middle at `p` (ground x, z), at height
/// `y`, facing `out`.
fn flower_box(i: usize, p: Vec2, y: f32, out: Vec2, pick: u32) -> Item {
    Item {
        what: What::FlowerBox,
        at: Vec3::new(p.x, y, p.y),
        yaw: facing(out),
        half: Vec2::new(0.7, 0.13),
        tall: 0.2,
        pick,
        house: Some(i),
    }
}

/// What hangs on the houses: flower boxes under the chalets' upstairs windows and along the
/// lodges' balconies, the shops' awnings and signs, and the hotels' names.
fn wall_things(v: &Village) -> Vec<Item> {
    let mut out = vec![];
    for (i, s) in v.structures.iter().enumerate() {
        let f = frame(s);
        let foot = s.center.y - s.size.y / 2.0;
        let centre = s.center.xz();
        // A house's flowers are all of a colour.
        let colour = (rnd(i as u32, 70) * 3.0) as u32;
        match s.kind {
            Kind::Chalet => {
                // Every window of every storey above the ground floor that the wall reaches: on
                // the gable ends (along c, up into the gable) and the long walls (along a).
                let eaves = s.size.y - f.rise;
                for (gable, half, normal, run) in [(true, f.lc, f.a, f.c), (false, f.la, f.c, f.a)] {
                    let height = |t: f32| if gable { eaves + f.rise * (1.0 - t.abs() / half) } else { eaves };
                    for side in [-1.0f32, 1.0] {
                        let face = centre + normal * side * if gable { f.la } else { f.lc };
                        let mut k = 0;
                        loop {
                            let t = -half + BAY / 2.0 + BAY * k as f32;
                            k += 1;
                            if t + 0.6 > half {
                                break;
                            }
                            for storey in 1..4 {
                                let sill = storey as f32 * STOREY + 0.9;
                                if sill + 1.3 > height(t - 0.6).min(height(t + 0.6)) {
                                    break;
                                }
                                let p = face + run * t;
                                out.push(flower_box(i, p, foot + sill - 0.24, normal * side, colour));
                            }
                        }
                    }
                }
            }
            Kind::Hotel | Kind::Shop => {
                // The balconies, as `building` builds them: along the long sides, on each storey
                // above the ground floor that the walls reach.
                let lw = f.lc - BALCONY;
                let eaves = if f.flat { s.size.y - f.rise } else { s.size.y - f.rise * lw / f.lc };
                let storeys: Vec<u32> = (1..10).take_while(|&k| k as f32 * STOREY + RAIL + 0.5 < eaves).collect();
                let front = street_side(s, &f);
                let face = centre + f.c * front * f.lc;
                let yaw = facing(f.c * front);
                let top = storeys.last().copied().unwrap_or(1);
                let n = i as u32;
                // The floor whose railing carries the shops' names, and the one with the house's.
                let shopped = v.shops.iter().any(|shop| shop.house == i && shop.out.dot(f.c * front) > 0.9);
                let named = [shopped.then_some(1), (s.kind == Kind::Hotel).then_some(top)];
                if s.kind == Kind::Hotel && !storeys.is_empty() {
                    let len = (0.45 * 2.0 * f.la).min(9.0);
                    out.push(Item {
                        what: What::HotelSign,
                        at: Vec3::new(face.x, foot + top as f32 * STOREY + 0.08, face.y),
                        yaw,
                        half: Vec2::new(len / 2.0, 0.05),
                        tall: (len / shops::NAME_ASPECT).min(0.95),
                        pick: shops::house_name(v, i) as u32,
                        house: Some(i),
                    });
                }
                for side in [-1.0f32, 1.0] {
                    let face = centre + f.c * side * f.lc;
                    for &storey in &storeys {
                        if side == front && named.contains(&Some(storey)) {
                            continue;
                        }
                        let mut k = 0;
                        loop {
                            let t = -f.la + BAY / 2.0 + BAY * k as f32;
                            k += 1;
                            if t + 0.8 > f.la - 0.3 {
                                break;
                            }
                            if rnd(n * 31 + storey, k + if side > 0.0 { 100 } else { 0 }) < 0.3 {
                                continue;
                            }
                            let y = foot + storey as f32 * STOREY + RAIL - 0.2;
                            out.push(flower_box(i, face + f.a * t, y, f.c * side, colour));
                        }
                    }
                }
            }
            _ => {}
        }
    }
    out
}

// ---- meshes ----

/// The materials, one mesh each.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum M {
    Stone,
    Water,
    /// Water falling from the fountain's bowl.
    Spray,
    /// Light larch: seats, counters.
    Planks,
    /// Dark weathered boards: the huts, the fountain's cover, the flower boxes.
    Hut,
    Shingle,
    LogEnds,
    Bark,
    Iron,
    /// The bins' dark green.
    Green,
    Snow,
    RedFlowers,
    PinkFlowers,
    Fir,
    AwningRed,
    AwningGreen,
    /// Cream canvas: awnings and parasols.
    Canvas,
    /// The shops' and hotels' names, gilded on dark boards.
    Names,
    Hiking,
    Yellow,
    Gold,
    Glass,
    /// The lit inside of a market hut.
    Glow,
    Coal,
    Carrot,
    Red,
    Blue,
    /// The shops' windows: their lit displays behind the glass (`shops::display`).
    Display,
    /// Tartan blankets on the café chairs in winter.
    Blanket,
    /// A patio heater's glowing element.
    Heat,
    /// A chemist's lit green cross.
    Cross,
    /// A chalkboard's slate.
    Slate,
}
const MATERIALS: usize = M::Slate as usize + 1;

/// A builder for each material, and another for the small parts that cast no shadow (`quiet`).
pub struct Parts {
    pub g: Vec<GeoBuilder>,
    pub q: Vec<GeoBuilder>,
    quiet: bool,
}

impl Parts {
    fn new() -> Self {
        let none = || (0..MATERIALS).map(|_| GeoBuilder::default()).collect();
        Parts { g: none(), q: none(), quiet: false }
    }
    fn b(&mut self, m: M) -> &mut GeoBuilder {
        if self.quiet { &mut self.q[m as usize] } else { &mut self.g[m as usize] }
    }
}

/// The faces of a box from its 8 corners (corner i has x from bit 0, y from bit 1, z from bit 2).
const FACES: [[usize; 4]; 6] = [[0, 4, 6, 2], [1, 3, 7, 5], [0, 1, 5, 4], [2, 6, 7, 3], [0, 2, 3, 1], [4, 5, 7, 6]];

/// A six-sided solid from its corners in frame `f`, its texture laid in metres (times `uv`) by
/// each face's way.
fn hexa(g: &mut GeoBuilder, f: &F, c: [Vec3; 8], uv: f32) {
    let centre = c.iter().copied().sum::<Vec3>() / 8.0;
    for face in FACES {
        let q = face.map(|i| c[i]);
        let mid = (q[0] + q[1] + q[2] + q[3]) / 4.0;
        let out = mid - centre;
        let n = out.abs();
        let proj = |p: Vec3| {
            if n.x >= n.y && n.x >= n.z {
                Vec2::new(p.z, -p.y)
            } else if n.y >= n.z {
                Vec2::new(p.x, p.z)
            } else {
                Vec2::new(p.x, -p.y)
            }
        };
        let ids = q.map(|p| g.vert(f.at(p), proj(p) * uv));
        g.quad(ids[0], ids[1], ids[2], ids[3], f.dir(out));
    }
}

fn corners(lo: Vec3, hi: Vec3) -> [Vec3; 8] {
    std::array::from_fn(|i| {
        Vec3::new(
            if i & 1 == 0 { lo.x } else { hi.x },
            if i & 2 == 0 { lo.y } else { hi.y },
            if i & 4 == 0 { lo.z } else { hi.z },
        )
    })
}

fn cube(g: &mut GeoBuilder, f: &F, lo: Vec3, hi: Vec3) {
    hexa(g, f, corners(lo, hi), 1.0);
}

/// A rod from `a` to `b`, `w` wide (level, across it) and `h` deep.
fn rod(g: &mut GeoBuilder, f: &F, a: Vec3, b: Vec3, w: f32, h: f32) {
    let d = (b - a).normalize_or(Vec3::Y);
    let u = if d.cross(Vec3::Y).length() > 0.1 { d.cross(Vec3::Y) } else { d.cross(Vec3::X) }.normalize() * (w / 2.0);
    let v = u.cross(d).normalize() * (h / 2.0);
    let c = std::array::from_fn(|i| {
        let end = if i & 4 == 0 { a } else { b };
        end + if i & 1 == 0 { -u } else { u } + if i & 2 == 0 { -v } else { v }
    });
    hexa(g, f, c, 1.0);
}

/// A quad with its own texture coordinates, facing `out`.
fn panel(g: &mut GeoBuilder, f: &F, p: [Vec3; 4], uv: [Vec2; 4], out: Vec3) {
    let ids: Vec<u32> = (0..4).map(|k| g.vert(f.at(p[k]), uv[k])).collect();
    g.quad(ids[0], ids[1], ids[2], ids[3], f.dir(out));
}

/// A solid of revolution about the frame's y through `base`: `profile` is (radius, height) pairs,
/// walked so that the outside is on the left going up. A few sides are drawn flat; many, round.
fn lathe(g: &mut GeoBuilder, f: &F, base: Vec3, profile: &[(f32, f32)], sides: usize) {
    for w in profile.windows(2) {
        let ((r0, y0), (r1, y1)) = (w[0], w[1]);
        let n2 = Vec2::new(y1 - y0, r0 - r1);
        let at = |k: usize, r: f32, y: f32| {
            let a = k as f32 / sides as f32 * TAU;
            base + Vec3::new(a.cos() * r, y, a.sin() * r)
        };
        let uv = |k: usize, r: f32, y: f32| Vec2::new(k as f32 / sides as f32 * TAU * r.max(0.2), -y);
        let flat = sides <= 8;
        let ring = |g: &mut GeoBuilder, r: f32, y: f32| -> Vec<u32> {
            (0..sides).map(|k| g.vert(f.at(at(k, r, y)), uv(k, r, y))).collect()
        };
        let (ra, rb) = if flat { (vec![], vec![]) } else { (ring(g, r0, y0), ring(g, r1, y1)) };
        for k in 0..sides {
            let j = (k + 1) % sides;
            let a = (k as f32 + 0.5) / sides as f32 * TAU;
            let out = Vec3::new(a.cos() * n2.x, n2.y, a.sin() * n2.x);
            if flat {
                let q = [at(k, r0, y0), at(k + 1, r0, y0), at(k + 1, r1, y1), at(k, r1, y1)];
                let u = [uv(k, r0, y0), uv(k + 1, r0, y0), uv(k + 1, r1, y1), uv(k, r1, y1)];
                panel(g, f, q, u, out);
            } else {
                g.quad(ra[k], ra[j], rb[j], rb[k], f.dir(out));
            }
        }
    }
}

/// An ellipsoid round `c` with radii `r`.
fn ellipsoid(g: &mut GeoBuilder, f: &F, c: Vec3, r: Vec3, around: usize, up: usize) {
    let mut rows: Vec<Vec<u32>> = vec![];
    for i in 0..=up {
        let t = i as f32 / up as f32 * PI;
        let n = if i == 0 || i == up { 1 } else { around };
        rows.push(
            (0..n)
                .map(|k| {
                    let a = k as f32 / around as f32 * TAU;
                    let p = c + Vec3::new(t.sin() * a.cos() * r.x, -t.cos() * r.y, t.sin() * a.sin() * r.z);
                    g.vert(f.at(p), Vec2::new(a * r.x, t * r.y))
                })
                .collect(),
        );
    }
    for i in 0..up {
        for k in 0..around {
            let j = (k + 1) % around;
            let at = |row: &Vec<u32>, k: usize| row[k.min(row.len() - 1)];
            let (a, b, cc, d) = (at(&rows[i], k), at(&rows[i], j), at(&rows[i + 1], j), at(&rows[i + 1], k));
            let mid = (g.pos[a as usize] + g.pos[cc as usize]) / 2.0;
            let out = mid - f.at(c);
            g.quad(a, b, cc, d, out);
        }
    }
}

/// A flat polygon in the frame's x-y plane (convex, round its first point's centroid), from z0 to z1.
fn prism(g: &mut GeoBuilder, f: &F, poly: &[Vec2], z0: f32, z1: f32) {
    let mid = poly.iter().copied().sum::<Vec2>() / poly.len() as f32;
    for (z, out) in [(z0, -Vec3::Z), (z1, Vec3::Z)] {
        let c = g.vert(f.at(mid.extend(z)), mid);
        let ids: Vec<u32> = poly.iter().map(|p| g.vert(f.at(p.extend(z)), *p)).collect();
        for k in 0..ids.len() {
            g.tri(c, ids[k], ids[(k + 1) % ids.len()], f.dir(out));
        }
    }
    for k in 0..poly.len() {
        let (a, b) = (poly[k], poly[(k + 1) % poly.len()]);
        let side = ((a + b) / 2.0 - mid).extend(0.0);
        let q = [a.extend(z0), b.extend(z0), b.extend(z1), a.extend(z1)];
        panel(g, f, q, [Vec2::ZERO, Vec2::X, Vec2::ONE, Vec2::Y], side);
    }
}

/// The meshes of `items`, by material; in `winter` with snow and fir, and when `festive` with
/// the market's lights (the bulbs go to [`spawn_furniture`]'s caller separately).
pub fn parts_of(items: &[Item], winter: bool, festive: bool) -> Parts {
    let mut p = Parts::new();
    let mut bulbs = Bulbs::default();
    for i in items {
        build(&mut p, &mut bulbs, i, winter, festive);
    }
    p
}

fn build(p: &mut Parts, bulbs: &mut Bulbs, i: &Item, winter: bool, festive: bool) {
    let f = F { o: i.at, yaw: i.yaw };
    match i.what {
        What::Fountain => fountain(p, &f, winter),
        What::Bench => bench(p, &f, Vec3::ZERO, winter),
        What::Bin => {
            lathe(p.b(M::Green), &f, Vec3::ZERO, &[(0.22, 0.0), (0.22, 0.85), (0.245, 0.88), (0.0, 0.9)], 12);
            if winter {
                lathe(p.b(M::Snow), &f, Vec3::ZERO, &[(0.25, 0.88), (0.2, 0.96), (0.0, 0.99)], 12);
            }
        }
        What::Stall => stall(p, bulbs, &f, i.pick, winter, festive),
        What::BusShelter => shelter(p, &f, winter),
        What::Signpost => signpost(p, &f, i.pick),
        What::SkiRack => ski_rack_mesh(p, &f),
        What::Snowman => {
            if winter {
                snowman(p, &f);
            }
        }
        What::WoodPile => woodpile(p, &f, i, winter),
        What::FlowerBox => flowers(p, &f, i, winter),
        What::HotelSign => board(p, &f, i.half.x, i.tall, i.pick as usize),
        What::Shopfront | What::Table | What::Heater | What::GearRack | What::Planter | What::Chalkboard => {
            p.quiet = true;
            shops::build(p, bulbs, &f, i, winter, festive);
            p.quiet = false;
        }
    }
}

fn fountain(p: &mut Parts, f: &F, winter: bool) {
    // The basin: a round stone trough, and the column in its middle with a bowl on top.
    lathe(
        p.b(M::Stone),
        f,
        Vec3::ZERO,
        &[(2.3, -0.2), (2.3, 0.62), (2.38, 0.7), (1.95, 0.7), (1.95, 0.2), (0.0, 0.2)],
        28,
    );
    if winter {
        // Boarded over for the winter, a cone of planks under snow.
        lathe(p.b(M::Hut), f, Vec3::ZERO, &[(2.42, 0.55), (2.42, 0.85), (0.0, 1.75)], 8);
        lathe(p.b(M::Snow), f, Vec3::ZERO, &[(2.5, 0.8), (2.4, 0.95), (0.0, 1.88)], 8);
        return;
    }
    lathe(
        p.b(M::Stone),
        f,
        Vec3::ZERO,
        &[(0.42, 0.2), (0.42, 0.45), (0.24, 0.6), (0.2, 1.4), (0.55, 1.55), (0.78, 1.72), (0.7, 1.74), (0.0, 1.74)],
        20,
    );
    lathe(p.b(M::Stone), f, Vec3::ZERO, &[(0.12, 1.74), (0.1, 2.15), (0.17, 2.22), (0.0, 2.38)], 10);
    lathe(p.b(M::Water), f, Vec3::ZERO, &[(1.96, 0.58), (0.0, 0.58)], 28);
    lathe(p.b(M::Water), f, Vec3::ZERO, &[(0.72, 1.76), (0.0, 1.76)], 16);
    // Water spilling over the bowl's rim into the basin.
    lathe(p.b(M::Spray), f, Vec3::ZERO, &[(1.0, 0.58), (0.92, 1.0), (0.8, 1.72)], 20);
    // Four spouts from the column, each with its jet.
    for k in 0..4 {
        let a = k as f32 * FRAC_PI_2 + 0.4;
        let d = Vec3::new(a.cos(), 0.0, a.sin());
        rod(p.b(M::Iron), f, d * 0.2 + Vec3::Y * 1.2, d * 0.45 + Vec3::Y * 1.18, 0.05, 0.05);
        let jet: Vec<Vec3> =
            (0..=6).map(|j| j as f32 / 6.0).map(|t| d * (0.45 + 0.9 * t) + Vec3::Y * (1.18 - 0.62 * t * t)).collect();
        for w in jet.windows(2) {
            rod(p.b(M::Spray), f, w[0], w[1], 0.05, 0.05);
        }
    }
}

/// A park bench at `o` in frame `f`: iron ends, larch slats, its seat toward +z.
fn bench(p: &mut Parts, f: &F, o: Vec3, winter: bool) {
    for x in [-0.8f32, 0.8] {
        let iron = p.b(M::Iron);
        rod(iron, f, o + Vec3::new(x, 0.0, 0.17), o + Vec3::new(x, 0.43, 0.17), 0.05, 0.05);
        rod(iron, f, o + Vec3::new(x, 0.0, -0.18), o + Vec3::new(x, 0.86, -0.3), 0.05, 0.05);
        rod(iron, f, o + Vec3::new(x, 0.41, 0.21), o + Vec3::new(x, 0.41, -0.22), 0.05, 0.04);
    }
    let wood = p.b(M::Planks);
    for (z0, z1) in [(0.1, 0.2), (-0.03, 0.07), (-0.16, -0.06)] {
        cube(wood, f, o + Vec3::new(-0.95, 0.43, z0), o + Vec3::new(0.95, 0.47, z1));
    }
    for (y0, z) in [(0.54, -0.235), (0.71, -0.265)] {
        cube(wood, f, o + Vec3::new(-0.95, y0, z - 0.02), o + Vec3::new(0.95, y0 + 0.1, z + 0.02));
    }
    if winter {
        cube(p.b(M::Snow), f, o + Vec3::new(-0.92, 0.47, -0.17), o + Vec3::new(0.92, 0.53, 0.2));
        cube(p.b(M::Snow), f, o + Vec3::new(-0.92, 0.81, -0.29), o + Vec3::new(0.92, 0.85, -0.24));
    }
}

/// A market hut: dark boards, a counter under its open front, goods on it, and a gable roof
/// (shingles, or snow). Lit inside at dusk, with warm lights along its eaves and a garland.
fn stall(p: &mut Parts, bulbs: &mut Bulbs, f: &F, pick: u32, winter: bool, festive: bool) {
    let hut = p.b(M::Hut);
    cube(hut, f, Vec3::new(-1.6, -0.2, -1.25), Vec3::new(1.6, 0.15, 1.25));
    cube(hut, f, Vec3::new(-1.5, 0.15, -1.1), Vec3::new(1.5, 2.2, -1.0));
    for x in [-1.5f32, 1.4] {
        cube(hut, f, Vec3::new(x, 0.15, -1.1), Vec3::new(x + 0.1, 2.2, 0.9));
        // The gable over the side wall, up to the ridge.
        let mut c = corners(Vec3::new(x, 2.2, -1.1), Vec3::new(x + 0.1, 2.2, 0.9));
        for k in [2usize, 3, 6, 7] {
            c[k] = Vec3::new(c[k].x, 2.85, -0.1);
        }
        hexa(hut, f, c, 1.0);
    }
    cube(hut, f, Vec3::new(-1.5, 0.15, 0.8), Vec3::new(1.5, 0.95, 0.9));
    cube(hut, f, Vec3::new(-1.5, 1.95, 0.8), Vec3::new(1.5, 2.2, 0.9));
    cube(p.b(M::Planks), f, Vec3::new(-1.55, 0.95, 0.7), Vec3::new(1.55, 1.01, 1.15));
    cube(p.b(M::Glow), f, Vec3::new(-1.4, 0.95, -1.0), Vec3::new(1.4, 1.95, -0.98));
    // Goods on the counter: gingerbread, candles, little trees, wool.
    let goods = [M::Carrot, M::Red, M::Fir, M::Gold, M::Planks, M::Blue];
    for k in 0..5 {
        let x = -1.2 + 0.6 * k as f32;
        let m = goods[(pick as usize + k) % goods.len()];
        let h = 0.1 + 0.08 * ((pick as usize * 3 + k) % 3) as f32;
        cube(p.b(m), f, Vec3::new(x - 0.16, 1.01, 0.8), Vec3::new(x + 0.16, 1.01 + h, 1.05));
    }
    // The roof: two slopes from the ridge, past the walls.
    let roof = if winter { M::Snow } else { M::Shingle };
    let thick = if winter { 0.2 } else { 0.08 };
    for (z_eave, y_eave) in [(-1.4f32, 2.08f32), (1.2, 2.08)] {
        let c = std::array::from_fn(|i| {
            let x = if i & 1 == 0 { -1.75 } else { 1.75 };
            let (z, y) = if i & 4 == 0 { (-0.1, 2.85) } else { (z_eave, y_eave) };
            Vec3::new(x, y + if i & 2 == 0 { 0.0 } else { thick }, z)
        });
        hexa(p.b(roof), f, c, 1.0);
    }
    if winter {
        rod(p.b(M::Fir), f, Vec3::new(-1.55, 1.98, 0.97), Vec3::new(1.55, 1.98, 0.97), 0.14, 0.14);
    } else {
        // A striped awning over the counter.
        let c = std::array::from_fn(|i| {
            let x = if i & 1 == 0 { -1.55 } else { 1.55 };
            let (z, y) = if i & 4 == 0 { (0.9, 1.95) } else { (1.65, 1.72) };
            Vec3::new(x, y + if i & 2 == 0 { 0.0 } else { 0.03 }, z)
        });
        hexa(p.b(if pick.is_multiple_of(2) { M::AwningRed } else { M::AwningGreen }), f, c, 1.0);
    }
    if festive {
        bulbs.string(f.at(Vec3::new(-1.75, 2.0, 1.2)), f.at(Vec3::new(1.75, 2.0, 1.2)), 0.12, Palette::Warm);
    }
}

fn shelter(p: &mut Parts, f: &F, winter: bool) {
    let iron = p.b(M::Iron);
    for (x, z) in [(-1.9f32, -0.65f32), (1.9, -0.65), (-1.9, 0.6), (1.9, 0.6)] {
        rod(iron, f, Vec3::new(x, 0.0, z), Vec3::new(x, 2.4, z), 0.07, 0.07);
    }
    cube(iron, f, Vec3::new(-2.1, 2.4, -0.85), Vec3::new(2.1, 2.52, 0.85));
    // Under a timber fascia.
    cube(p.b(M::Hut), f, Vec3::new(-2.12, 2.28, 0.8), Vec3::new(2.12, 2.52, 0.88));
    let glass = p.b(M::Glass);
    cube(glass, f, Vec3::new(-1.88, 0.12, -0.68), Vec3::new(1.88, 2.3, -0.64));
    for x in [-1.9f32, 1.9] {
        cube(glass, f, Vec3::new(x - 0.02, 0.12, -0.64), Vec3::new(x + 0.02, 2.3, 0.3));
    }
    bench(p, f, Vec3::new(0.0, 0.0, -0.33), false);
    if winter {
        cube(p.b(M::Snow), f, Vec3::new(-2.05, 2.52, -0.8), Vec3::new(2.05, 2.7, 0.8));
    }
    // The stop's sign on its pole: a yellow disc in a green ring with an H, to the street's way.
    let pole = Vec3::new(2.4, 0.0, 0.55);
    rod(p.b(M::Iron), f, pole, pole + Vec3::Y * 2.75, 0.06, 0.06);
    let disc = f.sub(pole + Vec3::Y * 2.45, FRAC_PI_2);
    let circle = |r: f32| (0..20).map(|k| Vec2::from_angle(k as f32 / 20.0 * TAU) * r).collect::<Vec<_>>();
    prism(p.b(M::Green), &disc, &circle(0.3), -0.02, 0.02);
    for s in [-1.0f32, 1.0] {
        prism(p.b(M::Yellow), &disc, &circle(0.24), s * 0.021, s * 0.026);
        let h = p.b(M::Green);
        for x in [-0.1f32, 0.1] {
            cube(h, &disc, Vec3::new(x - 0.025, -0.13, s * 0.026), Vec3::new(x + 0.025, 0.13, s * 0.031));
        }
        cube(h, &disc, Vec3::new(-0.1, -0.02, s * 0.026), Vec3::new(0.1, 0.02, s * 0.031));
    }
}

/// The words on the walkers' signposts (a row of the texture each).
const HIKING_WORDS: [&str; 4] = ["GIPFEL 2 H", "SEE 40 MIN", "DORF 15 MIN", "BERGHAUS 1 H"];

/// A board on a railing, `half` either way along it and `tall` high, lettered with name `row` of
/// `village::SHOP_NAMES`.
fn board(p: &mut Parts, f: &F, half: f32, tall: f32, row: usize) {
    cube(p.b(M::Hut), f, Vec3::new(-half, 0.0, 0.0), Vec3::new(half, tall, 0.06));
    let m = 0.06 * tall;
    let (u0, u1, v0, v1) = shops::name_cell(row);
    panel(
        p.b(M::Names),
        f,
        [
            Vec3::new(-half + m, m, 0.065),
            Vec3::new(half - m, m, 0.065),
            Vec3::new(half - m, tall - m, 0.065),
            Vec3::new(-half + m, tall - m, 0.065),
        ],
        [Vec2::new(u0, v1), Vec2::new(u1, v1), Vec2::new(u1, v0), Vec2::new(u0, v0)],
        Vec3::Z,
    );
}

/// A yellow signpost for walkers: a pole with arrows lettered with where they go and how long.
fn signpost(p: &mut Parts, f: &F, pick: u32) {
    rod(p.b(M::Iron), f, Vec3::ZERO, Vec3::new(0.0, 2.65, 0.0), 0.07, 0.07);
    let arrow = [
        Vec2::new(0.05, -0.085),
        Vec2::new(0.62, -0.085),
        Vec2::new(0.72, 0.0),
        Vec2::new(0.62, 0.085),
        Vec2::new(0.05, 0.085),
    ];
    for (k, turn) in [-FRAC_PI_2, FRAC_PI_2 + 0.5, -FRAC_PI_2 - 1.9].into_iter().enumerate() {
        let a = f.sub(Vec3::new(0.0, 2.4 - 0.21 * k as f32, 0.0), turn);
        prism(p.b(M::Yellow), &a, &arrow, -0.015, 0.015);
        let row = (pick as usize + k) % 4;
        let (v0, v1) = (row as f32 / 4.0, (row + 1) as f32 / 4.0);
        for s in [-1.0f32, 1.0] {
            // The words read from the pole outward on both sides.
            let (x0, x1) = if s > 0.0 { (0.1, 0.58) } else { (0.58, 0.1) };
            let z = s * 0.017;
            panel(
                p.b(M::Hiking),
                &a,
                [Vec3::new(x0, -0.06, z), Vec3::new(x1, -0.06, z), Vec3::new(x1, 0.06, z), Vec3::new(x0, 0.06, z)],
                [Vec2::new(0.0, v1), Vec2::new(1.0, v1), Vec2::new(1.0, v0), Vec2::new(0.0, v0)],
                Vec3::Z * s,
            );
        }
    }
}

fn ski_rack_mesh(p: &mut Parts, f: &F) {
    let iron = p.b(M::Iron);
    for x in [-1.6f32, 1.6] {
        rod(iron, f, Vec3::new(x, 0.0, 0.0), Vec3::new(x, 1.15, 0.0), 0.06, 0.06);
    }
    for y in [0.3f32, 1.12] {
        rod(iron, f, Vec3::new(-1.6, y, 0.0), Vec3::new(1.6, y, 0.0), 0.05, 0.05);
    }
    // Pairs of skis leaning on the top rail from the front.
    let colours = [M::Red, M::Blue, M::Snow, M::Coal, M::Yellow, M::Red, M::Blue];
    for (k, &m) in colours.iter().enumerate() {
        let x = -1.4 + 0.45 * k as f32;
        // One gap, where a pair is out on the piste.
        if k == 4 {
            continue;
        }
        for dx in [-0.045f32, 0.045] {
            let foot = Vec3::new(x + dx, 0.0, 0.42);
            let top = Vec3::new(x + dx, 1.72, -0.1);
            rod(p.b(m), f, foot, top, 0.07, 0.02);
        }
    }
}

fn snowman(p: &mut Parts, f: &F) {
    let snow = p.b(M::Snow);
    ellipsoid(snow, f, Vec3::new(0.0, 0.4, 0.0), Vec3::new(0.46, 0.43, 0.46), 14, 8);
    ellipsoid(snow, f, Vec3::new(0.0, 1.02, 0.0), Vec3::splat(0.32), 12, 7);
    ellipsoid(snow, f, Vec3::new(0.0, 1.47, 0.0), Vec3::splat(0.22), 12, 7);
    let coal = p.b(M::Coal);
    for x in [-0.08f32, 0.08] {
        cube(coal, f, Vec3::new(x - 0.025, 1.52, 0.18), Vec3::new(x + 0.025, 1.57, 0.22));
    }
    for (y, z) in [(1.12, 0.29), (0.97, 0.315), (0.82, 0.29)] {
        cube(coal, f, Vec3::new(-0.03, y - 0.03, z), Vec3::new(0.03, y + 0.03, z + 0.05));
    }
    lathe(coal, f, Vec3::ZERO, &[(0.24, 1.63), (0.24, 1.66), (0.15, 1.66), (0.15, 1.9), (0.0, 1.9)], 14);
    // The carrot: a cone out of the face.
    let mut c = corners(Vec3::new(-0.035, 1.43, 0.18), Vec3::new(0.035, 1.5, 0.18));
    for k in [4usize, 5, 6, 7] {
        c[k] = Vec3::new(0.0, 1.45, 0.45);
    }
    hexa(p.b(M::Carrot), f, c, 1.0);
    lathe(p.b(M::Red), f, Vec3::ZERO, &[(0.25, 1.24), (0.25, 1.32), (0.0, 1.32)], 14);
    rod(p.b(M::Red), f, Vec3::new(0.12, 1.3, 0.2), Vec3::new(0.16, 1.05, 0.3), 0.08, 0.02);
    for s in [-1.0f32, 1.0] {
        rod(p.b(M::Bark), f, Vec3::new(s * 0.27, 1.1, 0.0), Vec3::new(s * 0.75, 1.42, 0.06), 0.03, 0.03);
    }
}

/// Logs stacked against a wall, their cut ends out; snow on top in winter.
fn woodpile(p: &mut Parts, f: &F, i: &Item, winter: bool) {
    let (hx, hz, h) = (i.half.x, i.half.y, i.tall);
    // Its foot sunk a little where the ground falls away.
    cube(p.b(M::Bark), f, Vec3::new(-hx, -0.3, -hz), Vec3::new(hx, h, hz - 0.01));
    // The front: log ends, a little uneven at the top.

    let n = (hx * 2.0 / 0.5).ceil() as usize;
    for k in 0..n {
        let x0 = -hx + 2.0 * hx * k as f32 / n as f32;
        let x1 = -hx + 2.0 * hx * (k + 1) as f32 / n as f32;
        let top = h - 0.12 * rnd(i.pick, 80 + k as u32);
        let q = [Vec3::new(x0, -0.3, hz), Vec3::new(x1, -0.3, hz), Vec3::new(x1, top, hz), Vec3::new(x0, top, hz)];
        let o = Vec2::new(rnd(i.pick, 90), 0.0);
        panel(p.b(M::LogEnds), f, q, q.map(|v| Vec2::new(v.x, -v.y) + o), Vec3::Z);
        if top < h {
            // The bark of the logs behind, over the low ones.
            cube(p.b(M::Bark), f, Vec3::new(x0, top, hz - 0.02), Vec3::new(x1, h, hz - 0.01));
        }
    }
    if winter {
        cube(p.b(M::Snow), f, Vec3::new(-hx - 0.03, h, -hz), Vec3::new(hx + 0.03, h + 0.13, hz + 0.04));
    } else {
        // A board on top against the rain.
        cube(p.b(M::Hut), f, Vec3::new(-hx - 0.05, h, -hz), Vec3::new(hx + 0.05, h + 0.03, hz + 0.06));
    }
}

/// A box of geraniums (trailing over its front) or, in winter, of fir under snow.
fn flowers(p: &mut Parts, f: &F, i: &Item, winter: bool) {
    let hx = i.half.x;
    let d = 2.0 * i.half.y;
    cube(p.b(M::Hut), f, Vec3::new(-hx, 0.0, 0.0), Vec3::new(hx, 0.2, d));
    let m = if winter {
        M::Fir
    } else if i.pick == 1 {
        M::PinkFlowers
    } else {
        M::RedFlowers
    };
    let g = p.b(m);
    // A cushion of leaves and flowers over the box, in two mounds.
    for x in [-hx * 0.45, hx * 0.45] {
        ellipsoid(g, f, Vec3::new(x, 0.2, d * 0.55), Vec3::new(hx * 0.62, 0.17, d * 0.62), 8, 4);
    }
    if winter {
        // A long flat cap of snow over both mounds.
        ellipsoid(p.b(M::Snow), f, Vec3::new(0.0, 0.31, d * 0.5), Vec3::new(hx * 0.95, 0.07, d * 0.5), 8, 2);
        cube(p.b(M::Red), f, Vec3::new(-0.06, 0.06, d), Vec3::new(0.06, 0.16, d + 0.03));
    } else {
        // Trailing stems over the front, of different lengths.
        for k in 0..5 {
            let x0 = -hx * 0.9 + hx * 1.8 * k as f32 / 5.0;
            let x1 = x0 + hx * 1.8 / 5.0;
            let low = -0.15 - 0.3 * rnd(i.pick + k, (i.at.x * 10.0) as u32 & 1023);
            let z = d + 0.03;
            let q = [Vec3::new(x0, low, z), Vec3::new(x1, low, z), Vec3::new(x1, 0.22, z), Vec3::new(x0, 0.22, z)];
            panel(g, f, q, q.map(|v| Vec2::new(v.x, -v.y) * 2.0), Vec3::Z);
        }
    }
}

// ---- textures ----

/// A 5 by 7 letter (rows top down, `#` inked).
fn glyph(c: char) -> [&'static str; 7] {
    match c {
        'A' => [" ### ", "#   #", "#   #", "#####", "#   #", "#   #", "#   #"],
        'B' => ["#### ", "#   #", "#   #", "#### ", "#   #", "#   #", "#### "],
        'C' => [" ####", "#    ", "#    ", "#    ", "#    ", "#    ", " ####"],
        'D' => ["#### ", "#   #", "#   #", "#   #", "#   #", "#   #", "#### "],
        'E' => ["#####", "#    ", "#    ", "#### ", "#    ", "#    ", "#####"],
        'F' => ["#####", "#    ", "#    ", "#### ", "#    ", "#    ", "#    "],
        'G' => [" ####", "#    ", "#    ", "#  ##", "#   #", "#   #", " ### "],
        'H' => ["#   #", "#   #", "#   #", "#####", "#   #", "#   #", "#   #"],
        'I' => ["#####", "  #  ", "  #  ", "  #  ", "  #  ", "  #  ", "#####"],
        'Ä' => ["#   #", " ### ", "#   #", "#   #", "#####", "#   #", "#   #"],
        'É' => ["   # ", "#####", "#    ", "#### ", "#    ", "#    ", "#####"],
        'Ü' => ["#   #", "     ", "#   #", "#   #", "#   #", "#   #", " ### "],
        'V' => ["#   #", "#   #", "#   #", "#   #", "#   #", " # # ", "  #  "],
        'W' => ["#   #", "#   #", "#   #", "# # #", "# # #", "## ##", "#   #"],
        'Z' => ["#####", "    #", "   # ", "  #  ", " #   ", "#    ", "#####"],
        '&' => [" ##  ", "#  # ", "#  # ", " ##  ", "# # #", "#  # ", " ## #"],
        'K' => ["#   #", "#  # ", "# #  ", "##   ", "# #  ", "#  # ", "#   #"],
        'L' => ["#    ", "#    ", "#    ", "#    ", "#    ", "#    ", "#####"],
        'M' => ["#   #", "## ##", "# # #", "# # #", "#   #", "#   #", "#   #"],
        'N' => ["#   #", "##  #", "# # #", "#  ##", "#   #", "#   #", "#   #"],
        'O' => [" ### ", "#   #", "#   #", "#   #", "#   #", "#   #", " ### "],
        'P' => ["#### ", "#   #", "#   #", "#### ", "#    ", "#    ", "#    "],
        'R' => ["#### ", "#   #", "#   #", "#### ", "# #  ", "#  # ", "#   #"],
        'S' => [" ####", "#    ", "#    ", " ### ", "    #", "    #", "#### "],
        'T' => ["#####", "  #  ", "  #  ", "  #  ", "  #  ", "  #  ", "  #  "],
        'U' => ["#   #", "#   #", "#   #", "#   #", "#   #", "#   #", " ### "],
        '0' => [" ### ", "#   #", "#  ##", "# # #", "##  #", "#   #", " ### "],
        '1' => ["  #  ", " ##  ", "  #  ", "  #  ", "  #  ", "  #  ", " ### "],
        '2' => [" ### ", "#   #", "    #", "   # ", "  #  ", " #   ", "#####"],
        '4' => ["   # ", "  ## ", " # # ", "#  # ", "#####", "   # ", "   # "],
        '5' => ["#####", "#    ", "#### ", "    #", "    #", "#   #", " ### "],
        _ => ["     "; 7],
    }
}

/// Whether (u, v) of a lettering texture is ink: `rows` of words in `cols` columns, each centred in
/// its cell of the texture (down the first column, then the next), drawn for a board `aspect`
/// times as wide as a cell is high.
fn lettering_ink(rows: &[&str], cols: usize, aspect: f32, u: f32, v: f32) -> bool {
    let per_col = rows.len().div_ceil(cols);
    let (col, u) = (((u * cols as f32).floor() as usize).min(cols - 1), (u * cols as f32).fract());
    let row = ((v * per_col as f32).floor() as usize).min(per_col - 1);
    let Some(text) = rows.get(col * per_col + row) else { return false };
    let text: Vec<char> = text.chars().collect();
    let y = v * per_col as f32 - row as f32;
    // A letter's dot is this tall (of the row) and as wide on the board.
    let mut py = 0.62 / 7.0;
    let mut px = py / aspect;
    let width = (text.len() as f32 * 6.0 - 1.0) * px;
    if width > 0.9 {
        px *= 0.9 / width;
        py *= 0.9 / width;
    }
    let width = (text.len() as f32 * 6.0 - 1.0) * px;
    let (u0, y0) = ((1.0 - width) / 2.0, (1.0 - 7.0 * py) / 2.0);
    let (cx, cy) = (((u - u0) / px).floor(), ((y - y0) / py).floor());
    if u < u0 || cx < 0.0 || !(0.0..7.0).contains(&cy) {
        return false;
    }
    let (k, col) = ((cx / 6.0) as usize, (cx as usize) % 6);
    col < 5 && k < text.len() && glyph(text[k])[cy as usize].as_bytes()[col] == b'#'
}

/// A lettering texture `size` texels square: `ink` on `board` (see [`lettering_ink`]).
pub(crate) fn lettering(rows: &[&str], cols: usize, aspect: f32, size: u32, ink: [f32; 3], board: [f32; 3]) -> Image {
    texture(size, |u, v| {
        // Four samples a texel, for smooth edges.
        let d = 0.25 / size as f32;
        let n = [(-d, -d), (d, -d), (-d, d), (d, d)]
            .iter()
            .filter(|(a, b)| lettering_ink(rows, cols, aspect, u + a, v + b))
            .count();
        let t = n as f32 / 4.0;
        std::array::from_fn(|k| board[k] + (ink[k] - board[k]) * t)
    })
}

/// A periodic wobble, for textures that repeat without a seam: 0 to 1.
fn wave(u: f32, v: f32, k: f32) -> f32 {
    0.5 + 0.25 * (TAU * (3.0 * u + k)).sin() * (TAU * (2.0 * v + 0.37 * k)).cos()
        + 0.25 * (TAU * (7.0 * u - 5.0 * v + 1.7 * k)).sin()
}

/// Cut log ends (a metre square): rows of rounds of pale wood with growth rings and a ring of
/// bark, dark gaps between.
fn log_ends(u: f32, v: f32) -> [f32; 3] {
    let (rows, cols) = (7.0, 6.0);
    let row = (v * rows).floor();
    let shift = if row as i32 % 2 == 0 { 0.0 } else { 0.5 };
    let col = (u * cols + shift).floor();
    let h = |k: i32| hash_pub((col as i32).rem_euclid(6) * 13 + k, (row as i32).rem_euclid(7) * 7 + k);
    let centre = Vec2::new((col + 0.5 - shift) / cols + (h(1) - 0.5) * 0.02, (row + 0.5) / rows + (h(2) - 0.5) * 0.015);
    let r = (0.055 + 0.018 * h(3)).min(0.5 / rows);
    let d = Vec2::new(u, v).distance(centre);
    if d > r + 0.008 {
        return [0.012, 0.009, 0.007];
    }
    if d > r {
        return [0.07, 0.045, 0.028];
    }
    let tone = (0.75 + 0.45 * h(4)) * (0.9 + 0.1 * (d * 420.0).sin()) * (1.0 - 0.35 * (d / r).powi(2));
    // Older cuts are grey.
    let grey = h(5) * 0.5;
    let wood = [0.42, 0.28, 0.14];
    std::array::from_fn(|k| tone * (wood[k] * (1.0 - grey) + 0.26 * grey))
}

/// Bark, streaked along the logs.
fn bark(u: f32, v: f32) -> [f32; 3] {
    let t = 0.55 + 0.6 * wave(u * 4.0, v * 0.5, 0.3) * (0.7 + 0.3 * (TAU * 31.0 * v).sin());
    [0.075 * t, 0.05 * t, 0.032 * t]
}

/// Boards a metre square: `upright` boards (seams across u), else laid flat (seams across v),
/// with grain, in `wood`.
fn boards(u: f32, v: f32, upright: bool, wood: [f32; 3]) -> [f32; 3] {
    let (across, along) = if upright { (u, v) } else { (v, u) };
    let k = (across * 8.0).floor();
    let seam = if (across * 8.0).fract() < 0.07 { 0.45 } else { 1.0 };
    let grain = 0.85 + 0.15 * (TAU * (along * 3.0 + k * 0.37 + 0.15 * (TAU * across * 16.0).sin())).sin();
    let tone = seam * grain * (0.8 + 0.4 * hash_pub(k as i32, 7));
    wood.map(|c| c * tone)
}

/// Wooden shingles in rows across v.
fn shingles(u: f32, v: f32) -> [f32; 3] {
    let row = (v * 10.0).floor();
    let shift = if row as i32 % 2 == 0 { 0.0 } else { 0.5 };
    let k = (u * 12.0 + shift).floor();
    let gap = (u * 12.0 + shift).fract() < 0.06 || (v * 10.0).fract() > 0.9;
    let tone = if gap { 0.35 } else { 0.7 + 0.5 * hash_pub(k as i32 % 12, row as i32 % 10) };
    [0.12 * tone, 0.085 * tone, 0.06 * tone]
}

/// Geraniums: clusters of `bloom` (with lighter petals) over dark green leaves.
fn geraniums(u: f32, v: f32, bloom: [f32; 3]) -> [f32; 3] {
    let cells = 6.0;
    let leaf = 0.5 + 0.8 * wave(u * 2.0, v * 2.0, 1.1);
    let mut out = [0.025 * leaf, 0.075 * leaf, 0.02 * leaf];
    let (cu, cv) = ((u * cells).floor(), (v * cells).floor());
    for (du, dv) in [
        (0.0, 0.0),
        (-1.0, 0.0),
        (0.0, -1.0),
        (-1.0, -1.0),
        (1.0, 0.0),
        (0.0, 1.0),
        (1.0, 1.0),
        (1.0, -1.0),
        (-1.0, 1.0),
    ] {
        let (a, b) = (cu + du, cv + dv);
        let h = |k: i32| hash_pub((a as i32).rem_euclid(6) * 5 + k, (b as i32).rem_euclid(6) * 3 + k);
        if h(0) > 0.75 {
            continue;
        }
        let c = Vec2::new((a + 0.2 + 0.6 * h(1)) / cells, (b + 0.2 + 0.6 * h(2)) / cells);
        let d = Vec2::new(u, v).distance(c) * cells;
        let r = 0.42 + 0.12 * h(3);
        if d < r {
            // Petals: a ruffle round the cluster's middle.
            let ang = (Vec2::new(u, v) - c).to_angle();
            let petal = 0.75 + 0.25 * (ang * 5.0 + h(4) * 6.0).sin() * (d / r);
            let lift = 0.85 + 0.3 * h(5);
            out = bloom.map(|x| x * petal * lift);
        }
    }
    out
}

/// Fir: dark needles, with a few red berries and ribbons.
fn fir(u: f32, v: f32) -> [f32; 3] {
    let needle = 0.55 + 0.6 * wave(u * 3.0, v * 3.0, 2.3) * (0.6 + 0.4 * (TAU * (24.0 * u + 18.0 * v)).sin().abs());
    let cell = ((u * 5.0).floor() as i32, (v * 5.0).floor() as i32);
    let c = Vec2::new((cell.0 as f32 + 0.5) / 5.0, (cell.1 as f32 + 0.5) / 5.0);
    if hash_pub(cell.0.rem_euclid(5), cell.1.rem_euclid(5) + 40) < 0.3 && Vec2::new(u, v).distance(c) < 0.025 {
        return [0.45, 0.02, 0.02];
    }
    [0.012 * needle, 0.04 * needle, 0.02 * needle]
}

/// Awning canvas: stripes of `colour` and cream, a little weave.
fn stripes(u: f32, v: f32, colour: [f32; 3]) -> [f32; 3] {
    let weave = 0.94 + 0.06 * (TAU * 120.0 * u).sin() * (TAU * 120.0 * v).sin();
    let c = if (u * 4.0).fract() < 0.5 { colour } else { [0.72, 0.66, 0.52] };
    c.map(|x| x * weave)
}

// ---- drawing ----

fn plain(materials: &mut Assets<StandardMaterial>, c: [f32; 3], rough: f32) -> Handle<StandardMaterial> {
    materials.add(StandardMaterial {
        base_color: Color::linear_rgb(c[0], c[1], c[2]),
        perceptual_roughness: rough,
        ..default()
    })
}

fn textured(materials: &mut Assets<StandardMaterial>, img: Handle<Image>, rough: f32) -> Handle<StandardMaterial> {
    materials.add(StandardMaterial { base_color_texture: Some(img), perceptual_roughness: rough, ..default() })
}

/// The furniture: its meshes, one per material; the market's lights go into `bulbs`.
pub fn spawn_furniture(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    images: &mut Assets<Image>,
    bulbs: &mut Bulbs,
) {
    let Some(v) = village::village() else { return };
    let winter = crate::environment::winter();
    let festive = crate::festive::festive();
    let items = layout(v);
    let mut parts = Parts::new();
    for i in &items {
        build(&mut parts, bulbs, i, winter, festive);
    }

    let gold = [0.75, 0.5, 0.16];
    let names: Vec<&str> = village::SHOP_NAMES.iter().map(|n| n.1).collect();
    let shop_letters =
        images.add(lettering(&names, shops::NAME_COLUMNS, shops::NAME_ASPECT, 2048, gold, [0.006, 0.012, 0.008]));
    let hike_letters = images.add(lettering(&HIKING_WORDS, 1, 5.0, 1024, [0.01, 0.01, 0.01], [0.8, 0.55, 0.02]));
    let display = images.add(texture(1024, shops::display));
    let mut tex = |f: &dyn Fn(f32, f32) -> [f32; 3], size: u32| images.add(texture(size, f));
    let glow = WINDOW_GLOW_HUT;
    let mats: Vec<(M, Handle<StandardMaterial>)> = vec![
        (M::Stone, {
            let img = tex(&|u, v| crate::building::stone_albedo(u * 2.0, v * 2.0).map(|c| c * 0.8), 256);
            textured(materials, img, 0.85)
        }),
        (
            M::Water,
            materials.add(StandardMaterial {
                base_color: Color::linear_rgb(0.015, 0.03, 0.035),
                perceptual_roughness: 0.03,
                reflectance: 0.6,
                ..default()
            }),
        ),
        (M::Spray, plain(materials, [0.45, 0.52, 0.55], 0.15)),
        (M::Planks, {
            let img = tex(&|u, v| boards(u, v, false, [0.42, 0.27, 0.14]), 256);
            textured(materials, img, 0.8)
        }),
        (M::Hut, {
            let img = tex(&|u, v| boards(u, v, true, [0.15, 0.085, 0.045]), 256);
            textured(materials, img, 0.9)
        }),
        (M::Shingle, {
            let img = tex(&shingles, 256);
            textured(materials, img, 0.9)
        }),
        (M::LogEnds, {
            let img = tex(&log_ends, 512);
            textured(materials, img, 0.9)
        }),
        (M::Bark, {
            let img = tex(&bark, 128);
            textured(materials, img, 0.95)
        }),
        (
            M::Iron,
            materials.add(StandardMaterial {
                base_color: Color::srgb(0.05, 0.06, 0.06),
                perceptual_roughness: 0.5,
                metallic: 0.6,
                ..default()
            }),
        ),
        (M::Green, plain(materials, [0.012, 0.04, 0.02], 0.5)),
        (M::Snow, plain(materials, [0.80, 0.83, 0.88], 0.8)),
        (M::RedFlowers, {
            let img = tex(&|u, v| geraniums(u, v, [0.62, 0.015, 0.02]), 256);
            textured(materials, img, 0.8)
        }),
        (M::PinkFlowers, {
            let img = tex(&|u, v| geraniums(u, v, [0.75, 0.12, 0.32]), 256);
            textured(materials, img, 0.8)
        }),
        (M::Fir, {
            let img = tex(&fir, 256);
            textured(materials, img, 0.9)
        }),
        (M::AwningRed, {
            let img = tex(&|u, v| stripes(u, v, [0.45, 0.025, 0.025]), 256);
            textured(materials, img, 0.85)
        }),
        (M::AwningGreen, {
            let img = tex(&|u, v| stripes(u, v, [0.02, 0.17, 0.06]), 256);
            textured(materials, img, 0.85)
        }),
        (M::Canvas, {
            let img = tex(&|u, v| stripes(u, v, [0.72, 0.66, 0.52]), 256);
            textured(materials, img, 0.85)
        }),
        (
            M::Names,
            materials.add(StandardMaterial {
                base_color_texture: Some(shop_letters.clone()),
                perceptual_roughness: 0.6,
                emissive: if festive { LinearRgba::rgb(5.0, 4.2, 3.0) } else { LinearRgba::BLACK },
                emissive_texture: festive.then_some(shop_letters),
                ..default()
            }),
        ),
        (M::Hiking, textured(materials, hike_letters, 0.6)),
        (M::Yellow, plain(materials, [0.8, 0.55, 0.02], 0.6)),
        (
            M::Gold,
            materials.add(StandardMaterial {
                base_color: Color::linear_rgb(0.8, 0.55, 0.2),
                metallic: 0.9,
                perceptual_roughness: 0.3,
                ..default()
            }),
        ),
        (
            M::Glass,
            materials.add(StandardMaterial {
                base_color: Color::srgb(0.03, 0.035, 0.04),
                perceptual_roughness: 0.1,
                reflectance: 0.6,
                ..default()
            }),
        ),
        (
            M::Glow,
            if festive {
                let c = crate::festive::WINDOW_LIGHT;
                materials.add(StandardMaterial {
                    base_color: Color::linear_rgb(0.1, 0.06, 0.03),
                    emissive: LinearRgba::rgb(c[0] * glow, c[1] * glow, c[2] * glow),
                    ..default()
                })
            } else {
                plain(materials, [0.05, 0.035, 0.02], 0.9)
            },
        ),
        (M::Coal, plain(materials, [0.01, 0.01, 0.01], 0.7)),
        (M::Carrot, plain(materials, [0.6, 0.15, 0.01], 0.6)),
        (M::Red, plain(materials, [0.4, 0.02, 0.02], 0.6)),
        (M::Blue, plain(materials, [0.02, 0.06, 0.3], 0.5)),
        (M::Display, {
            // Lit inside: brightly at dusk, and in daylight a little, behind glass that catches
            // the street.
            let e = if festive { shops::DISPLAY_DUSK } else { shops::DISPLAY_DAY };
            materials.add(StandardMaterial {
                base_color: Color::linear_rgb(0.6, 0.6, 0.6),
                base_color_texture: Some(display.clone()),
                emissive: LinearRgba::rgb(e[0], e[1], e[2]),
                emissive_texture: Some(display),
                perceptual_roughness: 0.08,
                reflectance: 0.5,
                ..default()
            })
        }),
        (M::Blanket, {
            let img = tex(&shops::tartan, 128);
            textured(materials, img, 0.95)
        }),
        (
            M::Heat,
            materials.add(StandardMaterial {
                base_color: Color::linear_rgb(0.3, 0.08, 0.02),
                emissive: if winter { LinearRgba::rgb(40.0, 9.0, 1.5) } else { LinearRgba::BLACK },
                ..default()
            }),
        ),
        (
            M::Cross,
            materials.add(StandardMaterial {
                base_color: Color::linear_rgb(0.02, 0.35, 0.08),
                emissive: LinearRgba::rgb(0.3, 6.0, 1.2) * if festive { 1.0 } else { 0.15 },
                ..default()
            }),
        ),
        (M::Slate, {
            let img = tex(&shops::chalk, 256);
            textured(materials, img, 0.9)
        }),
    ];
    let small = [
        M::Spray,
        M::RedFlowers,
        M::PinkFlowers,
        M::Fir,
        M::Names,
        M::Hiking,
        M::Glow,
        M::Coal,
        M::Carrot,
        M::Gold,
        M::Yellow,
        M::Water,
    ];
    for (m, mat) in mats {
        // The shops' small parts cast no shadow.
        let quiet = std::mem::take(&mut parts.q[m as usize]);
        if !quiet.pos.is_empty() {
            let named = (Name::new("town shops"), NotShadowCaster);
            crate::model::spawn_tiled(commands, meshes, quiet.build(), &mat, named);
        }
        let g = std::mem::take(&mut parts.g[m as usize]);
        if g.pos.is_empty() {
            continue;
        }
        if small.contains(&m) {
            crate::model::spawn_tiled(
                commands,
                meshes,
                g.build(),
                &mat,
                (Name::new("town furniture"), NotShadowCaster),
            );
        } else {
            crate::model::spawn_tiled(commands, meshes, g.build(), &mat, Name::new("town furniture"));
        }
    }
}

/// How brightly a market hut is lit inside, in units of the colour of a lit window.
const WINDOW_GLOW_HUT: f32 = 3.5;
#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::OnceLock;
    use visualization_world::village::{self, CENTRE, Kind, PATH_HALF_WIDTH, SQUARE_RADIUS, STREET_HALF_WIDTH};

    fn town() -> &'static Village {
        village::village().expect("the town")
    }

    pub(super) fn all() -> &'static [Item] {
        static ITEMS: OnceLock<Vec<Item>> = OnceLock::new();
        ITEMS.get_or_init(|| layout(town()))
    }

    fn of(what: What) -> Vec<Item> {
        all().iter().filter(|i| i.what == what).copied().collect()
    }

    /// Points over an item's footprint, a quarter metre apart or closer, its edges included.
    pub(super) fn footprint(i: &Item) -> Vec<Vec2> {
        let (nx, nz) = ((i.half.x / 0.25).ceil().max(1.0) as i32, (i.half.y / 0.25).ceil().max(1.0) as i32);
        let (s, c) = i.yaw.sin_cos();
        let mut out = vec![];
        for a in -nx..=nx {
            for b in -nz..=nz {
                let l = Vec2::new(i.half.x * a as f32 / nx as f32, i.half.y * b as f32 / nz as f32);
                out.push(i.at.xz() + Vec2::new(l.x * c + l.y * s, -l.x * s + l.y * c));
            }
        }
        out
    }

    /// How far `p` is from an item's footprint.
    fn from(i: &Item, p: Vec2) -> f32 {
        let d = p - i.at.xz();
        let (s, c) = i.yaw.sin_cos();
        let l = Vec2::new(d.x * c - d.y * s, d.x * s + d.y * c);
        (l.abs() - i.half).max(Vec2::ZERO).length()
    }

    fn on_ground(i: &Item) -> bool {
        !matches!(i.what, What::FlowerBox | What::HotelSign | What::Shopfront)
    }

    /// The square: a stone fountain, benches round it and round the square's edge, and the huts of
    /// a market; all on the square, none on the lanes through it.
    #[test]
    fn the_square_has_a_fountain_benches_and_a_market() {
        let on_square = |i: &Item| i.at.xz().distance(CENTRE) < SQUARE_RADIUS;
        let fountains = of(What::Fountain);
        assert_eq!(fountains.len(), 1, "one fountain");
        assert!(fountains[0].at.xz().distance(CENTRE) < SQUARE_RADIUS - 5.0);
        let stalls = of(What::Stall);
        assert!((5..=10).contains(&stalls.len()), "{} market huts", stalls.len());
        assert!(stalls.iter().all(on_square), "the huts stand on the square");
        let benches = of(What::Bench).into_iter().filter(on_square).count();
        assert!(benches >= 8, "{benches} benches on the square");
        for s in &stalls {
            // A hut faces the middle of the square.
            let front = Vec2::new(s.yaw.sin(), s.yaw.cos());
            assert!(front.dot((CENTRE - s.at.xz()).normalize()) > 0.9, "a hut turns its back to the square");
        }
    }

    /// Nothing that stands on the ground stands in the street, on a path, in a house, on the ice
    /// or in the car park.
    #[test]
    fn nothing_stands_in_the_street_on_a_path_or_in_a_house() {
        let v = town();
        for i in all().iter().filter(|i| on_ground(i)) {
            for p in footprint(i) {
                assert!(village::street(p.x, p.y) > STREET_HALF_WIDTH + 0.3, "{:?} in the street at {p}", i.what);
                assert!(village::path(p.x, p.y) < 0.05, "{:?} on a path at {p}", i.what);
                assert!(!v.car_park.contains(p, 0.0) && !v.rink.contains(p, 0.5), "{:?} on the paving at {p}", i.what);
                for (k, s) in v.structures.iter().enumerate() {
                    // A shop's things may stand under its house's balconies.
                    if i.house == Some(k) && arcade(s, p) {
                        continue;
                    }
                    let margin = if i.house == Some(k) { -0.05 } else { 0.3 };
                    let d = p - s.center.xz();
                    let (sn, cs) = s.yaw.sin_cos();
                    let l = Vec2::new(d.x * cs - d.y * sn, d.x * sn + d.y * cs);
                    let inside = l.x.abs() < s.size.x / 2.0 + margin && l.y.abs() < s.size.z / 2.0 + margin;
                    assert!(!inside, "{:?} in a house at {p}", i.what);
                }
            }
        }
    }

    /// Nor on a lamp post, a lamp along a walk, a fence or the square's tree; and no two things
    /// stand in each other.
    #[test]
    fn nothing_stands_on_a_lamp_a_fence_the_tree_or_anything_else() {
        let v = town();
        let ground: Vec<&Item> = all().iter().filter(|i| on_ground(i)).collect();
        let lamps: Vec<Vec2> = crate::festive::lamp_posts()
            .iter()
            .map(|p| p.0.xz())
            .chain(crate::streetscape::bollards(v).iter().map(|b| b.xz()))
            .collect();
        let fences: Vec<Vec2> = v.fences.iter().flat_map(|f| village::points_along(f, 0.25)).collect();
        for i in &ground {
            for &l in &lamps {
                assert!(from(i, l) > 0.4, "{:?} on a lamp at {l}", i.what);
            }
            for &f in &fences {
                assert!(from(i, f) > 0.15, "{:?} on a fence at {f}", i.what);
            }
            assert!(from(i, CENTRE) > 4.6 + 0.5, "{:?} under the square's tree", i.what);
        }
        for (k, a) in ground.iter().enumerate() {
            for b in &ground[k + 1..] {
                assert!(footprint(b).iter().all(|&p| from(a, p) > 0.2), "{:?} and {:?} at {}", a.what, b.what, a.at);
            }
        }
    }

    /// Everything on the ground stands on it: not floating, not sunk.
    #[test]
    fn things_stand_on_the_ground() {
        for i in all().iter().filter(|i| on_ground(i)) {
            let g = crate::terrain::ground_height(i.at.x, i.at.z);
            assert!((-0.6..0.05).contains(&(i.at.y - g)), "{:?} {:.2} m off the ground", i.what, i.at.y - g);
        }
    }

    /// Firewood stacked against the side wall of most chalets, about head high.
    #[test]
    fn wood_is_stacked_against_most_chalets() {
        let v = town();
        let chalets = v.structures.iter().filter(|s| s.kind == Kind::Chalet).count();
        let piles = of(What::WoodPile);
        assert!(piles.len() * 2 > chalets, "{} piles for {chalets} chalets", piles.len());
        for p in &piles {
            let s = &v.structures[p.house.expect("a pile leans on a house")];
            assert_eq!(s.kind, Kind::Chalet);
            // Its back is against the wall: the back's middle is just outside the house's box.
            let back = p.at.xz() - Vec2::new(p.yaw.sin(), p.yaw.cos()) * p.half.y;
            let d = back - s.center.xz();
            let (sn, cs) = s.yaw.sin_cos();
            let l = Vec2::new(d.x * cs - d.y * sn, d.x * sn + d.y * cs);
            let out = (l.abs() - Vec2::new(s.size.x, s.size.z) / 2.0).max_element();
            assert!((0.0..0.2).contains(&out), "a pile {out:.2} m off its wall");
            assert!((1.2..2.0).contains(&p.tall), "a pile {:.1} m high", p.tall);
        }
    }

    /// Flower boxes under the upstairs windows of the chalets and along the lodges' balconies.
    #[test]
    fn flower_boxes_hang_under_the_windows_and_on_the_balconies() {
        let v = town();
        let boxes = of(What::FlowerBox);
        assert!(boxes.len() > 300, "{} flower boxes", boxes.len());
        let on = |k: Kind| boxes.iter().filter(|b| v.structures[b.house.unwrap()].kind == k).count();
        assert!(
            on(Kind::Chalet) > 100 && on(Kind::Hotel) > 100,
            "{} on chalets, {} on lodges",
            on(Kind::Chalet),
            on(Kind::Hotel)
        );
        for b in &boxes {
            let s = &v.structures[b.house.unwrap()];
            let foot = s.center.y - s.size.y / 2.0;
            assert!(b.at.y > foot + crate::building::STOREY, "a box on the ground floor");
            assert!(b.at.y < s.center.y + s.size.y / 2.0 - 1.0, "a box in the roof");
            // On the house's face, facing out.
            let d = b.at.xz() - s.center.xz();
            let (sn, cs) = s.yaw.sin_cos();
            let l = Vec2::new(d.x * cs - d.y * sn, d.x * sn + d.y * cs);
            let out = (l.abs() - Vec2::new(s.size.x, s.size.z) / 2.0).max_element();
            assert!(out.abs() < 0.05, "a box {out:.2} m off the wall");
            assert!(Vec2::new(b.yaw.sin(), b.yaw.cos()).dot(d.normalize()) > 0.0, "a box faces in");
        }
    }

    /// In summer the boxes are full of red and pink geraniums, trailing over the front; in winter
    /// they hold fir, under snow.
    #[test]
    fn geraniums_in_summer_and_fir_in_winter() {
        let b = of(What::FlowerBox)[0];
        let summer = parts_of(&[b], false, false);
        let winter = parts_of(&[b], true, false);
        let has = |p: &Parts, m: M| !p.g[m as usize].pos.is_empty();
        assert!(has(&summer, M::RedFlowers) || has(&summer, M::PinkFlowers));
        assert!(!has(&summer, M::Fir) && !has(&summer, M::Snow));
        assert!(has(&winter, M::Fir) && has(&winter, M::Snow));
        assert!(!has(&winter, M::RedFlowers) && !has(&winter, M::PinkFlowers));
    }

    /// Each lodge has its name on its top balcony, facing the street: its hotel's, where its
    /// front door is among its shops.
    #[test]
    fn hotels_have_their_names_up() {
        let v = town();
        let street_ward = |i: &Item| {
            let s = &v.structures[i.house.unwrap()];
            // Nearer the street or the square than the house's far side is.
            let p = i.at.xz();
            public(p) <= public(2.0 * s.center.xz() - p) + 0.01
        };
        let hotels = v.structures.iter().filter(|s| s.kind == Kind::Hotel).count();
        let signs = of(What::HotelSign);
        assert_eq!(signs.len(), hotels);
        for s in &signs {
            let h = &v.structures[s.house.unwrap()];
            assert!(street_ward(s), "the sign of the hotel at {} faces away from the street", h.center);
            assert_eq!(village::SHOP_NAMES[s.pick as usize].0, village::Trade::Hotel);
            if let Some(door) = v.shops.iter().find(|d| d.house == s.house.unwrap() && d.trade == village::Trade::Hotel)
            {
                assert_eq!(door.name, s.pick as usize, "a hotel with two names");
            }
        }
    }

    /// A bus shelter beside the main street, facing it.
    #[test]
    fn a_bus_stop_stands_beside_the_main_street() {
        let v = town();
        let stops = of(What::BusShelter);
        assert_eq!(stops.len(), 1);
        let s = stops[0];
        let (a, b) = v.avenues[0];
        let along = (b - a).normalize();
        let off = (s.at.xz() - a).perp_dot(along).abs();
        assert!((STREET_HALF_WIDTH..STREET_HALF_WIDTH + 3.0).contains(&off), "{off:.1} m from the main street");
        let front = Vec2::new(s.yaw.sin(), s.yaw.cos());
        assert!(front.perp_dot(along).abs() > 0.9, "it faces the street");
    }

    /// Yellow signposts for the walkers where the streets and the walks leave the town, a ski
    /// rack by the lift, and benches with bins along the walks.
    #[test]
    fn signposts_a_ski_rack_and_benches_along_the_walks() {
        let v = town();
        let posts = of(What::Signpost);
        assert!(posts.len() >= 3, "{} signposts", posts.len());
        assert!(posts.iter().all(|p| p.at.xz().distance(CENTRE) > 60.0), "a signpost in the middle of town");
        let racks = of(What::SkiRack);
        assert_eq!(racks.len(), 1);
        assert!(racks[0].at.xz().distance(v.lift.bottom.xz()) < 25.0, "the ski rack is far from the lift");
        let walks: Vec<Vec2> =
            v.paths.iter().filter(|p| p.lit).flat_map(|p| village::points_along(&p.points, 0.5)).collect();
        let by_walk = of(What::Bench)
            .iter()
            .filter(|b| walks.iter().any(|&w| w.distance(b.at.xz()) < PATH_HALF_WIDTH + 1.6))
            .count();
        assert!(by_walk >= 8, "{by_walk} benches along the walks");
        assert!(of(What::Bin).len() >= 6, "{} bins", of(What::Bin).len());
    }

    /// Snowmen in winter only: one on the square and a few in the gardens.
    #[test]
    fn snowmen_in_winter_only() {
        let men = of(What::Snowman);
        assert!(men.len() >= 4, "{} snowmen", men.len());
        assert!(men.iter().any(|m| m.at.xz().distance(CENTRE) < SQUARE_RADIUS));
        let summer = parts_of(&men, false, false);
        assert!(summer.g.iter().all(|g| g.pos.is_empty()), "no snowmen in summer");
        let winter = parts_of(&men, true, false);
        assert!(!winter.g[M::Snow as usize].pos.is_empty() && !winter.g[M::Carrot as usize].pos.is_empty());
    }

    /// A bench: about 1.8 m long, its seat knee high, its back up to about 0.85 m.
    #[test]
    fn a_bench_is_the_size_of_a_bench() {
        let b = Item { what: What::Bench, at: Vec3::ZERO, yaw: 0.0, half: Vec2::ZERO, tall: 0.0, pick: 0, house: None };
        let p = parts_of(&[b], false, false);
        let pts: Vec<Vec3> = p.g.iter().flat_map(|g| g.pos.iter().copied()).collect();
        let span = |f: fn(&Vec3) -> f32| {
            pts.iter().map(f).fold(f32::MIN, f32::max) - pts.iter().map(f).fold(f32::MAX, f32::min)
        };
        assert!((1.6..2.1).contains(&span(|p| p.x)), "{:.2} m long", span(|p| p.x));
        assert!((0.75..1.0).contains(&span(|p| p.y)), "{:.2} m high", span(|p| p.y));
        let seat = p.g[M::Planks as usize].pos.iter().filter(|q| q.z > 0.0).map(|q| q.y).fold(f32::MIN, f32::max);
        assert!((0.4..0.5).contains(&seat), "the seat {seat:.2} m up");
    }

    /// All of it, the whole town's, is a few hundred thousand triangles at most, in a few dozen
    /// meshes.
    #[test]
    fn the_furniture_is_cheap_to_draw() {
        for winter in [false, true] {
            let p = parts_of(all(), winter, winter);
            let tris: usize = p.g.iter().chain(&p.q).map(|g| g.idx.len() / 3).sum();
            eprintln!("winter {winter}: {tris} triangles, {} items", all().len());
            assert!(tris < 400_000, "{tris} triangles");
        }
    }

    /// The signs are lettered: ink in every row of the texture, and board between the letters.
    #[test]
    fn the_signs_are_lettered() {
        let names: Vec<&str> = village::SHOP_NAMES.iter().map(|n| n.1).collect();
        for row in 0..names.len() {
            let (u0, u1, v0, v1) = shops::name_cell(row);
            let v = (v0 + v1) / 2.0;
            let ink = (0..400)
                .filter(|k| lettering_ink(&names, shops::NAME_COLUMNS, 7.5, u0 + (u1 - u0) * *k as f32 / 400.0, v))
                .count();
            assert!((20..300).contains(&ink), "{}: {ink} of 400 in ink", names[row]);
        }
        assert!(!lettering_ink(&names, shops::NAME_COLUMNS, 7.5, 0.01, 0.01), "no ink at the board's edge");
    }
}
