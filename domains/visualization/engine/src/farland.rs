//! What stands beyond a real place's square (`visualization_world::far`): the sea to the horizon,
//! the hills as a ring of coarse ground, the cities on them (`city`), and the bridges and towers you
//! know the place by (`structures`), thin as they are from here (`ribbon`).
//!
//! It is only to look at: nothing flies there. So nothing casts a shadow (it is far outside the
//! sun's shadow maps), the walls that face away from the place are left out, and all of it is made
//! once, on a thread of its own while the loading screen shows. A place without far scenery (all but
//! Berkeley so far) spawns nothing.

pub mod city;
pub mod ribbon;
pub mod structures;

use crate::RenderSettings;
use crate::mesh_util::GeoBuilder;
use crate::model::rt;
use crate::terrain;
use bevy::asset::RenderAssetUsages;
use bevy::image::{ImageSampler, ImageSamplerDescriptor};
use bevy::light::{NotShadowCaster, NotShadowReceiver};
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use std::f32::consts::TAU;
use std::sync::{Arc, Mutex};
use visualization_mappack::far::cover;
use visualization_world::far::{self, Far, Layer};

/// Points round each ring of the ground.
const AROUND: usize = 2048;
/// The ground is cut into this many sectors, so that a camera draws only those it sees.
const SECTORS: usize = 24;
/// How far out the sea goes (m): the horizon from 700 m up.
const SEA_OUT: f32 = 100_000.0;
/// The far ground's edge at the place's own goes this much further down, so no gap shows (m).
const SKIRT: f32 = 12.0;
/// Over this distance the far ground takes over from the height of the place's edge (m).
const JOIN: f32 = 300.0;
/// The ground is seen from up to this high over the place (m): what is behind a hill even from
/// there is left out.
const EYE: f32 = 600.0;
/// The aerial photos are toned down as the place's own are (`realsite`).
const PHOTO_ALBEDO: f32 = 0.7;

/// The bay's oak, laurel and pine woods.
const WOODS: [f32; 3] = [0.026, 0.042, 0.017];

/// Where a point is in the world: north and east of home, `alt` above sea level, over the curve of
/// the Earth. The sea is at `sea` by home.
pub fn place(far: &Far, sea: f32, north: f32, east: f32, alt: f32) -> Vec3 {
    Vec3::new(east, sea + alt - far.drop(north, east), -north)
}

/// The colours of what is not ground: one texel each of a small texture, since the ray tracer has no
/// vertex colours.
#[derive(Default)]
pub struct Palette(Vec<[f32; 3]>);

impl Palette {
    const SIZE: usize = 256;

    /// The UV of a (linear) colour.
    pub fn uv(&mut self, c: [f32; 3]) -> [f32; 2] {
        let k = self.0.iter().position(|p| *p == c).unwrap_or_else(|| {
            self.0.push(c);
            self.0.len() - 1
        });
        assert!(k < Self::SIZE, "too many colours");
        [(k as f32 + 0.5) / Self::SIZE as f32, 0.5]
    }

    pub fn image(&self) -> Image {
        let mut data = vec![255u8; Self::SIZE * 4];
        for (px, c) in data.as_chunks_mut::<4>().0.iter_mut().zip(&self.0) {
            let s = LinearRgba::rgb(c[0], c[1], c[2]);
            *px = Color::from(s).to_srgba().to_u8_array();
        }
        let mut img = Image::new(
            Extent3d { width: Self::SIZE as u32, height: 1, depth_or_array_layers: 1 },
            TextureDimension::D2,
            data,
            TextureFormat::Rgba8UnormSrgb,
            RenderAssetUsages::RENDER_WORLD,
        );
        img.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor::nearest());
        img
    }
}

/// Triangles with a normal and a colour each, in the layout the ray tracer wants.
#[derive(Default)]
pub struct Soup {
    pub pos: Vec<[f32; 3]>,
    pub normal: Vec<[f32; 3]>,
    pub uv: Vec<[f32; 2]>,
    pub idx: Vec<u32>,
}

impl Soup {
    /// A flat, convex face, its corners counter-clockwise as seen from outside.
    pub fn face(&mut self, corners: &[Vec3], uv: [f32; 2]) {
        let normal = (corners[1] - corners[0]).cross(corners[2] - corners[0]).normalize_or(Vec3::Y);
        let base = self.pos.len() as u32;
        for c in corners {
            self.pos.push(c.to_array());
            self.normal.push(normal.to_array());
            self.uv.push(uv);
        }
        for k in 1..corners.len() as u32 - 1 {
            self.idx.extend([base, base + k, base + k + 1]);
        }
    }

    pub fn build(self) -> Mesh {
        let tangent = vec![[1.0f32, 0.0, 0.0, 1.0]; self.pos.len()];
        Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD)
            .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, self.pos)
            .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, self.uv)
            .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, self.normal)
            .with_inserted_attribute(Mesh::ATTRIBUTE_TANGENT, tangent)
            .with_inserted_indices(Indices::U32(self.idx))
    }
}

/// The point `k` of `n` round a square of half-width `r`: (north, east).
fn round_square(k: usize, n: usize, r: f32) -> (f32, f32) {
    let (s, c) = (k as f32 / n as f32 * TAU).sin_cos();
    let m = s.abs().max(c.abs());
    (c / m * r, s / m * r)
}

/// The sea, in metres below its level by home: flat within the place's square, then down over the
/// curve of the Earth, past the horizon.
pub fn sea(far: &Far) -> Mesh {
    const N: usize = 256;
    let mut b = GeoBuilder::default();
    // Ripples tile every 25 m, as on a real place's sea without far scenery.
    let vert = |b: &mut GeoBuilder, (n, e): (f32, f32)| {
        let p = place(far, 0.0, n, e, 0.0);
        b.vert(p, Vec2::new(e, -n) / 25.0)
    };
    let middle = vert(&mut b, (0.0, 0.0));
    let mut inner: Option<Vec<u32>> = None;
    let mut r = far.half;
    while r < SEA_OUT {
        let ring: Vec<u32> = (0..N).map(|k| vert(&mut b, round_square(k, N, r))).collect();
        for k in 0..N {
            let j = (k + 1) % N;
            match &inner {
                Some(i) => b.quad(i[k], i[j], ring[j], ring[k], Vec3::Y),
                None => b.tri(middle, ring[k], ring[j], Vec3::Y),
            }
        }
        inner = Some(ring);
        r = (r + 200.0).max(r * 1.07);
    }
    b.build()
}

/// The distances from home (along an axis) of the ground's rings.
fn rings(far: &Far) -> Vec<f32> {
    let end = far.wide.sq.size_m * 0.5 - 2.0 * far.wide.sq.m_per_px();
    let mut r = far.half;
    let mut out = vec![];
    while r < end {
        out.push(r);
        r += if r < 21_000.0 { (r * 0.011).max(40.0) } else { r * 0.02 };
    }
    out
}

/// The height of the far ground as it is drawn, straight from ring to ring: what stands on it does
/// not float over a crest that is between two rings.
pub struct Drawn<'a> {
    far: &'a Far,
    rings: Vec<f32>,
}

impl<'a> Drawn<'a> {
    pub fn new(far: &'a Far) -> Self {
        Drawn { far, rings: rings(far) }
    }

    /// Above sea level, and not under it.
    pub fn ground(&self, north: f32, east: f32) -> f32 {
        let r = north.abs().max(east.abs());
        let k = self.rings.partition_point(|x| *x <= r).clamp(1, self.rings.len() - 1);
        let (a, b) = (self.rings[k - 1], self.rings[k]);
        let at = |ring: f32| self.far.ground(north * ring / r, east * ring / r);
        let t = ((r - a) / (b - a)).clamp(0.0, 1.0);
        (at(a) + (at(b) - at(a)) * t).max(0.0)
    }
}

/// One piece of the far ground: a sector on one of the two photos.
pub struct Piece {
    pub near: bool,
    pub mesh: Mesh,
}

/// The land beyond the place's square, whose own ground is `edge` high (in the world) at a point
/// (north, east) of its edge.
pub fn ground(far: &Far, sea: f32, edge: impl Fn(f32, f32) -> f32) -> Vec<Piece> {
    let rings = rings(far);
    let height = |r: f32, n: f32, e: f32| -> f32 {
        let mut alt = far.ground(n, e);
        if far.cover(n, e) == cover::FOREST {
            // The tops of the trees, not the ground under them.
            alt += 7.0 + 9.0 * terrain::hash_pub((n / 37.0) as i32, (e / 37.0) as i32);
        }
        let y = place(far, sea, n, e, alt).y;
        let t = terrain::smoothstep(0.0, JOIN, r - far.half);
        if t >= 1.0 {
            return y;
        }
        let s = far.half / r;
        let at = edge(n * s, e * s);
        at + (y - at) * t
    };
    // The first row hangs down from the second, both on the edge.
    let mut pos: Vec<Vec3> = Vec::with_capacity((rings.len() + 1) * AROUND);
    for (row, &r) in std::iter::once(&rings[0]).chain(&rings).enumerate() {
        for k in 0..AROUND {
            let (n, e) = round_square(k, AROUND, r);
            let y = height(r, n, e) - if row == 0 { SKIRT } else { 0.0 };
            pos.push(Vec3::new(e, y, -n));
        }
    }
    let rows = rings.len() + 1;
    let at = |row: usize, k: usize| pos[row * AROUND + k % AROUND];
    let normal = |row: usize, k: usize| {
        let row = row.max(1);
        let out = at((row + 1).min(rows - 1), k) - at((row - 1).max(1), k);
        let round = at(row, k + 1) - at(row, k + AROUND - 1);
        let n = out.cross(round).normalize_or(Vec3::Y);
        if n.y < 0.0 { -n } else { n }
    };
    // Outwards from the place, the steepest line of sight so far: a point under it is behind a hill.
    // A little is allowed for flying about over the place.
    let mut hidden = vec![false; pos.len()];
    for k in 0..AROUND {
        let mut steepest = f32::MIN;
        for row in 1..rows {
            let p = at(row, k);
            let slope = (p.y - EYE) / p.x.hypot(p.z);
            hidden[row * AROUND + k] = slope < steepest - 0.003;
            steepest = steepest.max(slope);
        }
    }
    let in_sea = |p: Vec3| p.y + far.drop(-p.z, p.x) < sea - 0.5;
    let on = |l: &Layer, p: Vec3| l.holds(-p.z, p.x);

    #[derive(Default)]
    struct Building {
        soup: Soup,
        index: std::collections::HashMap<u32, u32>,
    }
    let mut pieces: Vec<Building> = (0..SECTORS * 2).map(|_| Building::default()).collect();
    for row in 0..rows - 1 {
        for k in 0..AROUND {
            let quad = [(row, k), (row, (k + 1) % AROUND), (row + 1, (k + 1) % AROUND), (row + 1, k)];
            let p = quad.map(|(r, k)| at(r, k));
            if p.iter().all(|p| in_sea(*p)) || quad.iter().all(|(r, k)| hidden[r * AROUND + k]) {
                continue;
            }
            let near = p.iter().all(|p| on(&far.near, *p));
            let layer = if near { &far.near } else { &far.wide };
            let piece = &mut pieces[(k * SECTORS / AROUND) * 2 + near as usize];
            let ids = quad.map(|(r, k)| {
                let key = (r * AROUND + k) as u32;
                *piece.index.entry(key).or_insert_with(|| {
                    let p = at(r, k);
                    let (x, y) = layer.sq.to_px(-p.z, p.x);
                    let px = layer.sq.px as f32;
                    piece.soup.pos.push(p.to_array());
                    piece.soup.normal.push(normal(r, k).to_array());
                    piece.soup.uv.push([x / px, y / px]);
                    piece.soup.pos.len() as u32 - 1
                })
            });
            piece.soup.idx.extend([ids[0], ids[1], ids[2], ids[0], ids[2], ids[3]]);
        }
    }
    pieces
        .into_iter()
        .enumerate()
        .filter(|(_, p)| !p.soup.idx.is_empty())
        .map(|(k, p)| Piece { near: k % 2 == 1, mesh: p.soup.build() })
        .collect()
}

/// A layer's photo as a texture with its mip levels, its woods as dark as woods are from the side
/// (the photo sees them from above, in the sun).
fn photo(far: &Far, layer: &Layer) -> Image {
    let n = layer.sq.px as f32;
    let linear = |c: u8| Srgba::gamma_function(c as f32 / 255.0) * PHOTO_ALBEDO;
    crate::mesh_util::texture(1024, |u, v| {
        let (x, y) = ((u * n - 0.5).clamp(0.0, n - 1.001), (v * n - 0.5).clamp(0.0, n - 1.001));
        let (i, j, tx, ty) = (x as u32, y as u32, x.fract(), y.fract());
        let p = |i, j| layer.photo.get_pixel(i, j).0.map(linear);
        let (a, b, c, d) = (p(i, j), p(i + 1, j), p(i, j + 1), p(i + 1, j + 1));
        let (north, east) = layer.sq.to_ne((x + 0.5) as u32, (y + 0.5) as u32);
        let w = 0.85 * far.woods(north, east);
        [0, 1, 2].map(|k| {
            let c = (a[k] * (1.0 - tx) + b[k] * tx) * (1.0 - ty) + (c[k] * (1.0 - tx) + d[k] * tx) * ty;
            c + (WOODS[k] - c) * w
        })
    })
}

/// All of it, ready to upload.
struct Build {
    ground: Vec<Piece>,
    near: Image,
    wide: Image,
    solids: Vec<Mesh>,
    palette: Image,
    ribbons: Vec<(ribbon::Look, Mesh)>,
}

fn build(far: &Far, sea: f32, raytracing: bool, edge: impl Fn(f32, f32) -> f32) -> Build {
    let t0 = std::time::Instant::now();
    let mut palette = Palette::default();
    let mut solids = city::build(far, sea, &mut palette);
    let mut landmarks = structures::build(far, sea, raytracing, &mut palette);
    let ribbons = if raytracing {
        landmarks.struts.iter().for_each(|s| s.prism(&mut landmarks.solids));
        vec![]
    } else {
        ribbon::meshes(&landmarks.struts)
    };
    solids.push(landmarks.solids);
    let b = Build {
        ground: ground(far, sea, edge),
        near: photo(far, &far.near),
        wide: photo(far, &far.wide),
        solids: solids.into_iter().filter(|s| !s.idx.is_empty()).map(Soup::build).collect(),
        palette: palette.image(),
        ribbons,
    };
    let tris = |m: &Mesh| m.indices().map_or(0, |i| i.len()) / 3;
    info!(
        "far scenery: {}k triangles of ground, {}k of buildings, {} struts, in {:.1} s",
        b.ground.iter().map(|p| tris(&p.mesh)).sum::<usize>() / 1000,
        b.solids.iter().map(tris).sum::<usize>() / 1000,
        landmarks.struts.len(),
        t0.elapsed().as_secs_f32()
    );
    b
}

#[derive(Resource, Clone, Default)]
struct Making(Arc<Mutex<Option<Build>>>);

pub fn farland_plugin(app: &mut App) {
    ribbon::ribbon_plugin(app);
    app.add_systems(Startup, start).add_systems(Update, spawn.run_if(resource_exists::<Making>));
}

fn start(mut commands: Commands, settings: Res<RenderSettings>) {
    let Some(far) = far::of_site() else { return };
    let making = Making::default();
    let (done, raytracing) = (making.clone(), settings.raytracing);
    std::thread::Builder::new()
        .name("far scenery".into())
        .spawn(move || {
            crate::terrain_render::background_priority();
            let b = build(far, terrain::water_level(), raytracing, |n, e| terrain::ground_height(e, -n));
            *done.0.lock().unwrap() = Some(b);
        })
        .expect("spawn the far scenery's thread");
    commands.insert_resource(making);
}

fn spawn(
    mut commands: Commands,
    making: Res<Making>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut ribbons: ResMut<Assets<ribbon::RibbonMaterial>>,
    mut images: ResMut<Assets<Image>>,
) {
    let Some(b) = making.0.lock().unwrap().take() else { return };
    let matte = |texture: Handle<Image>| StandardMaterial {
        base_color_texture: Some(texture),
        perceptual_roughness: 0.95,
        reflectance: 0.2,
        ..default()
    };
    let unlit_by_shadows = || (NotShadowCaster, NotShadowReceiver);
    let (near, wide) = (materials.add(matte(images.add(b.near))), materials.add(matte(images.add(b.wide))));
    for p in b.ground {
        let mat = if p.near { &near } else { &wide };
        commands.spawn((
            Name::new("far ground"),
            rt(meshes.add(p.mesh), mat.clone(), Transform::IDENTITY),
            unlit_by_shadows(),
        ));
    }
    let palette = images.add(b.palette);
    let paint = materials.add(matte(palette.clone()));
    for m in b.solids {
        commands.spawn((
            Name::new("far buildings"),
            rt(meshes.add(m), paint.clone(), Transform::IDENTITY),
            unlit_by_shadows(),
        ));
    }
    for (look, mesh) in b.ribbons {
        let alpha_mode = if look == ribbon::Look::Solid { AlphaMode::Opaque } else { AlphaMode::Blend };
        let base = StandardMaterial {
            alpha_mode,
            cull_mode: None,
            fog_enabled: look != ribbon::Look::Hazed,
            ..matte(palette.clone())
        };
        commands.spawn((
            Name::new("far bridges"),
            Mesh3d(meshes.add(mesh)),
            MeshMaterial3d(ribbons.add(ribbon::RibbonMaterial { base, extension: default() })),
            Transform::IDENTITY,
            unlit_by_shadows(),
        ));
    }
    commands.remove_resource::<Making>();
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use bevy::mesh::VertexAttributeValues;
    use std::path::Path;
    use visualization_mappack::MapConfig;

    pub const SEA: f32 = -10.75;

    pub fn berkeley() -> Far {
        let maps = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../maps");
        let cfg = MapConfig::load(&maps, "berkeley").unwrap();
        Far::load(&cfg.dir.join("far"), &cfg.geo(), 2552.0).unwrap()
    }

    pub fn points(m: &Mesh) -> Vec<Vec3> {
        match m.attribute(Mesh::ATTRIBUTE_POSITION) {
            Some(VertexAttributeValues::Float32x3(p)) => p.iter().map(|p| Vec3::from(*p)).collect(),
            _ => panic!("no positions"),
        }
    }

    /// The far land begins where the place's own ground ends, at its height, and none of it reaches
    /// into the place.
    #[test]
    fn the_far_land_meets_the_places_edge_and_stays_out_of_it() {
        let far = berkeley();
        let edge = |n: f32, e: f32| 3.0 + 0.001 * n + 0.002 * e;
        let pieces = ground(&far, SEA, edge);
        let (mut on_edge, mut highest) = (0, f32::MIN);
        for p in pieces.iter().flat_map(|p| points(&p.mesh)) {
            let out = far.outside(-p.z, p.x);
            assert!(out > -0.01, "{p} is inside the place");
            highest = highest.max(p.y);
            if out < 0.01 {
                let off = edge(-p.z, p.x) - p.y;
                assert!(off.abs() < 0.01 || (off - SKIRT).abs() < 0.01, "{p}: {off} m below the edge");
                on_edge += 1;
            }
        }
        assert!(on_edge > 1000, "{on_edge}");
        assert!((900.0..1180.0).contains(&highest), "Mount Diablo, less the Earth's curve: {highest}");
        // Every face looks up (or the ray tracer and the culling would see through it).
        for m in pieces.iter().map(|p| &p.mesh) {
            let p = points(m);
            let Some(Indices::U32(idx)) = m.indices() else { panic!() };
            for t in idx.as_chunks::<3>().0 {
                let [a, b, c] = t.map(|i| p[i as usize]);
                assert!((b - a).cross(c - a).y > -1e-2, "{a} {b} {c}");
            }
        }
    }

    /// The sea is flat by the place, and beyond the horizon you see no edge of it.
    #[test]
    fn the_sea_goes_past_the_horizon() {
        let far = berkeley();
        let p = points(&sea(&far));
        for v in p.iter().filter(|p| far.outside(-p.z, p.x) < 1.0) {
            assert!(v.y.abs() < 1e-3, "{v}");
        }
        // From 400 m up the highest line of sight to it is not to its end.
        let slope = |v: &Vec3| (v.y - 400.0) / v.x.hypot(v.z);
        let horizon = p.iter().filter(|v| v.length() > 1.0).max_by(|a, b| slope(a).total_cmp(&slope(b))).unwrap();
        let d = horizon.x.hypot(horizon.z);
        assert!((60_000.0..95_000.0).contains(&d), "the horizon is {d} m off");
    }
}
