//! The marina of a real place: docks with their piles, sailing boats with bare masts and covered
//! booms, motor boats and yachts. All of it is one material, each face in its own colour.

use crate::facade::{mix, unit};
use crate::painted::{Painted, Rgb};
use crate::terrain;
use bevy::prelude::*;
use visualization_world::town::{Boat, DECK, Dock};

const TILE: f32 = 256.0;
const WHITE: Rgb = [0.74, 0.74, 0.72];
const GLASS: Rgb = [0.03, 0.04, 0.05];
const ALUMINIUM: Rgb = [0.60, 0.61, 0.62];

/// The hull's half beam at the deck, from the stern (0) to the bow (1), as a share of it all.
const SAIL_PLAN: [(f32, f32); 7] =
    [(0.0, 0.34), (0.2, 0.45), (0.45, 0.5), (0.65, 0.45), (0.82, 0.29), (0.93, 0.13), (1.0, 0.0)];
const MOTOR_PLAN: [(f32, f32); 7] =
    [(0.0, 0.46), (0.2, 0.49), (0.45, 0.5), (0.65, 0.48), (0.82, 0.36), (0.93, 0.18), (1.0, 0.0)];

pub fn boat(out: &mut Painted, b: &Boat, seed: u32) {
    let r = |k: u32| unit(mix(seed, k));
    let at = Transform::from_translation(b.pos).with_rotation(Quat::from_rotation_y(b.yaw));
    let yacht = b.length > 15.0;
    let hull = match r(1) {
        c if yacht || c < 0.74 => WHITE,
        c if c < 0.86 => [0.05, 0.08, 0.16],
        c if c < 0.93 => [0.55, 0.50, 0.40],
        _ => [0.06, 0.14, 0.10],
    };
    let teak = if r(2) < 0.3 { [0.34, 0.24, 0.15] } else { [0.58, 0.57, 0.53] };
    let plan = if b.sail { &SAIL_PLAN } else { &MOTOR_PLAN };
    // The deck rises to the bow; the sides lean in to the water.
    let edge = |t: f32, w: f32, side: f32, deck: bool| {
        let y = if deck { b.deck + 0.045 * b.length * (t - 0.4).max(0.0) } else { -0.15 };
        let w = if deck { w } else { w * 0.8 };
        at.transform_point(Vec3::new(side * w * b.beam, y, (0.5 - if deck { t } else { t * 0.94 + 0.01 }) * b.length))
    };
    for w in plan.windows(2) {
        let ((t0, w0), (t1, w1)) = (w[0], w[1]);
        for side in [1.0f32, -1.0] {
            let q = [
                edge(t0, w0, side, false),
                edge(t1, w1, side, false),
                edge(t1, w1, side, true),
                edge(t0, w0, side, true),
            ];
            out.plain(&if side > 0.0 { q } else { [q[1], q[0], q[3], q[2]] }, hull);
        }
        out.plain(
            &[edge(t0, w0, -1.0, true), edge(t0, w0, 1.0, true), edge(t1, w1, 1.0, true), edge(t1, w1, -1.0, true)],
            teak,
        );
    }
    let (_, w0) = plan[0];
    out.plain(
        &[edge(0.0, w0, -1.0, false), edge(0.0, w0, 1.0, false), edge(0.0, w0, 1.0, true), edge(0.0, w0, -1.0, true)],
        hull,
    );
    // A house on the deck, from `aft` to `fore` (shares of the length), with dark windows round it. Its
    // sides lean in and its front leans back.
    let mut house = |aft: f32, fore: f32, wide: f32, y: f32, high: f32, colour: Rgb| {
        let (x, back, front) = (wide * b.beam / 2.0, (0.5 - aft) * b.length, (0.5 - fore) * b.length);
        let level = |k: f32, out: f32| {
            let x = x - 0.16 * high * k + out;
            Vec4::new(-x, x, front + 0.75 * high * k - out, back - 0.12 * high * k + out)
        };
        out.taper(&at, Vec3::Y * y, [level(0.0, 0.0), level(1.0, 0.0)], high, colour);
        let glass = [level(0.42, 0.015), level(0.8, 0.015)];
        out.taper(&at, Vec3::Y * (y + 0.42 * high), glass, 0.38 * high, GLASS);
    };
    let canvas = [
        [0.03, 0.08, 0.24],
        [0.04, 0.06, 0.11],
        [0.42, 0.36, 0.26],
        [0.06, 0.20, 0.16],
        [0.66, 0.66, 0.63],
        [0.05, 0.14, 0.34],
    ][(r(3) * 6.0) as usize % 6];
    if b.sail {
        house(0.34, 0.68, 0.46, b.deck, 0.045 * b.length, WHITE);
        // The cockpit, and a hood of canvas over the way down on some.
        let cockpit = Vec3::new(0.0, b.deck + 0.02, (0.5 - 0.2) * b.length);
        out.block(&at, cockpit, Vec3::new(0.42 * b.beam, 0.05, 0.2 * b.length), [0.10, 0.10, 0.10]);
        if r(4) < 0.45 {
            let hood = Vec3::new(0.0, b.deck + 0.55, (0.5 - 0.34) * b.length);
            out.block(&at, hood, Vec3::new(0.5 * b.beam, 1.1, 0.1 * b.length), canvas);
        }
        let mast = b.mast().unwrap_or_default();
        let foot = b.mast_foot();
        out.post(foot, mast, 0.085, ALUMINIUM);
        // The boom goes aft from the mast, with the sail furled on it under its cover.
        let local = at.compute_affine().inverse().transform_point3(foot);
        let boom = 0.38 * b.length;
        let y = b.deck + 0.045 * b.length + 0.75;
        out.block(&at, local + Vec3::new(0.0, y, boom / 2.0), Vec3::new(0.24, 0.32, boom), canvas);
        out.block(&at, local + Vec3::Y * mast * 0.58, Vec3::new(0.62 * b.beam, 0.05, 0.08), ALUMINIUM);
        // The jib rolled round its stay, from the bow to the top of the mast.
        if r(5) < 0.7 {
            let (bow, top) = (edge(0.97, 0.0, 1.0, true), foot + Vec3::Y * mast * 0.96);
            let across = at.rotation * Vec3::X * 0.075;
            let colour = if r(6) < 0.5 { WHITE } else { canvas };
            out.plain(&[bow - across, bow + across, top + across * 0.4, top - across * 0.4], colour);
            out.plain(&[bow + across, bow - across, top - across * 0.4, top + across * 0.4], colour);
        }
    } else if yacht {
        house(0.10, 0.80, 0.84, b.deck, 2.3, WHITE);
        house(0.14, 0.66, 0.74, b.deck + 2.3, 2.2, WHITE);
        if b.length > 22.0 {
            house(0.34, 0.54, 0.5, b.deck + 4.5, 1.9, WHITE);
        }
    } else {
        house(0.28, 0.70, 0.68, b.deck, 0.5 + 0.09 * b.length, WHITE);
        if b.length > 10.5 {
            house(0.30, 0.50, 0.55, b.deck + 0.5 + 0.09 * b.length, 0.9, WHITE);
        } else if r(4) < 0.5 {
            let cover = Vec3::new(0.0, b.deck + 0.6, (0.5 - 0.17) * b.length);
            out.block(&at, cover, Vec3::new(0.7 * b.beam, 1.2, 0.2 * b.length), canvas);
        }
    }
}

pub fn dock(out: &mut Painted, d: &Dock, water: f32) {
    let along = d.b - d.a;
    let long = along.length().max(0.01);
    let at = Transform::from_translation((d.a + d.b) / 2.0).looking_to(along, Vec3::Y);
    let deck = if d.floating { [0.46, 0.44, 0.40] } else { [0.36, 0.34, 0.31] };
    let size = Vec3::new(d.width, DECK, long);
    out.block(&at, -Vec3::Y * DECK / 2.0, size, deck);
    if d.width < 1.2 {
        return;
    }
    let brown = [0.13, 0.10, 0.08];
    let side = at.rotation * Vec3::X;
    let mut post = |t: f32, across: f32, top: f32| {
        let p = d.a + along * t + side * across;
        let foot = Vec3::new(p.x, water - 1.0, p.z);
        // Not up on the land.
        if terrain::ground_height(p.x, p.z) < water {
            out.post(foot, top - foot.y, 0.17, brown);
        }
    };
    if d.floating {
        // The dock goes up and down along its piles.
        for k in 0..(long / 14.0) as usize {
            let across = if k % 2 == 0 { 1.0 } else { -1.0 } * (d.width / 2.0 + 0.2);
            post((k as f32 + 0.5) * 14.0 / long, across, water + 2.6);
        }
    } else {
        let n = (long / 7.0).ceil() as usize;
        for k in 0..=n {
            let t = k as f32 / n as f32;
            let top = d.a.y + along.y * t - DECK / 2.0;
            post(t, d.width / 2.0 - 0.3, top);
            post(t, 0.3 - d.width / 2.0, top);
        }
        // A rail on a pier that is high over the water.
        if d.a.y.min(d.b.y) > water + 2.5 {
            for s in [1.0f32, -1.0] {
                for y in [0.55, 1.05] {
                    let rail = Vec3::new(s * (d.width / 2.0 - 0.1), y, 0.0);
                    out.block(&at, rail, Vec3::new(0.08, 0.1, long), deck);
                }
            }
        }
    }
}

pub fn spawn_marina(commands: &mut Commands, meshes: &mut Assets<Mesh>, materials: &mut Assets<StandardMaterial>) {
    let Some(site) = terrain::real() else { return };
    let mut all = Painted::default();
    for d in &site.docks {
        dock(&mut all, d, site.water_level);
    }
    for (i, b) in site.boats.iter().enumerate() {
        boat(&mut all, b, mix(i as u32, 611));
    }
    let mat = materials.add(StandardMaterial { perceptual_roughness: 0.5, reflectance: 0.4, ..default() });
    all.spawn(commands, meshes, &mat, TILE, "marina");
}

#[cfg(test)]
mod tests {
    use super::*;

    fn moored(length: f32, sail: bool) -> Boat {
        Boat { pos: Vec3::new(30.0, -10.8, 40.0), length, beam: 0.3 * length, deck: 1.1, yaw: 1.1, sail }
    }

    #[test]
    fn a_boat_stays_in_its_slip_and_its_mast_is_where_the_physics_has_it() {
        for (length, sail) in [(7.0, true), (13.0, true), (8.0, false), (12.0, false), (28.0, false)] {
            for seed in 0..20 {
                let b = moored(length, sail);
                let mut p = Painted::default();
                boat(&mut p, &b, seed);
                let own = Quat::from_rotation_y(-b.yaw);
                let d: Vec<Vec3> = p.pos.iter().map(|p| own * (Vec3::from(*p) - b.pos)).collect();
                assert!(d.iter().all(|d| d.x.abs() < b.beam / 2.0 + 0.05 && d.z.abs() < length / 2.0 + 0.05));
                let top = d.iter().map(|d| d.y).fold(0.0, f32::max);
                match b.mast() {
                    Some(m) => assert!((top - m).abs() < 0.01, "{top} {m}"),
                    None => assert!(top < 8.0, "{top}"),
                }
            }
        }
    }

    #[test]
    fn hundreds_of_boats_are_cheap() {
        let mut p = Painted::default();
        (0..100).for_each(|s| boat(&mut p, &moored(9.0, s % 5 != 0), s));
        assert!(p.idx.len() / 3 / 100 < 160, "{} triangles a boat", p.idx.len() / 300);
    }
}
