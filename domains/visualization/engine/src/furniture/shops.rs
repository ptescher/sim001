//! The shops on the ground floors round the square and along the main street
//! (`village::Shopfront`): a front of dark timber round lit display windows and a glazed door,
//! the shop's name gilded on a board on the balcony's railing above, a striped awning in summer
//! (rolled up in winter, or out under snow), and a wrought-iron sign on a bracket with the trade's
//! emblem. Out in front: café tables (parasols in summer; in winter a few by the door, blankets
//! on the chairs and a heater beside them), racks of skis and snowboards outside the sports shops
//! and the hotels in winter and of bikes in summer, a little fir in a tub either side of the door
//! in winter (geraniums in summer), and a chalkboard outside the cafés.
//!
//! The small parts cast no shadow (`Parts::quiet`); all of it is merged by material into the
//! town's tiles with the rest of the furniture.

use super::*;
use visualization_world::village::{SHOP_NAMES, Shopfront, Trade};

/// The names texture: the names in this many columns, each cell this many times as wide as tall.
pub(super) const NAME_COLUMNS: usize = 2;
pub(super) const NAME_ASPECT: f32 = 7.5;
/// How brightly the displays are lit (times their texture), at dusk and by day.
pub(super) const DISPLAY_DUSK: [f32; 3] = [2.2, 1.6, 1.0];
pub(super) const DISPLAY_DAY: [f32; 3] = [0.1, 0.08, 0.06];

/// A café table with its two chairs, and a rack (`What::GearRack`): their footprints.
const TABLE: Vec2 = Vec2::new(0.95, 0.42);
const GEAR: Vec2 = Vec2::new(1.7, 0.9);
const TUB: Vec2 = Vec2::new(0.3, 0.3);
const HEATER: Vec2 = Vec2::new(0.3, 0.3);
const CHALK: Vec2 = Vec2::new(0.33, 0.3);
/// The way to a door is kept this wide either side (m).
const DOORWAY: f32 = 0.6;
/// What stands on a pavement keeps this far from the middle of the street (m): the walkers'
/// line stays clear.
const KERB_CLEAR: f32 = STREET_HALF_WIDTH + 1.4;

/// Table flags (`Item::pick`): one used in winter too (by the door), one under a parasol.
const WINTER_TABLE: u32 = 1;
const PARASOL: u32 = 2;

/// The texture cell `(u0, u1, v0, v1)` of name `row` of [`SHOP_NAMES`].
pub(super) fn name_cell(row: usize) -> (f32, f32, f32, f32) {
    let per_col = SHOP_NAMES.len().div_ceil(NAME_COLUMNS);
    let (col, r) = (row / per_col, row % per_col);
    let (u0, v0) = (col as f32 / NAME_COLUMNS as f32, r as f32 / per_col as f32);
    (u0, u0 + 1.0 / NAME_COLUMNS as f32, v0, v0 + 1.0 / per_col as f32)
}

/// The name on lodge `i`'s top balcony: its hotel's, if its front door is among its shops, else a
/// guest house's name no hotel on the street has.
pub(super) fn house_name(v: &Village, i: usize) -> usize {
    if let Some(shop) = v.shops.iter().find(|s| s.house == i && s.trade == Trade::Hotel) {
        return shop.name;
    }
    let taken: Vec<usize> = v.shops.iter().filter(|s| s.trade == Trade::Hotel).map(|s| s.name).collect();
    let free: Vec<usize> =
        (0..SHOP_NAMES.len()).filter(|&n| SHOP_NAMES[n].0 == Trade::Hotel && !taken.contains(&n)).collect();
    let all: Vec<usize> = (0..SHOP_NAMES.len()).filter(|&n| SHOP_NAMES[n].0 == Trade::Hotel).collect();
    let pool = if free.is_empty() { all } else { free };
    pool[i % pool.len()]
}

/// A shop's ground floor: how far its wall stands back behind its house's box (under a lodge's
/// balconies, else 0), the height of the pavement in front, and how high over it the balconies'
/// underside is (on a house without, where the first floor starts).
#[derive(Clone, Copy, Debug)]
pub(super) struct Ground {
    pub recess: f32,
    pub level: f32,
    pub ceiling: f32,
}

pub(super) fn ground_of(v: &Village, shop: &Shopfront) -> Ground {
    let s = &v.structures[shop.house];
    let f = frame(s);
    let balconies = s.kind.look() == crate::terrain::Look::Lodge && 2.0 * f.lc > 3.0 * BALCONY;
    let recess = if balconies && f.c.dot(shop.out).abs() > 0.9 { BALCONY } else { 0.0 };
    let level = [-shop.half, 0.0, shop.half]
        .map(|x| {
            let p = shop.point(x, 0.6);
            ground_height(p.x, p.y)
        })
        .into_iter()
        .fold(f32::MIN, f32::max);
    let foot = s.center.y - s.size.y / 2.0;
    let ceiling = if recess > 0.0 { foot + STOREY - 0.2 } else { foot + STOREY + 0.2 } - level;
    Ground { recess, level, ceiling }
}

/// Places a shop's thing if it has room and keeps off the walkers' line; whether it did.
fn place(site: &mut Site, item: Item) -> bool {
    let (nx, nz) = ((item.half.x / 0.25).ceil() as i32, (item.half.y / 0.25).ceil() as i32);
    let kerb = (-nx..=nx).all(|a| {
        (-nz..=nz).all(|b| {
            let l = Vec2::new(item.half.x * a as f32 / nx as f32, item.half.y * b as f32 / nz as f32);
            let p = item.at.xz() + turn(l, item.yaw);
            village::street(p.x, p.y) > KERB_CLEAR
        })
    });
    kerb && site.try_place(item)
}

/// The shops: their fronts (returned, on the walls) and what stands outside them (placed on the
/// `site`).
pub(super) fn shops(site: &mut Site) -> Vec<Item> {
    let v = site.v;
    // The way to every door is kept clear first.
    for shop in &v.shops {
        let g = ground_of(v, shop);
        let mut z = -g.recess + 0.3;
        while z < 2.2 {
            site.points.push((shop.point(shop.door, z), DOORWAY));
            z += 0.4;
        }
    }
    let mut out = vec![];
    for (k, shop) in v.shops.iter().enumerate() {
        let g = ground_of(v, shop);
        let yaw = facing(shop.out);
        let n = k as u32;
        out.push(Item {
            what: What::Shopfront,
            at: Vec3::new(shop.at.x, g.level, shop.at.y),
            yaw,
            half: Vec2::new(shop.half, g.recess),
            tall: g.ceiling,
            pick: n,
            house: Some(shop.house),
        });
        let thing = |what: What, x: f32, z: f32, half: Vec2, pick: u32| {
            let mut i = grounded(what, shop.point(x, z), yaw, half);
            i.pick = pick;
            i.house = Some(shop.house);
            i
        };
        // A tub either side of the door, against the wall.
        let wall = -g.recess + TUB.y + 0.06;
        for side in [-1.0f32, 1.0] {
            if rnd(n, 90 + side as u32) < 0.8 {
                place(site, thing(What::Planter, shop.door + side * 1.0, wall, TUB, n * 2 + side.max(0.0) as u32));
            }
        }
        if shop.trade.terrace() {
            terrace(site, shop, &g, n, &thing);
        }
        if shop.trade.rack() {
            let mut racks = 0;
            let most = if shop.trade == Trade::Sport { 2 } else { 1 };
            'r: for z in [-g.recess + GEAR.y + 0.05, 1.2, 1.9] {
                let mut x = -shop.half + GEAR.x;
                while x <= shop.half - GEAR.x + 0.01 {
                    if (x - shop.door).abs() > GEAR.x + DOORWAY
                        && place(site, thing(What::GearRack, x, z, GEAR, n + racks))
                    {
                        racks += 1;
                        if racks == most {
                            break 'r;
                        }
                    }
                    x += 0.5;
                }
            }
        }
        if matches!(shop.trade, Trade::Cafe | Trade::Konditorei | Trade::Bakery) {
            for x in [shop.door + 1.7, shop.door - 1.7] {
                if place(site, thing(What::Chalkboard, x, 0.75, CHALK, n)) {
                    break;
                }
            }
        }
    }
    out
}

/// A café's tables: a row under its balconies and one out front under parasols; in winter only
/// the one or two nearest its door, with a heater beside them.
fn terrace(site: &mut Site, shop: &Shopfront, g: &Ground, n: u32, thing: &dyn Fn(What, f32, f32, Vec2, u32) -> Item) {
    let mut rows = vec![(1.7f32, PARASOL)];
    if g.recess > 0.0 {
        rows.insert(0, (-g.recess + TABLE.y + 0.25, 0));
    }
    let mut tables: Vec<(f32, f32)> = vec![];
    for (z, flags) in rows {
        let mut x = -shop.half + TABLE.x + 0.2;
        while x <= shop.half - TABLE.x - 0.2 {
            if (x - shop.door).abs() > TABLE.x + DOORWAY + 0.1 {
                let item = thing(What::Table, x, z, TABLE, flags | (n << 2));
                if place(site, item) {
                    tables.push((x, z));
                    x += 2.0 * TABLE.x + 0.5;
                    continue;
                }
            }
            x += 0.4;
        }
    }
    // Nearest the door: used in winter too.
    let mut near: Vec<usize> = (0..tables.len()).collect();
    near.sort_by(|&a, &b| {
        let d = |k: usize| (tables[k].0 - shop.door).abs() + tables[k].1.abs();
        d(a).total_cmp(&d(b))
    });
    let start = site.placed.len() - tables.len();
    for (rank, &k) in near.iter().enumerate().take(2) {
        if rank == 0 || rnd(n, 95) < 0.6 {
            site.placed[start + k].pick |= WINTER_TABLE;
        }
    }
    if let Some(&k) = near.first() {
        let (x, z) = tables[k];
        let away = if x > shop.door { 1.0 } else { -1.0 };
        let dx = TABLE.x + HEATER.x + GAP + 0.1;
        'h: for (ax, az) in [(dx, 0.0), (-dx, 0.0), (0.0, TABLE.y + HEATER.y + GAP + 0.1)] {
            for sz in [1.0f32, -1.0] {
                if place(site, thing(What::Heater, x + away * ax, z + sz * az, HEATER, n)) {
                    break 'h;
                }
            }
        }
    }
}

/// Draws a shop's thing.
pub(super) fn build(p: &mut Parts, bulbs: &mut Bulbs, f: &F, i: &Item, winter: bool, festive: bool) {
    match i.what {
        What::Shopfront => front(p, f, i, winter),
        What::Table => {
            let (in_winter, parasol) = (i.pick & WINTER_TABLE != 0, i.pick & PARASOL != 0);
            if !winter || in_winter {
                table(p, f, winter, parasol && !winter, i.pick >> 2);
            }
        }
        What::Heater => {
            if winter {
                heater(p, f);
            }
        }
        What::GearRack => {
            if winter {
                skis(p, f, i.pick);
            } else {
                bikes(p, f, i.pick);
            }
        }
        What::Planter => planter(p, bulbs, f, i.pick, winter, festive),
        What::Chalkboard => chalkboard(p, f, winter),
        _ => {}
    }
}

/// The display texture's cell for a trade (a 4 by 4 grid).
fn cell(t: Trade) -> usize {
    match t {
        Trade::Bakery => 0,
        Trade::Konditorei => 1,
        Trade::Cafe => 2,
        Trade::Sport => 3,
        Trade::Pharmacy => 4,
        Trade::Hotel => 5,
        Trade::Butcher => 6,
        Trade::Books => 7,
        Trade::Costume => 8,
        Trade::Cheese => 9,
        Trade::Souvenirs => 10,
        Trade::Florist => 11,
    }
}

/// A pane of display glass from (x0, y0) to (x1, y1) at depth z, showing part of `trade`'s
/// display (a cell of the texture is 1.4 m wide and 1.5 m tall).
fn pane(p: &mut Parts, f: &F, (x0, y0, x1, y1): (f32, f32, f32, f32), z: f32, trade: Trade, seed: u32) {
    let c = cell(trade);
    let (cu, cv) = ((c % 4) as f32 * 0.25, (c / 4) as f32 * 0.25);
    let (su, sv) = (((x1 - x0) / 1.4).min(1.0) * 0.25, ((y1 - y0) / 1.5).min(1.0) * 0.25);
    let ou = cu + (0.25 - su) * rnd(seed, 3);
    let (u0, u1, v0, v1) = (ou + 0.002, ou + su - 0.002, cv + 0.002, cv + sv - 0.002);
    panel(
        p.b(M::Display),
        f,
        [Vec3::new(x0, y0, z), Vec3::new(x1, y0, z), Vec3::new(x1, y1, z), Vec3::new(x0, y1, z)],
        [Vec2::new(u0, v1), Vec2::new(u1, v1), Vec2::new(u1, v0), Vec2::new(u0, v0)],
        Vec3::Z,
    );
}

/// A shop's front: in frame `f` (x along the front, z out of the house's box, y up from the
/// pavement), its wall `half.y` back.
fn front(p: &mut Parts, f: &F, i: &Item, winter: bool) {
    let Some(v) = village::village() else { return };
    let shop = v.shops[i.pick as usize];
    let (half, recess, ceiling) = (i.half.x, i.half.y, i.tall);
    let z0 = -recess;
    let head = if recess > 0.0 { (ceiling - 0.25).clamp(1.9, 2.4) } else { 2.35 };
    let (sill, low) = (0.55, -0.6);
    let (d0, d1) = (shop.door - 0.55, shop.door + 0.55);
    let n = i.pick;
    // Stone under the windows, the glass, a sill board, and mullions every metre and a bit.
    for (x0, x1) in [(-half + 0.25, d0 - 0.08), (d1 + 0.08, half - 0.25)] {
        if x1 - x0 < 0.3 {
            continue;
        }
        cube(p.b(M::Stone), f, Vec3::new(x0, low, z0), Vec3::new(x1, sill, z0 + 0.1));
        cube(p.b(M::Hut), f, Vec3::new(x0, sill - 0.04, z0), Vec3::new(x1, sill + 0.03, z0 + 0.16));
        let panes = ((x1 - x0) / 1.3).round().max(1.0) as usize;
        let w = (x1 - x0) / panes as f32;
        for k in 0..panes {
            let (a, b) = (x0 + w * k as f32, x0 + w * (k + 1) as f32);
            pane(p, f, (a, sill + 0.03, b, head), z0 + 0.03, shop.trade, n * 7 + k as u32);
            if k > 0 {
                cube(p.b(M::Hut), f, Vec3::new(a - 0.035, sill, z0), Vec3::new(a + 0.035, head, z0 + 0.09));
            }
        }
        // A transom bar across the top of the glass.
        cube(p.b(M::Hut), f, Vec3::new(x0, head - 0.38, z0), Vec3::new(x1, head - 0.33, z0 + 0.08));
    }
    let hut = p.b(M::Hut);
    // The pilasters at the ends, the door's posts and the head over everything.
    for x in [-half, half - 0.25] {
        cube(hut, f, Vec3::new(x, low, z0), Vec3::new(x + 0.25, head + 0.12, z0 + 0.15));
    }
    for x in [d0 - 0.08, d1] {
        cube(hut, f, Vec3::new(x, 0.0, z0), Vec3::new(x + 0.08, head, z0 + 0.13));
    }
    let top = if recess > 0.0 { ceiling.min(head + 0.3) } else { head + 0.25 };
    cube(hut, f, Vec3::new(-half, head, z0), Vec3::new(half, top, z0 + 0.16));
    // The door: a kick plate, glass, a rail across, and a brass bar.
    cube(hut, f, Vec3::new(d0, 0.0, z0), Vec3::new(d1, 0.32, z0 + 0.05));
    cube(hut, f, Vec3::new(d0, head - 0.3, z0), Vec3::new(d1, head, z0 + 0.05));
    cube(hut, f, Vec3::new(d0, 1.0, z0), Vec3::new(d1, 1.06, z0 + 0.06));
    pane(p, f, (d0, 0.32, d1, head - 0.3), z0 + 0.02, shop.trade, n * 7 + 6);
    let bar = if shop.door >= 0.0 { d0 + 0.12 } else { d1 - 0.12 };
    rod(p.b(M::Gold), f, Vec3::new(bar, 0.85, z0 + 0.1), Vec3::new(bar, 1.35, z0 + 0.1), 0.03, 0.03);
    // A stone step.
    cube(p.b(M::Stone), f, Vec3::new(d0 - 0.15, -0.3, z0), Vec3::new(d1 + 0.15, 0.04, z0 + 0.4));

    // The name: on the balcony's railing above, else on the wall over the windows.
    let len = (2.0 * half - 2.1).min(5.0);
    let tall = (len / NAME_ASPECT).min(0.62);
    let board_at = if recess > 0.0 { Vec3::new(0.0, ceiling + 0.3, 0.0) } else { Vec3::new(0.0, head + 0.55, 0.0) };
    p.quiet = false;
    board(p, &f.sub(board_at, 0.0), len / 2.0, tall, shop.name);
    awning(p, f, &shop, recess, ceiling, head, winter, n);
    p.quiet = true;
    // The sign on its bracket, at the end away from the door.
    let end = if shop.door > 0.0 { -1.0 } else { 1.0 };
    let arm = if recess > 0.0 { ceiling + 1.05 } else { head + 1.25 };
    hanging_sign(p, &f.sub(Vec3::new(end * (half - 0.45), arm, 0.0), 0.0), shop.trade);
}

/// A striped awning over a shop's windows (none over a café's: it has parasols), out in summer;
/// in winter rolled up into its case, or now and then left out under snow.
#[allow(clippy::too_many_arguments)]
fn awning(p: &mut Parts, f: &F, shop: &Shopfront, recess: f32, ceiling: f32, head: f32, winter: bool, n: u32) {
    if shop.trade.terrace() && !winter {
        return;
    }
    let canvas = [M::AwningRed, M::AwningGreen, M::Canvas][(n % 3) as usize];
    let hx = shop.half - 0.15;
    let y = if recess > 0.0 { ceiling + 0.1 } else { head + 0.45 };
    let out = 1.5;
    let rolled = winter && (!n.is_multiple_of(3) || shop.trade.terrace());
    if rolled {
        cube(p.b(M::Iron), f, Vec3::new(-hx, y - 0.2, 0.0), Vec3::new(hx, y, 0.2));
        cube(p.b(canvas), f, Vec3::new(-hx + 0.02, y - 0.26, 0.15), Vec3::new(hx - 0.02, y - 0.2, 0.21));
        cube(p.b(M::Snow), f, Vec3::new(-hx, y, 0.0), Vec3::new(hx, y + 0.05, 0.21));
        return;
    }
    let drop = 0.45;
    let slope = |thick: f32, lift: f32, inset: f32| {
        std::array::from_fn(|k| {
            let x = if k & 1 == 0 { -hx + inset } else { hx - inset };
            let (z, yy) = if k & 4 == 0 { (0.02, y) } else { (out, y - drop) };
            Vec3::new(x, yy + lift + if k & 2 == 0 { 0.0 } else { thick }, z)
        })
    };
    hexa(p.b(canvas), f, slope(0.03, 0.0, 0.0), 2.5);
    // The valance, scalloped by its stripes.
    cube(p.b(canvas), f, Vec3::new(-hx, y - drop - 0.2, out - 0.02), Vec3::new(hx, y - drop + 0.02, out + 0.01));
    for x in [-hx + 0.1, hx - 0.1] {
        rod(p.b(M::Iron), f, Vec3::new(x, y - 0.55, 0.02), Vec3::new(x, y - drop - 0.02, out - 0.05), 0.04, 0.04);
    }
    if winter {
        hexa(p.b(M::Snow), f, slope(0.12, 0.03, 0.08), 1.0);
    }
}

/// A wrought-iron sign on a bracket out from the front, its arm at the frame's origin: a board
/// hung under the arm, the trade's emblem gilded on both sides.
fn hanging_sign(p: &mut Parts, f: &F, trade: Trade) {
    let iron = p.b(M::Iron);
    rod(iron, f, Vec3::new(0.0, 0.0, 0.0), Vec3::new(0.0, 0.0, 1.15), 0.04, 0.04);
    rod(iron, f, Vec3::new(0.0, -0.45, 0.0), Vec3::new(0.0, 0.0, 0.7), 0.03, 0.03);
    // A scroll: a few short rods curling up from the brace.
    for k in 0..5 {
        let (a, b) = (k as f32 / 5.0 * PI, (k + 1) as f32 / 5.0 * PI);
        let at = |t: f32| Vec3::new(0.0, -0.12 + 0.1 * t.sin(), 0.45 + 0.1 * t.cos());
        rod(iron, f, at(a), at(b), 0.015, 0.015);
    }
    for z in [0.42f32, 1.02] {
        rod(iron, f, Vec3::new(0.0, -0.13, z), Vec3::new(0.0, 0.0, z), 0.015, 0.015);
    }
    cube(p.b(M::Hut), f, Vec3::new(-0.025, -0.68, 0.4), Vec3::new(0.025, -0.13, 1.04));
    // The emblem, both sides: in the board's plane (its x along z, y up).
    let mid = Vec3::new(0.0, -0.405, 0.72);
    for s in [-1.0f32, 1.0] {
        let side = f.sub(mid + Vec3::X * s * 0.03, -FRAC_PI_2);
        let circle =
            |r: f32, k: usize| (0..k).map(|j| Vec2::from_angle(j as f32 / k as f32 * TAU) * r).collect::<Vec<_>>();
        match trade {
            Trade::Bakery | Trade::Konditorei => {
                // A pretzel: a ring, its two loops crossing in the middle.
                let g = p.b(M::Gold);
                let ring: Vec<Vec3> = (0..=12)
                    .map(|j| {
                        let a = j as f32 / 12.0 * TAU;
                        Vec3::new(0.17 * a.cos(), 0.15 * a.sin(), 0.0)
                    })
                    .collect();
                for w in ring.windows(2) {
                    rod(g, &side, w[0], w[1], 0.04, 0.02);
                }
                rod(g, &side, Vec3::new(-0.12, 0.1, 0.0), Vec3::new(0.08, -0.13, 0.0), 0.04, 0.02);
                rod(g, &side, Vec3::new(0.12, 0.1, 0.0), Vec3::new(-0.08, -0.13, 0.0), 0.04, 0.02);
            }
            Trade::Pharmacy => {
                let g = p.b(M::Cross);
                cube(g, &side, Vec3::new(-0.06, -0.18, -0.01), Vec3::new(0.06, 0.18, 0.01));
                cube(g, &side, Vec3::new(-0.18, -0.06, -0.01), Vec3::new(0.18, 0.06, 0.01));
            }
            Trade::Sport => {
                // Two skis, crossed.
                let g = p.b(M::Gold);
                rod(g, &side, Vec3::new(-0.16, -0.2, 0.0), Vec3::new(0.16, 0.2, 0.0), 0.05, 0.015);
                rod(g, &side, Vec3::new(0.16, -0.2, 0.0), Vec3::new(-0.16, 0.2, 0.0), 0.05, 0.015);
            }
            Trade::Cheese => {
                prism(
                    p.b(M::Gold),
                    &side,
                    &[Vec2::new(-0.18, -0.12), Vec2::new(0.18, -0.12), Vec2::new(0.1, 0.12)],
                    -0.01,
                    0.01,
                );
            }
            Trade::Books => {
                prism(
                    p.b(M::Gold),
                    &side,
                    &[Vec2::new(-0.17, -0.12), Vec2::new(0.17, -0.12), Vec2::new(0.17, 0.12), Vec2::new(-0.17, 0.12)],
                    -0.01,
                    0.01,
                );
            }
            _ => prism(p.b(M::Gold), &side, &circle(0.17, 14), -0.01, 0.01),
        }
    }
}

/// A café table, round on a pedestal, with a chair either side (along x); in winter blankets over
/// the chairs and a lantern on the table; in summer, with `parasol`, a parasol over it.
fn table(p: &mut Parts, f: &F, winter: bool, parasol: bool, n: u32) {
    let iron = p.b(M::Iron);
    lathe(iron, f, Vec3::ZERO, &[(0.24, 0.0), (0.24, 0.03), (0.04, 0.05), (0.03, 0.72), (0.0, 0.72)], 8);
    lathe(p.b(M::Planks), f, Vec3::ZERO, &[(0.0, 0.72), (0.36, 0.72), (0.36, 0.76), (0.0, 0.76)], 12);
    for s in [-1.0f32, 1.0] {
        let chair = f.sub(Vec3::new(s * 0.68, 0.0, 0.0), if s > 0.0 { -FRAC_PI_2 } else { FRAC_PI_2 });
        // Its seat toward the table (its +z), its back away.
        let iron = p.b(M::Iron);
        for (x, z) in [(-0.19f32, -0.19f32), (0.19, -0.19), (-0.19, 0.19), (0.19, 0.19)] {
            let top = if z < 0.0 { 0.92 } else { 0.45 };
            rod(iron, &chair, Vec3::new(x, 0.0, z), Vec3::new(x, top, z), 0.025, 0.025);
        }
        cube(p.b(M::Planks), &chair, Vec3::new(-0.22, 0.43, -0.22), Vec3::new(0.22, 0.47, 0.22));
        cube(p.b(M::Planks), &chair, Vec3::new(-0.21, 0.62, -0.215), Vec3::new(0.21, 0.88, -0.19));
        if winter {
            // A blanket over the back and down onto the seat.
            let b = p.b(M::Blanket);
            cube(b, &chair, Vec3::new(-0.2, 0.47, -0.17), Vec3::new(0.2, 0.5, 0.16));
            cube(b, &chair, Vec3::new(-0.2, 0.5, -0.19), Vec3::new(0.2, 0.9, -0.16));
            cube(b, &chair, Vec3::new(-0.2, 0.6, -0.26), Vec3::new(0.2, 0.92, -0.215));
        }
    }
    if winter {
        // A lantern with a candle.
        lathe(p.b(M::Glow), f, Vec3::new(0.0, 0.76, 0.0), &[(0.05, 0.0), (0.05, 0.12), (0.0, 0.12)], 6);
        lathe(p.b(M::Iron), f, Vec3::new(0.0, 0.88, 0.0), &[(0.06, 0.0), (0.0, 0.05)], 6);
    } else {
        // Cups or glasses.
        for x in [-0.15f32, 0.17] {
            let m = if n.is_multiple_of(2) { M::Snow } else { M::Glass };
            lathe(p.b(m), f, Vec3::new(x, 0.76, 0.05), &[(0.04, 0.0), (0.045, 0.09), (0.0, 0.09)], 6);
        }
    }
    if parasol {
        p.quiet = false;
        rod(p.b(M::Planks), f, Vec3::new(0.0, 0.7, 0.0), Vec3::new(0.0, 2.75, 0.0), 0.045, 0.045);
        let canvas = if n % 3 == 1 { M::AwningGreen } else { M::Canvas };
        lathe(p.b(canvas), f, Vec3::ZERO, &[(1.35, 2.3), (1.35, 2.2), (1.2, 2.3), (0.05, 2.75), (0.0, 2.8)], 8);
        p.quiet = true;
    }
}

/// A patio heater: a pole on a round foot, the glowing element under a hood.
fn heater(p: &mut Parts, f: &F) {
    let iron = p.b(M::Iron);
    lathe(iron, f, Vec3::ZERO, &[(0.25, 0.0), (0.25, 0.06), (0.05, 0.1), (0.04, 1.75), (0.0, 1.75)], 10);
    lathe(iron, f, Vec3::ZERO, &[(0.0, 2.2), (0.42, 2.12), (0.42, 2.08), (0.05, 2.15)], 12);
    lathe(p.b(M::Heat), f, Vec3::ZERO, &[(0.09, 1.75), (0.09, 2.08), (0.0, 2.08)], 8);
}

/// A rack against a wall, full of skis and a couple of snowboards leaning on its rail.
fn skis(p: &mut Parts, f: &F, pick: u32) {
    let iron = p.b(M::Iron);
    for x in [-1.6f32, 1.6] {
        rod(iron, f, Vec3::new(x, 0.0, -0.75), Vec3::new(x, 1.15, -0.75), 0.06, 0.06);
    }
    for y in [0.3f32, 1.12] {
        rod(iron, f, Vec3::new(-1.6, y, -0.75), Vec3::new(1.6, y, -0.75), 0.05, 0.05);
    }
    let colours = [M::Red, M::Blue, M::Snow, M::Coal, M::Yellow, M::Green];
    let mut x = -1.45;
    let mut k = pick as usize;
    while x < 1.45 {
        k += 1;
        let m = colours[k % colours.len()];
        if rnd(pick, k as u32) < 0.22 {
            // A snowboard.
            let c = [Vec3::new(x - 0.13, 0.0, -0.28), Vec3::new(x + 0.13, 1.5, -0.68)];
            rod(p.b(m), f, c[0] + Vec3::X * 0.13, c[1] - Vec3::X * 0.13, 0.27, 0.02);
            x += 0.36;
        } else if rnd(pick, k as u32 + 50) < 0.85 {
            for dx in [-0.045f32, 0.045] {
                rod(p.b(m), f, Vec3::new(x + dx, 0.0, -0.3), Vec3::new(x + dx, 1.75, -0.82), 0.07, 0.02);
            }
            x += 0.25;
        } else {
            x += 0.3;
        }
    }
}

/// A rack of bikes: low hoops, a bike nosed into each of a few of them.
fn bikes(p: &mut Parts, f: &F, pick: u32) {
    let iron = p.b(M::Iron);
    let hoops = [-1.2f32, -0.4, 0.4, 1.2];
    for &x in &hoops {
        for z in [-0.55f32, -0.25] {
            rod(iron, f, Vec3::new(x, 0.0, z), Vec3::new(x, 0.75, z), 0.04, 0.04);
        }
        rod(iron, f, Vec3::new(x, 0.75, -0.57), Vec3::new(x, 0.75, -0.23), 0.04, 0.04);
    }
    let frames = [M::Red, M::Blue, M::Coal, M::Green, M::Yellow, M::Snow];
    for (k, &x) in hoops.iter().enumerate() {
        if rnd(pick, 30 + k as u32) < 0.3 {
            continue;
        }
        let frame = frames[(pick as usize + k * 5) % frames.len()];
        bike(p, &f.sub(Vec3::new(x + 0.12, 0.0, 0.0), 0.0), frame);
    }
}

/// A bike along z, its front wheel at -z.
fn bike(p: &mut Parts, f: &F, frame: M) {
    let r = 0.34;
    let (front, back) = (-0.7f32, 0.32f32);
    let tyre = p.b(M::Coal);
    for zc in [front, back] {
        let rim: Vec<Vec3> = (0..=12)
            .map(|j| {
                let a = j as f32 / 12.0 * TAU;
                Vec3::new(0.0, r + r * a.sin(), zc + r * a.cos())
            })
            .collect();
        for w in rim.windows(2) {
            rod(tyre, f, w[0], w[1], 0.035, 0.045);
        }
    }
    let at = |z: f32, y: f32| Vec3::new(0.0, y, z);
    let (hub_f, hub_b) = (at(front, r), at(back, r));
    let crank = at(-0.12, 0.3);
    let seat = at(0.08, 0.85);
    let head = at(-0.58, 0.88);
    let g = p.b(frame);
    for (a, b) in [(hub_b, crank), (hub_b, seat), (crank, seat), (seat, head), (crank, head), (head, hub_f)] {
        rod(g, f, a, b, 0.035, 0.035);
    }
    let iron = p.b(M::Iron);
    rod(iron, f, head, head + Vec3::new(0.0, 0.12, 0.05), 0.03, 0.03);
    rod(iron, f, head + Vec3::new(-0.27, 0.12, 0.05), head + Vec3::new(0.27, 0.12, 0.05), 0.03, 0.03);
    cube(p.b(M::Coal), f, seat + Vec3::new(-0.07, 0.05, -0.12), seat + Vec3::new(0.07, 0.1, 0.1));
}

/// A wooden tub by a door: a little fir under snow in winter (lit at dusk), geraniums in summer.
fn planter(p: &mut Parts, bulbs: &mut Bulbs, f: &F, pick: u32, winter: bool, festive: bool) {
    lathe(p.b(M::Hut), f, Vec3::ZERO, &[(0.24, -0.1), (0.29, 0.48), (0.25, 0.48), (0.0, 0.44)], 8);
    if winter {
        let tall = 1.0 + 0.35 * rnd(pick, 5);
        lathe(p.b(M::Bark), f, Vec3::ZERO, &[(0.04, 0.44), (0.04, 0.62), (0.0, 0.62)], 5);
        for (lo, r, hi) in [(0.55, 0.36, 0.55 + tall * 0.55), (0.55 + tall * 0.35, 0.27, 0.55 + tall)] {
            lathe(p.b(M::Fir), f, Vec3::ZERO, &[(0.0, lo), (r, lo), (0.0, hi)], 8);
            lathe(p.b(M::Snow), f, Vec3::ZERO, &[(r * 0.55, lo + (hi - lo) * 0.45), (0.0, hi + 0.02)], 8);
        }
        if festive {
            // A string of warm lights round it.
            let top = 0.55 + tall;
            for k in 0..3 {
                let (a, b) = (k as f32 * 2.2, k as f32 * 2.2 + 2.0);
                let y = |t: f32| 0.65 + (top - 0.75) * t;
                let ring =
                    |a: f32, t: f32| f.at(Vec3::new(a.cos() * 0.33 * (1.0 - t), y(t), a.sin() * 0.33 * (1.0 - t)));
                let (t0, t1) = (k as f32 / 3.0, (k as f32 + 0.9) / 3.0);
                bulbs.string(ring(a, t0), ring(b, t1), 0.02, Palette::Warm);
            }
        }
    } else {
        let m = if pick.is_multiple_of(2) { M::RedFlowers } else { M::PinkFlowers };
        ellipsoid(p.b(m), f, Vec3::new(0.0, 0.5, 0.0), Vec3::new(0.34, 0.24, 0.34), 8, 4);
    }
}

/// A chalkboard on the pavement: an A-frame of larch, slate both sides.
fn chalkboard(p: &mut Parts, f: &F, winter: bool) {
    for s in [-1.0f32, 1.0] {
        let lean = |y: f32| s * (0.28 - 0.25 * y / 1.0);
        let c = |x: f32, y: f32, d: f32| Vec3::new(x, y, lean(y) + s * d);
        let q = [c(-0.3, 0.05, 0.0), c(0.3, 0.05, 0.0), c(0.3, 1.0, 0.0), c(-0.3, 1.0, 0.0)];
        let mut g = corners(Vec3::ZERO, Vec3::ZERO);
        for (k, corner) in g.iter_mut().enumerate() {
            let base = q[[0, 1, 3, 2][k & 3]];
            *corner = base + Vec3::new(0.0, 0.0, if k & 4 == 0 { 0.0 } else { -s * 0.025 });
        }
        hexa(p.b(M::Planks), f, g, 1.0);
        let inset = |x: f32, y: f32| c(x, y, 0.004);
        panel(
            p.b(M::Slate),
            f,
            [inset(-0.25, 0.1), inset(0.25, 0.1), inset(0.25, 0.95), inset(-0.25, 0.95)],
            [Vec2::new(0.0, 1.0), Vec2::new(1.0, 1.0), Vec2::new(1.0, 0.0), Vec2::new(0.0, 0.0)],
            Vec3::new(0.0, 0.25, s),
        );
    }
    if winter {
        cube(p.b(M::Snow), f, Vec3::new(-0.31, 1.0, -0.04), Vec3::new(0.31, 1.04, 0.04));
    }
}

// ---- textures ----

/// A hash of a few integers, 0 to 1.
fn h(a: i32, b: i32, k: i32) -> f32 {
    hash_pub(a * 131 + k * 7, b * 71 - k * 13)
}

/// The shops' displays: a 4 by 4 grid of cells, one a trade ([`cell`]), each what one sees through
/// the glass (`v` down): the shelves and goods, lit warmly.
pub(super) fn display(u: f32, v: f32) -> [f32; 3] {
    let (cu, cv) = (((u * 4.0).floor() as usize).min(3), ((v * 4.0).floor() as usize).min(3));
    let (x, y) = ((u * 4.0).fract(), (v * 4.0).fract());
    let trade = [
        Trade::Bakery,
        Trade::Konditorei,
        Trade::Cafe,
        Trade::Sport,
        Trade::Pharmacy,
        Trade::Hotel,
        Trade::Butcher,
        Trade::Books,
        Trade::Costume,
        Trade::Cheese,
        Trade::Souvenirs,
        Trade::Florist,
    ]
    .get(cv * 4 + cu)
    .copied();
    let Some(trade) = trade else { return [0.05, 0.04, 0.03] };
    // Light from lamps along the ceiling, falling off toward the floor.
    let lamp = 0.75 + 0.25 * (x * TAU * 2.0).cos().abs() * (1.0 - y);
    let c = goods(trade, x, y);
    c.map(|k| k * lamp)
}

/// Shelves at these heights (of the cell, down), and goods standing on them.
fn shelves(x: f32, y: f32, rows: &[f32], wall: [f32; 3], item: impl Fn(i32, f32, f32) -> Option<[f32; 3]>) -> [f32; 3] {
    for (r, &s) in rows.iter().enumerate() {
        if (s..s + 0.025).contains(&y) {
            return [0.1, 0.06, 0.035];
        }
        let above = s - y;
        if (0.0..0.18).contains(&above)
            && let Some(c) = item(r as i32, x, above)
        {
            return c;
        }
    }
    wall
}

fn goods(trade: Trade, x: f32, y: f32) -> [f32; 3] {
    let warm = [0.5, 0.36, 0.22];
    match trade {
        Trade::Bakery | Trade::Cheese => {
            let cheese = trade == Trade::Cheese;
            shelves(x, y, &[0.32, 0.57, 0.82], [0.42, 0.3, 0.17], |r, x, up| {
                let k = (x * 9.0).floor();
                let (dx, cy) = ((x * 9.0).fract() - 0.5, 0.05);
                let hue = h(k as i32, r, 1);
                let (rx, ry) = if cheese { (0.42, 0.06) } else { (0.4 - 0.1 * hue, 0.045) };
                let d = (dx / rx).powi(2) + ((up - cy) / ry).powi(2);
                if d < 1.0 {
                    let shade = 0.8 + 0.2 * (1.0 - d);
                    let c = if cheese { [0.62, 0.42, 0.1] } else { [0.36 + 0.15 * hue, 0.18 + 0.08 * hue, 0.05] };
                    Some(c.map(|v| v * shade))
                } else {
                    None
                }
            })
        }
        Trade::Konditorei => shelves(x, y, &[0.4, 0.75], [0.55, 0.45, 0.4], |r, x, up| {
            let k = (x * 6.0).floor();
            let dx = ((x * 6.0).fract() - 0.5).abs();
            let hue = h(k as i32, r, 2);
            let colour =
                [[0.7, 0.35, 0.4], [0.75, 0.7, 0.62], [0.2, 0.09, 0.04], [0.65, 0.5, 0.3]][(hue * 4.0) as usize % 4];
            if dx < 0.36 && up < 0.11 {
                // A cream top on each cake.
                Some(if up > 0.09 { [0.8, 0.78, 0.72] } else { colour })
            } else if dx < 0.06 && up < 0.16 {
                Some([0.6, 0.6, 0.6])
            } else {
                None
            }
        }),
        Trade::Cafe | Trade::Hotel => {
            // A room: panelled below, lamps hanging, tables and people (the hotel: its desk).
            if y < 0.2 && ((x * 3.0).fract() - 0.5).abs() < 0.06 && y > 0.12 {
                return [1.0, 0.85, 0.6];
            }
            let body = |cx: f32, w: f32| ((x - cx) / w).powi(2) + ((y - 0.62) / 0.16).powi(2) < 1.0;
            let head = |cx: f32| ((x - cx) / 0.05).powi(2) + ((y - 0.43) / 0.06).powi(2) < 1.0;
            let hue = h((x * 3.0) as i32, 0, 5);
            if trade == Trade::Cafe && (body(0.3, 0.09) || body(0.72, 0.1) || head(0.3) || head(0.72)) {
                return [[0.25, 0.05, 0.05], [0.05, 0.08, 0.2], [0.12, 0.1, 0.08]][(hue * 3.0) as usize % 3];
            }
            if trade == Trade::Hotel && (0.62..0.9).contains(&y) && (0.15..0.7).contains(&x) {
                return if y < 0.65 { [0.55, 0.4, 0.2] } else { [0.18, 0.09, 0.04] };
            }
            if trade == Trade::Cafe && (0.7..0.73).contains(&y) {
                return [0.3, 0.18, 0.09];
            }
            if y > 0.6 {
                let panel = if ((x * 5.0).fract() - 0.5).abs() > 0.45 { 0.6 } else { 1.0 };
                [0.22 * panel, 0.12 * panel, 0.06 * panel]
            } else if trade == Trade::Hotel && ((x - 0.85).powi(2) / 0.01 + (y - 0.45).powi(2) / 0.04) < 1.0 {
                [0.05, 0.18, 0.04]
            } else {
                warm
            }
        }
        Trade::Sport => {
            // Bright, cooler light; skis stood up along the wall, jackets on a rail.
            let wall = [0.62, 0.62, 0.6];
            if x < 0.6 && (0.1..0.95).contains(&y) {
                let k = (x / 0.075).floor();
                let f = (x / 0.075).fract();
                if f < 0.55 {
                    let hue = h(k as i32, 3, 4);
                    let top = 0.1 + 0.12 * h(k as i32, 4, 4);
                    if y > top {
                        return [
                            [0.6, 0.05, 0.03],
                            [0.04, 0.12, 0.5],
                            [0.85, 0.85, 0.85],
                            [0.05, 0.05, 0.05],
                            [0.7, 0.55, 0.02],
                        ][(hue * 5.0) as usize % 5];
                    }
                }
                return wall;
            }
            if x >= 0.65 && (0.3..0.75).contains(&y) {
                let k = ((x - 0.65) / 0.08).floor();
                let hue = h(k as i32, 9, 6);
                if ((x - 0.65) / 0.08).fract() < 0.85 {
                    return [[0.55, 0.1, 0.02], [0.02, 0.25, 0.3], [0.1, 0.1, 0.12], [0.6, 0.6, 0.62]]
                        [(hue * 4.0) as usize % 4];
                }
            }
            if (0.27..0.29).contains(&y) && x > 0.62 {
                return [0.3, 0.3, 0.3];
            }
            wall
        }
        Trade::Pharmacy => {
            if ((x - 0.5).abs() < 0.04 && (0.06..0.26).contains(&y))
                || ((x - 0.5).abs() < 0.1 && (0.12..0.2).contains(&y))
            {
                return [0.05, 0.6, 0.15];
            }
            shelves(x, y, &[0.45, 0.62, 0.79, 0.96], [0.72, 0.74, 0.72], |r, x, up| {
                let k = (x * 14.0).floor();
                let hue = h(k as i32, r, 7);
                (up < 0.07 + 0.05 * hue && (x * 14.0).fract() < 0.85).then(|| {
                    [[0.7, 0.72, 0.75], [0.3, 0.55, 0.7], [0.75, 0.6, 0.3], [0.6, 0.3, 0.35]][(hue * 4.0) as usize % 4]
                })
            })
        }
        Trade::Butcher => {
            let tile = if (x * 12.0).fract() < 0.06 || (y * 12.0).fract() < 0.06 { 0.5 } else { 0.72 };
            if y < 0.3 && ((x * 7.0).fract() - 0.5).abs() < 0.07 && y > 0.05 + 0.1 * h((x * 7.0) as i32, 1, 8) {
                return [0.3, 0.12, 0.06];
            }
            if y > 0.62 {
                if y < 0.66 {
                    return [0.6, 0.6, 0.62];
                }
                let hue = h((x * 8.0) as i32, (y * 6.0) as i32, 9);
                return [0.45 + 0.2 * hue, 0.08 + 0.1 * hue, 0.06 + 0.05 * hue];
            }
            [tile, tile, tile * 0.97]
        }
        Trade::Books => shelves(x, y, &[0.22, 0.42, 0.62, 0.82], [0.2, 0.12, 0.07], |r, x, up| {
            let k = (x * 40.0).floor();
            let hue = h(k as i32, r, 10);
            (up < 0.12 + 0.05 * h(k as i32, r, 11)).then(|| {
                [[0.45, 0.08, 0.05], [0.05, 0.15, 0.35], [0.6, 0.55, 0.4], [0.1, 0.25, 0.1], [0.7, 0.5, 0.1]]
                    [(hue * 5.0) as usize % 5]
            })
        }),
        Trade::Costume => {
            // Dirndls on stands: a dark bodice, a full skirt, a light apron.
            let k = (x * 3.0).floor();
            let dx = (x * 3.0).fract() - 0.5;
            let hue = h(k as i32, 2, 12);
            let skirt = [[0.45, 0.04, 0.06], [0.04, 0.2, 0.1], [0.06, 0.1, 0.3]][(hue * 3.0) as usize % 3];
            if (0.18..0.28).contains(&y) && dx.abs() < 0.08 {
                return [0.7, 0.6, 0.5];
            }
            if (0.28..0.45).contains(&y) && dx.abs() < 0.13 {
                return [0.05, 0.04, 0.04];
            }
            if (0.45..0.88).contains(&y) && dx.abs() < 0.13 + 0.25 * (y - 0.45) {
                return if dx.abs() < 0.08 { [0.75, 0.72, 0.65] } else { skirt };
            }
            [0.3, 0.24, 0.15]
        }
        Trade::Souvenirs => shelves(x, y, &[0.35, 0.6, 0.85], [0.4, 0.3, 0.18], |r, x, up| {
            let k = (x * 8.0).floor();
            let dx = ((x * 8.0).fract() - 0.5).abs();
            let hue = h(k as i32, r, 13);
            if hue < 0.5 {
                // A cowbell.
                (dx < 0.12 + 0.6 * (0.12 - up).max(0.0) && up < 0.12).then_some([0.55, 0.4, 0.12])
            } else {
                (dx < 0.35 && up < 0.15)
                    .then(|| [[0.7, 0.7, 0.68], [0.3, 0.5, 0.7], [0.2, 0.5, 0.2]][(hue * 6.0) as usize % 3])
            }
        }),
        Trade::Florist => {
            let n = h((x * 30.0) as i32, (y * 30.0) as i32, 14);
            if y > 0.3 && n > 0.75 {
                return [[0.7, 0.1, 0.15], [0.8, 0.6, 0.1], [0.7, 0.5, 0.6], [0.9, 0.9, 0.85]]
                    [((n - 0.75) * 16.0) as usize % 4];
            }
            if y > 0.25 {
                let g = 0.6 + 0.4 * h((x * 20.0) as i32, (y * 20.0) as i32, 15);
                return [0.05 * g, 0.18 * g, 0.05 * g];
            }
            warm
        }
    }
}

/// A tartan blanket: red, crossed with dark green and a thin light line.
pub(super) fn tartan(u: f32, v: f32) -> [f32; 3] {
    let band = |t: f32| {
        let f = (t * 4.0).fract();
        if f < 0.3 {
            1.0
        } else if (0.55..0.6).contains(&f) {
            2.0
        } else {
            0.0
        }
    };
    let (a, b) = (band(u), band(v));
    let c = |k: f32| match k as u8 {
        1 => [0.03, 0.08, 0.04],
        2 => [0.6, 0.55, 0.4],
        _ => [0.42, 0.03, 0.03],
    };
    let (ca, cb) = (c(a), c(b));
    let weave = if ((u * 64.0).floor() + (v * 64.0).floor()) as i32 % 2 == 0 { ca } else { cb };
    weave.map(|x| x * (0.9 + 0.1 * (u * 200.0).sin()))
}

/// A chalkboard: dark slate, chalked with a few lines of a menu.
pub(super) fn chalk(u: f32, v: f32) -> [f32; 3] {
    let slate = [0.025, 0.03, 0.03];
    let line = (v * 9.0).floor();
    let f = (v * 9.0).fract();
    if (1.0..8.0).contains(&line) && (0.35..0.6).contains(&f) {
        let len = 0.45 + 0.4 * h(line as i32, 0, 16);
        let word = ((u * 40.0).floor() as i32 * 7 + line as i32 * 3) % 5 != 0;
        if (0.08..len).contains(&u) && word && (u * 90.0).sin() > -0.3 {
            return [0.55, 0.55, 0.52];
        }
    }
    slate
}

#[cfg(test)]
mod tests {
    use super::super::tests::{all, footprint};
    use super::*;

    fn of(what: What) -> Vec<Item> {
        all().iter().filter(|i| i.what == what).copied().collect()
    }

    /// Every shop of the village has its front: on its house's wall, facing the street, its name
    /// the shop's.
    #[test]
    fn every_shop_has_its_front_on_its_wall() {
        let v = village::village().unwrap();
        let fronts = of(What::Shopfront);
        assert_eq!(fronts.len(), v.shops.len());
        for f in &fronts {
            let shop = &v.shops[f.pick as usize];
            assert_eq!(f.house, Some(shop.house));
            assert!(f.at.xz().distance(shop.at) < 1e-3);
            let out = Vec2::new(f.yaw.sin(), f.yaw.cos());
            assert!(out.dot(shop.out) > 0.999, "a front turned from its street");
            // Under the balconies a shop is a storey high, near enough.
            assert!((1.85..3.2).contains(&f.tall), "a ground floor {:.2} m high", f.tall);
        }
    }

    /// Outside the shops: café tables, racks for skis or bikes outside the sports shops and the
    /// hotels, tubs by the doors and chalkboards; none in a doorway or on the walkers' line.
    #[test]
    fn tables_racks_and_tubs_stand_outside_the_shops() {
        let v = village::village().unwrap();
        let tables = of(What::Table);
        assert!(tables.len() >= 12, "{} café tables", tables.len());
        assert!(tables.iter().filter(|t| t.pick & WINTER_TABLE != 0).count() >= 4, "too few tables out in winter");
        assert!(tables.iter().filter(|t| t.pick & PARASOL != 0).count() >= 4, "too few parasols");
        assert!(of(What::Heater).len() >= 3, "{} heaters", of(What::Heater).len());
        assert!(of(What::GearRack).len() >= 3, "{} racks", of(What::GearRack).len());
        assert!(of(What::Planter).len() >= 20, "{} tubs", of(What::Planter).len());
        assert!(!of(What::Chalkboard).is_empty());
        let things = [What::Table, What::Heater, What::GearRack, What::Planter, What::Chalkboard];
        for i in all().iter().filter(|i| things.contains(&i.what)) {
            let k = i.house.expect("a shop's thing belongs to its house");
            let shop = v
                .shops
                .iter()
                .filter(|s| s.house == k)
                .min_by(|a, b| a.at.distance(i.at.xz()).total_cmp(&b.at.distance(i.at.xz())));
            let shop = shop.expect("a thing outside a house with no shop");
            for p in footprint(i) {
                assert!(village::street(p.x, p.y) > KERB_CLEAR - 0.01, "{:?} on the walkers' line at {p}", i.what);
                for s in v.shops.iter().filter(|s| s.house == k) {
                    let door = s.point(s.door, 0.0);
                    let (along, out) = ((p - door).dot(s.along()), (p - door).dot(s.out));
                    let blocks = along.abs() < DOORWAY - 0.05 && (-2.0..2.0).contains(&out);
                    assert!(!blocks, "{:?} in the doorway at {door}", i.what);
                }
            }
            assert!(i.at.xz().distance(shop.at) < shop.half + 4.0, "{:?} far from its shop", i.what);
        }
    }

    /// Summer and winter dress the same shops differently: awnings out and parasols, bikes and
    /// geraniums in summer; awnings rolled up or under snow, skis, firs, blankets and heaters in
    /// winter.
    #[test]
    fn the_shops_dress_for_the_season() {
        let items: Vec<Item> = all()
            .iter()
            .filter(|i| matches!(i.what, What::Shopfront | What::Table | What::Heater | What::GearRack | What::Planter))
            .copied()
            .collect();
        let summer = parts_of(&items, false, false);
        let winter = parts_of(&items, true, true);
        let has = |p: &Parts, m: M| !p.g[m as usize].pos.is_empty() || !p.q[m as usize].pos.is_empty();
        for m in [M::Display, M::Names, M::Gold, M::Canvas] {
            assert!(has(&summer, m) && has(&winter, m), "{m:?} in one season only");
        }
        assert!(has(&summer, M::RedFlowers) && !has(&winter, M::RedFlowers));
        assert!(has(&winter, M::Fir) && has(&winter, M::Blanket) && has(&winter, M::Heat));
        assert!(!has(&summer, M::Blanket) && !has(&summer, M::Heat));
        // Rolled up, an awning reaches a few centimetres out; out, a metre and a half.
        let out = |winter: bool| {
            let fronts = items.iter().filter(|i| i.what == What::Shopfront);
            fronts
                .filter(|i| {
                    let p = parts_of(&[**i], winter, winter);
                    let dir = Vec3::new(i.yaw.sin(), 0.0, i.yaw.cos());
                    [M::AwningRed, M::AwningGreen, M::Canvas]
                        .iter()
                        .flat_map(|&m| p.g[m as usize].pos.iter())
                        .any(|q| (*q - i.at).dot(dir) > 1.0)
                })
                .count()
        };
        assert!(out(false) >= 8, "{} awnings out in summer", out(false));
        assert!(out(true) * 2 < out(false), "{} awnings out in winter", out(true));
        // The shops' small parts cast no shadow: they are all among the quiet ones.
        assert!(summer.q[M::Display as usize].pos.len() > 100 && summer.g[M::Display as usize].pos.is_empty());
    }

    /// Their names are in the font: every letter of every name has a glyph.
    #[test]
    fn every_name_is_in_the_font() {
        for (_, name) in SHOP_NAMES {
            for c in name.chars().filter(|c| *c != ' ') {
                assert!(glyph(c).iter().any(|r| r.contains('#')), "no glyph for {c:?} in {name}");
            }
        }
    }

    /// The displays differ by trade, and are not black.
    #[test]
    fn the_displays_show_their_trades_goods() {
        let mean = |t: Trade| {
            let c = cell(t);
            let (cu, cv) = ((c % 4) as f32 * 0.25, (c / 4) as f32 * 0.25);
            let mut acc = [0.0f32; 3];
            for a in 0..32 {
                for b in 0..32 {
                    let px = display(cu + (a as f32 + 0.5) / 128.0, cv + (b as f32 + 0.5) / 128.0);
                    for k in 0..3 {
                        acc[k] += px[k] / 1024.0;
                    }
                }
            }
            acc
        };
        let all = [
            Trade::Bakery,
            Trade::Konditorei,
            Trade::Cafe,
            Trade::Sport,
            Trade::Pharmacy,
            Trade::Hotel,
            Trade::Butcher,
            Trade::Books,
            Trade::Costume,
            Trade::Cheese,
            Trade::Souvenirs,
            Trade::Florist,
        ];
        for (k, &a) in all.iter().enumerate() {
            assert!(mean(a).iter().sum::<f32>() > 0.2, "{a:?}'s display is dark");
            for &b in &all[k + 1..] {
                let (ma, mb) = (mean(a), mean(b));
                let d: f32 = (0..3).map(|i| (ma[i] - mb[i]).abs()).sum();
                assert!(d > 0.005, "{a:?} and {b:?} look alike");
            }
        }
    }
}
