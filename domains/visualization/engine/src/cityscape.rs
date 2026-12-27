//! The town of a real place: houses, blocks of flats, offices, shops, sheds and hotels, each drawn as
//! what it is for (`Use`), with its roof in the colour the aerial photo shows.
//!
//! The walls share one texture of storeys ([`facade`]): a wall is a strip of it for each storey, so
//! that windows have their real size on every building, tinted by the building's own paint. All of
//! the town is four materials in a few hundred tiles.

use crate::facade::{mix, unit};
use crate::painted::{Painted, Rgb};
use crate::terrain;
use bevy::prelude::*;

use visualization_world::town::{TownBuilding, Use};

/// The side of the tiles the town is cut into (m).
const TILE: f32 = 256.0;

/// The texture of the walls: for each use four rows a storey high, of eight bays.
const BAYS: usize = 8;
const ROWS: usize = 4;
const BAY_PX: u32 = 128;
const ROW_PX: u32 = 128;

/// Which row of a use's storeys a strip of wall is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Row {
    Ground,
    Upper,
    Other,
    /// No windows: gables, foundations, narrow walls.
    Blank,
}

/// How wide a bay is (m).
fn bay(used: Use) -> f32 {
    match used {
        Use::House | Use::Shed => 3.4,
        Use::Apartments => 3.9,
        Use::Hotel => 4.0,
        Use::Office => 3.6,
        Use::Shop => 4.6,
        Use::Warehouse => 5.5,
    }
}

const GLASS: Rgb = [0.10, 0.13, 0.16];
const FRAME: Rgb = [1.0, 1.0, 0.98];

/// The colour of a wall `x` metres along bay `k` and `y` over the floor, of a storey `h` high: the
/// plaster near white, to be tinted by the building's paint.
pub fn facade(used: Use, row: Row, k: usize, x: f32, y: f32, h: f32) -> Rgb {
    let w = bay(used);
    let seed = mix(mix(used as u32 * 4 + row as u32, 77), k as u32);
    let grain = 0.03 * (unit(mix((x * 40.0) as u32, (y * 40.0) as u32 + seed)) - 0.5);
    let line = |v: f32, every: f32, wide: f32| if v.rem_euclid(every) < wide { 0.82 } else { 1.0 };
    let wall = match used {
        Use::House | Use::Shed => 0.80 * line(y, 0.22, 0.035),
        Use::Hotel => 0.80 * line(y, 0.28, 0.04) * line(x + (y / 0.28).floor() * 0.37, 0.5, 0.02),
        Use::Warehouse => 0.80 * (0.94 + 0.06 * (x * 18.0).sin()) * line(x, w, 0.05),
        _ => 0.80 * line(y - 0.02, h, 0.06),
    } + grain;
    let wall = [wall; 3];
    let dim = |c: Rgb, by: f32| c.map(|v| v * by);
    // A window (or a door of glass) `half` metres to each side of `mid`, between two heights.
    let opening = |mid: f32, half: f32, lo: f32, hi: f32, panes: usize| -> Option<Rgb> {
        let (dx, frame) = ((x - mid).abs(), 0.09);
        if dx > half + frame || y < lo - frame || y > hi + frame {
            return None;
        }
        if dx > half || y < lo || y > hi {
            return Some(FRAME);
        }
        let t = (x - mid + half) / (2.0 * half) * panes as f32;
        if panes > 1 && (t - t.round()).abs() * 2.0 * half / (panes as f32) < 0.035 && t > 0.2 && t < panes as f32 - 0.2
        {
            return Some(FRAME);
        }
        // Drawn curtains in some, and the sky in the upper panes.
        let curtain = unit(mix(seed, (mid * 10.0) as u32 + 5));
        let light = if curtain < 0.25 { 3.0 } else { 0.8 + 0.7 * (y - lo) / (hi - lo) };
        Some(dim(GLASS, light))
    };
    let some = unit(mix(seed, 3));
    let hole = match (used, row) {
        (_, Row::Blank) => None,
        (Use::House, Row::Ground) if k == 2 => {
            // The front door, and a step.
            let door = (x - 1.7).abs() < 0.48 && y < 2.1;
            door.then_some([0.30, 0.16, 0.10]).or_else(|| opening(1.7, 0.55, 0.0, 2.15, 1).map(|_| FRAME))
        }
        (Use::House, Row::Ground) if k == 6 => garage(x, y, 1.7, 1.25),
        (Use::House, _) if some < 0.25 => None,
        (Use::House, _) if some < 0.5 => opening(1.7, 0.9, 0.85, 2.2, 3),
        (Use::House, _) => opening(1.7, 0.5, 0.85, 2.2, 1),
        (Use::Shed, _) if k.is_multiple_of(3) => garage(x, y, 1.7, 1.2),
        (Use::Shed, _) => None,
        (Use::Apartments, Row::Ground) if k % 4 == 1 => garage(x, y, 1.95, 1.3),
        (Use::Apartments, _) if k % 4 == 3 => opening(1.95, 0.4, 1.3, 2.2, 1),
        (Use::Apartments, _) if k.is_multiple_of(2) => opening(1.95, 1.1, 0.12, 2.3, 2),
        (Use::Apartments, _) => opening(1.95, 0.8, 0.9, 2.3, 2),
        (Use::Hotel, _) => opening(1.6, 1.05, 0.08, 2.35, 2).or_else(|| opening(3.35, 0.25, 0.9, 2.35, 1)),
        (Use::Office, Row::Ground) if k == 3 => opening(1.8, 1.3, 0.0, 2.6, 3),
        // A band of glass all along.
        (Use::Office, _) => (y > 0.95 && y < 2.75).then(|| {
            let post = x.rem_euclid(1.2) < 0.06 || !(1.02..2.68).contains(&y);
            let pane = unit(mix(seed, (x / 1.2) as u32));
            if post { [0.55; 3] } else { dim(GLASS, if pane < 0.2 { 2.2 } else { 1.0 + 0.4 * y / 2.7 }) }
        }),
        (Use::Shop, Row::Ground) if k == 5 => garage(x, y, 2.3, 1.3),
        (Use::Shop, Row::Ground) => {
            // Shop windows, an awning over them and a board with a name on it.
            let awning = [[0.45, 0.08, 0.06], [0.07, 0.20, 0.32], [0.10, 0.25, 0.12], [0.75, 0.72, 0.62]][k % 4];
            if (2.55..3.05).contains(&y) && (0.3..w - 0.3).contains(&x) {
                Some(awning)
            } else if (3.25..3.8).contains(&y) && (0.9..w - 0.9).contains(&x) && some < 0.6 {
                let letters = (x * 7.0).sin() * (x * 17.0).sin() > 0.1 && (3.38..3.66).contains(&y);
                Some(if letters { [0.95; 3] } else { dim(awning, 0.6) })
            } else {
                opening(w / 2.0, w / 2.0 - 0.45, 0.45, 2.5, 3)
            }
        }
        (Use::Shop, _) => opening(w / 2.0, 1.0, 1.0, 2.6, 2),
        (Use::Warehouse, Row::Ground) if k % 3 == 1 => garage(x, y, w / 2.0, 1.9),
        (Use::Warehouse, _) if some < 0.55 => opening(w / 2.0, 1.7, 0.66 * h, 0.66 * h + 0.9, 5),
        (Use::Warehouse, _) => None,
    };
    hole.unwrap_or(wall)
}

/// A garage's or a loading bay's door, of panels.
fn garage(x: f32, y: f32, mid: f32, half: f32) -> Option<Rgb> {
    let (dx, high) = ((x - mid).abs(), 0.55 + 1.35 * half);
    if dx > half + 0.1 || y > high + 0.1 {
        return None;
    }
    let edge = dx > half || y > high;
    let groove = y.rem_euclid(0.5) < 0.05;
    Some(if edge { FRAME } else { [if groove { 0.45 } else { 0.66 }; 3] })
}

fn row_of(used: Use, row: Row) -> usize {
    used as usize * ROWS + row as usize
}

fn walls_texture() -> Image {
    let rows = [Row::Ground, Row::Upper, Row::Other, Row::Blank];
    let (w, h) = (BAYS as u32 * BAY_PX, (Use::ALL.len() * ROWS) as u32 * ROW_PX);
    crate::mesh_util::texture_rgba(w, h, true, |px, py| {
        let used = Use::ALL[py as usize / ROW_PX as usize / ROWS];
        let row = rows[py as usize / ROW_PX as usize % ROWS];
        let (k, storey) = ((px / BAY_PX) as usize, used.storey());
        let mut sum = [0.0; 3];
        // Four samples a texel: the frames are about two texels wide.
        for (dx, dy) in [(0.25, 0.25), (0.75, 0.25), (0.25, 0.75), (0.75, 0.75)] {
            let x = ((px % BAY_PX) as f32 + dx) / BAY_PX as f32 * bay(used);
            let y = (1.0 - ((py % ROW_PX) as f32 + dy) / ROW_PX as f32) * storey;
            let c = facade(used, row, k, x, y, storey);
            sum = [0, 1, 2].map(|i| sum[i] + c[i] / 4.0);
        }
        [sum[0], sum[1], sum[2], 1.0]
    })
}

/// The paint of a building's walls.
fn paint(used: Use, pitch: f32, seed: u32) -> Rgb {
    const HOUSES: [Rgb; 10] = [
        [0.60, 0.55, 0.45],
        [0.68, 0.67, 0.64],
        [0.42, 0.47, 0.39],
        [0.38, 0.44, 0.50],
        [0.52, 0.43, 0.33],
        [0.62, 0.52, 0.32],
        [0.45, 0.28, 0.20],
        [0.46, 0.46, 0.45],
        [0.26, 0.19, 0.13],
        [0.66, 0.62, 0.55],
    ];
    const FLATS: [Rgb; 6] = [
        [0.60, 0.55, 0.47],
        [0.66, 0.64, 0.60],
        [0.54, 0.45, 0.36],
        [0.48, 0.49, 0.49],
        [0.60, 0.47, 0.36],
        [0.42, 0.45, 0.40],
    ];
    const PUBLIC: [Rgb; 5] =
        [[0.58, 0.56, 0.52], [0.40, 0.24, 0.17], [0.50, 0.50, 0.50], [0.62, 0.58, 0.50], [0.44, 0.38, 0.32]];
    const SHEDS: [Rgb; 6] = [
        [0.64, 0.64, 0.62],
        [0.52, 0.53, 0.53],
        [0.56, 0.51, 0.43],
        [0.42, 0.48, 0.48],
        [0.38, 0.24, 0.18],
        [0.60, 0.58, 0.50],
    ];
    let pick = |of: &[Rgb]| of[seed as usize % of.len()];
    let c = match used {
        Use::House | Use::Shed => pick(&HOUSES),
        // Grey shingles.
        Use::Hotel if pitch > 0.0 => [0.40, 0.39, 0.37],
        Use::Hotel => [0.47, 0.46, 0.43],
        Use::Apartments => pick(&FLATS),
        Use::Office | Use::Shop => pick(&PUBLIC),
        Use::Warehouse => pick(&SHEDS),
    };
    let shade = 0.9 + 0.2 * unit(mix(seed, 9));
    c.map(|v| v * shade)
}

const WHITE: Rgb = [0.70, 0.69, 0.66];
const METAL: Rgb = [0.48, 0.49, 0.50];

/// The town's geometry, by material.
#[derive(Default)]
pub struct Town {
    pub walls: Painted,
    /// Pitched roofs, of shingles, and flat ones, of felt and gravel.
    pub shingles: Painted,
    pub flat: Painted,
    /// Balconies, trim, and what stands on flat roofs.
    pub trim: Painted,
}

/// One box of a building in its own frame: x across, z along, y from the ground floor.
struct Shell<'a> {
    b: &'a TownBuilding,
    at: Transform,
    /// Half the sides, the height of the eaves over the floor, and the ground's depth below it.
    half: Vec2,
    eaves: f32,
    deep: f32,
    seed: u32,
    paint: Rgb,
    /// Whether a point is in another box of the same building.
    inside: &'a dyn Fn(Vec3) -> bool,
}

impl Town {
    /// Adds a box of a building. `roof` is its colour in the photo; `alone` says that the building is
    /// this box only; `inside` whether a point is in another of its boxes.
    pub fn add(&mut self, b: &TownBuilding, roof: Rgb, alone: bool, inside: &dyn Fn(Vec3) -> bool) {
        let (size, c) = (b.body.size, b.body.center);
        let (bottom, top) = (c.y - size.y / 2.0, c.y + size.y / 2.0);
        let half = Vec2::new(size.x / 2.0, size.z / 2.0);
        let rise = half.x * b.pitch.to_radians().tan();
        let seed = mix(b.group, 4177);
        let s = Shell {
            b,
            at: Transform::from_xyz(c.x, b.floor, c.z).with_rotation(Quat::from_rotation_y(b.body.yaw)),
            half,
            eaves: (top - b.floor - rise).max(0.5),
            deep: b.floor - bottom,
            seed,
            paint: paint(b.used, b.pitch, seed),
            inside,
        };
        self.walls(&s);
        if b.pitch > 0.0 {
            let square = half.y < 1.3 * half.x;
            let hip = square && (alone || b.used == Use::Hotel) && half.y >= half.x * 0.98;
            self.pitched(&s, rise, roof, hip);
            if b.used == Use::Hotel && s.eaves > 5.0 && half.y > 12.0 {
                self.rooms(&s, roof);
            }
        } else {
            self.flat_roof(&s, roof);
            if b.used == Use::Apartments && s.eaves > 24.0 && half.x > 5.0 {
                self.balconies(&s, 1.2, 0.0);
            }
        }
    }

    /// The four walls, a strip a storey.
    fn walls(&mut self, s: &Shell) {
        let used = s.b.used;
        let storeys = (s.eaves / used.storey()).round().max(1.0) as usize;
        let high = s.eaves / storeys as f32;
        let (x, z) = (s.half.x, s.half.y);
        // Each wall from its left end to its right, as seen from outside.
        let sides = [
            (Vec3::new(-x, 0.0, z), Vec3::new(x, 0.0, z)),
            (Vec3::new(x, 0.0, z), Vec3::new(x, 0.0, -z)),
            (Vec3::new(x, 0.0, -z), Vec3::new(-x, 0.0, -z)),
            (Vec3::new(-x, 0.0, -z), Vec3::new(-x, 0.0, z)),
        ];
        for (side, (a, b)) in sides.into_iter().enumerate() {
            let long = a.distance(b);
            let bays = (long / bay(used)).round();
            let h = mix(s.seed, side as u32 + 20);
            let u0 = (h % BAYS as u32) as f32 / BAYS as f32;
            let mut strip = |lo: f32, hi: f32, row: Row| {
                let n = if row == Row::Blank { long / bay(used) } else { bays };
                let (u1, v) = (u0 + n / BAYS as f32, row_of(used, row) as f32);
                let rows = (Use::ALL.len() * ROWS) as f32;
                // Half a texel off the rows above and below.
                let (v0, v1) = ((v + 1.0 - 0.006) / rows, (v + 0.006) / rows);
                let p = [a + Vec3::Y * lo, b + Vec3::Y * lo, b + Vec3::Y * hi, a + Vec3::Y * hi];
                let uv = [Vec2::new(u0, v0), Vec2::new(u1, v0), Vec2::new(u1, v1), Vec2::new(u0, v1)];
                self.walls.face(&p.map(|p| s.at.transform_point(p)), &uv, s.paint);
            };
            strip(-s.deep, 0.0, Row::Blank);
            for k in 0..storeys {
                let row = match k {
                    _ if bays < 1.0 => Row::Blank,
                    0 => Row::Ground,
                    k if k % 2 == 1 => Row::Upper,
                    _ => Row::Other,
                };
                strip(k as f32 * high, (k + 1) as f32 * high, row);
            }
        }
    }

    /// A gable, or a hip on a square house, with its eaves over the walls.
    fn pitched(&mut self, s: &Shell, rise: f32, roof: Rgb, hip: bool) {
        let (x, z) = (s.half.x, s.half.y);
        let out = if s.b.used == Use::Shed { 0.2 } else { 0.45 };
        let slope = rise / x;
        let end = if hip { out } else { 0.3 };
        let (ex, ez, low) = (x + out, z + end, s.eaves - out * slope + 0.06);
        let ridge = s.eaves + rise + 0.06;
        let rz = if hip { (ez - ex).max(0.0) } else { ez };
        let p = |x: f32, y: f32, z: f32| s.at.transform_point(Vec3::new(x, y, z));
        let slant = ex.hypot(ridge - low);
        for side in [1.0f32, -1.0] {
            // The slope that looks towards `side` on x, then the end that looks towards it on z.
            let q = [
                p(side * ex, low, side * ez),
                p(side * ex, low, -side * ez),
                p(0.0, ridge, -side * rz),
                p(0.0, ridge, side * rz),
            ];
            let uv =
                [Vec2::new(0.0, slant), Vec2::new(2.0 * ez, slant), Vec2::new(ez + rz, 0.0), Vec2::new(ez - rz, 0.0)];
            self.shingles.face(&q, &uv.map(|v| v / 4.0), roof);
            // The board under the eaves, and their underside.
            let board = [q[0] - Vec3::Y * 0.2, q[1] - Vec3::Y * 0.2, q[1], q[0]];
            self.trim.plain(&board, WHITE);
            let wall = |z: f32| p(side * x, low - 0.2, z);
            self.trim.plain(&[wall(side * ez), wall(-side * ez), board[1], board[0]], WHITE.map(|v| v * 0.6));
            if hip {
                let tri = [p(-side * ex, low, side * ez), p(side * ex, low, side * ez), p(0.0, ridge, side * rz)];
                let uv = [Vec2::new(0.0, slant), Vec2::new(2.0 * ex, slant), Vec2::new(ex, 0.0)];
                self.shingles.face(&tri, &uv.map(|v| v / 4.0), roof);
                self.trim.plain(&[tri[0] - Vec3::Y * 0.2, tri[1] - Vec3::Y * 0.2, tri[1], tri[0]], WHITE);
            } else {
                let tri = [p(-side * x, s.eaves, side * z), p(side * x, s.eaves, side * z), p(0.0, ridge, side * z)];
                let v = (row_of(s.b.used, Row::Blank) as f32 + 0.5) / (Use::ALL.len() * ROWS) as f32;
                self.walls.face(&tri, &[Vec2::new(0.0, v), Vec2::new(0.2, v), Vec2::new(0.1, v)], s.paint);
                // The boards along the gable.
                for s1 in [1.0f32, -1.0] {
                    let (foot, top) = (p(side * s1 * ex, low, side * ez), p(0.0, ridge, side * ez));
                    let drop = Vec3::Y * 0.25;
                    let q = [foot - drop, foot, top, top - drop];
                    self.trim.plain(&if s1 > 0.0 { q } else { [q[3], q[2], q[1], q[0]] }, WHITE);
                }
            }
        }
    }

    fn flat_roof(&mut self, s: &Shell, roof: Rgb) {
        let (x, z, y) = (s.half.x, s.half.y, s.eaves);
        let p = [Vec3::new(-x, y, z), Vec3::new(x, y, z), Vec3::new(x, y, -z), Vec3::new(-x, y, -z)];
        let uv = p.map(|p| Vec2::new(p.x, p.z) / 8.0);
        self.flat.face(&p.map(|p| s.at.transform_point(p)), &uv, roof);
        // Its machines: fans and coolers on a wide roof, the lift's room on a tower.
        let area = 4.0 * x * z;
        if s.eaves > 22.0 && x > 5.0 {
            self.trim.block(&s.at, Vec3::new(0.0, y + 1.7, z * 0.2), Vec3::new(5.0, 3.4, 9.0), s.paint);
        }
        if area < 260.0 || s.b.used == Use::House {
            return;
        }
        for k in 0..((area / 450.0) as u32).clamp(1, 7) {
            let r = |i: u32| unit(mix(mix(s.seed, (area * 10.0) as u32), 50 + k * 5 + i));
            let size = Vec3::new(1.4 + 1.6 * r(0), 1.0 + 0.8 * r(1), 1.6 + 2.4 * r(2));
            let at = Vec3::new((r(3) - 0.5) * 1.5 * x, y + size.y / 2.0, (r(4) - 0.5) * 1.6 * z);
            self.trim.block(&s.at, at, size, METAL);
        }
    }

    /// A balcony at each room of the long sides, over the ground floor.
    fn balconies(&mut self, s: &Shell, deep: f32, every: f32) {
        let (x, z) = (s.half.x, s.half.y);
        let storeys = (s.eaves / s.b.used.storey()).round().max(1.0) as usize;
        let high = s.eaves / storeys as f32;
        let bays = (2.0 * z / bay(s.b.used)).round().max(1.0) as usize;
        let wide = 2.0 * z / bays as f32;
        for side in [1.0f32, -1.0] {
            for k in 0..bays {
                let at = -z + (k as f32 + 0.5) * wide;
                let front = s.at.transform_point(Vec3::new(side * (x + deep), 1.0, at));
                if (s.inside)(front) || (every == 0.0 && (k + usize::from(side > 0.0)).is_multiple_of(2)) {
                    continue;
                }
                for j in 1..storeys {
                    let y = j as f32 * high;
                    let slab = Vec3::new(deep, 0.16, wide - 0.12);
                    self.trim.block(&s.at, Vec3::new(side * (x + deep / 2.0), y - 0.02, at), slab, WHITE);
                    let rail = Vec3::new(0.07, 0.95, wide - 0.12);
                    self.trim.block(&s.at, Vec3::new(side * (x + deep), y + 0.5, at), rail, WHITE);
                }
            }
        }
    }

    /// The rooms of a hotel by the water: balconies between walls, and a small gable over every
    /// other one.
    fn rooms(&mut self, s: &Shell, roof: Rgb) {
        const DEEP: f32 = 1.5;
        self.balconies(s, DEEP, 1.0);
        let (x, z) = (s.half.x, s.half.y);
        let bays = (2.0 * z / bay(Use::Hotel)).round().max(1.0) as usize;
        let wide = 2.0 * z / bays as f32;
        let slope = s.b.pitch.to_radians().tan();
        for side in [1.0f32, -1.0] {
            let open = |at: f32| !(s.inside)(s.at.transform_point(Vec3::new(side * (x + DEEP), 1.0, at)));
            for k in 0..=bays {
                let at = -z + k as f32 * wide;
                if open(at.clamp(0.3 - z, z - 0.3)) {
                    let fin = Vec3::new(DEEP, s.eaves + 0.05, 0.18);
                    self.trim.block(
                        &s.at,
                        Vec3::new(side * (x + DEEP / 2.0), fin.y / 2.0, at),
                        fin,
                        s.paint.map(|v| v * 0.9),
                    );
                }
            }
            for k in (0..bays).step_by(2) {
                let at = -z + (k as f32 + 0.5) * wide;
                if !open(at) {
                    continue;
                }
                let (half, up) = (wide / 2.0 + 0.35, 1.75);
                let p = |out: f32, y: f32, along: f32| {
                    s.at.transform_point(Vec3::new(side * (x + out), s.eaves + y, at + side * along))
                };
                let back = -(up / slope).min(x);
                // (`along` goes to the left, as seen from outside.)
                let front = [p(DEEP + 0.25, 0.0, half), p(DEEP + 0.25, 0.0, -half), p(DEEP + 0.25, up, 0.0)];
                self.trim.plain(&front, WHITE);
                let (h, u) = (half * 0.66, up * 0.66);
                let inner = [p(DEEP + 0.28, 0.16, h), p(DEEP + 0.28, 0.16, -h), p(DEEP + 0.28, 0.16 + u, 0.0)];
                self.trim.plain(&inner, s.paint.map(|v| v * 0.8));
                let ridge = p(back, up, 0.0);
                let long = (DEEP - back) / 4.0;
                let uv = [Vec2::new(0.0, 0.6), Vec2::new(0.4, 0.6), Vec2::new(long, 0.0), Vec2::new(0.0, 0.0)];
                self.shingles.face(&[front[1], p(0.0, 0.0, -half), ridge, front[2]], &uv, roof);
                let uv = [Vec2::new(0.4, 0.6), Vec2::new(0.0, 0.6), Vec2::new(0.0, 0.0), Vec2::new(long, 0.0)];
                self.shingles.face(&[p(0.0, 0.0, half), front[0], front[2], ridge], &uv, roof);
            }
        }
    }
}

/// The colour of a roof in the photo: the middle of the samples, so that a tree over a corner or a
/// skylight does not count.
fn roof_colour(site: &visualization_world::realsite::RealSite, b: &terrain::Building) -> Rgb {
    let turn = Quat::from_rotation_y(b.yaw);
    let mut seen: Vec<Rgb> = [(0.0, 0.0), (0.25, 0.25), (-0.25, 0.25), (0.25, -0.25), (-0.25, -0.25)]
        .iter()
        .map(|(x, z)| {
            let p = b.center + turn * Vec3::new(x * b.size.x, 0.0, z * b.size.z);
            site.color(p.x, p.z)
        })
        .collect();
    seen.sort_by(|a, b| a.iter().sum::<f32>().total_cmp(&b.iter().sum()));
    seen[2].map(|v| v.clamp(0.02, 0.8))
}

/// Everything that is built at a real place.
pub fn town(site: &visualization_world::realsite::RealSite) -> Town {
    let mut out = Town::default();
    let mut groups: std::collections::BTreeMap<u32, Vec<&TownBuilding>> = Default::default();
    for b in &site.town {
        groups.entry(b.group).or_default().push(b);
    }
    for group in groups.values() {
        for (i, b) in group.iter().enumerate() {
            let inside = |p: Vec3| {
                group.iter().enumerate().any(|(j, o)| {
                    let d = Quat::from_rotation_y(-o.body.yaw) * (p - o.body.center);
                    j != i && d.x.abs() < o.body.size.x / 2.0 && d.z.abs() < o.body.size.z / 2.0
                })
            };
            out.add(b, roof_colour(site, &b.body), group.len() == 1, &inside);
        }
    }
    out
}

pub fn spawn_town(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    images: &mut Assets<Image>,
) {
    let Some(site) = terrain::real() else { return };
    let town = town(site);
    // Rows of shingles, 4 m of them, and 8 m of felt with its seams.
    let shingles = images.add(crate::mesh_util::texture(256, |u, v| {
        let row = (v * 20.0).floor();
        let tab = (u * 14.0 + 0.5 * (row % 2.0)).floor() % 14.0;
        let shade = 0.88 + 0.2 * (unit(mix(row as u32, tab as u32 + 91)) - 0.5);
        [shade * if (v * 20.0).fract() > 0.85 { 0.75 } else { 1.0 }; 3]
    }));
    let felt = images.add(crate::mesh_util::texture(256, |u, v| {
        let blotch = terrain::fbm(u * 6.0, v * 6.0, 3);
        let seam = if (u * 8.0).fract() < 0.03 { 0.88 } else { 1.0 };
        [(0.82 + 0.2 * blotch) * seam; 3]
    }));
    let walls = images.add(walls_texture());
    let mut material = |texture: Option<Handle<Image>>, roughness: f32| {
        materials.add(StandardMaterial {
            base_color_texture: texture,
            perceptual_roughness: roughness,
            reflectance: 0.35,
            ..default()
        })
    };
    let (walls, shingles) = (material(Some(walls), 0.85), material(Some(shingles), 0.9));
    let (felt, trim) = (material(Some(felt), 0.9), material(None, 0.7));
    town.walls.spawn(commands, meshes, &walls, TILE, "walls");
    town.shingles.spawn(commands, meshes, &shingles, TILE, "pitched roofs");
    town.flat.spawn(commands, meshes, &felt, TILE, "flat roofs");
    town.trim.spawn(commands, meshes, &trim, TILE, "balconies and roof machines");
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terrain::{Building, Look, Roof};

    fn building(used: Use, size: Vec3, pitch: f32) -> TownBuilding {
        let center = Vec3::new(50.0, size.y / 2.0 - 1.0, -20.0);
        let body = Building { center, size, yaw: 0.6, roof: Roof::Auto, look: Look::Plain };
        TownBuilding { body, floor: 0.0, used, pitch, group: 3 }
    }

    fn drawn(b: &TownBuilding) -> Town {
        let mut t = Town::default();
        t.add(b, [0.3; 3], true, &|_| false);
        t
    }

    #[test]
    fn a_building_is_drawn_where_the_physics_has_it() {
        for used in Use::ALL {
            for pitch in [0.0, 20.0] {
                let b = building(used, Vec3::new(12.0, 11.0, 30.0), pitch);
                let t = drawn(&b);
                let own = Quat::from_rotation_y(-b.body.yaw);
                let (mut lo, mut hi) = (Vec3::MAX, Vec3::MIN);
                for p in &t.walls.pos {
                    let d = own * (Vec3::from(*p) - b.body.center);
                    (lo, hi) = (lo.min(d), hi.max(d));
                }
                let half = b.body.size / 2.0;
                assert!(
                    (lo + half).abs().max_element() < 0.1 && (hi - half).abs().max_element() < 0.1,
                    "{used:?} {lo} {hi}"
                );
                for p in t.shingles.pos.iter().chain(&t.flat.pos) {
                    let d = own * (Vec3::from(*p) - b.body.center);
                    assert!(d.x.abs() < half.x + 2.0 && d.z.abs() < half.z + 0.6, "{used:?} {d}");
                }
            }
        }
    }

    #[test]
    fn a_tower_has_a_row_of_windows_for_each_storey() {
        let b = building(Use::Apartments, Vec3::new(20.0, 46.0, 40.0), 0.0);
        let t = drawn(&b);
        // 45 m over the ground floor are 15 storeys, and the foundation is blank: 16 strips a wall.
        assert_eq!(t.walls.pos.len(), 4 * 4 * 16);
        assert!(t.trim.idx.len() > 1000, "with balconies");
    }

    #[test]
    fn the_hotel_has_balconies_and_small_gables_and_a_house_has_not() {
        let size = Vec3::new(18.0, 12.0, 60.0);
        let (hotel, house) = (drawn(&building(Use::Hotel, size, 14.0)), drawn(&building(Use::House, size, 14.0)));
        assert!(hotel.trim.idx.len() > 5 * house.trim.idx.len());
        assert!(hotel.shingles.idx.len() > house.shingles.idx.len());
    }

    #[test]
    fn every_use_has_its_windows_and_a_blank_wall_has_none() {
        let mean = |used: Use, row: Row| {
            let (mut sum, mut n) = (0.0, 0.0);
            for k in 0..BAYS {
                for i in 0..400 {
                    let (x, y) = (i % 20, i / 20);
                    let h = used.storey();
                    let c = facade(used, row, k, (x as f32 + 0.5) / 20.0 * bay(used), (y as f32 + 0.5) / 20.0 * h, h);
                    sum += c[2];
                    n += 1.0;
                }
            }
            sum / n
        };
        for used in Use::ALL {
            let blank = mean(used, Row::Blank);
            assert!(blank > 0.6, "{used:?} {blank}");
            assert!(mean(used, Row::Ground) < blank - 0.01, "{used:?}");
        }
        assert!(mean(Use::Office, Row::Upper) < mean(Use::House, Row::Upper), "an office has more glass");
    }
}
