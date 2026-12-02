//! The flying field: terrain, runway, lake, trees, buildings, windsock, sun and sky.

use crate::mesh_util::{GeoBuilder, cuboid, finish, texture};
use crate::model::rt;
use crate::terrain::{self, fbm};
use crate::{RenderSettings, Scene};
use bevy::light::atmosphere::ScatteringMedium;
use bevy::light::{Atmosphere, SunDisk, light_consts::lux};
use bevy::prelude::*;

/// How far the winter sun's shadow maps reach (m).
const WINTER_SHADOWS: f32 = 3500.0;
/// The render layer only the sun sees: the coarse terrain that casts the winter sun's long
/// shadows (`terrain_render::sun_terrain`). (The battlefield's drones are on layer 1.)
pub const SUN_ONLY: usize = 7;

/// Whether the sun's shadows reach kilometres (the winter sun, behind the peaks), cast by the
/// coarse terrain rather than the drawn one.
pub fn long_shadows() -> bool {
    crate::environment::winter()
}

#[derive(Component)]
pub struct Windsock;

pub fn spawn_world(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    images: &mut Assets<Image>,
    media: &mut Assets<ScatteringMedium>,
    settings: &RenderSettings,
) {
    // Sky + sun. Raw sunlight is filtered by the atmosphere for sky colour; Solari uses the
    // directional light directly and the atmosphere's environment map for sky lighting.
    commands.spawn(Atmosphere::earth(media.add(ScatteringMedium::earth(256, 256))));
    let sun = commands
        .spawn((
            DirectionalLight { illuminance: lux::RAW_SUNLIGHT, shadow_maps_enabled: !settings.raytracing, ..default() },
            SunDisk::EARTH,
            Transform::IDENTITY.looking_to(-sun_dir(), Vec3::Y),
        ))
        .id();
    // The December sun is behind the ridge: its shadow covers the valley floor for kilometres, so
    // the shadow maps reach that far (the default stops at 150 m, and the town beyond it is lit).
    if long_shadows() {
        commands.entity(sun).insert((
            bevy::camera::visibility::RenderLayers::from_layers(&[0, SUN_ONLY]),
            bevy::light::CascadeShadowConfigBuilder {
                num_cascades: 2,
                first_cascade_far_bound: 150.0,
                maximum_distance: WINTER_SHADOWS,
                ..default()
            }
            .build(),
        ));
    }

    // Terrain, trees and boulders are generated in the background (see `loading`).

    // ---- runway texture ----
    let asphalt = images.add(texture(512, |u, v| {
        let n = fbm(u * 128.0, v * 128.0, 3);
        let patch = fbm(u * 6.0 + 3.0, v * 6.0, 3);
        let c = 0.07 + 0.04 * n + 0.03 * (patch - 0.5);
        [c, c, c * 1.03]
    }));
    let asphalt_mat = materials.add(StandardMaterial {
        base_color_texture: Some(asphalt),
        perceptual_roughness: 0.85,
        reflectance: 0.3,
        ..default()
    });

    let alpine = terrain::alpine();
    // ---- runway (the Alpine Valley's; a real place's runway is in its aerial photo) ----
    let rc = terrain::RUNWAY_CENTER;
    let mut rw = GeoBuilder::default();
    let (hw, hl) = (terrain::RUNWAY_HALF_WIDTH, terrain::RUNWAY_HALF_LENGTH);
    let corners = [(-hw, -hl), (hw, -hl), (hw, hl), (-hw, hl)];
    let ids: Vec<u32> = corners
        .iter()
        .map(|&(x, z)| rw.vert(Vec3::new(rc.x + x, 0.01, rc.y + z), Vec2::new(x / 8.0, z / 8.0)))
        .collect();
    rw.quad(ids[0], ids[1], ids[2], ids[3], Vec3::Y);
    if alpine {
        commands.spawn(rt(meshes.add(rw.build()), asphalt_mat, Transform::IDENTITY));
    }
    let paint = materials.add(StandardMaterial {
        base_color: Color::srgb(0.85, 0.85, 0.82),
        perceptual_roughness: 0.7,
        ..default()
    });
    let dash = meshes.add(cuboid(Vec3::new(0.3, 0.01, 6.0)));
    let mut z = -hl + 14.0;
    while alpine && z < hl - 14.0 {
        commands.spawn(rt(dash.clone(), paint.clone(), Transform::from_xyz(rc.x, 0.015, rc.y + z)));
        z += 12.0;
    }
    let bar = meshes.add(cuboid(Vec3::new(0.45, 0.01, 5.0)));
    for end in if alpine { [-1.0f32, 1.0].as_slice() } else { &[] } {
        let end = *end;
        for k in 0..8 {
            let x = -hw + 1.2 + k as f32 * ((2.0 * hw - 2.4) / 7.0);
            commands.spawn(rt(
                bar.clone(),
                paint.clone(),
                Transform::from_xyz(rc.x + x, 0.015, rc.y + end * (hl - 4.0)),
            ));
        }
    }

    // ---- lake and clouds ----
    crate::scenery::spawn_scenery(commands, meshes, materials, images);

    // ---- buildings ----
    // Plastered walls with windows under a pitched roof (`building`); houses of the same size
    // share their meshes.
    let plaster = images.add(crate::building::wall_texture());
    let timber_tex = images.add(crate::building::timber_texture());
    // In the winter village the rooms are lit behind the windows (`festive`).
    let festive = crate::festive::festive();
    let lit = |w: crate::building::Window, look: crate::terrain::Look, images: &mut Assets<Image>| {
        festive.then(|| images.add(crate::building::window_light_texture(w, look)))
    };
    let (plaster_light, timber_light, lodge_light) = (
        lit(crate::building::PLASTER_WINDOW, crate::terrain::Look::Plain, images),
        lit(crate::building::TIMBER_WINDOW, crate::terrain::Look::Chalet, images),
        lit(crate::building::LODGE_WINDOW, crate::terrain::Look::Lodge, images),
    );
    let room = crate::festive::WINDOW_LIGHT.map(|c| c * crate::festive::WINDOW_GLOW);
    let room = if festive { LinearRgba::rgb(room[0], room[1], room[2]) } else { LinearRgba::BLACK };
    // Matte roofs of clay tile, slate and old wood, and walls of white, cream and ochre plaster,
    // picked per house.
    let roofs: Vec<Handle<StandardMaterial>> = [[0.36, 0.13, 0.08], [0.16, 0.16, 0.17], [0.27, 0.17, 0.11]]
        .map(|c| {
            materials.add(StandardMaterial {
                base_color: Color::srgb(c[0], c[1], c[2]),
                perceptual_roughness: 0.8,
                ..default()
            })
        })
        .into();
    let walls: Vec<Handle<StandardMaterial>> = [[0.95, 0.93, 0.88], [0.93, 0.87, 0.74], [0.90, 0.80, 0.62]]
        .map(|c| {
            materials.add(StandardMaterial {
                base_color: Color::srgb(c[0], c[1], c[2]),
                base_color_texture: Some(plaster.clone()),
                emissive: room,
                emissive_texture: plaster_light.clone(),
                perceptual_roughness: 0.85,
                ..default()
            })
        })
        .into();
    // At a real place, roofs take their colour from the aerial photo (it sees them from above),
    // quantized so similar roofs share a material; walls are a light neutral.
    let mut roof_mats: std::collections::HashMap<[u8; 3], Handle<StandardMaterial>> = Default::default();
    let real_wall = materials.add(StandardMaterial {
        base_color: Color::linear_rgb(0.36, 0.35, 0.33),
        base_color_texture: Some(plaster),
        perceptual_roughness: 0.85,
        ..default()
    });
    // Chalets have timber walls over stone (`building::timber_texture`), the wood weathered
    // lighter or darker.
    let timber: Vec<Handle<StandardMaterial>> = [[1.0, 1.0, 1.0], [0.80, 0.76, 0.72], [0.93, 0.90, 0.82]]
        .map(|c| {
            materials.add(StandardMaterial {
                base_color: Color::srgb(c[0], c[1], c[2]),
                base_color_texture: Some(timber_tex.clone()),
                emissive: room,
                emissive_texture: timber_light.clone(),
                perceptual_roughness: 0.9,
                ..default()
            })
        })
        .into();
    // Lodges: stone, dark timber and big windows (`building::lodge_texture`), a little warmer or
    // greyer; their balconies and railings are dark wood.
    let lodge_tex = images.add(crate::building::lodge_texture());
    let lodges: Vec<Handle<StandardMaterial>> = [[1.0f32, 1.0, 1.0], [0.85, 0.85, 0.9], [1.0, 0.92, 0.84]]
        .map(|c| {
            materials.add(StandardMaterial {
                base_color: Color::srgb(c[0], c[1], c[2]),
                base_color_texture: Some(lodge_tex.clone()),
                // Big windows: dimmer, so the light stays amber and does not wash to white.
                emissive: room * 0.3,
                emissive_texture: lodge_light.clone(),
                perceptual_roughness: 0.85,
                ..default()
            })
        })
        .into();
    let balcony = materials.add(StandardMaterial {
        base_color: Color::srgb(0.09, 0.065, 0.05),
        perceptual_roughness: 0.85,
        ..default()
    });
    // In winter every roof is under snow.
    let snow_roof = materials.add(StandardMaterial {
        base_color: Color::srgb(0.90, 0.92, 0.95),
        perceptual_roughness: 0.7,
        ..default()
    });
    // Houses of the same size share their meshes; placed, the houses of a material are merged and
    // cut into the town's tiles (`model::spawn_tiled`): a few dozen draws for the whole town.
    let mut shapes: std::collections::HashMap<[i32; 5], crate::building::House> = Default::default();
    let mut houses = crate::mesh_util::ByMaterial::default();
    let winter = crate::environment::winter();
    let mut bulbs = crate::festive::Bulbs::default();
    for b in terrain::buildings() {
        // A tower or a pylon: the scene's own module draws it.
        let pitch = match b.roof {
            terrain::Roof::Other => continue,
            terrain::Roof::Auto => crate::building::PITCH,
            terrain::Roof::Gable(p) => p,
        };
        let rot = Quat::from_rotation_y(b.yaw);
        let pick = (b.center.x * 0.37 + b.center.z * 0.61).abs() as usize;
        let (wall, roof) = match terrain::real() {
            Some(site) => {
                let c = site.color(b.center.x, b.center.z);
                let key = c.map(|v| (v.sqrt() * 12.0).round() as u8);
                let mat = roof_mats
                    .entry(key)
                    .or_insert_with(|| {
                        let lin = key.map(|k| (k as f32 / 12.0).powi(2) * 0.8);
                        materials.add(StandardMaterial {
                            base_color: Color::linear_rgb(lin[0], lin[1], lin[2]),
                            perceptual_roughness: 0.75,
                            ..default()
                        })
                    })
                    .clone();
                (real_wall.clone(), mat)
            }
            None => {
                let wall = match b.look {
                    terrain::Look::Chalet => &timber[pick % timber.len()],
                    terrain::Look::Lodge => &lodges[pick % lodges.len()],
                    terrain::Look::Plain => &walls[pick % walls.len()],
                };
                let roof = if crate::environment::winter() { &snow_roof } else { &roofs[(pick / 3) % roofs.len()] };
                (wall.clone(), roof.clone())
            }
        };
        let size = (b.size * 10.0).round().as_ivec3();
        let key = [size.x, size.y, size.z, pitch.round() as i32, b.look as i32];
        let h = shapes
            .entry(key)
            .or_insert_with(|| crate::building::house_look(size.as_vec3() / 10.0, pitch, b.look, winter));
        let at = Transform::from_translation(b.center).with_rotation(rot);
        if festive {
            bulbs.house(&h.edges, &at, pick);
        }
        houses.add(&wall, &h.walls, at);
        houses.add(&roof, &h.roof, at);
        if b.look == terrain::Look::Lodge {
            houses.add(&balcony, &h.trim, at);
        }
    }
    for (mat, mesh) in houses.into_parts() {
        crate::model::spawn_tiled(commands, meshes, mesh, &mat, Name::new("houses"));
    }

    // ---- the village's tower and lift (its houses are buildings, above) ----
    crate::village::spawn_village(commands, meshes, materials, images);
    crate::streetscape::spawn_streetscape(commands, meshes, materials, images, &mut bulbs);
    crate::rooftops::spawn_rooftops(commands, meshes, materials, images);
    crate::furniture::spawn_furniture(commands, meshes, materials, images, &mut bulbs);
    crate::outskirts::spawn_outskirts(commands, meshes, materials, images);
    crate::festive::spawn_festive(commands, meshes, materials, &mut bulbs);
    crate::people::spawn_people(commands, meshes, materials);
    crate::recreation::spawn_recreation(commands, meshes, materials, images);
    crate::traffic::spawn_traffic(commands, meshes, materials);
    crate::lakeside::spawn_lakeside(commands, meshes, materials, images, &mut bulbs);
    crate::mountainside::spawn_mountainside(commands, meshes, materials, images);
    crate::stream::spawn_stream(commands, meshes, materials, images);
    crate::railway::spawn_railway(commands, meshes, materials, images);
    crate::festive::spawn_bulbs(commands, meshes, materials, &bulbs);

    // ---- field furniture: pylons, pilot, windsock ----
    let orange = materials.add(StandardMaterial {
        base_color: Color::srgb(1.0, 0.35, 0.02),
        perceptual_roughness: 0.5,
        ..default()
    });
    let pylon = meshes.add(finish(Cone { radius: 0.6, height: 2.2 }.mesh().resolution(16).build()));
    for &(x, z) in
        if alpine { [(-60.0, -160.0), (60.0, -160.0), (-60.0, 100.0), (60.0, 100.0)].as_slice() } else { &[] }
    {
        let h = terrain::ground_height(x, z);
        commands.spawn(rt(pylon.clone(), orange.clone(), Transform::from_xyz(x, h + 1.1, z)));
    }

    let p = terrain::pilot_pos();
    let ph = terrain::ground_height(p.x, p.z);
    let shirt = materials.add(StandardMaterial {
        base_color: Color::srgb(0.1, 0.25, 0.55),
        perceptual_roughness: 0.8,
        ..default()
    });
    let skin = materials.add(StandardMaterial {
        base_color: Color::srgb(0.8, 0.6, 0.48),
        perceptual_roughness: 0.7,
        ..default()
    });
    let body = meshes.add(finish(Capsule3d::new(0.22, 1.0).mesh().build()));
    let head = meshes.add(finish(Sphere::new(0.12).mesh().ico(2).unwrap()));
    // The pilot stands by the pilot box (not in the middle of the Towers field).
    if terrain::arena().is_none() {
        commands.spawn(rt(body, shirt, Transform::from_xyz(p.x + 0.3, ph + 0.72, p.z + 0.3)));
        commands.spawn(rt(head, skin, Transform::from_xyz(p.x + 0.3, ph + 1.58, p.z + 0.3)));
    }

    let pole_mat = materials.add(StandardMaterial {
        base_color: Color::srgb(0.7, 0.7, 0.72),
        metallic: 1.0,
        perceptual_roughness: 0.35,
        ..default()
    });
    let pole = meshes.add(finish(Cylinder::new(0.04, 5.0).mesh().build()));
    // Beside the pilot box.
    let (wx, wz) = (p.x + 8.0, p.z - 14.0);
    let wh = terrain::ground_height(wx, wz);
    if terrain::arena().is_none() {
        commands.spawn(rt(pole, pole_mat, Transform::from_xyz(wx, wh + 2.5, wz)));
    }
    if terrain::arena().is_some() {
        return;
    }
    let sock = meshes.add(finish(ConicalFrustum { radius_top: 0.1, radius_bottom: 0.25, height: 1.6 }.mesh().build()));
    let sock_root = commands.spawn((Windsock, Transform::from_xyz(wx, wh + 4.85, wz), Visibility::default())).id();
    let sock_mesh = commands
        .spawn(rt(
            sock,
            orange,
            // Frustum axis is +Y; lay it along +Z (downwind direction of the pivot).
            Transform::from_xyz(0.0, 0.0, 0.8).with_rotation(Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2)),
        ))
        .id();
    commands.entity(sock_root).add_child(sock_mesh);
}

pub fn update_windsock(scene: Res<Scene>, mut socks: Query<&mut Transform, With<Windsock>>) {
    let w = scene.wind.at_sock;
    for mut t in &mut socks {
        let horiz = Vec3::new(w.x, 0.0, w.z);
        let speed = horiz.length();
        let yaw = if speed > 0.05 { horiz.x.atan2(horiz.z) } else { 0.0 };
        // Fully extended at ~8 m/s, hanging down in calm air.
        let droop = (1.0 - (speed / 8.0).min(1.0)) * 1.3;
        t.rotation = Quat::from_rotation_y(yaw) * Quat::from_rotation_x(droop);
    }
}

/// Direction *towards* the sun: a mid-afternoon sun (38 deg) in the west-south-west. The views
/// up the valley (north) are side-lit, so trees, buildings and ridges throw their shadows across
/// the picture, and the long shadows model the ground.
///
/// In winter it is a December afternoon: the sun is 6 deg up in the south-south-west, where the
/// peaks stand close (at least 10 deg high from anywhere in the village), so the town is in the
/// mountain's shadow and only the peaks still catch the light.
pub fn sun_dir() -> Vec3 {
    sun_at(crate::environment::winter())
}

/// The summer or the winter sun (`sun_dir`).
pub fn sun_at(winter: bool) -> Vec3 {
    let (elevation, azimuth) = if winter { (6f32, 200f32) } else { (38f32, 250f32) };
    let elevation = elevation.to_radians();
    let azimuth = azimuth.to_radians(); // clockwise from north (-Z)
    Vec3::new(azimuth.sin() * elevation.cos(), elevation.sin(), -azimuth.cos() * elevation.cos()).normalize()
}

#[cfg(test)]
mod tests {
    use super::{sun_at, sun_dir};
    use crate::terrain;
    use bevy::prelude::*;

    /// Elevation and azimuth (clockwise from north) of the sun, in degrees.
    fn sun() -> (f32, f32) {
        let s = sun_dir();
        let elevation = s.y.asin().to_degrees();
        let azimuth = s.x.atan2(-s.z).to_degrees().rem_euclid(360.0);
        (elevation, azimuth)
    }

    /// A photo looks real when the light models the ground: a sun low enough to cast long
    /// shadows, and off to the side of the views up the valley (north), so the shadows fall
    /// across the picture and not behind what casts them.
    #[test]
    fn an_afternoon_sun_lights_the_valley_from_the_side() {
        let (elevation, azimuth) = sun();
        assert!((30.0..=45.0).contains(&elevation), "the sun is {elevation:.0} deg high");
        assert!((235.0..=285.0).contains(&azimuth), "the sun is at {azimuth:.0} deg, not in the west");
    }

    /// How high the ground stands against the sky from `p` (2 m up), looking along `towards` (deg).
    fn horizon(p: Vec2, towards: Vec3) -> f32 {
        let h0 = terrain::ground_height(p.x, p.y) + 2.0;
        let d = Vec2::new(towards.x, towards.z).normalize();
        let mut best = -90f32;
        let mut t = 20.0;
        while t < 5000.0 {
            let q = p + d * t;
            best = best.max(((terrain::ground_height(q.x, q.y) - h0) / t).atan().to_degrees());
            t += 5.0;
        }
        best
    }

    /// The December sun is behind the mountains from anywhere in the village (not only from the
    /// square: the peaks have gaps the sun shines through), and still on the peaks.
    #[test]
    fn the_winter_sun_is_behind_the_mountains_from_the_village_and_on_the_peaks() {
        let sun = sun_at(true);
        let elevation = sun.y.asin().to_degrees();
        let centre = visualization_world::village::CENTRE;
        for i in -6..=6 {
            for j in -6..=6 {
                let p = centre + Vec2::new(i as f32, j as f32) * 45.0;
                let h = horizon(p, sun);
                assert!(h > elevation + 2.0, "from {p} the ridge is {h:.1} deg high, the sun {elevation:.1}");
            }
        }
        // The highest peaks, up the valley from the town, face the sun across the valley.
        let peak = (0..360)
            .map(|k| {
                let a = (k as f32).to_radians();
                Vec2::new(a.cos(), a.sin()) * 2300.0
            })
            .max_by(|a, b| terrain::ground_height(a.x, a.y).total_cmp(&terrain::ground_height(b.x, b.y)))
            .unwrap();
        assert!(horizon(peak, sun) < elevation, "the highest peak, at {peak}, is in the sun");
    }
}
