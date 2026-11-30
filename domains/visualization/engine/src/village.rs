//! What the village has that is not a house (`visualization_world::village`): the church's tower
//! and spire, and the chairlift's pylons, cables and chairs. The houses, the hotels, the shops, the
//! nave and the lift's stations are buildings, drawn with the others (`field`).

use crate::mesh_util::finish;
use crate::model::rt;
use bevy::prelude::*;
use visualization_world::village::{self, Kind};

/// Chairs hang on the cable this far apart (m), and the two cables are this far apart (m).
const CHAIR_EVERY: f32 = 40.0;
const CABLE_GAP: f32 = 5.0;

pub fn spawn_village(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    images: &mut Assets<Image>,
) {
    let Some(v) = village::village() else { return };
    let mat = |m: &mut Assets<StandardMaterial>, c: [f32; 3], rough: f32, metal: f32| {
        m.add(StandardMaterial {
            base_color: Color::srgb(c[0], c[1], c[2]),
            perceptual_roughness: rough,
            metallic: metal,
            ..default()
        })
    };
    let plaster = materials.add(StandardMaterial {
        base_color: Color::srgb(0.95, 0.93, 0.88),
        base_color_texture: Some(images.add(crate::building::wall_texture())),
        perceptual_roughness: 0.85,
        ..default()
    });
    let spire_mat = mat(materials, [0.16, 0.17, 0.18], 0.6, 0.3);
    let steel = mat(materials, [0.55, 0.57, 0.60], 0.45, 0.8);
    let cable = mat(materials, [0.12, 0.12, 0.13], 0.5, 0.6);
    let seat = mat(materials, [0.70, 0.10, 0.08], 0.6, 0.0);
    let gold = mat(materials, [0.85, 0.65, 0.25], 0.3, 1.0);

    for s in v.structures.iter().filter(|s| s.kind == Kind::Tower) {
        // The tower's plastered shaft to its belfry, then a slender pyramid spire with a cross.
        let rot = Quat::from_rotation_y(s.yaw);
        let shaft = meshes.add(finish(Cuboid::new(s.size.x, s.size.y, s.size.z).mesh().build()));
        commands.spawn(rt(shaft, plaster.clone(), Transform::from_translation(s.center).with_rotation(rot)));
        let top = s.center.y + s.size.y / 2.0;
        let spire_h = s.size.y * 0.55;
        let spire = meshes.add(finish(Cone { radius: s.size.x * 0.72, height: spire_h }.mesh().resolution(4).build()));
        let at = Vec3::new(s.center.x, top + spire_h / 2.0, s.center.z);
        commands.spawn(rt(
            spire,
            spire_mat.clone(),
            Transform::from_translation(at).with_rotation(rot * Quat::from_rotation_y(std::f32::consts::FRAC_PI_4)),
        ));
        let cross = meshes.add(finish(Cuboid::new(0.15, 1.6, 0.15).mesh().build()));
        let arm = meshes.add(finish(Cuboid::new(0.9, 0.15, 0.15).mesh().build()));
        let tip = Vec3::new(s.center.x, top + spire_h + 0.8, s.center.z);
        commands.spawn(rt(cross, gold.clone(), Transform::from_translation(tip).with_rotation(rot)));
        commands.spawn(rt(arm, gold.clone(), Transform::from_translation(tip + Vec3::Y * 0.3).with_rotation(rot)));
    }

    // The lift: a post and a crossarm for each pylon, two cables, chairs along them.
    let l = &v.lift;
    let (a, b) = (l.bottom.xz(), l.top.xz());
    let dir = (b - a).normalize();
    let side = Vec3::new(-dir.y, 0.0, dir.x);
    let yaw = (-dir.y).atan2(dir.x);
    let post = meshes.add(finish(Cylinder::new(0.35, 1.0).mesh().resolution(10).build()));
    let crossarm = meshes.add(finish(Cuboid::new(0.4, 0.4, CABLE_GAP + 1.4).mesh().build()));
    for &(foot, h) in &l.pylons {
        commands.spawn(rt(
            post.clone(),
            steel.clone(),
            Transform::from_translation(foot + Vec3::Y * h / 2.0).with_scale(Vec3::new(1.0, h, 1.0)),
        ));
        commands.spawn(rt(
            crossarm.clone(),
            steel.clone(),
            Transform::from_translation(foot + Vec3::Y * h).with_rotation(Quat::from_rotation_y(yaw)),
        ));
    }
    // The cable's points: the stations, and each pylon's top, in order up the hill.
    let length = a.distance(b);
    let mut points: Vec<(f32, Vec3)> = vec![(0.0, Vec3::new(a.x, l.cable_bottom, a.y))];
    for &(foot, h) in &l.pylons {
        points.push((foot.xz().distance(a) / length, foot + Vec3::Y * h));
    }
    points.push((1.0, Vec3::new(b.x, l.cable_top, b.y)));
    let wire = meshes.add(finish(Cylinder::new(0.035, 1.0).mesh().resolution(6).build()));
    let chair = meshes.add(finish(Cuboid::new(1.6, 0.12, 0.6).mesh().build()));
    let hanger = meshes.add(finish(Cuboid::new(0.06, 2.2, 0.06).mesh().build()));
    for k in [-0.5f32, 0.5] {
        let off = side * CABLE_GAP * k;
        for pair in points.windows(2) {
            let (p, q) = (pair[0].1 + off, pair[1].1 + off);
            // A cable sags a little between its supports.
            let mid = (p + q) / 2.0 - Vec3::Y * p.distance(q) * 0.01;
            for (s, e) in [(p, mid), (mid, q)] {
                let d = e - s;
                commands.spawn(rt(
                    wire.clone(),
                    cable.clone(),
                    Transform::from_translation((s + e) / 2.0)
                        .with_rotation(Quat::from_rotation_arc(Vec3::Y, d.normalize()))
                        .with_scale(Vec3::new(1.0, d.length(), 1.0)),
                ));
            }
        }
        let mut t = CHAIR_EVERY * (0.5 + k);
        while t < length {
            let f = t / length;
            let at2 = a + (b - a) * f;
            let y = l.cable_at(f) - 0.2 - 2.4;
            let at = Vec3::new(at2.x, y, at2.y) + off;
            let rot = Quat::from_rotation_y(yaw + std::f32::consts::FRAC_PI_2);
            commands.spawn(rt(
                hanger.clone(),
                steel.clone(),
                Transform::from_translation(at + Vec3::Y * 1.2).with_rotation(rot),
            ));
            commands.spawn(rt(chair.clone(), seat.clone(), Transform::from_translation(at).with_rotation(rot)));
            t += CHAIR_EVERY;
        }
    }
}
