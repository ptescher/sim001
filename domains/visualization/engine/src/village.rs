//! What the village has that is not a house (`visualization_world::village`): the church's tower
//! and spire, and the ski area (the chairlift and the piste, `piste`). The houses, the hotels, the
//! shops, the nave and the lift's stations are buildings, drawn with the others (`field`).

use crate::mesh_util::finish;
use crate::model::rt;
use bevy::prelude::*;
use visualization_world::village::{self, Kind};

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

    // The lift, and in winter the piste's furniture.
    crate::piste::spawn_ski_area(commands, meshes, materials, images);
}
