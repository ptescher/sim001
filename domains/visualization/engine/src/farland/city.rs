//! The cities beyond the place: the high buildings as they are (their footprints and heights are
//! OpenStreetMap's), and houses where the land cover says that there are houses. From here a house
//! is a few pixels, so they stand on a grid of the land cover's cells, turned a little this way and
//! that, one for the few that are really there; and only where they can be seen from the air over
//! the place, since most of a city is behind its own hills.

use super::{Drawn, Palette, Soup, place};
use crate::terrain::hash_pub;
use bevy::prelude::*;
use visualization_mappack::PackBox;
use visualization_mappack::far::{Kind, cover};
use visualization_world::far::Far;

/// The houses are seen from up to this high over the place (m).
const EYE: f32 = 150.0;
/// Further off than this they are left to the ground's photo (m).
const HOUSES_OUT: f32 = 16_500.0;
/// Trees stand among the houses up to here (m).
const TREES_OUT: f32 = 11_000.0;
/// The houses are in this many sectors round the place, so that a camera draws only those it sees.
const SECTORS: usize = 32;

/// Painted stucco and timber, as the bay's houses are: mostly white, cream and grey.
const HOUSES: [[f32; 3]; 8] = [
    [0.46, 0.44, 0.40],
    [0.38, 0.365, 0.33],
    [0.40, 0.35, 0.27],
    [0.29, 0.285, 0.27],
    [0.33, 0.29, 0.23],
    [0.25, 0.27, 0.29],
    [0.30, 0.21, 0.16],
    [0.19, 0.155, 0.125],
];
const ROOFS: [[f32; 3]; 5] =
    [[0.11, 0.105, 0.10], [0.17, 0.16, 0.145], [0.085, 0.075, 0.065], [0.24, 0.235, 0.22], [0.17, 0.085, 0.06]];
/// Concrete, stone and glass.
const TOWERS: [[f32; 3]; 7] = [
    [0.46, 0.44, 0.40],
    [0.52, 0.50, 0.46],
    [0.34, 0.35, 0.35],
    [0.20, 0.24, 0.28],
    [0.38, 0.33, 0.28],
    [0.27, 0.31, 0.34],
    [0.14, 0.15, 0.17],
];
const TREES: [[f32; 3]; 3] = [[0.030, 0.045, 0.018], [0.040, 0.058, 0.022], [0.024, 0.036, 0.018]];

/// Whether a wall that looks `out` can be seen from anywhere over the place's square.
fn faces_the_place(far: &Far, wall: Vec3, out: Vec3) -> bool {
    far.half * (out.x.abs() + out.z.abs()) > out.x * wall.x + out.z * wall.z
}

/// A box on the ground: only its roof and the walls that some point of the place can see.
fn block(soup: &mut Soup, far: &Far, drawn: &Drawn, sea: f32, b: &PackBox, wall: [f32; 2], roof: [f32; 2]) {
    let base = drawn.ground(b.north, b.east);
    let foot = place(far, sea, b.north, b.east, base - 4.0);
    let top = foot + Vec3::Y * (b.height + 4.0);
    let (s, c) = b.heading.to_radians().sin_cos();
    // North is -z.
    let (along, across) = (Vec3::new(s, 0.0, -c), Vec3::new(c, 0.0, s));
    let (l, w) = (along * b.length * 0.5, across * b.width * 0.5);
    // Clockwise from above.
    let corners = [l - w, l + w, w - l, -l - w];
    for k in 0..4 {
        let (p, q) = (corners[k], corners[(k + 1) % 4]);
        let out = (p + q).normalize_or_zero();
        if faces_the_place(far, foot, out) {
            soup.face(&[foot + q, foot + p, top + p, top + q], wall);
        }
    }
    soup.face(&[top + corners[3], top + corners[2], top + corners[1], top + corners[0]], roof);
}

/// The crown of a tree, or of a few: a blunt cone down to the ground.
fn tree(soup: &mut Soup, far: &Far, at: Vec3, r: f32, h: f32, uv: [f32; 2]) {
    let ring = |r: f32, y: f32| {
        [(1.0, 0.0), (0.0, 1.0), (-1.0, 0.0), (0.0, -1.0)].map(|(x, z)| at + Vec3::new(x * r, y, z * r))
    };
    let (low, high) = (ring(r, 0.0), ring(r * 0.8, h * 0.65));
    for k in 0..4 {
        let j = (k + 1) % 4;
        if !faces_the_place(far, at, low[j] + low[k] - at * 2.0) {
            continue;
        }
        soup.face(&[low[j], low[k], high[k], high[j]], uv);
        soup.face(&[high[j], high[k], at + Vec3::Y * h], uv);
    }
}

/// Whether something `up` metres high at a point can be seen from [`EYE`] metres over home.
fn in_sight(far: &Far, north: f32, east: f32, up: f32) -> bool {
    let alt = |n: f32, e: f32| far.ground(n, e) - far.drop(n, e);
    let top = alt(north, east) + up;
    let d = north.hypot(east);
    let steps = (d / 120.0) as usize;
    (1..steps).all(|k| {
        let t = k as f32 / steps as f32;
        let (n, e) = (north * t, east * t);
        // The hill it stands on itself does not hide it.
        far.outside(n, e) < 0.0 || (1.0 - t) * d < 100.0 || alt(n, e) < EYE + (top - EYE) * t
    })
}

/// The way the streets run (degrees true): in San Francisco north of Market Street and in the East
/// Bay they lean a little west of north, south of Market they run along the bay.
fn streets(north: f32, east: f32) -> f32 {
    if east < -4000.0 && north < -9500.0 && east > -8300.0 && north + 0.9 * east < -15_800.0 { 45.0 } else { 351.0 }
}

pub fn build(far: &Far, sea: f32, palette: &mut Palette) -> Vec<Soup> {
    let houses = HOUSES.map(|c| palette.uv(c));
    let roofs = ROOFS.map(|c| palette.uv(c));
    let towers = TOWERS.map(|c| palette.uv(c));
    let trees = TREES.map(|c| palette.uv(c));
    let pick =
        |a: i32, b: i32, uvs: &[[f32; 2]]| uvs[((hash_pub(a, b) * uvs.len() as f32) as usize).min(uvs.len() - 1)];

    let drawn = Drawn::new(far);
    // The landmarks have shapes of their own.
    let landmarks: Vec<(f32, f32)> = far
        .landmarks
        .iter()
        .filter_map(|l| match &l.kind {
            Kind::Tower { at, .. } => Some((at.north, at.east)),
            Kind::Bridge(_) => None,
        })
        .collect();
    let mut soups: Vec<Soup> = (0..=SECTORS).map(|_| Soup::default()).collect();
    for (k, b) in far.buildings.iter().enumerate() {
        let mine = landmarks.iter().any(|(n, e)| (b.north - n).hypot(b.east - e) < 45.0);
        if far.outside(b.north, b.east) < 60.0 || mine {
            continue;
        }
        let uv = pick(k as i32, 7, &towers);
        block(&mut soups[0], far, &drawn, sea, b, uv, pick(k as i32, 3, &roofs));
    }

    let sq = &far.near.sq;
    let cells = (0..sq.px as i32).flat_map(|j| (0..sq.px as i32).map(move |i| (i, j)));
    for (i, j) in cells {
        let (north, east) = sq.to_ne(i as u32, j as u32);
        let class = far.near_cover(north, east);
        let out = far.outside(north, east);
        let d = north.hypot(east);
        let wood = class == cover::FOREST && d < TREES_OUT;
        if (class < cover::PARK && !wood) || out < 30.0 || d > HOUSES_OUT || !in_sight(far, north, east, 12.0) {
            continue;
        }
        let round = east.atan2(north) / std::f32::consts::TAU + 0.5;
        let soup = &mut soups[1 + ((round * SECTORS as f32) as usize).min(SECTORS - 1)];
        let r = |k: i32| hash_pub(i * 7 + k * 131, j * 5 - k * 57);
        let woods = far.woods(north, east);
        // Close by a cell has several houses; far off one stands for them.
        let (many, chance) = match (class, d < 9000.0) {
            (cover::FOREST, _) => (0, 0.0),
            (cover::PARK, _) => (1, 0.12),
            (cover::LOW, true) => (2, 0.6),
            (cover::MEDIUM, true) => (2, 0.8),
            (cover::LOW, false) => (1, 0.8),
            (_, true) => (1, 0.95),
            (_, false) => (1, 0.95),
        };
        let heading = streets(north, east) + 8.0 * (r(1) - 0.5);
        for k in 0..many {
            if r(10 + k) > chance * (1.0 - 0.9 * woods) {
                continue;
            }
            // Quarters of the cell.
            let (qn, qe) =
                if many == 1 { (0.0, 0.0) } else { ((k / 2) as f32 * 20.0 - 10.0, (k % 2) as f32 * 20.0 - 10.0) };
            let (dn, de) = ((r(20 + k) - 0.5) * 10.0, (r(30 + k) - 0.5) * 10.0);
            let (length, width, height) = match (class, d < 9000.0) {
                (cover::HIGH, _) => {
                    let s = 1.25;
                    (s * (20.0 + 14.0 * r(40 + k)), s * (14.0 + 10.0 * r(50 + k)), 7.0 + 12.0 * r(60 + k).powi(2))
                }
                (_, true) => (12.0 + 7.0 * r(40 + k), 9.0 + 3.0 * r(50 + k), 5.5 + 3.5 * r(60 + k)),
                (_, false) => (26.0 + 10.0 * r(40 + k), 15.0 + 6.0 * r(50 + k), 8.0 + 4.0 * r(60 + k)),
            };
            let turn = if r(70 + k) < 0.5 { 90.0 } else { 0.0 };
            let b = PackBox {
                north: north + qn + dn,
                east: east + qe + de,
                length,
                width,
                height,
                heading: heading + turn,
            };
            let wall = pick(i * 3 + k, j, &houses);
            block(soup, far, &drawn, sea, &b, wall, pick(i, j * 3 + k, &roofs));
        }
        // Woods: crowns that run into one another over the dark ground. Else a few trees in the
        // gardens and the streets.
        let thick = woods > 0.5;
        let (trees_here, chance) = match class {
            _ if thick => (2, 0.9),
            cover::PARK | cover::LOW | cover::MEDIUM => (1, 0.3),
            _ => (0, 0.0),
        };
        if d < TREES_OUT && east > -9000.0 {
            for k in 0..trees_here {
                if r(80 + k) < chance {
                    let (n, e) = (north + (r(90 + k) - 0.5) * 40.0, east + (r(100 + k) - 0.5) * 40.0);
                    let at = place(far, sea, n, e, drawn.ground(n, e) - 1.0);
                    let s = if thick { 2.0 } else { 1.0 };
                    tree(
                        soup,
                        far,
                        at,
                        s * (4.0 + 4.0 * r(110 + k)),
                        (7.0 + 8.0 * r(120 + k)) * if thick { 1.2 } else { 1.0 },
                        pick(i + k, j * 5, &trees),
                    );
                }
            }
        }
    }
    soups
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_buildings_walls_face_out_and_those_behind_are_left_out() {
        let far = crate::farland::tests::berkeley();
        // By Union Square, west-south-west of the place's edge: its west wall can't be seen.
        let b = PackBox { north: -9300.0, east: -7500.0, length: 40.0, width: 30.0, height: 100.0, heading: 0.0 };
        let mut soup = Soup::default();
        block(&mut soup, &far, &Drawn::new(&far), 0.0, &b, [0.0; 2], [0.5; 2]);
        assert_eq!(soup.pos.len(), 3 * 4, "the roof, the north and the east wall");
        let centre = soup.pos.iter().map(|p| Vec3::from(*p)).sum::<Vec3>() / 12.0;
        for (f, n) in soup.pos.as_chunks::<4>().0.iter().zip(soup.normal.as_chunks::<4>().0) {
            let m = f.iter().map(|p| Vec3::from(*p)).sum::<Vec3>() / 4.0;
            assert!((m - centre).dot(Vec3::from(n[0])) > 0.0, "a face looks in: {n:?}");
        }
    }

    #[test]
    fn hills_hide_what_is_behind_them() {
        let far = crate::farland::tests::berkeley();
        assert!(in_sight(&far, -9100.0, -6800.0, 12.0), "downtown San Francisco");
        assert!(!in_sight(&far, 2000.0, 14_000.0, 12.0), "Orinda, behind the Berkeley hills");
    }
}
