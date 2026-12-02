//! Procedural spruce, aspen and granite boulder meshes, and their placement.
//!
//! All meshes are unit-sized and shared between instances (one BLAS each for Solari);
//! variety comes from several variants, per-instance scale/rotation and material tints.

use crate::cards::{CardMaterial, card};
use crate::impostor::{self, ImpostorBake, ImpostorHandles, ImpostorMaterial};
use crate::mesh_util::GeoBuilder;
use crate::model::rt;
use crate::scatter::{Spawner, TileGrid};
use crate::terrain::{self, gradient_noise};
use bevy::prelude::*;
use std::f32::consts::TAU;

fn hash3(x: i32, y: i32, z: i32) -> f32 {
    let mut h = (x as u32).wrapping_mul(0x8da6_b343)
        ^ (y as u32).wrapping_mul(0xd816_3841)
        ^ (z as u32).wrapping_mul(0xcb1a_b31f);
    h = (h ^ (h >> 13)).wrapping_mul(0x5bd1_e995);
    h ^= h >> 15;
    (h & 0x00ff_ffff) as f32 / 0x00ff_ffff as f32
}

/// Smooth 3D value noise in [0, 1].
pub(crate) fn noise3(p: Vec3) -> f32 {
    let i = p.floor();
    let f = p - i;
    let u = f * f * (Vec3::splat(3.0) - 2.0 * f);
    let (ix, iy, iz) = (i.x as i32, i.y as i32, i.z as i32);
    let mut acc = 0.0;
    for dz in 0..2 {
        for dy in 0..2 {
            for dx in 0..2 {
                let w = (if dx == 1 { u.x } else { 1.0 - u.x })
                    * (if dy == 1 { u.y } else { 1.0 - u.y })
                    * (if dz == 1 { u.z } else { 1.0 - u.z });
                acc += w * hash3(ix + dx, iy + dy, iz + dz);
            }
        }
    }
    acc
}

pub(crate) fn rnd(seed: u32, k: u32) -> f32 {
    hash3(seed as i32, k as i32, 911)
}

/// Spruce/fir foliage: stacked drooping whorls with star-shaped (branch tip) edges.
/// Unit height, base at y = 0.12 (trunk below).
fn spruce_foliage(seed: u32) -> Mesh {
    let mut b = GeoBuilder::default();
    let tiers = 9u32;
    let segs = 18usize;
    let base_r = 0.17 + 0.04 * rnd(seed, 1);
    for t in 0..tiers {
        let f = t as f32 / tiers as f32;
        let y_bottom = 0.12 + f * 0.82;
        let y_top = y_bottom + 0.82 / tiers as f32 * 1.9;
        let r = base_r * (1.0 - f).powf(0.85) + 0.012;
        let rot = rnd(seed, 10 + t) * TAU;
        let apex = b.vert(Vec3::new(0.0, y_top.min(1.0), 0.0), Vec2::new(0.5, 1.0));
        let mut ring = Vec::new();
        for s in 0..=segs {
            let a = rot + s as f32 / segs as f32 * TAU;
            // Alternate long/short spokes for a ragged branch-tip silhouette.
            let spoke = if s % 2 == 0 { 1.0 } else { 0.72 };
            let jitter = 0.85 + 0.3 * rnd(seed, 100 + t * 40 + s as u32);
            let rr = r * spoke * jitter;
            let droop = 0.025 * spoke;
            let p = Vec3::new(a.cos() * rr, y_bottom - droop, a.sin() * rr);
            ring.push(b.vert(p, Vec2::new(s as f32 / segs as f32, 0.0)));
        }
        for s in 0..segs {
            let mid = (b.pos[ring[s] as usize] + b.pos[ring[s + 1] as usize]) * 0.5;
            let out = Vec3::new(mid.x, 0.35 * r, mid.z);
            b.tri(apex, ring[s], ring[s + 1], out);
        }
        // Underside so the tier isn't see-through from below.
        let under = b.vert(Vec3::new(0.0, y_bottom + 0.02, 0.0), Vec2::new(0.5, 0.0));
        for s in 0..segs {
            b.tri(under, ring[s + 1], ring[s], Vec3::NEG_Y);
        }
    }
    b.build()
}

/// Smooth bell-shaped cone (unit height, crown from y = 0.12 to the tip): the ray-tracing
/// proxy for a spruce's needle mass. A smooth shape avoids the deep self-shadowed pockets a
/// tiered shape gets under ray-traced sunlight (which made distant spruces render as black
/// triangles).
fn spruce_proxy() -> Mesh {
    let mut b = GeoBuilder::default();
    let segs = 14;
    let rings = 8;
    let mut grid = Vec::new();
    for r in 0..=rings {
        let t = r as f32 / rings as f32; // 0 at the bottom of the crown, 1 at the tip
        let y = 0.12 + 0.88 * t;
        let radius = 0.19 * (1.0 - t).powf(0.85);
        let row: Vec<u32> = (0..=segs)
            .map(|k| {
                let a = k as f32 / segs as f32 * TAU;
                b.vert(Vec3::new(a.cos() * radius, y, a.sin() * radius), Vec2::new(k as f32 / segs as f32, t))
            })
            .collect();
        grid.push(row);
    }
    for r in 0..rings {
        for k in 0..segs {
            let mid = b.pos[grid[r][k] as usize];
            b.quad(grid[r][k], grid[r][k + 1], grid[r + 1][k + 1], grid[r + 1][k], Vec3::new(mid.x, 0.3, mid.z));
        }
    }
    let centre = b.vert(Vec3::new(0.0, 0.12, 0.0), Vec2::ZERO);
    for k in 0..segs {
        b.tri(centre, grid[0][k + 1], grid[0][k], Vec3::NEG_Y);
    }
    b.build()
}

/// Distant spruce (beyond ~900 m, a few pixels tall): a plain 7-sided cone.
fn spruce_distant() -> Mesh {
    let mut b = GeoBuilder::default();
    let segs = 7;
    let tip = b.vert(Vec3::new(0.0, 1.0, 0.0), Vec2::new(0.5, 1.0));
    let ring: Vec<u32> = (0..=segs)
        .map(|k| {
            let a = k as f32 / segs as f32 * TAU;
            b.vert(Vec3::new(a.cos() * 0.19, 0.08, a.sin() * 0.19), Vec2::new(k as f32 / segs as f32, 0.0))
        })
        .collect();
    let centre = b.vert(Vec3::new(0.0, 0.08, 0.0), Vec2::ZERO);
    for k in 0..segs {
        let mid = (b.pos[ring[k] as usize] + b.pos[ring[k + 1] as usize]) * 0.5;
        b.tri(tip, ring[k], ring[k + 1], Vec3::new(mid.x, 0.2, mid.z));
        b.tri(centre, ring[k + 1], ring[k], Vec3::NEG_Y);
    }
    b.build()
}

fn trunk(radius: f32, height: f32, taper: f32) -> Mesh {
    let mut b = GeoBuilder::default();
    let segs = 8;
    let mut rings = Vec::new();
    for (k, y) in [0.0f32, height].iter().enumerate() {
        let r = if k == 0 { radius } else { radius * taper };
        let ring: Vec<u32> = (0..=segs)
            .map(|s| {
                let a = s as f32 / segs as f32 * TAU;
                b.vert(Vec3::new(a.cos() * r, *y, a.sin() * r), Vec2::new(s as f32 / segs as f32, k as f32))
            })
            .collect();
        rings.push(ring);
    }
    for s in 0..segs {
        let mid = (b.pos[rings[0][s] as usize] + b.pos[rings[0][s + 1] as usize]) * 0.5;
        b.quad(rings[0][s], rings[0][s + 1], rings[1][s + 1], rings[1][s], Vec3::new(mid.x, 0.0, mid.z));
    }
    b.build()
}

/// Lumpy blob cluster (aspen canopy or boulder): displaced icospheres (subdivision `detail`)
/// merged.
pub fn lumpy(
    seed: u32,
    blobs: usize,
    spread: Vec3,
    blob_r: f32,
    bump: f32,
    flat_bottom: Option<f32>,
    detail: u32,
) -> Mesh {
    let ico = Sphere::new(1.0).mesh().ico(detail).unwrap();
    let base_pos: Vec<Vec3> = match ico.attribute(Mesh::ATTRIBUTE_POSITION) {
        Some(bevy::mesh::VertexAttributeValues::Float32x3(v)) => v.iter().map(|p| Vec3::from_array(*p)).collect(),
        _ => unreachable!(),
    };
    let base_idx: Vec<u32> = ico.indices().unwrap().iter().map(|i| i as u32).collect();
    let mut b = GeoBuilder::default();
    for k in 0..blobs {
        let c = if k == 0 {
            Vec3::ZERO
        } else {
            Vec3::new(
                rnd(seed, 3 * k as u32) - 0.5,
                rnd(seed, 3 * k as u32 + 1) - 0.5,
                rnd(seed, 3 * k as u32 + 2) - 0.5,
            ) * spread
        };
        let r = blob_r * (0.75 + 0.5 * rnd(seed, 500 + k as u32));
        let off = Vec3::splat(seed as f32 * 3.7 + k as f32 * 11.0);
        let start = b.pos.len() as u32;
        for p in &base_pos {
            let n = noise3(*p * 2.2 + off) * 0.65 + noise3(*p * 5.0 + off) * 0.35;
            let mut q = c + *p * r * (1.0 - bump + 2.0 * bump * n);
            if let Some(fb) = flat_bottom {
                q.y = q.y.max(fb);
            }
            let uv = Vec2::new(p.x.atan2(p.z) / TAU + 0.5, p.y * 0.5 + 0.5);
            b.vert(q, uv);
        }
        for t in base_idx.chunks(3) {
            let (i0, i1, i2) = (start + t[0], start + t[1], start + t[2]);
            let mid = (b.pos[i0 as usize] + b.pos[i1 as usize] + b.pos[i2 as usize]) / 3.0;
            b.tri(i0, i1, i2, mid - c);
        }
    }
    b.build()
}

/// Trees within this distance of the field (m) cast ray-traced branch shadows.
const RT_WOOD_RADIUS: f32 = 400.0;

/// Generated trees are built at these heights and instanced with a scale factor.
const SPRUCE_REF: f32 = 20.0;
/// How much light leaves pass through, as emission in nits (full sun on a leaf is about 5000).
const LEAF_GLOW: f32 = 2500.0;

/// The ray tracer's stand-ins for the crowns block the sun completely, so the crowns' drawn
/// surfaces glow a little in their own colour to stand for the light through the leaves. The
/// rasterized view has shadow maps that the cards do not fully block, so a crown is lit as it
/// is and a glow would only blow it out.
fn leaf_glow(raytracing: bool, over: Option<f32>) -> f32 {
    over.unwrap_or(if raytracing { LEAF_GLOW } else { 0.0 })
}
/// The crowns' colours, one a shade (linear RGB).
const SPRUCE_SHADES: [(f32, f32, f32); 4] =
    [(0.026, 0.058, 0.032), (0.031, 0.066, 0.032), (0.024, 0.054, 0.036), (0.036, 0.074, 0.032)];
const ASPEN_SHADES: [(f32, f32, f32); 3] = [(0.060, 0.120, 0.028), (0.078, 0.135, 0.030), (0.050, 0.100, 0.026)];

/// The spruce crowns' colours in this season: in winter, snow on the green.
fn spruce_shades() -> [(f32, f32, f32); 4] {
    if crate::environment::winter() {
        SPRUCE_SHADES.map(|(r, g, b)| (r * 0.5 + 0.80 * 0.4, g * 0.5 + 0.82 * 0.4, b * 0.5 + 0.86 * 0.4))
    } else {
        SPRUCE_SHADES
    }
}

/// Whether the aspens have their leaves (not in winter) and the shrubs show (not under snow).
fn in_leaf() -> bool {
    !crate::environment::winter()
}
const SAPLING_REF: f32 = 4.0;
const SHRUB_REF: f32 = 1.5;
/// How many different trees of each kind are grown; instances pick one by index.
const SPRUCE_VARIANTS: u32 = 10;
const ASPEN_VARIANTS: u32 = 6;
const ASPEN_REF: f32 = 14.0;

/// CPU-side vegetation assets, built on a background thread while the loading screen shows.
pub struct VegetationBuild {
    spray_tex: Vec<Image>,
    leaf_tex: Vec<Image>,
    bark_tex: Image,
    aspen_bark_tex: Image,
    granite_tex: Image,
    granite_normal: Image,
    cobble_meshes: Vec<Mesh>,
    spruce_gen: Vec<(Mesh, Mesh)>,
    aspen_gen: Vec<(Mesh, Mesh)>,
    spruce_mid: Vec<(Mesh, Mesh)>,
    aspen_mid: Vec<(Mesh, Mesh)>,
    snag_gen: Vec<(Mesh, Mesh)>,
    snag_mid: Vec<(Mesh, Mesh)>,
    sapling_gen: Vec<(Mesh, Mesh)>,
    shrub_gen: Vec<(Mesh, Mesh)>,
    spruce_solid: Vec<Mesh>,
    aspen_solid: Vec<Mesh>,
    aspen_trunk: Mesh,
    spruce_proxy: Mesh,
    spruce_distant: Mesh,
    aspen_distant: Mesh,
    boulder_meshes: Vec<Mesh>,
    /// (variant index, transform)
    boulders: Vec<(usize, Transform)>,
    /// The distant forest, one spruce and one aspen mesh a tile ([`VegetationBuild::merge_distant`]).
    distant_tiles: Vec<(IVec2, Option<Mesh>, Option<Mesh>)>,
    /// The middle distance's pictures of the spruce, then the aspen ([`impostor`]).
    impostors: Option<ImpostorBake>,
}

/// GPU handles shared by every tree instance.
#[derive(Resource, Clone)]
pub struct VegetationHandles {
    spruce_gen: Vec<(Handle<Mesh>, Handle<Mesh>)>,
    aspen_gen: Vec<(Handle<Mesh>, Handle<Mesh>)>,
    /// The same trees with a tenth of the branches, for the middle distance.
    spruce_mid: Vec<(Handle<Mesh>, Handle<Mesh>)>,
    aspen_mid: Vec<(Handle<Mesh>, Handle<Mesh>)>,
    snag_gen: Vec<(Handle<Mesh>, Handle<Mesh>)>,
    snag_mid: Vec<(Handle<Mesh>, Handle<Mesh>)>,
    sapling_gen: Vec<(Handle<Mesh>, Handle<Mesh>)>,
    shrub_gen: Vec<(Handle<Mesh>, Handle<Mesh>)>,
    spruce_solid: Vec<Handle<Mesh>>,
    aspen_solid: Vec<Handle<Mesh>>,
    aspen_trunk: Handle<Mesh>,
    spruce_proxy: Handle<Mesh>,
    spruce_solid_mats: Vec<Handle<StandardMaterial>>,
    /// The needle mass as reflections and bounced light see it: a smooth cone has none of the
    /// shadowed gaps between branches, so it is darker than the crown it stands in for.
    spruce_proxy_mats: Vec<Handle<StandardMaterial>>,
    aspen_solid_mats: Vec<Handle<StandardMaterial>>,
    /// The aspen crowns as the ray tracer sees them: the same colours, and no glow.
    aspen_proxy_mats: Vec<Handle<StandardMaterial>>,
    spray_mats: Vec<Handle<StandardMaterial>>,
    leaf_mats: Vec<Handle<StandardMaterial>>,
    /// The same as card materials, lit once (`cards`): what is drawn (`make_cards`).
    spray_cards: Vec<Handle<CardMaterial>>,
    leaf_cards: Vec<Handle<CardMaterial>>,
    /// The distant forest's tiles and their materials (the shades are in the meshes' vertices).
    pub distant_tiles: Vec<(IVec2, Option<Handle<Mesh>>, Option<Handle<Mesh>>)>,
    pub spruce_distant_mat: Handle<StandardMaterial>,
    pub aspen_distant_mat: Handle<StandardMaterial>,
    /// The middle distance as pictures (not in the ray-traced view), and their materials by shade
    /// (`make_cards`).
    impostors: Option<ImpostorHandles>,
    spruce_impostors: Vec<Handle<ImpostorMaterial>>,
    aspen_impostors: Vec<Handle<ImpostorMaterial>>,
    /// The ray-traced view: the trees put their stand-ins into its scene.
    raytracing: bool,
    bark: Handle<StandardMaterial>,
    aspen_bark: Handle<StandardMaterial>,
    /// Weathered grey wood for dead trees.
    snag_bark: Handle<StandardMaterial>,
}

/// Whether a boulder `size` across at (x, z) would lie in the town's way: in its churchyard, on
/// its paving or in a house.
fn in_town(x: f32, z: f32, size: f32) -> bool {
    use visualization_world::village;
    let Some(v) = village::village() else { return false };
    v.churchyard.area.contains(Vec2::new(x, z), size + 2.0)
        || village::paved(x, z) > 0.0
        || village::street(x, z) < village::STREET_HALF_WIDTH + size
        || village::indoors(x, z)
}

/// Pure CPU work: textures, tree meshes and boulder placement. `step` reports progress.
pub fn build_vegetation(mut step: impl FnMut(&str)) -> VegetationBuild {
    use crate::foliage;
    step("Painting needles and leaves");
    let spray_tex: Vec<_> = (0..3).map(foliage::spruce_spray_texture).collect();
    let leaf_tex: Vec<_> = (0..2).map(foliage::aspen_leaf_texture).collect();
    let bark_tex = foliage::bark_spruce_texture();
    let aspen_bark_tex = foliage::bark_aspen_texture();
    step("Growing spruce and aspen");
    use crate::treegen::{Lod, Species};
    let grow = |sp, seed, h, lod| {
        let t = crate::treegen::generate_lod(sp, seed, h, lod);
        (t.wood, t.foliage)
    };
    let spruce_gen: Vec<_> =
        (0..SPRUCE_VARIANTS).map(|s| grow(Species::Spruce, 11 + s, SPRUCE_REF, Lod::Full)).collect();
    let aspen_gen: Vec<_> = (0..ASPEN_VARIANTS).map(|s| grow(Species::Aspen, 51 + s, ASPEN_REF, Lod::Full)).collect();
    // The same seeds, so that a tree keeps its shape as it comes closer.
    let spruce_mid: Vec<_> =
        (0..SPRUCE_VARIANTS).map(|s| grow(Species::Spruce, 11 + s, SPRUCE_REF, Lod::Mid)).collect();
    let aspen_mid: Vec<_> = (0..ASPEN_VARIANTS).map(|s| grow(Species::Aspen, 51 + s, ASPEN_REF, Lod::Mid)).collect();
    let snag_gen: Vec<_> = (0..4).map(|s| grow(Species::Snag, 31 + s, SPRUCE_REF, Lod::Full)).collect();
    let snag_mid: Vec<_> = (0..4).map(|s| grow(Species::Snag, 31 + s, SPRUCE_REF, Lod::Mid)).collect();
    let sapling_gen: Vec<_> = (0..6).map(|s| grow(Species::Spruce, 71 + s, SAPLING_REF, Lod::Low)).collect();
    let shrub_gen: Vec<_> = (0..6).map(|s| grow(Species::Shrub, 91 + s, SHRUB_REF, Lod::Low)).collect();
    let spruce_solid: Vec<_> = (0..5).map(spruce_foliage).collect();
    // Far crowns are seen from 200 m out: a coarse icosphere per blob is plenty.
    let aspen_solid: Vec<_> =
        (0..4).map(|s| lumpy(100 + s, 6, Vec3::new(0.45, 0.9, 0.45), 0.42, 0.25, None, 1)).collect();
    let aspen_distant = lumpy(150, 1, Vec3::ZERO, 0.55, 0.2, None, 0);
    let spruce_distant = spruce_distant();
    let spruce_proxy = spruce_proxy();
    let aspen_trunk = trunk(0.02, 0.85, 0.35);
    let impostors = impostor::enabled().then(|| {
        step("Picturing the trees from afar");
        let bark_scale = Vec2::new(2.0, 10.0);
        let spruce = spruce_gen.iter().map(|(wood, foliage)| impostor::Source {
            wood,
            bark: &bark_tex,
            bark_scale,
            foliage: Some((foliage, &spray_tex[0])),
        });
        let aspen = aspen_gen.iter().map(|(wood, foliage)| impostor::Source {
            wood,
            bark: &aspen_bark_tex,
            bark_scale,
            foliage: in_leaf().then_some((foliage, &leaf_tex[0])),
        });
        let start = std::time::Instant::now();
        let bake = impostor::bake(&spruce.chain(aspen).collect::<Vec<_>>());
        info!("pictured {} trees from afar in {:.1} s", bake.shapes.len(), start.elapsed().as_secs_f32());
        bake
    });

    step("Placing granite boulders");
    let granite_tex = crate::rocks::granite_texture();
    let granite_normal = crate::rocks::granite_normal();
    use crate::rocks::{self, Size};
    let boulder_meshes: Vec<_> = (1..=10).map(|k| rocks::rock(k, Size::Boulder)).collect();
    let cobble_meshes: Vec<_> = (1..=10).map(|k| rocks::rock(100 + k, Size::Cobble)).collect();
    let mut boulders = Vec::new();
    let mut place = |x: f32, z: f32, size: f32, sink: f32, k: u32| {
        let h = terrain::ground_height(x, z);
        let n = terrain::ground_normal(x, z);
        let rot =
            Quat::from_rotation_arc(Vec3::Y, n.lerp(Vec3::Y, 0.5).normalize()) * Quat::from_rotation_y(rnd(k, 1) * TAU);
        let s =
            Vec3::new(size * (0.8 + 0.4 * rnd(k, 2)), size * (0.55 + 0.35 * rnd(k, 3)), size * (0.8 + 0.4 * rnd(k, 4)));
        boulders.push((k as usize, Transform::from_xyz(x, h - sink * s.y, z).with_rotation(rot).with_scale(s)));
        // A big boulder has smaller ones round it, where pieces have broken off and rolled.
        if size > 2.2 && k < 1000 {
            for j in 0..(2 + (rnd(k, 60) * 3.0) as u32) {
                let a = rnd(k, 61 + j) * TAU;
                let d = size * (0.9 + 0.8 * rnd(k, 70 + j));
                let (sx, sz) = (x + a.cos() * d, z + a.sin() * d);
                let small = size * (0.12 + 0.28 * rnd(k, 80 + j));
                let sh = terrain::ground_height(sx, sz);
                let spin = Quat::from_rotation_y(rnd(k, 90 + j) * TAU);
                let sv = Vec3::new(small, small * (0.5 + 0.4 * rnd(k, 100 + j)), small);
                boulders.push((
                    5000 + (k as usize) * 8 + j as usize,
                    Transform::from_xyz(sx, sh - 0.3 * sv.y, sz).with_rotation(spin).with_scale(sv),
                ));
            }
        }
    };
    // Lake shore boulders, some standing in the water (the Alpine Valley and the Towers valley).
    let alpine = terrain::alpine();
    let lakeside = terrain::real().is_none();
    let lakes = terrain::lakes();
    let per_lake = if lakeside { 70 / lakes.len().max(1) as u32 } else { 0 };
    for k in 0..per_lake * lakes.len() as u32 {
        let lc = lakes[(k / per_lake.max(1)) as usize % lakes.len()].0;
        let a = rnd(k, 20) * TAU;
        // Walk out from the centre to the shoreline, then scatter around it.
        let dir = Vec2::new(a.cos(), a.sin());
        let mut d = 0.0;
        while terrain::lake_factor(lc.x + dir.x * d, lc.y + dir.y * d) < 1.0 && d < 400.0 {
            d += 2.0;
        }
        let d = d * (0.88 + 0.22 * rnd(k, 21));
        let size = 0.8 + 2.4 * rnd(k, 22).powi(2);
        place(lc.x + dir.x * d, lc.y + dir.y * d, size, 0.15, k);
    }
    // Cobbles along the waterline, some under the water, as a stream or a lake leaves them.
    let per_lake = if lakeside { 900 / lakes.len().max(1) as u32 } else { 0 };
    for k in 0..per_lake * lakes.len() as u32 {
        let lc = lakes[(k / per_lake.max(1)) as usize % lakes.len()].0;
        let a = rnd(k, 40) * TAU;
        let dir = Vec2::new(a.cos(), a.sin());
        let mut d = 0.0;
        while terrain::ground_height(lc.x + dir.x * d, lc.y + dir.y * d) < terrain::WATER_LEVEL && d < 400.0 {
            d += 0.5;
        }
        let d = d + (rnd(k, 41) - 0.6) * 5.0;
        let size = 0.12 + 0.55 * rnd(k, 42).powi(3);
        place(lc.x + dir.x * d, lc.y + dir.y * d, size, 0.3, 1000 + k);
    }
    // Outcrops on steep hillsides, and scattered erratics in the meadows.
    let spacing = 34.0;
    let n = if alpine { (1700.0 / spacing) as i32 } else { -1 };
    for iz in -n..=n {
        for ix in -n..=n {
            let k = ((ix + 500) * 2003 + iz + 500) as u32;
            let x = (ix as f32 + rnd(k, 30) - 0.5) * spacing;
            let z = (iz as f32 + rnd(k, 31) - 0.5) * spacing;
            let r = (x * x + z * z).sqrt();
            if r < 240.0 || r > 1700.0 || terrain::lake_factor(x, z) < 1.2 {
                continue;
            }
            let slope = 1.0 - terrain::ground_normal(x, z).y;
            let rocky =
                ((slope - 0.12) * 5.0).clamp(0.0, 1.0) * 0.6 + gradient_noise(x / 200.0, z / 200.0).max(0.0) * 0.25;
            if rnd(k, 32) < rocky {
                let size = 2.5 + 9.0 * rnd(k, 33).powi(2) * (0.5 + slope);
                // None on the loop over the meadows or on the sledging hill.
                let on_trail = visualization_world::recreation::across(x, z)
                    .is_some_and(|(d, _)| d.abs() < size + visualization_world::recreation::TRACK_HALF_WIDTH + 1.0);
                // Nor on the railway, its banks and cuttings.
                let on_line = visualization_world::railway::clearing(x, z) > 0.0;
                if on_trail || on_line || visualization_world::recreation::clearing(x, z) > 0.0 || in_town(x, z, size) {
                    continue;
                }
                place(x, z, size, 0.35, k);
            }
        }
    }
    VegetationBuild {
        spray_tex,
        leaf_tex,
        bark_tex,
        aspen_bark_tex,
        granite_tex,
        granite_normal,
        cobble_meshes,
        spruce_gen,
        aspen_gen,
        spruce_mid,
        aspen_mid,
        snag_gen,
        snag_mid,
        sapling_gen,
        shrub_gen,
        spruce_solid,
        aspen_solid,
        aspen_trunk,
        spruce_proxy,
        spruce_distant,
        aspen_distant,
        boulder_meshes,
        boulders,
        distant_tiles: vec![],
        impostors,
    }
}

/// Main thread: upload assets, create materials, spawn boulders. Trees are spawned in
/// batches afterwards with `spawn_tree`.
pub fn upload_vegetation(
    mut b: VegetationBuild,
    raytracing: bool,
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    images: &mut Assets<Image>,
) -> VegetationHandles {
    let mat = |m: &mut Assets<StandardMaterial>, c: Color, rough: f32| {
        m.add(StandardMaterial { base_color: c, perceptual_roughness: rough, reflectance: 0.3, ..default() })
    };
    // The solid crowns seen far away let the sun through as the cards do.
    let glow = leaf_glow(raytracing, std::env::var("SIM001_LEAF_GLOW").ok().and_then(|v| v.parse::<f32>().ok()));
    let lit_mat = |m: &mut Assets<StandardMaterial>, c: Color, rough: f32| {
        let l = c.to_linear();
        m.add(StandardMaterial {
            base_color: c,
            emissive: LinearRgba::rgb(l.red * glow, l.green * glow, l.blue * glow),
            perceptual_roughness: rough,
            reflectance: 0.3,
            ..default()
        })
    };
    // Solid crowns: used far away (raster) and as the ray-tracing proxy (shadows/reflections).
    let spruce_solid_mats: Vec<_> =
        spruce_shades().iter().map(|&(r, g, b)| lit_mat(materials, Color::linear_rgb(r, g, b), 0.85)).collect();
    let spruce_proxy_mats: Vec<_> = SPRUCE_SHADES
        .iter()
        .map(|&(r, g, b)| mat(materials, Color::linear_rgb(r * 0.3, g * 0.3, b * 0.3), 0.9))
        .collect();
    let aspen_solid_mats: Vec<_> =
        ASPEN_SHADES.iter().map(|&(r, g, b)| lit_mat(materials, Color::linear_rgb(r, g, b), 0.75)).collect();
    let aspen_proxy_mats: Vec<_> =
        ASPEN_SHADES.iter().map(|&(r, g, b)| mat(materials, Color::linear_rgb(r, g, b), 0.75)).collect();
    // The distant forest, merged by tile: the shades are in the vertices, the glow is the mean's.
    let merged_mat = |m: &mut Assets<StandardMaterial>, shades: &[(f32, f32, f32)], rough: f32| {
        let n = shades.len() as f32;
        let mean = shades.iter().fold(Vec3::ZERO, |a, &(r, g, b)| a + Vec3::new(r, g, b)) / n;
        m.add(StandardMaterial {
            base_color: Color::WHITE,
            emissive: LinearRgba::rgb(mean.x * glow, mean.y * glow, mean.z * glow),
            perceptual_roughness: rough,
            reflectance: 0.3,
            ..default()
        })
    };
    let spruce_distant_mat = merged_mat(materials, &spruce_shades(), 0.85);
    let aspen_distant_mat = merged_mat(materials, &ASPEN_SHADES, 0.75);
    let distant_tiles: Vec<_> = std::mem::take(&mut b.distant_tiles)
        .into_iter()
        .map(|(key, spruce, aspen)| (key, spruce.map(|m| meshes.add(m)), aspen.map(|m| meshes.add(m))))
        .collect();
    // Near: alpha-cut foliage cards with painted needles / leaves (raster only).
    let card_mat = |m: &mut Assets<StandardMaterial>, tex: Handle<Image>, tint: Vec3| {
        // Leaves and needles pass some of the sun's light through: the side of a crown in its own
        // shadow is not black but glows, dimly, in the leaves' colour. (The ray tracer's
        // stand-ins for the crowns block the sun completely, so the glow is added here.)
        let glow = leaf_glow(raytracing, std::env::var("SIM001_LEAF_GLOW").ok().and_then(|v| v.parse::<f32>().ok()));
        m.add(StandardMaterial {
            base_color: Color::linear_rgb(tint.x, tint.y, tint.z),
            emissive: LinearRgba::rgb(tint.x * glow, tint.y * glow, tint.z * glow),
            emissive_texture: Some(tex.clone()),
            base_color_texture: Some(tex),
            alpha_mode: AlphaMode::Mask(0.5),
            // Bent normals are authored per vertex; keep them on both sides.
            double_sided: false,
            cull_mode: None,
            perceptual_roughness: 0.8,
            reflectance: 0.25,
            ..default()
        })
    };
    let spray_tex: Vec<_> = b.spray_tex.into_iter().map(|i| images.add(i)).collect();
    let leaf_tex: Vec<_> = b.leaf_tex.into_iter().map(|i| images.add(i)).collect();
    let tints =
        [Vec3::new(1.0, 1.0, 1.0), Vec3::new(1.1, 1.08, 0.95), Vec3::new(0.88, 0.92, 1.05), Vec3::new(1.2, 1.15, 0.9)];
    // Spruce needles a little darker and bluer than the painted texture (Engelmann / blue spruce).
    let spray_mats: Vec<_> =
        (0..4).map(|k| card_mat(materials, spray_tex[k % 3].clone(), tints[k] * Vec3::new(0.72, 0.76, 0.86))).collect();
    let leaf_mats: Vec<_> = (0..3).map(|k| card_mat(materials, leaf_tex[k % 2].clone(), tints[k])).collect();
    let bark_mat = |m: &mut Assets<StandardMaterial>, tex: Handle<Image>| {
        m.add(StandardMaterial {
            base_color_texture: Some(tex),
            perceptual_roughness: 0.9,
            reflectance: 0.25,
            uv_transform: bevy::math::Affine2::from_scale(Vec2::new(2.0, 10.0)),
            ..default()
        })
    };
    let bark_image = images.add(b.bark_tex);
    let bark = bark_mat(materials, bark_image.clone());
    let aspen_bark = bark_mat(materials, images.add(b.aspen_bark_tex));
    // Dead wood is silver-grey, bleached by sun and snow.
    let snag_bark = materials.add(StandardMaterial {
        base_color: Color::linear_rgb(0.34, 0.32, 0.30),
        base_color_texture: Some(bark_image),
        perceptual_roughness: 0.95,
        reflectance: 0.2,
        uv_transform: bevy::math::Affine2::from_scale(Vec2::new(2.0, 10.0)),
        ..default()
    });

    // Boulders.
    let granite = images.add(b.granite_tex);
    let granite_normal = images.add(b.granite_normal);
    let rock_mats: Vec<_> = [1.0f32, 0.85, 1.12]
        .iter()
        .map(|&k| {
            materials.add(StandardMaterial {
                base_color: Color::linear_rgb(k, k, k * 0.98),
                base_color_texture: Some(granite.clone()),
                normal_map_texture: Some(granite_normal.clone()),
                perceptual_roughness: 0.82,
                reflectance: 0.3,
                ..default()
            })
        })
        .collect();
    let boulder_meshes: Vec<_> = b.boulder_meshes.into_iter().map(|m| meshes.add(m)).collect();
    let cobble_meshes: Vec<_> = b.cobble_meshes.into_iter().map(|m| meshes.add(m)).collect();
    for (k, tf) in &b.boulders {
        // Cobbles and the small pieces round a boulder are the cheap meshes.
        let mesh = if *k >= 1000 {
            &cobble_meshes[k % cobble_meshes.len()]
        } else {
            &boulder_meshes[k % boulder_meshes.len()]
        };
        commands.spawn(rt(mesh.clone(), rock_mats[k % rock_mats.len()].clone(), *tf));
    }
    info!("placed {} boulders", b.boulders.len());
    // The ray tracer sees the reduced trees' stand-ins; it keeps the reduced trees to match.
    let impostors = b.impostors.take().filter(|_| !raytracing).map(|bake| bake.upload(images, meshes));

    VegetationHandles {
        spruce_gen: b.spruce_gen.into_iter().map(|(w, f)| (meshes.add(w), meshes.add(f))).collect(),
        aspen_gen: b.aspen_gen.into_iter().map(|(w, f)| (meshes.add(w), meshes.add(f))).collect(),
        spruce_mid: b.spruce_mid.into_iter().map(|(w, f)| (meshes.add(w), meshes.add(f))).collect(),
        snag_gen: b.snag_gen.into_iter().map(|(w, f)| (meshes.add(w), meshes.add(f))).collect(),
        snag_mid: b.snag_mid.into_iter().map(|(w, f)| (meshes.add(w), meshes.add(f))).collect(),
        sapling_gen: b.sapling_gen.into_iter().map(|(w, f)| (meshes.add(w), meshes.add(f))).collect(),
        shrub_gen: b.shrub_gen.into_iter().map(|(w, f)| (meshes.add(w), meshes.add(f))).collect(),
        aspen_mid: b.aspen_mid.into_iter().map(|(w, f)| (meshes.add(w), meshes.add(f))).collect(),
        spruce_solid: b.spruce_solid.into_iter().map(|m| meshes.add(m)).collect(),
        aspen_solid: b.aspen_solid.into_iter().map(|m| meshes.add(m)).collect(),
        aspen_trunk: meshes.add(b.aspen_trunk),
        spruce_proxy: meshes.add(b.spruce_proxy),
        spruce_solid_mats,
        spruce_proxy_mats,
        aspen_solid_mats,
        aspen_proxy_mats,
        spray_mats,
        leaf_mats,
        spray_cards: Vec::new(),
        leaf_cards: Vec::new(),
        impostors,
        spruce_impostors: Vec::new(),
        aspen_impostors: Vec::new(),
        distant_tiles,
        spruce_distant_mat,
        aspen_distant_mat,
        raytracing,
        bark,
        aspen_bark,
        snag_bark,
    }
}

/// Where each version of a tree is drawn (metres from the camera): the full tree, its picture
/// ([`impostor`], or the reduced tree), and a solid crown. They hand over without a fade: a cross-fade is dithered, and the temporal
/// accumulation turns that into a see-through tree. Past [`FAR_TILES`] a tile's crowns are one
/// merged mesh ([`VegetationBuild::merge_distant`]), so the solid crown has no far end of its own.
pub fn tree_ranges() -> [bevy::camera::visibility::VisibilityRange; 3] {
    use bevy::camera::visibility::VisibilityRange as R;
    [R::abrupt(0.0, 90.0), R::abrupt(90.0, 700.0), R::abrupt(700.0, 1.0e7)]
}

/// The forest's tiles: a tree's entities exist only in the tiles near a camera.
pub const FOREST_TILES: TileGrid = TileGrid { size: 250.0 };
/// A tile's trees are drawn as merged distant crowns once every camera is this far from its centre
/// (m, on the ground): its nearest tree is then at least 1000 m away, where the trees were cones.
pub const FAR_TILES: f32 = 1000.0 + 177.0;
/// The full and reduced trees are streamed in within this of a tile's centre (their range ends at
/// 700 m, and a tile's corner is 177 m from its centre), and out beyond the second.
pub const DETAIL_STREAM: (f32, f32) = (950.0, 1150.0);
/// The solid crowns are streamed within this, and drawn up to [`FAR_TILES`].
pub const FAR_STREAM: (f32, f32) = (1300.0, 1500.0);
/// Saplings and shrubs (drawn to 220 m) by smaller tiles.
pub const UNDERGROWTH_TILES: TileGrid = TileGrid { size: 100.0 };
pub const UNDERGROWTH_STREAM: (f32, f32) = (320.0, 450.0);

impl VegetationHandles {
    /// The needles' and leaves' card materials, and the impostors' in the same shades, from their
    /// standard ones: before any tree is spawned.
    pub fn make_cards(
        &mut self,
        standard: &Assets<StandardMaterial>,
        cards: &mut Assets<CardMaterial>,
        impostors: &mut Assets<ImpostorMaterial>,
    ) {
        let mut convert = |from: &[Handle<StandardMaterial>]| {
            from.iter().map(|h| cards.add(card(standard.get(h).cloned().unwrap_or_default()))).collect()
        };
        self.spray_cards = convert(&self.spray_mats);
        self.leaf_cards = convert(&self.leaf_mats);
        if let Some(handles) = &self.impostors {
            let mut convert = |from: &[Handle<StandardMaterial>]| {
                from.iter()
                    .map(|h| impostors.add(handles.material(&standard.get(h).cloned().unwrap_or_default())))
                    .collect()
            };
            self.spruce_impostors = convert(&self.spray_mats);
            self.aspen_impostors = convert(&self.leaf_mats);
        }
    }

    /// The materials of everything the crowns put into the ray-traced scene.
    pub fn ray_traced_materials(&self) -> Vec<Handle<StandardMaterial>> {
        self.spruce_proxy_mats.iter().chain(&self.aspen_proxy_mats).cloned().collect()
    }

    /// Whether the trees put stand-ins into the ray-traced scene.
    pub fn raytracing(&self) -> bool {
        self.raytracing
    }
}

/// Which of a tree's entities to spawn.
#[derive(Clone, Copy, Debug, Default)]
pub struct TreeParts {
    /// The full and the reduced tree (near and middle distance).
    pub detail: bool,
    /// The solid crown (far).
    pub far: bool,
    /// What the ray tracer sees: the crown's stand-in, and the branches near the field.
    pub ray_traced: bool,
}

/// Whether tree (or plant) `i` is kept: `SIM001_TREE_FRAC` (or `SIM001_PLANT_FRAC`) keeps a share,
/// for timing.
fn kept(i: usize, var: &str, k: u32) -> bool {
    let keep = std::env::var(var).ok().and_then(|v| v.parse::<f32>().ok()).unwrap_or(1.0);
    rnd(i as u32, k) <= keep
}

/// Where a tree's meshes go: the generated tree (`grown`), the solid crown (`crown`) and an
/// aspen's trunk below its crown (`trunk`).
struct Pose {
    grown: Transform,
    crown: Transform,
    trunk: Transform,
}

fn pose(i: usize, t: &terrain::Tree) -> Pose {
    let h = t.height;
    let yaw = Quat::from_rotation_y(rnd(i as u32, 7) * TAU);
    let tilt =
        Quat::from_rotation_x((rnd(i as u32, 8) - 0.5) * 0.06) * Quat::from_rotation_z((rnd(i as u32, 9) - 0.5) * 0.06);
    let base = t.pos - Vec3::Y * 0.3;
    if t.conifer && t.dead {
        let grown = Transform::from_translation(base).with_rotation(tilt * yaw).with_scale(Vec3::splat(h / SPRUCE_REF));
        return Pose { grown, crown: grown, trunk: grown };
    }
    if t.conifer {
        // Narrow spires, as subalpine fir and Engelmann spruce grow where the snow is deep.
        let w = h * (0.55 + 0.3 * rnd(i as u32, 11));
        let k = h / SPRUCE_REF;
        let grown =
            Transform::from_translation(base).with_rotation(tilt * yaw).with_scale(Vec3::new(k * w / h, k, k * w / h));
        let crown = Transform::from_translation(base).with_rotation(tilt * yaw).with_scale(Vec3::new(w, h, w));
        return Pose { grown, crown, trunk: crown };
    }
    let h = h * 0.8;
    let grown = Transform::from_translation(base).with_rotation(tilt * yaw).with_scale(Vec3::splat(h / ASPEN_REF));
    let trunk = Transform::from_translation(base).with_rotation(tilt * yaw).with_scale(Vec3::splat(h));
    let crown = Transform::from_translation(base + Vec3::Y * h * 0.68).with_rotation(yaw).with_scale(Vec3::new(
        h * 0.36,
        h * 0.5,
        h * 0.36,
    ));
    Pose { grown, crown, trunk }
}

impl VegetationBuild {
    /// Bakes the distant forest into one spruce and one aspen mesh for each of its tiles
    /// ([`FOREST_TILES`]), each tree's shade in its vertices. Off the main thread, with the trees.
    pub fn merge_distant(&mut self, trees: &[terrain::Tree]) {
        let linear = |(r, g, b): (f32, f32, f32)| LinearRgba::rgb(r, g, b);
        let tiles = FOREST_TILES.bucket(trees.iter().map(|t| t.pos));
        let mut out: Vec<_> = tiles
            .into_iter()
            .map(|(key, items)| {
                let kept = || items.iter().map(|&i| i as usize).filter(|&i| kept(i, "SIM001_TREE_FRAC", 99));
                let spruce = crate::scatter::merge(kept().filter(|&i| trees[i].conifer && !trees[i].dead).map(|i| {
                    (
                        &self.spruce_distant,
                        pose(i, &trees[i]).crown,
                        linear(spruce_shades()[trees[i].shade as usize % 4]),
                    )
                }));
                let aspen = crate::scatter::merge(kept().filter(|&i| !trees[i].conifer && in_leaf()).map(|i| {
                    (&self.aspen_distant, pose(i, &trees[i]).crown, linear(ASPEN_SHADES[trees[i].shade as usize % 3]))
                }));
                (key, spruce, aspen)
            })
            .collect();
        out.sort_by_key(|(k, _, _)| (k.x, k.y));
        self.distant_tiles = out;
    }
}

/// Spawns `parts` of tree `i`: the full and reduced tree with their wood and cards, the solid
/// crown, and what the ray tracer sees.
pub fn spawn_tree(s: &mut impl Spawner, v: &VegetationHandles, i: usize, t: &terrain::Tree, parts: TreeParts) {
    use bevy::light::NotShadowCaster;
    use bevy::solari::prelude::RaytracingMesh3d;
    if !kept(i, "SIM001_TREE_FRAC", 99) {
        return;
    }
    // The full trees are 6-20k triangles each and every camera draws them, so they stop at 90 m;
    // the tree's picture (`impostor`, or a reduced tree of a few hundred triangles in the ray-traced
    // view and for a snag) carries on to 700 m, then a solid crown.
    let [near, mid, far] = tree_ranges();
    // The sun's shadow maps reach 150 m (Bevy's cascades): only the full trees cast into them (a
    // caster beyond them is still checked against each cascade every frame). Between 90 and 150 m
    // a tree's shadow is a few pixels, under the crowns of its neighbours.
    // Branch shadows only matter close to where the aircraft flies; the proxies carry the
    // crowns' shadows everywhere. SIM001_PROXY=0 leaves the crowns out of the ray-traced scene.
    let rt_wood = parts.ray_traced && Vec2::new(t.pos.x, t.pos.z).length() < RT_WOOD_RADIUS;
    let proxies = parts.ray_traced && std::env::var("SIM001_PROXY").map_or(true, |v| v != "0");
    let Pose { grown, crown, trunk } = pose(i, t);
    let shade = t.shade as usize;
    let (grown_set, mid_set, bark, cards) = if t.conifer && t.dead {
        (&v.snag_gen, &v.snag_mid, &v.snag_bark, &v.spray_cards[shade % 4])
    } else if t.conifer {
        (&v.spruce_gen, &v.spruce_mid, &v.bark, &v.spray_cards[shade % 4])
    } else {
        (&v.aspen_gen, &v.aspen_mid, &v.aspen_bark, &v.leaf_cards[shade % 3])
    };
    let (wood, foliage) = &grown_set[i % grown_set.len()];
    if rt_wood {
        s.put((RaytracingMesh3d(wood.clone()), MeshMaterial3d(bark.clone()), grown));
    }
    if parts.detail {
        let (mid_wood, mid_foliage) = &mid_set[i % mid_set.len()];
        // A bare aspen in winter: its wood, no leaves.
        let leaves = t.conifer || in_leaf();
        s.put((Mesh3d(wood.clone()), MeshMaterial3d(bark.clone()), grown, near.clone()));
        if leaves {
            s.put((Mesh3d(foliage.clone()), MeshMaterial3d(cards.clone()), grown, near.clone()));
        }
        // The middle distance: the tree's picture, or (a snag, or without pictures) the reduced tree.
        let picture = v.impostors.as_ref().filter(|_| !t.dead).map(|h| {
            if t.conifer {
                (&h.quads[i % v.spruce_gen.len()], &v.spruce_impostors[shade % 4])
            } else {
                (&h.quads[v.spruce_gen.len() + i % v.aspen_gen.len()], &v.aspen_impostors[shade % 3])
            }
        });
        if let Some((quad, mat)) = picture {
            s.put((Mesh3d(quad.clone()), MeshMaterial3d(mat.clone()), grown, mid.clone(), NotShadowCaster));
        } else {
            s.put((Mesh3d(mid_wood.clone()), MeshMaterial3d(bark.clone()), grown, mid.clone(), NotShadowCaster));
            if leaves {
                s.put((
                    Mesh3d(mid_foliage.clone()),
                    MeshMaterial3d(cards.clone()),
                    grown,
                    mid.clone(),
                    NotShadowCaster,
                ));
            }
        }
    }
    // A snag has nothing out past the middle distance (a few pixels).
    if t.conifer && t.dead {
        return;
    }
    if t.conifer {
        let solid_mat = &v.spruce_solid_mats[shade % 4];
        if parts.far {
            s.put((
                Mesh3d(v.spruce_solid[i % v.spruce_solid.len()].clone()),
                MeshMaterial3d(solid_mat.clone()),
                crown,
                far,
                NotShadowCaster,
            ));
        }
        // The ray tracer's stand-in for the needle mass: a smooth cone a bit inside the crown.
        if proxies {
            let proxy = crown.with_scale(crown.scale * Vec3::new(0.62, 0.92, 0.62));
            s.put((
                RaytracingMesh3d(v.spruce_proxy.clone()),
                MeshMaterial3d(v.spruce_proxy_mats[shade % 4].clone()),
                proxy,
            ));
        }
    } else {
        let solid = v.aspen_solid[i % v.aspen_solid.len()].clone();
        if parts.far {
            s.put((
                Mesh3d(v.aspen_trunk.clone()),
                MeshMaterial3d(v.aspen_bark.clone()),
                trunk,
                far.clone(),
                NotShadowCaster,
            ));
        }
        if parts.far && in_leaf() {
            s.put((
                Mesh3d(solid.clone()),
                MeshMaterial3d(v.aspen_solid_mats[shade % 3].clone()),
                crown,
                far,
                NotShadowCaster,
            ));
        }
        if proxies {
            let proxy = crown.with_scale(crown.scale * 0.75);
            s.put((RaytracingMesh3d(solid), MeshMaterial3d(v.aspen_proxy_mats[shade % 3].clone()), proxy));
        }
    }
}

/// Spawns one sapling or shrub: raster only, drawn out to a couple of hundred metres.
pub fn spawn_plant(s: &mut impl Spawner, v: &VegetationHandles, i: usize, p: &terrain::Plant) {
    use bevy::camera::visibility::VisibilityRange;
    if !kept(i, "SIM001_PLANT_FRAC", 98) {
        return;
    }
    // Shrubs are under the snow in winter.
    if p.kind == terrain::PlantKind::Shrub && !in_leaf() {
        return;
    }
    let yaw = Quat::from_rotation_y(rnd(i as u32, 17) * TAU);
    let tilt = Quat::from_rotation_x((rnd(i as u32, 18) - 0.5) * 0.12)
        * Quat::from_rotation_z((rnd(i as u32, 19) - 0.5) * 0.12);
    let base = p.pos - Vec3::Y * 0.1;
    let shade = p.shade as usize;
    let (wood, cards) = match p.kind {
        terrain::PlantKind::Sapling => &v.sapling_gen[i % v.sapling_gen.len()],
        terrain::PlantKind::Shrub => &v.shrub_gen[i % v.shrub_gen.len()],
    };
    let (reference, reach) = match p.kind {
        terrain::PlantKind::Sapling => (SAPLING_REF, 220.0),
        terrain::PlantKind::Shrub => (SHRUB_REF, 160.0),
    };
    let tf = Transform::from_translation(base).with_rotation(tilt * yaw).with_scale(Vec3::splat(p.height / reference));
    let range = VisibilityRange::abrupt(0.0, reach);
    let (wood_mat, card_mat) = match p.kind {
        terrain::PlantKind::Sapling => (v.bark.clone(), v.spray_cards[shade % 4].clone()),
        terrain::PlantKind::Shrub => (v.aspen_bark.clone(), v.leaf_cards[shade % 3].clone()),
    };
    s.put((Mesh3d(wood.clone()), MeshMaterial3d(wood_mat), tf, range.clone()));
    s.put((Mesh3d(cards.clone()), MeshMaterial3d(card_mat), tf, range));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// No erratic lies in the town's churchyard, its streets or its houses.
    #[test]
    fn no_boulder_lies_in_the_churchyard_or_the_streets() {
        let v = visualization_world::village::village().unwrap();
        let yard = v.churchyard.area;
        assert!(in_town(yard.centre.x, yard.centre.y, 2.0));
        let corner = yard.corners()[0];
        assert!(in_town(corner.x, corner.y, 2.0), "a boulder reaching into the churchyard");
        let street = v.streets[0].0.lerp(v.streets[0].1, 0.5);
        assert!(in_town(street.x, street.y, 1.0));
        assert!(!in_town(0.0, -900.0, 3.0), "out in the valley");
    }

    /// The leaves' glow stands in for light the ray tracer's solid crowns block; the rasterized
    /// view has none of that problem, and a glow there only blows the trees out white.
    #[test]
    fn leaves_glow_only_in_the_ray_traced_view() {
        assert_eq!(leaf_glow(false, None), 0.0);
        assert_eq!(leaf_glow(true, None), LEAF_GLOW);
        assert_eq!(leaf_glow(false, Some(900.0)), 900.0, "an override still works");
        let mut meshes = Assets::<Mesh>::default();
        let mut materials = Assets::<StandardMaterial>::default();
        let mut images = Assets::<Image>::default();
        let mut world = World::new();
        let mut queue = bevy::ecs::world::CommandQueue::default();
        let mut commands = Commands::new(&mut queue, &world);
        let handles =
            upload_vegetation(build_vegetation(|_| {}), false, &mut commands, &mut meshes, &mut materials, &mut images);
        queue.apply(&mut world);
        for h in handles.leaf_mats.iter().chain(&handles.spray_mats) {
            assert_eq!(materials.get(h).unwrap().emissive, LinearRgba::BLACK, "a raster leaf glows");
        }
    }

    /// The ray tracer treats a glowing mesh in its scene as a light and spends the sun's samples
    /// on it, which darkens everything else: so nothing the crowns put in the ray-traced scene
    /// may glow. (The glow that stands for light through leaves is on the drawn crowns only.)
    #[test]
    fn what_the_ray_tracer_sees_of_a_tree_does_not_glow() {
        let mut meshes = Assets::<Mesh>::default();
        let mut materials = Assets::<StandardMaterial>::default();
        let mut images = Assets::<Image>::default();
        let mut commands_world = World::new();
        let mut queue = bevy::ecs::world::CommandQueue::default();
        let mut commands = Commands::new(&mut queue, &commands_world);
        let handles =
            upload_vegetation(build_vegetation(|_| {}), true, &mut commands, &mut meshes, &mut materials, &mut images);
        queue.apply(&mut commands_world);
        let ray_traced = handles.ray_traced_materials();
        assert!(!ray_traced.is_empty());
        for h in ray_traced {
            let m = materials.get(&h).expect("a material");
            assert_eq!(m.emissive, LinearRgba::BLACK, "a ray-traced crown glows");
        }
        // And the drawn crowns do glow: that is the light through the leaves.
        let drawn = materials.get(&handles.leaf_mats[0]).expect("leaf");
        assert!(drawn.emissive.green > 0.0, "the leaves let no light through");
    }

    /// Each version of a tree takes over where the one before it leaves off, with no band in
    /// which both are drawn (a cross-fade is dithered, and the temporal accumulation turns that
    /// into a see-through tree).
    #[test]
    fn the_tree_versions_hand_over_without_a_cross_fade() {
        let ranges = tree_ranges();
        assert_eq!(ranges.len(), 3, "full, mid, far (the distant crowns are merged by tile)");
        assert_eq!(ranges[0].start_margin.start, 0.0);
        for pair in ranges.windows(2) {
            assert_eq!(pair[0].end_margin.end, pair[1].start_margin.start, "no gap or overlap");
        }
        for r in &ranges {
            assert!(r.is_abrupt(), "{:?} fades", (&r.start_margin, &r.end_margin));
        }
        assert!(
            ranges[0].end_margin.end >= 80.0 && ranges[0].end_margin.end <= 200.0,
            "the full tree is for the near range"
        );
        assert!(ranges[1].end_margin.end > 400.0, "the mid tree reaches well out");
        // A tile's merged crowns take over only when its nearest tree is as far as the distant
        // cones began, and the streamed layers are in place before they are drawn.
        assert!(FAR_TILES - FOREST_TILES.half_diagonal() >= 1000.0 - 0.5);
        assert!(FAR_STREAM.0 > FAR_TILES && FAR_STREAM.1 > FAR_STREAM.0);
        assert!(DETAIL_STREAM.0 - FOREST_TILES.half_diagonal() >= ranges[1].end_margin.end);
    }
}
