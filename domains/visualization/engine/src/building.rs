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
/// The wall texture covers this many bays and storeys.
pub const TILE_BAYS: f32 = 2.0;
/// How many storeys a wall texture covers before it repeats: a lodge's covers its whole height,
/// so the stone of its ground floor stays there.
pub fn tile_storeys(look: Look) -> f32 {
    if look == Look::Lodge { 6.0 } else { 2.0 }
}

/// How deep a lodge's balconies are: its long walls stand this far inside its box (m).
pub const BALCONY: f32 = 1.4;
/// A balcony's railing, this high (m).
const RAILING: f32 = 1.0;

/// The meshes of one building, centred on its box.
pub struct House {
    pub walls: Mesh,
    pub roof: Mesh,
    /// A lodge's balconies and railings (empty on other houses).
    pub trim: Mesh,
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

    // Walls: four sides up to the eaves, and on a gable roof, the gable ends up to the ridge. The
    // texture is laid in metres: along the wall from its corner, and up from its foot.
    let mut w = GeoBuilder::default();
    let (tw, th) = (TILE_BAYS * BAY, tile_storeys(look) * STOREY);
    let uv = |along: f32, y: f32| Vec2::new(along / tw, 1.0 - (y - foot) / th);
    for (s, out_a) in [(-1.0f32, true), (1.0, true), (-1.0, false), (1.0, false)] {
        // A wall at a = ±la (out_a) runs across c, else at c = ±lc it runs along a.
        let half = if out_a { lc } else { la };
        let corner = |t: f32, y: f32| if out_a { at(s * la, y, t) } else { at(t, y, s * lc) };
        let out = if out_a { at(s, 0.0, 0.0) } else { at(0.0, 0.0, s) };
        let p0 = w.vert(corner(-half, foot), uv(0.0, foot));
        let p1 = w.vert(corner(half, foot), uv(2.0 * half, foot));
        let p2 = w.vert(corner(half, eaves), uv(2.0 * half, eaves));
        let p3 = w.vert(corner(-half, eaves), uv(0.0, eaves));
        w.quad(p0, p1, p2, p3, out);
        if out_a && !flat && rise > 0.0 {
            let peak = w.vert(corner(0.0, top), uv(half, top));
            let l = w.vert(corner(-half, eaves), uv(0.0, eaves));
            let r = w.vert(corner(half, eaves), uv(2.0 * half, eaves));
            w.tri(l, r, peak, out);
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
    let mut t = GeoBuilder::default();
    if balconies {
        let (c0, c1) = (lc, roof_lc);
        let (a0, a1) = (-la + 0.3, la - 0.3);
        let mut floor = foot + STOREY;
        while floor + RAILING + 0.5 < eaves {
            for s in [-1.0f32, 1.0] {
                let (lo, hi) = if s > 0.0 { (c0, c1) } else { (-c1, -c0) };
                solid(&mut t, at, [a0, floor - 0.2, lo], [a1, floor, hi]);
                let rail = if s > 0.0 { (c1 - 0.08, c1) } else { (-c1, -c1 + 0.08) };
                solid(&mut t, at, [a0, floor, rail.0], [a1, floor + RAILING, rail.1]);
            }
            floor += STOREY;
        }
    }
    House { walls: w.build(), roof: r.build(), trim: t.build(), edges }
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

/// The wall's albedo at `along` metres along the wall and `up` metres above its foot: plaster,
/// a darker plinth, and in every bay of every storey a window in a light frame.
pub fn wall_albedo(along: f32, up: f32) -> [f32; 3] {
    let plaster = 0.82 * (0.93 + 0.07 * crate::terrain::fbm(along * 1.7, up * 1.7, 3));
    let (bx, sy) = (along.rem_euclid(BAY) - BAY / 2.0, up.rem_euclid(STOREY));
    let Window { half_w, sill, head, frame } = PLASTER_WINDOW;
    let v = if bx.abs() < half_w && (sill..head).contains(&sy) {
        if bx.abs() > half_w - frame || sy < sill + frame || sy > head - frame { 0.85 } else { 0.05 }
    } else if up < 0.4 {
        0.6 * plaster
    } else {
        plaster
    };
    // Glass is a little blue, plaster a little warm.
    if v < 0.1 { [v * 0.9, v, v * 1.15] } else { [v, v * 0.98, v * 0.93] }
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

/// A lodge's wall at `along` and `up` metres: a stone ground floor, dark weathered timber boards
/// above (laid upright), and big windows with dark frames.
pub fn lodge_albedo(along: f32, up: f32) -> [f32; 3] {
    let (bx, sy) = (along.rem_euclid(BAY) - BAY / 2.0, up.rem_euclid(STOREY));
    let Window { half_w, sill, head, frame } = LODGE_WINDOW;
    if bx.abs() < half_w && (sill..head).contains(&sy) {
        let edge = bx.abs() > half_w - frame || sy < sill + frame || sy > head - frame || bx.abs() < 0.03;
        return if edge { [0.06, 0.05, 0.045] } else { [0.035, 0.04, 0.05] };
    }
    if up < STOREY * 0.95 {
        return stone_albedo(along, up);
    }
    let board = (along / 0.2).fract();
    let seam = if board < 0.08 { 0.6 } else { 1.0 };
    let grain = 0.85 + 0.25 * crate::terrain::fbm(along * 9.0, up * 0.8, 3);
    let v = seam * grain;
    [0.055 * v, 0.038 * v, 0.027 * v]
}

/// The lodge texture: two bays by [`tile_storeys`], laid once up the walls.
pub fn lodge_texture() -> Image {
    let (tw, th) = (TILE_BAYS * BAY, tile_storeys(Look::Lodge) * STOREY);
    crate::mesh_util::texture(512, |u, v| lodge_albedo(u * tw, (1.0 - v) * th))
}

/// How brightly the room behind the glass is lit, 0 to 1, at `along` and `up` on a wall with
/// windows `w` (0 off the glass). Of the texture's four windows one is dark and the others are lit
/// more or less: rooms with the lamps on, and one without.
pub fn window_light(along: f32, up: f32, w: Window) -> f32 {
    let (bx, sy) = (along.rem_euclid(BAY) - BAY / 2.0, up.rem_euclid(STOREY));
    let inner = w.half_w - w.frame;
    if bx.abs() >= inner || sy <= w.sill + w.frame || sy >= w.head - w.frame {
        return 0.0;
    }
    let (bay, storey) = ((along / BAY).floor() as i32, (up / STOREY).floor() as i32);
    let room = [1.0, 0.55, 0.8, 0.0][(bay + 2 * storey).rem_euclid(4) as usize];
    // A lamp hangs in the middle of the room: the glass is brighter there.
    let falloff = 1.0 - 0.35 * (bx / inner).powi(2) - 0.25 * ((sy - w.sill) / (w.head - w.sill) - 0.6).powi(2);
    room * falloff
}

/// The windows' light, laid like [`wall_texture`] (for a material's emissive texture, tinted by
/// its emissive colour).
pub fn window_light_texture(w: Window, look: Look) -> Image {
    let (tw, th) = (TILE_BAYS * BAY, tile_storeys(look) * STOREY);
    crate::mesh_util::texture(if look == Look::Lodge { 512 } else { 256 }, |u, v| {
        [window_light(u * tw, (1.0 - v) * th, w); 3]
    })
}

/// The wall texture: `TILE_BAYS` bays by two storeys, repeated along every wall.
pub fn wall_texture() -> Image {
    let (tw, th) = (TILE_BAYS * BAY, 2.0 * STOREY);
    crate::mesh_util::texture(256, |u, v| wall_albedo(u * tw, (1.0 - v) * th))
}

/// A chalet's wall at `along` metres along it and `up` above its foot: a stone ground floor,
/// larch boards above with dark seams and grain, and windows with light frames between green
/// shutters. (A material's base colour tints it, darker or lighter wood.)
pub fn timber_albedo(along: f32, up: f32) -> [f32; 3] {
    let (bx, sy) = (along.rem_euclid(BAY) - BAY / 2.0, up.rem_euclid(STOREY));
    let Window { half_w, sill, head, frame } = TIMBER_WINDOW;
    let window = bx.abs() < half_w && (sill..head).contains(&sy);
    let shutter = !window && bx.abs() < half_w + 0.45 && (sill..head).contains(&sy);
    if window {
        let edge = bx.abs() > half_w - frame || sy < sill + frame || sy > head - frame;
        return if edge { [0.80, 0.78, 0.72] } else { [0.04, 0.045, 0.06] };
    }
    if shutter {
        return [0.07, 0.17, 0.09];
    }
    if up < STOREY * 0.95 {
        return stone_albedo(along, up);
    }
    let board = (up / 0.24).fract();
    let seam = if board < 0.07 { 0.55 } else { 1.0 };
    let grain = 0.86 + 0.2 * crate::terrain::fbm(along * 0.9, up * 9.0, 3);
    let v = seam * grain;
    [0.30 * v, 0.17 * v, 0.08 * v]
}

/// The timber wall texture, laid like [`wall_texture`].
pub fn timber_texture() -> Image {
    let (tw, th) = (TILE_BAYS * BAY, 2.0 * STOREY);
    crate::mesh_util::texture(256, |u, v| timber_albedo(u * tw, (1.0 - v) * th))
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

    /// A lodge's wall texture is laid once up its walls (the stone of its ground floor does not
    /// come back higher up).
    #[test]
    fn a_lodge_has_stone_on_its_ground_floor_only() {
        let h = house_look(Vec3::new(24.0, 16.0, 13.0), 32.0, Look::Lodge, false);
        let Some(VertexAttributeValues::Float32x2(uv)) = h.walls.attribute(Mesh::ATTRIBUTE_UV_0) else { panic!() };
        let v_min = uv.iter().map(|t| t[1]).fold(f32::MAX, f32::min);
        assert!(v_min >= -0.01, "the texture repeats up the wall (v down to {v_min:.2})");
        let lum = |c: [f32; 3]| (c[0] + c[1] + c[2]) / 3.0;
        // Between windows: stone on the ground floor, dark timber on the third.
        assert!(lum(lodge_albedo(0.1, 1.5)) > 1.5 * lum(lodge_albedo(0.1, 2.0 * STOREY + 1.5)));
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
        let lum = |c: [f32; 3]| 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
        // The middle of a window, and the plaster between windows and between storeys.
        let glass = lum(wall_albedo(BAY / 2.0, 1.5));
        let pier = lum(wall_albedo(0.1, 1.5));
        let band = lum(wall_albedo(BAY / 2.0, STOREY - 0.1));
        let upstairs = lum(wall_albedo(BAY / 2.0, STOREY + 1.5));
        assert!(glass < 0.35 * pier, "glass {glass:.2} is dark against the plaster {pier:.2}");
        assert!(glass < 0.35 * band, "glass {glass:.2} is dark against the band {band:.2}");
        assert!((upstairs - glass).abs() < 0.1, "the next storey has a window too");
        assert!(pier > 0.5, "the plaster is light ({pier:.2})");
    }
}
