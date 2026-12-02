//! Buildings: plastered walls with windows, under a pitched roof (a gable, its ridge along the
//! long side) or, for a big footprint, a flat one. A building fills the box the map gives it
//! (`terrain::Building`), roof and all, so what the drone hits is what it sees.

use crate::mesh_util::GeoBuilder;
pub use crate::terrain::Look;
use bevy::prelude::*;

/// A footprint whose short side is wider than this has a flat roof (m): a warehouse, a hall.
pub const FLAT_ABOVE: f32 = 20.0;
/// The pitch of a gable roof (deg).
pub const PITCH: f32 = 30.0;
/// Walls are at least this high under the eaves (m).
pub const MIN_EAVES: f32 = 2.2;
/// How far the roof reaches past the walls (m).
pub const OVERHANG: f32 = 0.5;
/// A bay of the facade: one window, every this many metres along a wall.
pub const BAY: f32 = 3.0;
/// A storey (m).
pub const STOREY: f32 = 2.8;
/// How deep a lodge's balconies are: its long walls stand this far inside its box (m).
pub const BALCONY: f32 = 1.4;
/// A balcony's railing, this high (m).
const RAILING: f32 = 1.0;
/// The handrail on top of a balcony's balustrade: this high and this deep (m).
const HANDRAIL: (f32, f32) = (0.07, 0.11);
/// How high a balcony's balustrade of sawn boards stands, between its slab and its handrail (m).
pub const BALUSTRADE: f32 = RAILING - HANDRAIL.0;

/// A cell of a wall: its palette, what it shows, and what room the wall left for a window there.
#[derive(Clone, Copy, Debug)]
pub struct Cell {
    pub palette: usize,
    pub kind: crate::facade::Kind,
    pub fit: crate::facade::Fit,
}

/// The meshes of one building, centred on its box.
pub struct House {
    pub walls: Mesh,
    pub roof: Mesh,
    /// A lodge's balconies: their slabs and handrails (empty on other houses).
    pub trim: Mesh,
    /// Their balustrades of sawn boards: one face each, to be drawn from both sides with
    /// [`crate::facade::balustrade_texture`] (empty on other houses).
    pub rail: Mesh,
    /// The walls' cells, as `facade` lays them.
    pub cells: Vec<Cell>,
    /// The roof's edges, under the fascia: along the eaves and up the verges to the ridge (or round
    /// a flat roof). Where a string of lights hangs.
    pub edges: Vec<(Vec3, Vec3)>,
}

/// A building that fills a box of `size` centred on the origin, its gable at [`PITCH`].
pub fn house(size: Vec3) -> House {
    house_with(size, PITCH)
}

/// The same with its gable at `pitch` degrees (a chalet's is steep, about 40 to 46).
pub fn house_with(size: Vec3, pitch: f32) -> House {
    house_look(size, pitch, Look::Plain, false)
}

/// A building of `look`: a lodge's long walls stand back behind its balconies. With `snow` the
/// roof carries a thick layer of it (the roof's own material is then the snow's).
pub fn house_look(size: Vec3, pitch: f32, look: Look, snow: bool) -> House {
    house_dressed(size, pitch, look, snow, 0)
}

/// The same, its facade dressed by `seed` (`facade::house_seed`): its palette, and which windows
/// have their shutters shut or their rooms lit.
pub fn house_dressed(size: Vec3, pitch: f32, look: Look, snow: bool, seed: u32) -> House {
    let (top, foot) = (size.y / 2.0, -size.y / 2.0);
    // Work along the ridge (a) and across it (c); `at` puts a point back in the box's frame.
    let along_x = size.x >= size.z;
    let (la, lc) = if along_x { (size.x / 2.0, size.z / 2.0) } else { (size.z / 2.0, size.x / 2.0) };
    let at = |a: f32, y: f32, c: f32| if along_x { Vec3::new(a, y, c) } else { Vec3::new(c, y, a) };
    let flat = 2.0 * lc > FLAT_ABOVE;
    let slope = pitch.to_radians().tan();
    let rise = if flat { 0.3 } else { (lc * slope).min(size.y - MIN_EAVES.min(size.y)).max(0.0) };
    let eaves = top - rise;
    // A lodge's long walls stand back behind its balconies, up to where the roof is above them.
    let balconies = look == Look::Lodge && 2.0 * lc > 3.0 * BALCONY;
    let roof_lc = lc;
    let (lc, eaves) = if balconies {
        let lw = lc - BALCONY;
        (lw, if flat { eaves } else { top - rise * lw / roof_lc })
    } else {
        (lc, eaves)
    };

    // Walls: four sides up to the eaves, and on a gable roof, the gable ends up to the ridge. Each
    // wall is cut into cells a bay wide and a storey high, from its corner and its foot, and each
    // cell is laid from its cell of the look's atlas (`facade`): a window where one fits, with
    // shutters where they do too, its room lit or dark, in the house's palette.
    let mut w = GeoBuilder::default();
    let pal = crate::facade::palette_of(seed);
    let mut cells = vec![];
    for (wall, (s, out_a)) in [(-1.0f32, true), (1.0, true), (-1.0, false), (1.0, false)].into_iter().enumerate() {
        // A wall at a = ±la (out_a) runs across c, else at c = ±lc it runs along a.
        let half = if out_a { lc } else { la };
        let corner = |t: f32, y: f32| if out_a { at(s * la, y, t) } else { at(t, y, s * lc) };
        let out = if out_a { at(s, 0.0, 0.0) } else { at(0.0, 0.0, s) };
        let (len, eh, peak) = (2.0 * half, eaves - foot, top - foot);
        let gable = out_a && !flat && rise > 0.0;
        let outline: Vec<Vec2> = if gable {
            vec![Vec2::ZERO, Vec2::new(len, 0.0), Vec2::new(len, eh), Vec2::new(half, peak), Vec2::new(0.0, eh)]
        } else {
            vec![Vec2::ZERO, Vec2::new(len, 0.0), Vec2::new(len, eh), Vec2::new(0.0, eh)]
        };
        let wall_top = |x: f32| if gable { eh + (peak - eh) * (1.0 - (x - half).abs() / half) } else { eh };
        let high = if gable { peak } else { eh };
        for j in 0..(high / STOREY).ceil() as usize {
            for k in 0..(len / BAY).ceil() as usize {
                let (x0, y0) = (k as f32 * BAY, j as f32 * STOREY);
                let poly = clip(&outline, x0, x0 + BAY, y0, y0 + STOREY);
                if poly.len() < 3 {
                    continue;
                }
                let fit = crate::facade::fit(look, len, &wall_top, k, j);
                let h = crate::facade::mix(crate::facade::mix(seed, wall as u32), (j * 64 + k) as u32);
                let kind = crate::facade::choose(look, pal, fit, h);
                let ground = j == 0;
                let ids: Vec<u32> = poly
                    .iter()
                    .map(|p| {
                        let uv = crate::facade::cell_uv(look, pal, kind, ground, p.x - x0, p.y - y0);
                        w.vert(corner(p.x - half, p.y + foot), uv)
                    })
                    .collect();
                for i in 1..ids.len() - 1 {
                    w.tri(ids[0], ids[i], ids[i + 1], out);
                }
                cells.push(Cell { palette: pal, kind, fit });
            }
        }
    }

    // Roof: a slab of `thick` that reaches past the walls; on a gable, two slopes that meet at
    // the ridge and run on down past the eaves.
    let mut r = GeoBuilder::default();
    let thick = if snow { 0.45 } else { 0.15 };
    let ra = la + OVERHANG;
    let roof_eaves = top - rise;
    let (rc, low) = if flat { (roof_lc + OVERHANG, top) } else { (roof_lc + OVERHANG, roof_eaves - OVERHANG * slope) };
    let ridge = top;
    let face = |pts: [Vec3; 4], out: Vec3, r: &mut GeoBuilder| {
        let uvs = [Vec2::ZERO, Vec2::X, Vec2::ONE, Vec2::Y];
        let i: Vec<u32> = pts.iter().zip(uvs).map(|(p, u)| r.vert(*p, u)).collect();
        r.quad(i[0], i[1], i[2], i[3], out);
    };
    let edges = if flat {
        let y = top - thick;
        let c = [at(-ra, y, -rc), at(ra, y, -rc), at(ra, y, rc), at(-ra, y, rc)];
        (0..4).map(|i| (c[i], c[(i + 1) % 4])).collect()
    } else {
        let mut e = vec![];
        for s in [-1.0f32, 1.0] {
            e.push((at(-ra, low - thick, s * rc), at(ra, low - thick, s * rc)));
            for end in [-1.0f32, 1.0] {
                e.push((at(end * ra, low - thick, s * rc), at(end * ra, ridge - thick, 0.0)));
            }
        }
        e
    };
    if flat {
        let (y1, y0) = (top, top - thick);
        face([at(-ra, y1, -rc), at(ra, y1, -rc), at(ra, y1, rc), at(-ra, y1, rc)], Vec3::Y, &mut r);
        face([at(-ra, y0, -rc), at(ra, y0, -rc), at(ra, y0, rc), at(-ra, y0, rc)], -Vec3::Y, &mut r);
        for s in [-1.0f32, 1.0] {
            face(
                [at(-ra, y0, s * rc), at(ra, y0, s * rc), at(ra, y1, s * rc), at(-ra, y1, s * rc)],
                at(0.0, 0.0, s),
                &mut r,
            );
            face(
                [at(s * ra, y0, -rc), at(s * ra, y0, rc), at(s * ra, y1, rc), at(s * ra, y1, -rc)],
                at(s, 0.0, 0.0),
                &mut r,
            );
        }
    } else {
        for s in [-1.0f32, 1.0] {
            let n = at(0.0, 1.0, s * slope).normalize();
            let top_face = [at(-ra, ridge, 0.0), at(ra, ridge, 0.0), at(ra, low, s * rc), at(-ra, low, s * rc)];
            face(top_face, n, &mut r);
            face(top_face.map(|p| p - Vec3::Y * thick), -n, &mut r);
            // The fascia along the eaves, and the verge at each gable end.
            face(
                [at(-ra, low - thick, s * rc), at(ra, low - thick, s * rc), at(ra, low, s * rc), at(-ra, low, s * rc)],
                at(0.0, 0.0, s),
                &mut r,
            );
            for e in [-1.0f32, 1.0] {
                let edge = [
                    at(e * ra, ridge - thick, 0.0),
                    at(e * ra, low - thick, s * rc),
                    at(e * ra, low, s * rc),
                    at(e * ra, ridge, 0.0),
                ];
                face(edge, at(e, 0.0, 0.0), &mut r);
            }
        }
    }
    // The balconies: a slab and a railing along each long side, on each storey above the ground
    // floor that the walls reach.
    // Each balcony's balustrade is a face of sawn boards (their cut-outs in its texture) under a
    // handrail, along its front and across its ends back to the wall.
    let mut t = GeoBuilder::default();
    let mut b = GeoBuilder::default();
    if balconies {
        let (c0, c1) = (lc, roof_lc);
        let (a0, a1) = (-la + 0.3, la - 0.3);
        let (rh, rd) = HANDRAIL;
        let mut floor = foot + STOREY;
        while floor + RAILING + 0.5 < eaves {
            let (y0, y1) = (floor, floor + BALUSTRADE);
            for s in [-1.0f32, 1.0] {
                let (lo, hi) = if s > 0.0 { (c0, c1) } else { (-c1, -c0) };
                solid(&mut t, at, [a0, floor - 0.2, lo], [a1, floor, hi]);
                // The handrails: along the front and back along each end.
                let front = if s > 0.0 { (c1 - rd, c1) } else { (-c1, -c1 + rd) };
                solid(&mut t, at, [a0, y1, front.0], [a1, y1 + rh, front.1]);
                for e in [a0, a1 - rd] {
                    solid(&mut t, at, [e, y1, lo], [e + rd, y1 + rh, hi]);
                }
                // The boards: in the handrail's middle, along the front and across the ends.
                let c = s * (c1 - rd / 2.0);
                let uv = |d: f32, y: f32| Vec2::new(d / crate::facade::BALUSTER_REPEAT, 1.0 - (y - y0) / BALUSTRADE);
                let face = |b: &mut GeoBuilder, p: [Vec3; 2], d: [f32; 2], out: Vec3| {
                    let i = [
                        b.vert(p[0] + Vec3::Y * y0, uv(d[0], y0)),
                        b.vert(p[1] + Vec3::Y * y0, uv(d[1], y0)),
                        b.vert(p[1] + Vec3::Y * y1, uv(d[1], y1)),
                        b.vert(p[0] + Vec3::Y * y1, uv(d[0], y1)),
                    ];
                    b.quad(i[0], i[1], i[2], i[3], out);
                };
                face(&mut b, [at(a0, 0.0, c), at(a1, 0.0, c)], [0.0, a1 - a0], at(0.0, 0.0, s));
                for (e, dir) in [(a0 + rd / 2.0, -1.0f32), (a1 - rd / 2.0, 1.0)] {
                    face(&mut b, [at(e, 0.0, s * c0), at(e, 0.0, c)], [0.0, c1 - c0], at(dir, 0.0, 0.0));
                }
            }
            floor += STOREY;
        }
    }
    House { walls: w.build(), roof: r.build(), trim: t.build(), rail: b.build(), cells, edges }
}

/// A box from `lo` to `hi` in the house's (along, up, across) frame, `at` placing it.
fn solid(g: &mut GeoBuilder, at: impl Fn(f32, f32, f32) -> Vec3, lo: [f32; 3], hi: [f32; 3]) {
    let p = |a: usize, b: usize, c: usize| at([lo[0], hi[0]][a], [lo[1], hi[1]][b], [lo[2], hi[2]][c]);
    let centre = at((lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0, (lo[2] + hi[2]) / 2.0);
    let faces = [
        [(0, 0, 0), (1, 0, 0), (1, 1, 0), (0, 1, 0)],
        [(0, 0, 1), (1, 0, 1), (1, 1, 1), (0, 1, 1)],
        [(0, 0, 0), (0, 0, 1), (0, 1, 1), (0, 1, 0)],
        [(1, 0, 0), (1, 0, 1), (1, 1, 1), (1, 1, 0)],
        [(0, 0, 0), (1, 0, 0), (1, 0, 1), (0, 0, 1)],
        [(0, 1, 0), (1, 1, 0), (1, 1, 1), (0, 1, 1)],
    ];
    for f in faces {
        let q = f.map(|(a, b, c)| p(a, b, c));
        let mid = (q[0] + q[1] + q[2] + q[3]) / 4.0;
        let ids: Vec<u32> = q.iter().map(|v| g.vert(*v, Vec2::ZERO)).collect();
        g.quad(ids[0], ids[1], ids[2], ids[3], mid - centre);
    }
}

/// A window in every bay of every storey: half its width, its sill and head above the storey's
/// floor, and its frame (m).
#[derive(Clone, Copy)]
pub struct Window {
    pub half_w: f32,
    pub sill: f32,
    pub head: f32,
    pub frame: f32,
}

pub const PLASTER_WINDOW: Window = Window { half_w: 0.65, sill: 0.9, head: 2.2, frame: 0.08 };
pub const TIMBER_WINDOW: Window = Window { half_w: 0.55, sill: 0.9, head: 2.1, frame: 0.07 };
/// A lodge's windows: tall and wide, to the balcony.
pub const LODGE_WINDOW: Window = Window { half_w: 1.0, sill: 0.35, head: 2.45, frame: 0.06 };

/// Rough-dressed stone, grey and a little warm, in courses with dark joints, at `along` and `up`
/// metres (a ground floor's).
pub fn stone_albedo(along: f32, up: f32) -> [f32; 3] {
    let course = 0.42;
    let row = (up / course).floor();
    let block = 0.55 + 0.35 * crate::terrain::fbm(row * 3.1, 0.0, 1);
    let shift = if row as i32 % 2 == 0 { 0.0 } else { block * 0.5 };
    let joint = (up / course).fract() < 0.08 || ((along + shift) / block).fract() < 0.05;
    let tone = 0.32
        + 0.14 * crate::terrain::fbm(((along + shift) / block).floor() * 1.7, row * 2.3, 2)
        + 0.05 * crate::terrain::fbm(along * 6.0, up * 6.0, 2);
    let v = if joint { tone * 0.45 } else { tone };
    [v * 1.02, v, v * 0.95]
}

/// `outline` (a convex polygon) cut to the rectangle from (`x0`, `y0`) to (`x1`, `y1`).
fn clip(outline: &[Vec2], x0: f32, x1: f32, y0: f32, y1: f32) -> Vec<Vec2> {
    let mut poly = outline.to_vec();
    // Keep what is on the inner side of each edge: the point's value along the edge's normal.
    let sides: [(Vec2, f32); 4] = [(Vec2::X, x0), (-Vec2::X, -x1), (Vec2::Y, y0), (-Vec2::Y, -y1)];
    for (n, d) in sides {
        let inside = |p: Vec2| p.dot(n) >= d - 1e-5;
        let mut out = vec![];
        for i in 0..poly.len() {
            let (p, q) = (poly[i], poly[(i + 1) % poly.len()]);
            if inside(p) {
                out.push(p);
            }
            if inside(p) != inside(q) {
                let t = (d - p.dot(n)) / (q - p).dot(n);
                out.push(p + (q - p) * t);
            }
        }
        poly = out;
        if poly.is_empty() {
            break;
        }
    }
    // Drop repeated points, and slivers.
    poly.dedup_by(|a, b| a.distance(*b) < 1e-4);
    if poly.len() > 1 && poly[0].distance(poly[poly.len() - 1]) < 1e-4 {
        poly.pop();
    }
    let area: f32 = (0..poly.len()).map(|i| poly[i].perp_dot(poly[(i + 1) % poly.len()])).sum::<f32>() / 2.0;
    if area.abs() < 1e-3 { vec![] } else { poly }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::mesh::VertexAttributeValues;

    fn points(m: &Mesh) -> Vec<Vec3> {
        match m.attribute(Mesh::ATTRIBUTE_POSITION) {
            Some(VertexAttributeValues::Float32x3(p)) => p.iter().map(|v| Vec3::from_array(*v)).collect(),
            _ => vec![],
        }
    }

    fn top(m: &Mesh) -> f32 {
        points(m).iter().map(|p| p.y).fold(f32::MIN, f32::max)
    }

    /// A family house: 12 m long, 8 m deep, 7 m to the ridge.
    const HOME: Vec3 = Vec3::new(12.0, 7.0, 8.0);

    #[test]
    fn a_house_has_a_pitched_roof_with_its_ridge_along_the_long_side() {
        let h = house(HOME);
        let roof = points(&h.roof);
        assert!(!roof.is_empty(), "a house has a roof");
        let ridge_y = top(&h.roof);
        let eaves_y = top(&h.walls.clone());
        let ridge: Vec<Vec3> = roof.iter().copied().filter(|p| p.y > ridge_y - 0.05).collect();
        let span = |f: fn(&Vec3) -> f32| {
            ridge.iter().map(f).fold(f32::MIN, f32::max) - ridge.iter().map(f).fold(f32::MAX, f32::min)
        };
        let rise = ridge_y - roof.iter().map(|p| p.y).fold(f32::MAX, f32::min);
        assert!(rise > 1.5, "the roof rises {rise:.2} m from the eaves to the ridge");
        assert!(span(|p| p.x) > 10.0, "the ridge runs {:.1} m along the 12 m side", span(|p| p.x));
        assert!(span(|p| p.z) < 0.5, "the ridge is a line, {:.1} m across", span(|p| p.z));
        assert!(eaves_y <= ridge_y, "the gable walls reach the ridge, not past it");
    }

    #[test]
    fn a_long_house_turned_the_other_way_has_its_ridge_the_other_way() {
        let h = house(Vec3::new(8.0, 7.0, 12.0));
        let roof = points(&h.roof);
        let ridge_y = top(&h.roof);
        let ridge: Vec<Vec3> = roof.into_iter().filter(|p| p.y > ridge_y - 0.05).collect();
        let along_z =
            ridge.iter().map(|p| p.z).fold(f32::MIN, f32::max) - ridge.iter().map(|p| p.z).fold(f32::MAX, f32::min);
        assert!(along_z > 10.0, "the ridge runs {along_z:.1} m along z");
    }

    #[test]
    fn the_roof_overhangs_the_walls() {
        let h = house(HOME);
        let roof = points(&h.roof);
        let walls = points(&h.walls);
        for (axis, half) in [(0usize, HOME.x / 2.0), (2, HOME.z / 2.0)] {
            let r = roof.iter().map(|p| p[axis].abs()).fold(0.0, f32::max);
            let w = walls.iter().map(|p| p[axis].abs()).fold(0.0, f32::max);
            assert!((w - half).abs() < 0.01, "the walls stand on the footprint ({w:.2} against {half:.2})");
            assert!(r - w >= 0.3, "the roof reaches {:.2} m past the walls on axis {axis}", r - w);
        }
    }

    #[test]
    fn a_building_stays_in_its_box() {
        for size in [HOME, Vec3::new(5.0, 3.0, 4.0), Vec3::new(40.0, 9.0, 25.0), Vec3::new(10.0, 2.5, 6.0)] {
            let h = house(size);
            for p in points(&h.walls).iter().chain(points(&h.roof).iter()) {
                assert!(p.y <= size.y / 2.0 + 0.01, "{size}: a point at {:.2} is above the box", p.y);
                assert!(p.y >= -size.y / 2.0 - 0.01, "{size}: a point at {:.2} is under the box", p.y);
            }
            let walls = points(&h.walls);
            let eaves = walls.iter().filter(|p| p.x.abs() > size.x / 2.0 - 0.01).map(|p| p.y).fold(f32::MIN, f32::max);
            let low = walls.iter().filter(|p| p.z.abs() > size.z / 2.0 - 0.01).map(|p| p.y).fold(f32::MIN, f32::max);
            assert!(
                eaves.min(low) + size.y / 2.0 >= MIN_EAVES.min(size.y) - 0.01,
                "{size}: the walls are tall enough to stand in"
            );
        }
    }

    #[test]
    fn a_big_building_has_a_flat_roof() {
        let size = Vec3::new(40.0, 9.0, 25.0);
        let roof = points(&house(size).roof);
        let lo = roof.iter().map(|p| p.y).fold(f32::MAX, f32::min);
        let hi = roof.iter().map(|p| p.y).fold(f32::MIN, f32::max);
        assert!(!roof.is_empty());
        assert!(hi - lo < 1.0, "a hall's roof is flat ({:.2} m from low to high)", hi - lo);
    }

    /// A lodge: balconies along its long sides on every storey above the ground floor, inside
    /// its box (the walls stand back behind them), and dark railings on them.
    #[test]
    fn a_lodge_has_balconies_inside_its_box() {
        let size = Vec3::new(30.0, 16.0, 14.0);
        let h = house_look(size, 36.0, Look::Lodge, false);
        let walls = points(&h.walls);
        let trim = points(&h.trim);
        assert!(!trim.is_empty(), "a lodge has balconies");
        let wall_z = walls.iter().map(|p| p.z.abs()).fold(0.0, f32::max);
        let trim_z = trim.iter().map(|p| p.z.abs()).fold(0.0, f32::max);
        assert!(wall_z <= size.z / 2.0 - BALCONY + 0.01, "the long walls stand back ({wall_z:.2})");
        assert!((trim_z - size.z / 2.0).abs() < 0.05, "the balconies reach the box ({trim_z:.2})");
        let levels: std::collections::BTreeSet<i32> =
            trim.iter().filter(|p| p.z.abs() > wall_z + 0.5).map(|p| (p.y / STOREY).floor() as i32).collect();
        assert!(levels.len() >= 3, "balconies on {} storeys", levels.len());
        for p in walls.iter().chain(&trim).chain(&points(&h.roof)) {
            assert!(p.x.abs() <= size.x / 2.0 + OVERHANG + 0.01 && p.y.abs() <= size.y / 2.0 + 0.01);
        }
        assert!(points(&house(size).trim).is_empty(), "a plain house has none");
    }

    /// A lodge's ground floor is stone, its floors above dark timber: the ground floor's cells
    /// come from the atlas's ground-floor rows, the others not.
    #[test]
    fn a_lodge_has_stone_on_its_ground_floor_only() {
        use crate::facade::{Kind, albedo};
        let lum = |c: [f32; 3]| (c[0] + c[1] + c[2]) / 3.0;
        for pal in 0..crate::facade::PALETTES {
            let ground = albedo(Look::Lodge, pal, Kind::Blank, true, 0.1, 1.5);
            let above = albedo(Look::Lodge, pal, Kind::Blank, false, 0.1, 1.5);
            assert!(lum(ground) > 1.5 * lum(above), "{pal}: stone {ground:?}, timber {above:?}");
        }
        let h = house_dressed(Vec3::new(24.0, 16.0, 13.0), 32.0, Look::Lodge, false, 7);
        let (pos, uv) = (points(&h.walls), uvs(&h.walls));
        let (_, height) = crate::facade::atlas_size(Look::Lodge);
        let rows = crate::facade::kinds(Look::Lodge).len() as f32;
        let Some(bevy::mesh::Indices::U32(idx)) = h.walls.indices() else { panic!() };
        for t in idx.as_chunks::<3>().0 {
            let y = t.iter().map(|&i| pos[i as usize].y + 8.0).sum::<f32>() / 3.0;
            let v = t.iter().map(|&i| uv[i as usize][1]).sum::<f32>() / 3.0;
            let row = (v * height as f32 / crate::facade::CELL.1 as f32).floor();
            assert_eq!(row < rows, y < STOREY, "a triangle {y:.2} m up uses row {row}");
        }
    }

    fn uvs(m: &Mesh) -> Vec<[f32; 2]> {
        match m.attribute(Mesh::ATTRIBUTE_UV_0) {
            Some(VertexAttributeValues::Float32x2(t)) => t.clone(),
            _ => vec![],
        }
    }

    /// Every triangle of a wall is laid from one cell of the atlas (none spans two), and the walls
    /// are covered: their area is the box's sides and gables.
    #[test]
    fn walls_are_laid_a_cell_at_a_time() {
        for look in [Look::Plain, Look::Chalet, Look::Lodge] {
            let h = house_dressed(Vec3::new(13.0, 10.0, 10.5), 42.0, look, false, 3);
            let (pos, uv) = (points(&h.walls), uvs(&h.walls));
            let (w, ht) = crate::facade::atlas_size(look);
            let Some(bevy::mesh::Indices::U32(idx)) = h.walls.indices() else { panic!() };
            let mut area = 0.0;
            let cell = |i: u32| {
                let c = uv[i as usize];
                let (cw, ch) = (crate::facade::CELL.0 as f32, crate::facade::CELL.1 as f32);
                ((c[0] * w as f32 / cw).floor(), (c[1] * ht as f32 / ch).floor())
            };
            for t in idx.as_chunks::<3>().0 {
                assert!(cell(t[0]) == cell(t[1]) && cell(t[1]) == cell(t[2]), "{look:?}: a triangle spans cells");
                let p = |i: u32| pos[i as usize];
                area += (p(t[1]) - p(t[0])).cross(p(t[2]) - p(t[0])).length() / 2.0;
            }
            assert!(area > 2.0 * 13.0 * 5.0 && area < 2.0 * (13.0 + 10.5) * 10.0, "{look:?}: {area:.0} m2 of wall");
            assert!(h.cells.iter().any(|c| c.kind.window()), "{look:?} has windows");
        }
    }

    /// A lodge's balconies have balustrades of sawn boards (their own mesh) under a handrail.
    #[test]
    fn a_lodge_has_balustrades() {
        let h = house_look(Vec3::new(30.0, 16.0, 14.0), 36.0, Look::Lodge, false);
        let rail = points(&h.rail);
        assert!(rail.len() >= 4 * 3 * 2, "{} points of balustrade", rail.len());
        let lo = rail.iter().map(|p| p.y).fold(f32::MAX, f32::min);
        let hi = rail.iter().map(|p| p.y).fold(f32::MIN, f32::max);
        assert!(hi - lo > 2.0 * STOREY, "balustrades on several storeys");
        assert!(points(&house(HOME).rail).is_empty());
    }

    /// Snow lies thick on a roof in winter.
    #[test]
    fn snow_lies_thick_on_a_roof() {
        let thickness = |snow| {
            let r = points(&house_look(HOME, 30.0, Look::Plain, snow).roof);
            // The fascia at the eaves: the roof's lowest points.
            let lo = r.iter().map(|p| p.y).fold(f32::MAX, f32::min);
            let next = r.iter().map(|p| p.y).filter(|y| *y > lo + 0.01).fold(f32::MAX, f32::min);
            next - lo
        };
        assert!(thickness(true) > 2.0 * thickness(false), "{} against {}", thickness(true), thickness(false));
    }

    #[test]
    fn walls_have_windows_a_storey_apart() {
        use crate::facade::{Kind, Room, albedo};
        let lum = |c: [f32; 3]| 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
        let wall = |x: f32, y: f32| albedo(Look::Plain, 0, Kind::Window(Room::Dark), y < STOREY, x, y % STOREY);
        // A pane of a window, and the plaster between windows and between storeys.
        let glass = lum(wall(BAY / 2.0 + 0.3, 1.5));
        let pier = lum(wall(0.1, 1.5));
        let band = lum(wall(BAY / 2.0, STOREY - 0.1));
        let upstairs = lum(wall(BAY / 2.0 + 0.3, STOREY + 1.5));
        assert!(glass < 0.35 * pier, "glass {glass:.2} is dark against the plaster {pier:.2}");
        assert!(glass < 0.35 * band, "glass {glass:.2} is dark against the band {band:.2}");
        assert!((upstairs - glass).abs() < 0.1, "the next storey has a window too");
        assert!(pier > 0.5, "the plaster is light ({pier:.2})");
    }
}
