//! The clubhouse as it is seen (`crate::clubhouse` is what it is made of): each of its parts in
//! what it is made of ([`shell`], [`skins`]), pictures on its walls ([`art`]), lamps that are real
//! lights, and the light they throw about the rooms ([`bounce`]).
//!
//! The rooms get no light of the sky but what comes in by the windows: the sky's light on
//! everything outdoors (`camera::ambient`, the atmosphere's environment map) does not know of
//! walls, so what is indoors has an occlusion texture that is black, and no gloss.

pub mod art;
pub mod bounce;
pub mod shadows;
pub mod shell;
pub mod skins;

use crate::Scene;
use crate::clubhouse::{self, Clubhouse, EAVES, Finish, HALF, Lamp, PASSAGE, PITCH, Part, Prop, PropKind, RIDGE, TREE};
use crate::environment::winter;
use crate::mesh_util::{GeoBuilder, finish, texture_rgba};
use crate::model::rt;
use crate::terrain::{Look, fbm, hash_pub};
use bevy::asset::RenderAssetUsages;
use bevy::camera::visibility::NoFrustumCulling;
use bevy::image::{Image, ImageSampler};
use bevy::light::NotShadowCaster;
use bevy::pbr::Lightmap;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy::render::view::ColorGrading;
use bounce::{Face, Probe};
use shadows::{Kept, Redraw};
use skins::{Skin, colour};
use std::f32::consts::{PI, TAU};

/// The light of a lamp of power 1 (lumen). The outdoors is as bright as day even at blue hour, and
/// its picture is held down (`camera::BLUE_HOUR_EXPOSURE`), so the lamps are as bright as that.
const LUMENS: f32 = 3.7e6;
/// How far a lamp reaches (m).
const RANGE: f32 = 14.0;
/// The colours of the lamps' and the fire's light (linear).
const LAMP: Vec3 = Vec3::new(1.0, 0.68, 0.40);
const FIRE: Vec3 = Vec3::new(1.0, 0.42, 0.12);
/// How bright a lamp looks (emissive is not scaled by the camera's exposure), and what the ray
/// tracer needs of it, whose only lights indoors these are.
const LIT: f32 = 14.0;
const LIT_TRACED: f32 = 110.0;
/// How bright the flames and the embers look: orange, not white.
const FLAME: f32 = 0.9;
const FLAMES: Vec3 = Vec3::new(1.0, 0.17, 0.015);
/// The boards of the outer walls are paler than those inside: the weather gets at them.
const WEATHERED: Color = Color::linear_rgb(1.9, 1.9, 1.9);
/// How much the snow raises the roof (m): it lies on it, and the boards inside stay where they are.
const SNOW: f32 = 0.30;
/// How bright a lampshade is with its lamp in it.
const SHADE: f32 = 0.55;
/// A lamp is left out while no camera sees anything it lights. It looks for that at this many points, over a round of a few frames, and stays on
/// for this long after one was last seen (s).
const GLINTS: usize = 160;
const ROUND: usize = 4;
const LINGER: f32 = 0.5;
/// The lamps are off, and the panes lit, further from every camera than this (m).
const NEAR: f32 = 60.0;
/// The reach of a lamp that is left out (m). It stays a light: were it none, the other lamps'
/// shadows would all have to be drawn again ([`shadows`]).
const OUT: f32 = 0.01;
/// How near to what throws it a shadow begins (m): a whoop on the floor, 3 cm high, has one.
const CONTACT: f32 = 0.012;
/// How far a drone and a plane reach from their middle (m).
const DRONE: f32 = 0.3;
const PLANE: f32 = 1.6;
/// Indoors at blue hour the picture is held down less, and the sky's blue is weaker, so the
/// field through the windows is dark (stops; a share).
const INDOOR_EXPOSURE: f32 = -0.6;
const INDOOR_SKY: f32 = 0.35;
/// The rooms, worked out while the world loads.
pub struct Rooms {
    house: &'static Clubhouse,
    /// What is of each finish, indoors and outdoors.
    meshes: Vec<(Finish, bool, Mesh)>,
    skins: Vec<(Finish, Skin)>,
    pictures: Image,
    bounced: Option<Image>,
}

/// Works out the rooms, if the place has a clubhouse. The ray tracer finds the bounced light itself.
pub fn build(raytracing: bool) -> Option<Rooms> {
    let house = clubhouse::clubhouse()?;
    let (mut inner, outer) = faces(&house.parts);
    let mut probes: Vec<Probe> = house.props.iter().map(probe).collect();
    let size = bounce::pack(&mut inner, &mut probes);
    let props: Vec<(Prop, Probe)> = house.props.iter().copied().zip(probes.iter().copied()).collect();
    let mut meshes = vec![];
    for (finish, mesh) in shell::meshes(&house.parts, &inner, &props, (!raytracing).then_some(size)) {
        meshes.push((finish, false, mesh));
    }
    for (finish, mesh) in shell::meshes(&house.parts, &outer, &[], None) {
        meshes.push((finish, true, mesh));
    }
    let skins = skins::SKINNED.into_iter().map(|f| (f, skins::skin(f))).collect();
    let pictures = art::atlas();
    let bounced = (!raytracing).then(|| {
        let light = daylight(&house.lamps, winter());
        let map = bounce::bake(&house.parts, &inner, &probes, size, &light, opaque, |p| colour(p.finish));
        let data = map.iter().flat_map(|c| [c.x, c.y, c.z, 1.0]).flat_map(|x| bounce::half(x).to_le_bytes()).collect();
        let mut image = Image::new(
            Extent3d { width: size.x, height: size.y, depth_or_array_layers: 1 },
            TextureDimension::D2,
            data,
            TextureFormat::Rgba16Float,
            RenderAssetUsages::RENDER_WORLD,
        );
        image.sampler = ImageSampler::linear();
        image
    });
    Some(Rooms { house, meshes, skins, pictures, bounced })
}

/// The lamps, and the light outside.
fn daylight(lamps: &[Lamp], winter: bool) -> bounce::Light<'_> {
    let (sun, sky, ground) = if winter {
        (Vec3::ZERO, Vec3::new(120.0, 1300.0, 3000.0), Vec3::new(150.0, 1300.0, 2800.0))
    } else {
        (Vec3::new(90_000.0, 84_000.0, 72_000.0), Vec3::new(5000.0, 6700.0, 8500.0), Vec3::new(4200.0, 4600.0, 2700.0))
    };
    bounce::Light {
        lamps,
        candela: LUMENS / (4.0 * PI),
        lamp: LAMP,
        fire: FIRE,
        range: RANGE,
        sun: (crate::field::sun_at(winter), sun),
        sky,
        ground,
    }
}

/// Whether a part stops light.
fn opaque(p: &Part) -> bool {
    !matches!(p.finish, Finish::Glass | Finish::Lit | Finish::Fire)
}

/// Where a thing gets its bounced light: over its middle.
fn probe(p: &Prop) -> Probe {
    // (What hangs gets it from below: the lamp in it is not in the way of its own light.)
    let up = if p.kind == PropKind::Shade { -0.05 } else { 0.5 * p.size.y + 0.05 };
    Probe::new(p.at + p.turn * Vec3::Y * up)
}

/// The faces to draw, indoors and outdoors: none that another part covers.
fn faces(parts: &[Part]) -> (Vec<Face>, Vec<Face>) {
    let mut seen = (vec![], vec![]);
    for (k, p) in parts.iter().enumerate() {
        for f in bounce::faces(k, p) {
            let at = |s: f32, t: f32| f.corner + f.u * s + f.v * t + f.out * 0.004;
            let points = [(0.02, 0.02), (0.98, 0.02), (0.02, 0.98), (0.98, 0.98), (0.5, 0.5)].map(|(s, t)| at(s, t));
            // (Stuffed things have round edges: one does not close the gap to the next.)
            let covered = |o: &Part| !shell::soft(p) && !shell::soft(o) && points.iter().all(|q| o.contains(*q, 0.0));
            // The boards' tops are under the roof, the far sides of the walls under it are over the
            // low ceilings or behind the gables, and the foot's underside is in the ground.
            let high = points[4].y >= EAVES - 0.01;
            let over = high && (f.out.y > 0.5 || f.out.x > 0.9 && f.corner.x > PASSAGE);
            let hidden =
                over || high && f.out.x < -0.9 && f.corner.x < 0.06 - HALF.x || (f.out.y < 0.0 && f.corner.y < -1.0);
            let hidden = hidden && p.finish != Finish::Timber;
            if hidden || parts.iter().enumerate().any(|(j, o)| j != k && opaque(o) && covered(o)) {
                continue;
            }
            let middle = points[4];
            let indoors = middle.x.abs() < HALF.x && middle.z.abs() < HALF.y && middle.y > -0.06;
            if indoors { seen.0.push(f) } else { seen.1.push(f) }
        }
    }
    seen
}

/// A lamp's light, and what it is at its steadiest (lumen).
#[derive(Component)]
pub struct RoomLight {
    lumens: f32,
    fire: bool,
    /// Where it is in the house.
    at: Vec3,
    kept: Kept,
    /// Points that it lights, from the middle of the floor.
    glints: Vec<Vec3>,
    /// When a camera last saw one (s, and which frame).
    seen: (f32, usize),
}

/// Whether a lamp whose light was last seen at `seen` still burns at time `t` in frame `frame`: a
/// slow computer gets to look at all of its points, too, before it goes out.
fn burns(seen: (f32, usize), t: f32, frame: usize) -> bool {
    frame - seen.1 <= ROUND || t - seen.0 < LINGER
}

/// Points that a lamp at `at` lights, all round it.
fn glints(solids: &[Part], at: Vec3) -> Vec<Vec3> {
    (0..GLINTS)
        .filter_map(|k| {
            let y = 1.0 - 2.0 * (k as f32 + 0.5) / GLINTS as f32;
            let (r, a) = ((1.0 - y * y).sqrt(), k as f32 * 2.399_963);
            let dir = Vec3::new(a.cos() * r, y, a.sin() * r);
            let (_, t, _) = clubhouse::first_met(solids, at, dir, RANGE)?;
            Some(at + dir * (t - 0.03))
        })
        .collect()
}

/// Whether anything stands between `eye` and `p`.
fn hidden(solids: &[Part], eye: Vec3, p: Vec3) -> bool {
    let (dir, far) = (p - eye).normalize_and_length();
    clubhouse::first_met(solids, eye, dir, far).is_some()
}

/// The ways in which a lamp at `lamp` throws the shadows of `movers`, each a place and a reach.
fn shaded(solids: &[Part], lamp: Vec3, movers: &[(Vec3, f32)]) -> u8 {
    let mut out = 0;
    for &(at, reach) in movers.iter().filter(|(at, reach)| at.distance(lamp) < RANGE + reach) {
        let round = [Vec3::ZERO, Vec3::X, Vec3::NEG_X, Vec3::Y, Vec3::NEG_Y, Vec3::Z, Vec3::NEG_Z];
        if round.iter().any(|way| !hidden(solids, lamp, at + way * reach)) {
            out |= shadows::ways(at - lamp, reach);
        }
    }
    out
}

/// The parts that hide a whole lamp's light from a camera: not a handle, nor a chair's leg.
fn walls(parts: &[Part]) -> Vec<Part> {
    let big = |p: &&Part| {
        let size = p.hi - p.lo;
        size.element_sum() - size.max_element() - size.min_element() > 0.4
    };
    parts.iter().filter(|p| p.solid && opaque(p)).filter(big).copied().collect()
}

/// A tongue of the fire: how fast it moves.
#[derive(Component)]
pub struct Tongue {
    own: f32,
    at: Transform,
}

/// The windows' glass, and whether it is lit as seen from afar.
#[derive(Resource)]
pub struct Panes {
    glass: Handle<StandardMaterial>,
    lit: bool,
    /// The parts that stop light.
    solids: Vec<Part>,
    frame: usize,
}

/// Puts the rooms in the world.
pub fn spawn(
    rooms: Rooms,
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    images: &mut Assets<Image>,
    raytracing: bool,
) {
    let Rooms { house, meshes: built, skins, pictures, bounced } = rooms;
    let at = Transform::from_translation(house.origin);
    let skins: Vec<(Finish, [Handle<Image>; 2])> =
        skins.into_iter().map(|(f, s)| (f, [images.add(s.colour), images.add(s.relief)])).collect();
    let dress = |f: Finish, m: StandardMaterial| {
        let Some((_, [colour, relief])) = skins.iter().find(|(g, _)| *g == f) else {
            let c = colour(f);
            return StandardMaterial { base_color: Color::linear_rgb(c.x, c.y, c.z), ..m };
        };
        StandardMaterial { base_color_texture: Some(colour.clone()), normal_map_texture: Some(relief.clone()), ..m }
    };
    let pictures = images.add(pictures);
    let bounced = bounced.map(|i| images.add(i));
    let black = images.add(Image::new(
        Extent3d { width: 1, height: 1, depth_or_array_layers: 1 },
        TextureDimension::D2,
        vec![0, 0, 0, 255],
        TextureFormat::Rgba8Unorm,
        RenderAssetUsages::RENDER_WORLD,
    ));
    let indoor =
        StandardMaterial { occlusion_texture: Some(black), reflectance: 0.0, perceptual_roughness: 0.9, ..default() };
    let glass = materials.add(pane(false));
    let solids = walls(&house.parts);
    let lit = |c: Vec3, glow: f32| StandardMaterial {
        base_color: Color::BLACK,
        emissive: LinearRgba::rgb(c.x * glow, c.y * glow, c.z * glow),
        ..indoor.clone()
    };
    for (f, outdoors, mesh) in built {
        let material = match f {
            Finish::Glass => glass.clone(),
            Finish::Lit => materials.add(lit(LAMP, if raytracing { LIT_TRACED } else { LIT })),
            Finish::Fire => materials.add(lit(FLAMES, if raytracing { 0.5 * LIT_TRACED } else { 0.6 * FLAME })),
            Finish::Shade => {
                let glow = LAMP * colour(f) * SHADE * if raytracing { 2.0 } else { 1.0 };
                let m = dress(Finish::Linen, indoor.clone());
                materials.add(StandardMaterial { emissive: LinearRgba::rgb(glow.x, glow.y, glow.z), ..m })
            }
            Finish::Art(_) => materials.add(StandardMaterial {
                base_color: Color::linear_rgb(0.72, 0.72, 0.72),
                base_color_texture: Some(pictures.clone()),
                ..indoor.clone()
            }),
            _ if outdoors => {
                let m = dress(f, StandardMaterial { perceptual_roughness: 0.9, ..default() });
                let base_color = if f == Finish::Barn { WEATHERED } else { m.base_color };
                materials.add(StandardMaterial { base_color, ..m })
            }
            _ => {
                // (Any gloss but a tap's would show the sky at the edges, through the walls.)
                let (metallic, perceptual_roughness, reflectance) =
                    if f == Finish::Steel { (0.75, 0.32, 0.5) } else { (0.0, 0.9, 0.0) };
                let of = StandardMaterial { metallic, perceptual_roughness, reflectance, ..indoor.clone() };
                let sides = (f == Finish::Leaf).then_some(StandardMaterial {
                    cull_mode: None,
                    double_sided: true,
                    ..of.clone()
                });
                materials.add(dress(f, sides.unwrap_or(of)))
            }
        };
        let mut part = commands.spawn((rt(meshes.add(mesh), material, at), Name::new(format!("clubhouse {f:?}"))));
        if matches!(f, Finish::Glass | Finish::Lit | Finish::Fire | Finish::Shade) {
            part.insert(NotShadowCaster);
        }
        part.insert(NoFrustumCulling);
        if let Some(image) = bounced.clone().filter(|_| !outdoors) {
            part.insert(Lightmap { image, uv_rect: Rect::new(0.0, 0.0, 1.0, 1.0), bicubic_sampling: false });
        }
    }

    // The roof, under snow in winter, and the gables.
    let roof = if winter() {
        StandardMaterial { base_color: Color::srgb(0.90, 0.92, 0.95), perceptual_roughness: 0.7, ..default() }
    } else {
        StandardMaterial { base_color: Color::srgb(0.27, 0.17, 0.11), perceptual_roughness: 0.8, ..default() }
    };
    let over = Transform::from_translation(house.origin + roof_at());
    commands.spawn((rt(meshes.add(dressed().roof), materials.add(roof), over), Name::new("clubhouse roof")));
    let boards = dress(Finish::Barn, StandardMaterial { perceptual_roughness: 0.9, ..default() });
    let boards = materials.add(StandardMaterial { base_color: WEATHERED, ..boards });
    commands.spawn((rt(meshes.add(gables()), boards, at), Name::new("clubhouse gables")));

    // The lamps, and the fire.
    if !raytracing {
        for l in &house.lamps {
            let (c, lumens) = (if l.fire { FIRE } else { LAMP }, LUMENS * l.power);
            commands.spawn((
                RoomLight {
                    lumens,
                    fire: l.fire,
                    at: l.at,
                    kept: Kept::default(),
                    glints: glints(&solids, l.at),
                    seen: (f32::NEG_INFINITY, 0),
                },
                PointLight {
                    color: Color::linear_rgb(c.x, c.y, c.z),
                    intensity: lumens,
                    range: RANGE,
                    shadow_maps_enabled: true,
                    shadow_map_near_z: 0.05,
                    shadow_depth_bias: CONTACT,
                    ..default()
                },
                Transform::from_translation(house.origin + l.at),
                Visibility::Hidden,
                NoFrustumCulling,
                Name::new("clubhouse lamp"),
            ));
        }
    }
    commands.insert_resource(Panes { glass, lit: false, solids, frame: 0 });
    let flames = materials.add(StandardMaterial {
        base_color: Color::linear_rgb(FLAME, FLAME, FLAME),
        base_color_texture: Some(images.add(flames())),
        unlit: true,
        cull_mode: None,
        alpha_mode: AlphaMode::Add,
        ..default()
    });
    for (own, tongue) in tongues() {
        let at = tongue.with_translation(house.origin + tongue.translation);
        let blade = meshes.add(blade());
        commands.spawn((
            Mesh3d(blade),
            MeshMaterial3d(flames.clone()),
            at,
            Tongue { own, at },
            NotShadowCaster,
            NoFrustumCulling,
            Name::new("clubhouse flame"),
        ));
    }
    if winter() {
        spawn_tree(commands, meshes, materials, &indoor, house.origin + TREE.0);
    }
}

/// The glass: clear, or lit by the rooms behind it as it looks from afar.
fn pane(lit: bool) -> StandardMaterial {
    let [r, g, b] = crate::festive::WINDOW_LIGHT.map(|c| c * crate::festive::WINDOW_GLOW * crate::facade::HOUSE_GLOW);
    StandardMaterial {
        base_color: if lit { Color::BLACK } else { Color::linear_rgba(0.02, 0.025, 0.03, 0.10) },
        emissive: if lit { LinearRgba::rgb(r, g, b) } else { LinearRgba::BLACK },
        alpha_mode: AlphaMode::Blend,
        perceptual_roughness: 0.1,
        reflectance: 0.0,
        ..default()
    }
}

/// The clubhouse's outside, as a house of the valley is built.
fn dressed() -> crate::building::House {
    crate::building::house_dressed(Vec3::new(2.0 * HALF.x, RIDGE, 2.0 * HALF.y), PITCH, Look::Chalet, winter(), 0)
}

/// Where the middle of [`dressed`] is.
fn roof_at() -> Vec3 {
    Vec3::Y * (0.5 * RIDGE + if winter() { SNOW } else { 0.0 })
}

/// The holiday lights along its roof.
pub fn string_lights(bulbs: &mut crate::festive::Bulbs) {
    if let Some(c) = clubhouse::clubhouse() {
        bulbs.house(&dressed().edges, &Transform::from_translation(c.origin + roof_at()), 0);
    }
}

/// The two gables, over the outer walls.
fn gables() -> Mesh {
    let mut g = GeoBuilder::default();
    for s in [-1.0f32, 1.0] {
        let v = [(-HALF.y, EAVES), (HALF.y, EAVES), (0.0, RIDGE)]
            .map(|(z, y)| g.vert(Vec3::new(s * HALF.x, y, z), Vec2::new(z, -y) / skins::repeat(Finish::Barn)));
        g.tri(v[0], v[1], v[2], Vec3::X * s);
    }
    g.build()
}

/// Where the tongues of the fire are: sheets that look into the room, one behind the other.
fn tongues() -> Vec<(f32, Transform)> {
    let c = clubhouse::clubhouse().expect("a clubhouse to have a fire in");
    let logs = c.props.iter().find(|p| p.kind == PropKind::Logs).map_or(Vec3::ZERO, |p| p.at);
    [
        (-0.10, -0.20, 0.42, 0.40),
        (-0.08, 0.17, 0.46, 0.46),
        (0.02, -0.02, 0.58, 0.51),
        (0.09, -0.24, 0.34, 0.32),
        (0.10, 0.24, 0.36, 0.35),
    ]
    .into_iter()
    .enumerate()
    .map(|(k, (x, z, wide, high))| {
        let turn = Quat::from_rotation_y(0.5 * PI + 0.35 * (k as f32 * 2.1).sin());
        let at = Transform::from_translation(logs + Vec3::new(x, 0.03, z)).with_rotation(turn);
        (k as f32 * 1.7, at.with_scale(Vec3::new(wide, high, 1.0)))
    })
    .collect()
}

/// A sheet of flame 1 m wide and high that stands on its foot.
fn blade() -> Mesh {
    let mut g = GeoBuilder::default();
    let v = [(-0.5, 0.0), (0.5, 0.0), (0.5, 1.0), (-0.5, 1.0)]
        .map(|(x, y): (f32, f32)| g.vert(Vec3::new(x, y, 0.0), Vec2::new(x + 0.5, 1.0 - y)));
    g.quad(v[0], v[1], v[2], v[3], Vec3::Z);
    g.build()
}

/// The light of a flame, brightest low in its middle: tongues that part as they go up.
fn flames() -> Image {
    texture_rgba(256, 256, false, |x, y| {
        let (u, up) = ((x as f32 + 0.5) / 128.0 - 1.0, 1.0 - (y as f32 + 0.5) / 256.0);
        let sway = 0.55 * up * (fbm(up * 2.6 + 3.0, 7.0, 2) - 0.5);
        let across = (u + sway).abs();
        let licks = fbm((u + sway) * 3.6 + 20.0, up * 1.9 + 5.0, 4);
        let body = (1.0 - across / (0.86 * (1.0 - up).powf(0.55) + 0.02)).max(0.0) * (1.0 - up).powf(0.5);
        let heat = (body * 1.5 + 1.7 * (licks - 0.56) * (0.35 + up)).clamp(0.0, 1.0) * (up * 14.0).min(1.0);
        let heat = heat * heat * (3.0 - 2.0 * heat);
        // Deep orange at the edge, yellow within.
        let c = Vec3::new(heat.powf(0.8), 0.50 * heat.powf(1.9), 0.10 * heat.powf(4.0));
        [c.x, c.y, c.z, 1.0]
    })
}

/// The boughs of a fir `height` m high from `base` up, `reach` wide at its foot: rings of branches that
/// droop, each with twigs to both sides, round a dark core.
fn boughs(height: f32, reach: f32, base: f32) -> Mesh {
    let mut g = GeoBuilder::default();
    const RINGS: i32 = 15;
    for ring in 0..RINGS {
        let up = ring as f32 / RINGS as f32;
        let n = 7 + ((1.0 - up) * 10.0) as i32;
        for k in 0..n {
            let own = |j: i32| hash_pub(ring * 40 + k, j + 60);
            let a = (k as f32 + 0.6 * own(0)) / n as f32 * TAU + ring as f32 * 0.7;
            let way = Vec3::new(a.cos(), 0.0, a.sin());
            let side = Vec3::new(-a.sin(), 0.0, a.cos());
            let long = 0.80 * reach * (1.0 - up).powf(0.9) * (0.88 + 0.16 * own(1)) + 0.05;
            let foot = Vec3::Y * (base + (height - base) * (up + 0.4 * own(2) / RINGS as f32));
            // Out and down, and up again at the tip.
            let at = |t: f32| foot + way * long * t + Vec3::Y * long * (0.10 * t - 0.62 * t * t + 0.34 * t * t * t);
            const TWIGS: i32 = 9;
            for j in 0..TWIGS {
                let t = 0.12 + 0.88 * j as f32 / TWIGS as f32;
                let (from, to) = (at(t), at((t + 0.16).min(1.02)));
                for s in [-1.0f32, 1.0] {
                    let reach =
                        long * 0.34 * (1.05 - t) * (0.8 + 0.4 * hash_pub(ring * 40 + k, j * 2 + s as i32)) + 0.025;
                    let tip = to + side * s * reach + way * 0.5 * reach - Vec3::Y * 0.30 * reach;
                    let middle = from.lerp(tip, 0.5) + Vec3::Y * 0.012;
                    let v = [from, to, tip, middle].map(|p| g.vert(p, Vec2::new(p.x + p.z, p.y)));
                    let out = (Vec3::Y + 0.5 * way).normalize();
                    g.tri(v[0], v[1], v[3], out);
                    g.tri(v[1], v[2], v[3], out);
                    g.tri(v[0], v[3], v[2], out);
                }
            }
        }
    }
    g.build()
}

/// The Christmas tree in the great room, with its lights.
fn spawn_tree(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    indoor: &StandardMaterial,
    foot: Vec3,
) {
    let (_, height, reach) = TREE;
    let green = |c: [f32; 3]| StandardMaterial { base_color: Color::linear_rgb(c[0], c[1], c[2]), ..indoor.clone() };
    // (It is not in the bounced light's texture: a little light of its own stands in for that.)
    let green_needles = materials.add(StandardMaterial {
        emissive: LinearRgba::rgb(0.006, 0.018, 0.008),
        cull_mode: None,
        ..green([0.035, 0.095, 0.045])
    });
    let bark = materials.add(green([0.10, 0.06, 0.035]));
    let trunk = meshes.add(finish(Cylinder::new(0.05, 0.4).mesh().resolution(10).build()));
    commands.spawn(rt(trunk, bark, Transform::from_translation(foot + Vec3::Y * 0.2)));
    let base = 0.25;
    let fir = meshes.add(boughs(height, reach, base));
    commands.spawn((rt(fir, green_needles, Transform::from_translation(foot)), Name::new("clubhouse tree")));
    for (i, c) in crate::festive::COLOURS.iter().take(4).enumerate() {
        let at: Vec<Vec3> = (i..90)
            .step_by(4)
            .map(|k| {
                let f = (k as f32 + 0.5) / 90.0;
                let (r, a) = (reach * (1.0 - f) * 0.98, k as f32 * 2.399_963);
                foot + Vec3::new(a.cos() * r, base + f * (height - base) + 0.02, a.sin() * r)
            })
            .collect();
        let glow = materials.add(StandardMaterial {
            base_color: Color::BLACK,
            emissive: LinearRgba::rgb(c[0] * 60.0, c[1] * 60.0, c[2] * 60.0),
            ..indoor.clone()
        });
        let mesh = meshes.add(crate::festive::bulb_mesh(&at, 0.014));
        commands.spawn((rt(mesh, glow, Transform::IDENTITY), NotShadowCaster));
    }
}

/// The lamps burn while a camera is near and sees their light, and the fire flickers. From afar the
/// panes glow.
pub fn light_rooms(
    time: Res<Time>,
    panes: Option<ResMut<Panes>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    cameras: Query<(&Camera, &GlobalTransform), With<Camera3d>>,
    scene: Res<Scene>,
    mut redraw: ResMut<Redraw>,
    mut lights: Query<(Entity, &mut RoomLight, &mut PointLight, &mut Visibility)>,
    mut tongues: Query<(&Tongue, &mut Transform)>,
) {
    let (Some(mut panes), Some(house)) = (panes, clubhouse::clubhouse()) else { return };
    let eyes: Vec<Vec3> = cameras
        .iter()
        .filter(|(c, _)| c.is_active)
        .map(|(_, at)| at.translation() - house.origin)
        .filter(|eye| eye.length() < NEAR)
        .collect();
    let near = !eyes.is_empty();
    panes.frame += 1;
    let t = time.elapsed_secs();
    let movers: Vec<(Vec3, f32)> = scene
        .vehicles
        .iter()
        .flatten()
        .map(|p| (p.pos - house.origin, if p.look() == crate::Look::T1s { PLANE } else { DRONE }))
        .collect();
    // One way of one lamp has its turn.
    let turn = panes.frame % (6 * lights.iter().len().max(1));
    redraw.0.clear();
    for (k, (lamp, mut l, mut light, mut shown)) in lights.iter_mut().enumerate() {
        let mut some = l.glints.iter().skip(panes.frame % ROUND).step_by(ROUND);
        if some.any(|p| eyes.iter().any(|eye| !hidden(&panes.solids, *eye, *p))) {
            l.seen = (t, panes.frame);
        }
        let on = near && burns(l.seen, t, panes.frame);
        shown.set_if_neq(if near { Visibility::Inherited } else { Visibility::Hidden });
        let range = if on { RANGE } else { OUT };
        if light.range != range {
            light.range = range;
        }
        if l.fire && on {
            light.intensity = l.lumens * flicker(t);
        }
        let movers = if on { shaded(&panes.solids, l.at, &movers) } else { 0 };
        let turn = if turn / 6 == k { 1 << (turn % 6) } else { 0 };
        redraw.0.insert(lamp, l.kept.draw(on, movers, turn));
    }
    if near {
        for (tongue, mut at) in &mut tongues {
            *at = licks(tongue, t);
        }
    }
    let lit = winter() && !near;
    if panes.lit != lit
        && let Some(mut glass) = materials.get_mut(&panes.glass)
    {
        *glass = pane(lit);
        panes.lit = lit;
    }
}

/// How a tongue of the fire stands at time `t`: it leaps, leans and thins.
fn licks(tongue: &Tongue, t: f32) -> Transform {
    let k = tongue.own;
    let leap = 1.0 + 0.16 * (t * (6.1 + k) + k).sin() + 0.10 * (t * (13.7 - k) + 3.0 * k).sin();
    let lean = 0.07 * (t * (3.3 + 0.4 * k) + 2.0 * k).sin() + 0.03 * (t * 9.1 + k).sin();
    let mut at = tongue.at;
    at.scale.y *= leap;
    at.scale.x *= 1.0 + 0.10 * (t * 7.9 + 5.0 * k).sin();
    at.rotation *= Quat::from_rotation_z(lean);
    at
}

/// The fire's light over time, about 1.
fn flicker(t: f32) -> f32 {
    1.0 + 0.10 * (t * 7.3).sin() + 0.07 * (t * 12.9 + 1.0).sin() + 0.05 * (t * 23.1 + 2.0).sin()
}

/// At blue hour a camera that comes indoors opens up, as an eye does, and closes down again
/// outdoors.
pub fn adapt_cameras(
    time: Res<Time>,
    mut cameras: Query<(&GlobalTransform, &mut ColorGrading, &mut bevy::light::AmbientLight), With<Camera3d>>,
) {
    if !winter() || clubhouse::clubhouse().is_none() {
        return;
    }
    let step = 1.0 - (-2.5 * time.delta_secs()).exp();
    for (at, mut grading, mut sky) in &mut cameras {
        let (exposure, share) = if clubhouse::indoors(at.translation()) {
            (INDOOR_EXPOSURE, INDOOR_SKY)
        } else {
            (crate::camera::BLUE_HOUR_EXPOSURE, 1.0)
        };
        let off = exposure - grading.global.exposure;
        if off.abs() > 1e-3 {
            grading.global.exposure += off * step;
            sky.brightness += (share * crate::camera::BLUE_HOUR_FILL - sky.brightness) * step;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn house() -> &'static Clubhouse {
        clubhouse::clubhouse().expect("the Alpine Valley has its clubhouse")
    }

    #[test]
    fn every_part_that_can_be_hit_is_drawn() {
        let (inner, outer) = faces(&house().parts);
        for (k, p) in house().parts.iter().enumerate() {
            assert!(inner.iter().chain(&outer).any(|f| f.part == k), "{p:?} is not drawn");
        }
        // Walls are seen from both sides, each in its own light.
        assert!(outer.iter().any(|f| f.out == Vec3::X && f.corner.x == HALF.x));
        // The boards under the roof are seen from the room, and their backs are not.
        let sloped = |f: &Face| house().parts[f.part].pitch != 0.0 && house().parts[f.part].finish == Finish::Pine;
        assert!(inner.iter().any(|f| sloped(f) && f.out.y < -0.5));
        assert!(!inner.iter().chain(&outer).any(|f| sloped(f) && f.out.y > 0.5));
    }

    /// Everywhere a drone can fly in the rooms there is light, and none is blinding.
    #[test]
    fn the_rooms_are_lit() {
        let c = house();
        let (mut all, _) = faces(&c.parts);
        let rooms = [
            ("the great room", -3.0, 1.5, 2.0),
            ("the roof of the great room", -3.0, 6.5, 1.0),
            ("the kitchen", 6.0, 1.5, -1.5),
            ("the boot room", 6.0, 1.5, 3.0),
            ("the bunk room", 4.5, 4.4, -1.5),
            ("the den", 5.0, 4.4, 4.5),
        ];
        let mut probes: Vec<Probe> = rooms.iter().map(|(_, x, y, z)| Probe::new(Vec3::new(*x, *y, *z))).collect();
        probes.extend(c.props.iter().map(probe));
        let size = bounce::pack(&mut all, &mut probes);
        assert!(size.y <= 2048, "{size}");
        let light = daylight(&c.lamps, true);
        let map = bounce::bake(&c.parts, &all, &probes, size, &light, opaque, |p| colour(p.finish));
        let glow = |p: &Probe, way: Vec3| {
            let at = p.uv(way, way.y >= 0.0, size) * size.as_vec2();
            map[at.y as usize * size.x as usize + at.x as usize].y
        };
        for ((room, ..), p) in rooms.iter().zip(&probes) {
            for way in [Vec3::Y, Vec3::NEG_Y] {
                assert!((400.0..40_000.0).contains(&glow(p, way)), "{room}: {} from {way}", glow(p, way));
            }
        }
        // No thing is in the dark on all sides.
        for (p, thing) in probes[rooms.len()..].iter().zip(&c.props) {
            assert!(glow(p, Vec3::Y).max(glow(p, Vec3::NEG_Y)) > 50.0, "{thing:?}");
        }
    }

    /// From a room its own lamp is seen, and one behind closed walls is not.
    #[test]
    fn a_lamp_is_seen_where_its_light_is() {
        let solids = walls(&house().parts);
        let seen = |lamp: &Lamp, eye: Vec3| glints(&solids, lamp.at).iter().any(|p| !hidden(&solids, eye, *p));
        let nearest =
            |at: Vec3| house().lamps.iter().min_by(|a, b| a.at.distance(at).total_cmp(&b.at.distance(at))).unwrap();
        let (boots, den) = (Vec3::new(4.7, 1.5, 2.8), Vec3::new(5.8, 4.6, 4.6));
        assert!(seen(nearest(boots), boots) && seen(nearest(den), den));
        assert!(!seen(nearest(den), boots) && !seen(nearest(boots), den));
        for l in &house().lamps {
            assert!(glints(&solids, l.at).len() > GLINTS / 2, "{l:?}");
        }
    }

    /// All that a flight through the great room has drawn of the lamps' shadows is a few ways each
    /// frame, not six of every lamp.
    #[test]
    fn a_flight_draws_few_shadows() {
        let solids = walls(&house().parts);
        let lamps = &house().lamps;
        let mut kept: Vec<Kept> = lamps.iter().map(|_| Kept::default()).collect();
        let (mut most, mut moved) = (0, 0);
        for step in 0..400 {
            let s = step as f32 / 400.0 * TAU;
            let drone = [(Vec3::new(-3.0 + 2.5 * s.cos(), 2.0 + 0.8 * (2.0 * s).sin(), 3.0 * s.sin()), DRONE)];
            let mut ways = 0;
            for (k, l) in kept.iter_mut().zip(lamps) {
                let of = shaded(&solids, l.at, &drone);
                moved += of.count_ones();
                ways += k.draw(true, of, 0).count_ones();
            }
            if step > 0 {
                most = most.max(ways);
            }
        }
        assert!(moved >= 400, "the drone always throws a shadow: {moved}");
        assert!(most as usize <= 2 * lamps.len(), "{most} of {} ways", 6 * lamps.len());
        // A drone behind closed walls throws none in the den.
        let den = lamps
            .iter()
            .min_by(|a, b| a.at.distance(Vec3::new(5.8, 4.6, 4.6)).total_cmp(&b.at.distance(Vec3::new(5.8, 4.6, 4.6))))
            .unwrap();
        assert_eq!(shaded(&solids, den.at, &[(Vec3::new(4.7, 1.5, 2.8), DRONE)]), 0);
    }

    /// At 2 frames a second, a lamp seen in one frame of each round stays on, and goes out later.
    #[test]
    fn a_slow_computer_does_not_make_the_lamps_flicker() {
        let at = |frame: usize| frame as f32 * 0.5;
        assert!((10..=14).all(|f| burns((at(10), 10), at(f), f)));
        assert!(!burns((at(10), 10), at(15), 15));
        assert!(burns((1.0, 100), 1.4, 150) && !burns((1.0, 100), 1.6, 175), "a fast one waits {LINGER} s");
    }

    /// The flames stay in the firebox, on the logs.
    #[test]
    fn the_flames_stay_in_the_firebox() {
        let c = house();
        let bed = c.parts.iter().find(|p| p.finish == Finish::Fire).unwrap();
        for (own, at) in tongues() {
            for k in 0..500 {
                let now = licks(&Tongue { own, at }, k as f32 * 0.037);
                for corner in [Vec3::new(-0.35, 0.0, 0.0), Vec3::new(0.35, 0.0, 0.0), Vec3::new(0.0, 0.95, 0.0)] {
                    let p = now.transform_point(corner);
                    assert!((bed.hi.y - 0.05..bed.hi.y + 0.72).contains(&p.y), "{p} is {} up", p.y - bed.hi.y);
                    let solid = c.parts.iter().find(|q| q.solid && q.contains(p, 0.0));
                    assert!(solid.is_none(), "{p} is in {solid:?}");
                }
            }
        }
    }

    /// The snowy roof is over the boards that are seen from the room.
    #[test]
    fn the_roof_does_not_come_through_the_ceiling() {
        for (snow, up) in [(true, SNOW), (false, 0.0)] {
            let size = Vec3::new(2.0 * HALF.x, RIDGE, 2.0 * HALF.y);
            let roof = crate::building::house_dressed(size, PITCH, Look::Chalet, snow, 0).roof;
            let at = roof.attribute(Mesh::ATTRIBUTE_POSITION).unwrap().as_float3().unwrap();
            let ridge = at.iter().filter(|p| p[2].abs() < 0.01).map(|p| p[1]).fold(f32::MAX, f32::min);
            let under = ridge + 0.5 * RIDGE + up;
            assert!(under > clubhouse::ceiling(-3.0, 0.0) + 0.05, "with snow {snow}: {under}");
        }
    }

    /// The tree's boughs stay within the space a drone finds taken.
    #[test]
    fn the_tree_keeps_its_shape() {
        let (_, height, reach) = TREE;
        let mesh = boughs(height, reach, 0.25);
        let at = mesh.attribute(Mesh::ATTRIBUTE_POSITION).unwrap().as_float3().unwrap();
        let far = at.iter().map(|p| p[0].hypot(p[2])).fold(0.0, f32::max);
        let (lo, hi) = at.iter().fold((f32::MAX, 0.0f32), |(a, b), p| (a.min(p[1]), b.max(p[1])));
        assert!((0.9..1.15).contains(&(far / reach)), "{far} wide");
        assert!(lo > 0.0 && (0.9..1.05).contains(&(hi / height)), "from {lo} to {hi}");
    }

    #[test]
    fn the_fire_flickers_and_does_not_go_out() {
        let all: Vec<f32> = (0..1000).map(|k| flicker(k as f32 * 0.03)).collect();
        assert!(all.iter().all(|f| (0.7..1.3).contains(f)));
        assert!(all.iter().any(|f| *f < 0.9) && all.iter().any(|f| *f > 1.1));
    }
}
