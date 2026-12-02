//! What the village has that is not a house (`visualization_world::village`): the church's tower
//! and spire, the stone plinths the houses stand on and the retaining walls round the terraces cut
//! for them, and the ski area (the chairlift and the piste, `piste`). The houses, the hotels, the
//! shops, the nave and the lift's stations are buildings, drawn with the others (`field`).

use crate::mesh_util::{GeoBuilder, finish, texture};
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

    spawn_stonework(commands, meshes, materials, images, v);

    // The lift, and in winter the piste's furniture.
    crate::piste::spawn_ski_area(commands, meshes, materials, images);
}

/// How far a plinth stands proud of the walls of its house (m).
const PLINTH_PROUD: f32 = 0.08;
/// How far the stone texture reaches before it repeats (m).
const STONE_TILE: f32 = 2.0;

/// The houses' plinths, from their floors down into the ground, and the retaining walls behind
/// their terraces: dressed stone, merged into the town's tiles; in winter a cap of snow on the
/// walls.
fn spawn_stonework(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    images: &mut Assets<Image>,
    v: &village::Village,
) {
    let (stone, snow) = stonework(v, crate::environment::winter());
    let tex = images.add(texture(256, |u, v| crate::building::stone_albedo(u * STONE_TILE, (1.0 - v) * STONE_TILE)));
    let stone_mat = materials.add(StandardMaterial {
        base_color: Color::srgb(0.78, 0.76, 0.74),
        base_color_texture: Some(tex),
        perceptual_roughness: 0.92,
        ..default()
    });
    crate::model::spawn_tiled(commands, meshes, stone.build(), &stone_mat, Name::new("stonework"));
    if !snow.idx.is_empty() {
        let snow_mat = materials.add(StandardMaterial {
            base_color: Color::srgb(0.90, 0.92, 0.95),
            perceptual_roughness: 0.7,
            ..default()
        });
        crate::model::spawn_tiled(commands, meshes, snow.build(), &snow_mat, Name::new("stonework snow"));
    }
}

/// The plinths' and the walls' stone, and with `winter` the snow on the walls' tops.
fn stonework(v: &village::Village, winter: bool) -> (GeoBuilder, GeoBuilder) {
    let (mut stone, mut snow) = (GeoBuilder::default(), GeoBuilder::default());
    for s in v.structures.iter().filter(|s| s.plinth > 0.0) {
        let half = Vec3::new(s.size.x / 2.0 + PLINTH_PROUD, s.plinth / 2.0, s.size.z / 2.0 + PLINTH_PROUD);
        let center = Vec3::new(s.center.x, s.floor() - s.plinth / 2.0 + 0.02, s.center.z);
        stone_box(&mut stone, center, half, s.yaw);
    }
    for w in &v.retaining_walls {
        let half = Vec3::new(w.length / 2.0, (w.top - w.foot) / 2.0, w.thick / 2.0);
        stone_box(&mut stone, Vec3::new(w.center.x, (w.top + w.foot) / 2.0, w.center.y), half, w.yaw);
        if winter {
            let cap = Vec3::new(w.length / 2.0, 0.06, w.thick / 2.0 + 0.03);
            stone_box(&mut snow, Vec3::new(w.center.x, w.top + 0.06, w.center.y), cap, w.yaw);
        }
    }
    (stone, snow)
}

/// A box of `half` its size either way, turned by `yaw` about +Y, its sides and top (no bottom: it
/// stands in the ground). The texture is laid in metres, level courses round the sides.
fn stone_box(g: &mut GeoBuilder, center: Vec3, half: Vec3, yaw: f32) {
    let rot = Quat::from_rotation_y(yaw);
    let at = |x: f32, y: f32, z: f32| center + rot * Vec3::new(x, y, z);
    let (lo, hi) = (center.y - half.y, center.y + half.y);
    let uv = |along: f32, y: f32| Vec2::new(along / STONE_TILE, -y / STONE_TILE);
    // The four sides: along each, from one corner to the next.
    let corners = [(-half.x, -half.z), (half.x, -half.z), (half.x, half.z), (-half.x, half.z)];
    let mut along = 0.0;
    for k in 0..4 {
        let (a, b) = (corners[k], corners[(k + 1) % 4]);
        let len = Vec2::new(b.0 - a.0, b.1 - a.1).length();
        let out = rot * Vec3::new(a.0 + b.0, 0.0, a.1 + b.1).normalize();
        let p0 = g.vert(at(a.0, -half.y, a.1), uv(along, lo));
        let p1 = g.vert(at(b.0, -half.y, b.1), uv(along + len, lo));
        let p2 = g.vert(at(b.0, half.y, b.1), uv(along + len, hi));
        let p3 = g.vert(at(a.0, half.y, a.1), uv(along, hi));
        g.quad(p0, p1, p2, p3, out);
        along += len;
    }
    let top = corners.map(|(x, z)| {
        let p = at(x, half.y, z);
        g.vert(p, Vec2::new(p.x, p.z) / STONE_TILE)
    });
    g.quad(top[0], top[1], top[2], top[3], Vec3::Y);
}
