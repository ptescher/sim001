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

/// The rubble's stones: this many across and up a tile of the texture ([`STONE_TILE`] square), so
/// that it repeats without a seam.
const RUBBLE_ACROSS: i32 = 5;
const RUBBLE_UP: i32 = 8;

/// Rubble stone at `along` and `up` metres (linear albedo): rough field stones of every size and
/// shade, darker than the dressed stone of the ground floors and not laid in level courses, each
/// darker toward its rounded edges, set in pale lime mortar that shows in lines between them.
pub fn rubble_albedo(along: f32, up: f32) -> [f32; 3] {
    use crate::terrain::{fbm, hash_pub, smoothstep};
    let (w, h) = (STONE_TILE / RUBBLE_ACROSS as f32, STONE_TILE / RUBBLE_UP as f32);
    let (ix, iy) = ((along / w).floor() as i32, (up / h).floor() as i32);
    // The nearest stone's middle and the next nearest: a jittered grid, wrapped to the tile.
    let (mut d1, mut d2, mut id) = (f32::MAX, f32::MAX, (0, 0));
    for j in -1..=1 {
        for i in -1..=1 {
            let (cx, cy) = (ix + i, iy + j);
            let (wx, wy) = (cx.rem_euclid(RUBBLE_ACROSS), cy.rem_euclid(RUBBLE_UP));
            let px = (cx as f32 + 0.15 + 0.7 * hash_pub(wx * 3 + 1, wy * 5 + 2)) * w;
            let py = (cy as f32 + 0.2 + 0.6 * hash_pub(wx * 7 + 3, wy * 11 + 5)) * h;
            let d = Vec2::new(along - px, (up - py) * 1.3).length();
            if d < d1 {
                (d2, d1, id) = (d1, d, (wx, wy));
            } else if d < d2 {
                d2 = d;
            }
        }
    }
    // How far in from the joint between the two (m), a little ragged.
    let edge = (d2 - d1) * 0.5 + 0.008 * (fbm(along * 23.0, up * 23.0, 2) - 0.5);
    const JOINT: f32 = 0.017;
    if edge < JOINT {
        let m = 0.40 + 0.07 * fbm(along * 13.0, up * 13.0, 2);
        return [m * 1.02, m, m * 0.92];
    }
    let pick = hash_pub(id.0 * 13 + 7, id.1 * 17 + 3);
    let tint = hash_pub(id.0 * 5 + 11, id.1 * 3 + 19) - 0.5;
    let tone = (0.11 + 0.15 * pick) * (0.85 + 0.3 * fbm(along * 9.0, up * 9.0, 3));
    let v = tone * (0.65 + 0.35 * smoothstep(JOINT, JOINT + 0.06, edge));
    [v * (1.0 + 0.16 * tint), v, v * (1.0 - 0.12 * tint)]
}

/// The houses' plinths, from their floors down into the ground, and the retaining walls behind
/// their terraces: rubble in pale mortar (not the dressed stone of the ground floors, so the
/// basement storey reads), merged into the town's tiles; in winter a cap of snow on the walls.
fn spawn_stonework(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    images: &mut Assets<Image>,
    v: &village::Village,
) {
    let (stone, snow) = stonework(v, crate::environment::winter());
    let tex = images.add(texture(512, |u, v| rubble_albedo(u * STONE_TILE, (1.0 - v) * STONE_TILE)));
    let stone_mat = materials.add(StandardMaterial {
        base_color: Color::srgb(0.95, 0.94, 0.92),
        base_color_texture: Some(tex),
        perceptual_roughness: 0.97,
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

#[cfg(test)]
mod tests {
    use super::*;

    fn lum(c: [f32; 3]) -> f32 {
        0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]
    }

    /// The plinths and retaining walls are rubble, not the dressed stone of the ground floors:
    /// darker field stones of every size, rougher in tone, set in pale mortar lines that show
    /// between them.
    #[test]
    fn plinths_are_rubble_in_pale_mortar() {
        let sample = |f: &dyn Fn(f32, f32) -> [f32; 3]| -> Vec<f32> {
            (0..120)
                .flat_map(|i| (0..60).map(move |j| (i as f32 * 0.0331, j as f32 * 0.0337)))
                .map(|(a, u)| lum(f(a, u)))
                .collect()
        };
        let mut rubble = sample(&rubble_albedo);
        let mut dressed = sample(&crate::building::stone_albedo);
        rubble.sort_by(f32::total_cmp);
        dressed.sort_by(f32::total_cmp);
        let median = |v: &[f32]| v[v.len() / 2];
        // The stones darker than the dressed stone's.
        assert!(
            median(&rubble) < 0.8 * median(&dressed),
            "rubble {:.3}, dressed {:.3}",
            median(&rubble),
            median(&dressed)
        );
        // The mortar: a tenth or more of it, much paler than the stones.
        let pale = rubble.iter().filter(|&&l| l > 1.6 * median(&rubble)).count() as f32 / rubble.len() as f32;
        assert!((0.08..0.35).contains(&pale), "{:.0} % mortar", pale * 100.0);
        // Rough: the stones' tones vary more than the dressed stone's.
        let spread = |v: &[f32]| v[v.len() * 3 / 4] / v[v.len() / 4];
        let stones: Vec<f32> = rubble.iter().copied().filter(|&l| l < 1.3 * median(&rubble)).collect();
        assert!(spread(&stones) > 1.25, "the stones' spread {:.2}", spread(&stones));
        // Not laid in level courses: mortar lines are not all at the same heights along the wall.
        let joint_rows = |along: f32| {
            (0..60).filter(|j| lum(rubble_albedo(along, *j as f32 * 0.02)) > 1.6 * median(&rubble)).collect::<Vec<_>>()
        };
        assert_ne!(joint_rows(0.3), joint_rows(1.1), "the joints run in level courses");
    }
}
