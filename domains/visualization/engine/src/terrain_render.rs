//! Chunked terrain with baked, per-chunk surface textures.
//!
//! Solari only ray traces `StandardMaterial` with a single UV set, so material blending
//! (grass, mown field, dirt, forest floor, rock, snow, shore) is baked into one colour
//! texture per chunk. Chunks near the field get dense geometry and ~14 cm texels; chunks
//! toward the horizon get coarser ones. Skirts hide cracks between LOD levels.

use crate::model::rt;
use crate::terrain::{self, fbm, gradient_noise};
use bevy::asset::RenderAssetUsages;
use bevy::image::{ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor};
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};

const CHUNKS: i32 = 9; // odd, so the field sits in the middle of the centre chunk
/// Mesh cells and texture size per ring (Chebyshev distance from the centre chunk).
/// Each ring's count divides the next-inner ring's, so shared chunk edges line up vertex
/// for vertex and can be stitched watertight (no skirts, which the ray tracer would see).
const RING_CELLS: [usize; 5] = [384, 192, 192, 96, 96];
const RING_TEX: [u32; 5] = [4096, 2048, 1024, 512, 512];
/// Normal map size per ring, for the relief finer than the mesh (`relief`): 56 cm texels near
/// the field, 1.1 m on the far mountains.
const RING_RELIEF: [u32; 5] = [1024, 1024, 1024, 512, 512];

/// A chunk of terrain, built in the background.
pub struct Chunk {
    /// The ground, with its colour baked on from above.
    pub mesh: Mesh,
    pub color: Image,
    /// The relief finer than the mesh (none at a real place, whose lidar heights are the relief).
    pub relief: Option<Image>,
    /// Its faces steeper than 60°, drawn as rock that runs up the face (see `cliff`).
    pub cliffs: Option<Mesh>,
    /// The warm light of the village's lamps and windows on it at dusk, where any falls (`glow`).
    pub glow: Option<Image>,
    /// In winter, what kind of snow lies where, for its close-up detail (`snow`).
    pub surface: Option<crate::snow::Surface>,
}

/// Worker threads for world generation: leave headroom so the app keeps rendering.
pub fn worker_threads() -> usize {
    std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4).saturating_sub(3).max(2)
}

/// Lower the calling thread's scheduling priority (macOS "utility" QoS), so the main and
/// render threads stay responsive while the world is generated.
pub fn background_priority() {
    #[cfg(target_os = "macos")]
    // SAFETY: plain syscall wrapper that only affects the calling thread.
    unsafe {
        libc::pthread_set_qos_class_self_np(libc::qos_class_t::QOS_CLASS_UTILITY, 0);
    }
}

fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn mix(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t]
}

fn scale(a: [f32; 3], k: f32) -> [f32; 3] {
    [a[0] * k, a[1] * k, a[2] * k]
}

fn seg_dist(p: Vec2, a: Vec2, b: Vec2) -> f32 {
    let ab = b - a;
    let t = ((p - a).dot(ab) / ab.length_squared()).clamp(0.0, 1.0);
    p.distance(a + ab * t)
}

// Slowly varying surface fields (indices into a [f32; NF] array). They are evaluated on a
// coarse grid (~1 m near the field) and interpolated; only fine detail runs per texel.
const F_SLOPE: usize = 0;
const F_H: usize = 1;
const F_N1: usize = 2;
const F_N2: usize = 3;
const F_FIELD: usize = 4;
const F_FOREST: usize = 5;
const F_MOSS: usize = 6;
const F_DRIFT: usize = 7;
const F_KIND: usize = 8;
const F_LAKE: usize = 9;
const F_ROCK: usize = 10;
const F_ROCK_TONE: usize = 11;
const F_STRATA: usize = 12;
const F_SNOW: usize = 13;
const F_CANOPY: usize = 14;
const F_DOWN_X: usize = 15;
const F_DOWN_Z: usize = 16;
/// How far from the stream's water's edge (m; past `STREAM_FAR`, or no stream near), and its
/// water's level there.
const F_STREAM: usize = 17;
const F_STREAM_LEVEL: usize = 18;
const NF: usize = 19;
const STREAM_FAR: f32 = 8.0;

/// Which way is downhill at (x, z), on the ground, seen at the scale of a rock face (60 m), not
/// of every bump in it.
fn fall_line(x: f32, z: f32) -> Vec2 {
    let d = 30.0;
    let gx = terrain::ground_height(x + d, z) - terrain::ground_height(x - d, z);
    let gz = terrain::ground_height(x, z + d) - terrain::ground_height(x, z - d);
    -Vec2::new(gx, gz).normalize_or_zero()
}

fn coarse_fields(x: f32, z: f32, h: f32, n: Vec3) -> [f32; NF] {
    let mut f = [0.0f32; NF];
    let slope = 1.0 - n.y.clamp(0.0, 1.0);
    let r = (x * x + z * z).sqrt();
    f[F_SLOPE] = slope;
    f[F_H] = h;
    f[F_N1] = fbm(x / 70.0 + 7.0, z / 70.0 - 3.0, 4);
    f[F_N2] = fbm(x / 11.0, z / 11.0, 3);
    let field_edge = 205.0 + 15.0 * gradient_noise(x / 40.0, z / 40.0);
    if let Some(a) = terrain::arena() {
        // The lanes and clearings are the mown ground; the rest of the field is under the woods.
        let open = (a.open_distance)(x, z);
        f[F_FIELD] = 1.0 - smoothstep(-3.0, 3.0, open);
        f[F_FOREST] = smoothstep(0.0, 8.0, open) * (1.0 - smoothstep(a.radius + 400.0, a.radius + 700.0, r));
    } else {
        f[F_FIELD] = 1.0 - smoothstep(field_edge - 6.0, field_edge, r);
        f[F_FOREST] = if r > 140.0 {
            smoothstep(0.1, 0.6, terrain::forest_density(x, z)) * smoothstep(140.0, 180.0, r)
        } else {
            0.0
        };
    }
    f[F_CANOPY] = terrain::canopy(x, z);
    f[F_STREAM] = STREAM_FAR;
    if let Some((d, n)) = visualization_world::stream::stream().and_then(|s| s.nearest(Vec2::new(x, z))) {
        f[F_STREAM] = (d - n.half_width).min(STREAM_FAR);
        f[F_STREAM_LEVEL] = n.surface;
    }
    f[F_MOSS] = if f[F_FOREST] > 0.0 { smoothstep(0.55, 0.75, fbm(x / 6.0 + 9.0, z / 6.0, 3)) } else { 0.0 };
    f[F_DRIFT] = smoothstep(0.50, 0.75, fbm(x / 18.0 + 3.0, z / 18.0 - 8.0, 3));
    f[F_KIND] = fbm(x / 40.0 - 2.0, z / 40.0 + 5.0, 2);
    f[F_LAKE] = if terrain::lakes().iter().any(|&(c, r)| Vec2::new(x, z).distance(c) < r * 2.0) {
        terrain::lake_factor(x, z)
    } else {
        9.0
    };
    if slope > 0.2 || h > 140.0 {
        f[F_ROCK] = (smoothstep(0.30, 0.48, slope + 0.08 * gradient_noise(x / 25.0, z / 25.0))
            + smoothstep(180.0, 260.0, h + 30.0 * gradient_noise(x / 120.0, z / 120.0)))
        .clamp(0.0, 1.0);
        f[F_ROCK_TONE] = fbm(x / 60.0, z / 60.0, 3);
        f[F_STRATA] = 0.97 + 0.03 * (h * 0.12 + gradient_noise(x / 30.0, z / 30.0) * 4.0).sin();
        // Which way the face falls, for the gullies (see `gully`).
        let down = fall_line(x, z);
        f[F_DOWN_X] = down.x;
        f[F_DOWN_Z] = down.y;
    }
    if h > 230.0 {
        f[F_SNOW] = smoothstep(
            290.0,
            330.0,
            h + 45.0 * gradient_noise(x / 150.0, z / 150.0) + 12.0 * gradient_noise(x / 23.0, z / 23.0),
        ) * (1.0 - smoothstep(0.45, 0.65, slope));
    }
    f
}

/// How much of the ground under a crown is litter, given how wooded the place is (0 to 1).
fn litter_share(forest: f32) -> f32 {
    0.2 + 0.75 * forest.clamp(0.0, 1.0)
}

/// Gullies on a rock face at (x, z), falling along `down`: noise smeared down the fall line
/// (averaged along it), so dark runnels and pale ribs run down the face, as water and falling
/// stones cut them. About -0.5 to 0.5.
fn gully(x: f32, z: f32, down: Vec2) -> f32 {
    let down = down.normalize_or_zero();
    let mut g = 0.0;
    for k in 0..8 {
        let q = Vec2::new(x, z) + down * (k as f32 - 3.5) * 3.0;
        g += gradient_noise(q.x / 6.0, q.y / 6.0) + 0.6 * gradient_noise(q.x / 15.0 + 4.0, q.y / 15.0);
    }
    g / 8.0
}

/// The relief at (x, z) that the mesh is too coarse for (m, up from the mesh). Rock is broken
/// into crags and cut by runnels that run down the fall line (the grooves of the gullies that
/// streak its colour); snow fills them in. Soil has bumps of a few centimetres, which the mown
/// field hardly has.
fn relief(x: f32, z: f32, f: &[f32; NF]) -> f32 {
    let soil =
        0.05 * gradient_noise(x / 3.0 + 1.7, z / 3.0 - 4.1) * (1.0 + 2.0 * f[F_FOREST]) * (1.0 - 0.8 * f[F_FIELD]);
    let rock = f[F_ROCK] * (1.0 - 0.7 * f[F_SNOW]);
    if rock < 0.01 {
        return soil;
    }
    let down = Vec2::new(f[F_DOWN_X], f[F_DOWN_Z]);
    let crags = 1.0 * gradient_noise(x / 9.0 + 2.0, z / 9.0 - 6.0) + 0.35 * gradient_noise(x / 3.5, z / 3.5 + 8.0);
    let grooves = -2.4 * gully(x, z, down);
    soil + (crags + grooves - soil) * rock
}

/// The slope of `relief` at (x, z) with the fields `f`, over `step` metres.
fn relief_slope_with(x: f32, z: f32, step: f32, f: &[f32; NF]) -> Vec2 {
    let r = relief(x, z, f);
    Vec2::new(relief(x + step, z, f) - r, relief(x, z + step, f) - r) / step
}

/// The slope of the fine relief at (x, z) (rise per metre along x and z), over `step` metres.
pub fn relief_slope(x: f32, z: f32, step: f32) -> Vec2 {
    let f = coarse_fields(x, z, terrain::ground_height(x, z), terrain::ground_normal(x, z));
    relief_slope_with(x, z, step, &f)
}

/// A tangent-space normal map texel (x along +x, y along +z) for a relief rising at `slope`.
/// The chunk's u runs along +x and its v along +z, so the mesh's tangent is +x and its
/// bitangent +z; the third component is rebuilt from these two.
fn encode_normal(slope: Vec2) -> [u8; 2] {
    let n = Vec3::new(-slope.x, -slope.y, 1.0).normalize();
    [((n.x * 0.5 + 0.5) * 255.0).round() as u8, ((n.y * 0.5 + 0.5) * 255.0).round() as u8]
}

/// Per-texel detail on top of the interpolated coarse fields.
fn fine_color(x: f32, z: f32, f: &[f32; NF]) -> [f32; 3] {
    fine_color_at(x, z, f, 0.0)
}

/// A flower speckle's cell (m): seven to the metre.
const FLOWER_CELL: f32 = 1.0 / 7.0;

/// [`fine_color`] for a texel `texel` metres across. Where a texel is wider than a flower's cell,
/// one sample decides the whole texel: a single flower would be smeared over it into a pale blot
/// half a metre or more across (which reads as a disc lying on the grass close up), so there the
/// flowers only tint the meadow by how many of them the texel holds.
fn fine_color_at(x: f32, z: f32, f: &[f32; NF], texel: f32) -> [f32; 3] {
    // Grass: four-tone alpine meadow green (deep, lush, sunny yellow-green, dry) mixed at
    // several scales, plus per-texel blade noise.
    let deep = [0.020, 0.070, 0.009];
    let lush = [0.038, 0.118, 0.011];
    let sunny = [0.090, 0.142, 0.014];
    let dry = [0.105, 0.115, 0.032];
    let n3 = fbm(x / 3.3 + 5.0, z / 3.3, 2);
    let mut c = mix(deep, lush, smoothstep(0.30, 0.62, f[F_N1] * 0.7 + n3 * 0.3));
    c = mix(c, sunny, smoothstep(0.55, 0.80, f[F_N2]) * 0.75);
    c = mix(c, dry, smoothstep(0.66, 0.86, f[F_N1]) * 0.45);
    let blade = gradient_noise(x * 3.1, z * 3.1) * 0.5 + gradient_noise(x * 9.7, z * 9.7) * 0.5;
    c = scale(c, 0.86 + 0.22 * blade.abs().min(1.0) + 0.06 * blade);

    // Mown flying field: faint stripes along the runway (grass laid one way, then the other),
    // over the patches a real field has: darker and greener where it's wet, yellowed where it's
    // dry, bluish clover in drifts.
    let field = f[F_FIELD];
    if field > 0.0 {
        let tri = ((x / 6.0).rem_euclid(2.0) - 1.0).abs(); // 0..1 triangle wave across 12 m
        let stripe = smoothstep(0.35, 0.65, tri);
        let mut mown = [0.040, 0.112, 0.016];
        mown = mix(mown, [0.026, 0.094, 0.013], smoothstep(0.30, 0.62, f[F_KIND]) * 0.9);
        mown = mix(mown, [0.098, 0.118, 0.034], smoothstep(0.52, 0.80, f[F_N1]) * 0.85);
        mown = mix(mown, [0.034, 0.090, 0.032], smoothstep(0.55, 0.78, f[F_N2]) * 0.6);
        let mown = scale(mown, (0.975 + 0.05 * stripe) * (0.92 + 0.12 * blade.abs()));
        c = mix(c, mown, field);
    }

    // The woods: the gaps between the crowns are grassy, a little shaded; under each crown is
    // needle litter, brown, with patches of moss.
    let forest = f[F_FOREST];
    if forest > 0.0 {
        c = scale(c, 1.0 - 0.15 * forest);
    }
    if f[F_CANOPY] > 0.0 {
        // Thick in the woods; a lone tree in the meadow drops too little to bury the grass.
        let litter = mix([0.036, 0.026, 0.015], [0.034, 0.050, 0.016], f[F_MOSS] * 0.7);
        let litter = scale(litter, 0.85 + 0.3 * blade.abs());
        c = mix(c, litter, f[F_CANOPY] * litter_share(forest));
    }

    // Alpine flowers in meadow drifts (single-texel speckles read as flowers from the air).
    if (1.0 - field) * (1.0 - forest) > 0.2 {
        let drift = f[F_DRIFT] * (1.0 - field) * (1.0 - forest);
        let cell_x = (x * 7.0).floor() as i32;
        let cell_z = (z * 7.0).floor() as i32;
        let hsh = terrain::hash_pub(cell_x, cell_z);
        let odds = (0.03 + 0.16 * drift) * (1.0 - smoothstep(90.0, 150.0, f[F_H]));
        let blur = smoothstep(FLOWER_CELL * 1.2, FLOWER_CELL * 2.0, texel);
        // Their mean colour (mostly hawkweed, then daisies, then a few violets), by their share.
        c = mix(c, [0.55, 0.42, 0.22], 0.85 * odds * blur);
        if blur < 1.0 && hsh < odds {
            let pick = terrain::hash_pub(cell_x + 7, cell_z - 3) + (f[F_KIND] - 0.5) * 0.4;
            let flower = if pick < 0.45 {
                [0.70, 0.40, 0.02]
            } else if pick < 0.8 {
                [0.66, 0.66, 0.60]
            } else {
                [0.28, 0.08, 0.34]
            };
            c = mix(c, flower, 0.85 * (1.0 - blur));
        }
    }

    // Worn dirt (pilot box, path to the hangar, runway shoulders) and the lake shore:
    // only evaluated where they can appear.
    let p = Vec2::new(x, z);
    let near_field = terrain::alpine()
        && (p.distance(Vec2::new(terrain::pilot_pos().x, terrain::pilot_pos().z)) < 60.0
            || ((x - terrain::RUNWAY_CENTER.x).abs() < terrain::RUNWAY_HALF_WIDTH + 3.0
                && (z - terrain::RUNWAY_CENTER.y).abs() < terrain::RUNWAY_HALF_LENGTH + 3.0));
    if near_field || f[F_LAKE] < 1.4 {
        let wobble = gradient_noise(x * 0.9, z * 0.9) * 0.4;
        if near_field {
            let pilot = Vec2::new(terrain::pilot_pos().x, terrain::pilot_pos().z);
            let path = 1.0 - smoothstep(0.6, 1.1, seg_dist(p, pilot, Vec2::new(34.0, 36.0)) + wobble);
            let pad = 1.0 - smoothstep(2.5, 4.5, p.distance(pilot) + wobble * 2.0);
            let rx = (x - terrain::RUNWAY_CENTER.x).abs() - terrain::RUNWAY_HALF_WIDTH;
            let rz = (z - terrain::RUNWAY_CENTER.y).abs() - terrain::RUNWAY_HALF_LENGTH;
            let shoulder = if rz < 0.0 { 1.0 - smoothstep(0.0, 0.9, rx + wobble * 0.5) } else { 0.0 };
            let dirt = [0.110, 0.080, 0.050];
            let dirt_amt = path.max(pad).max(shoulder * 0.8) * (0.8 + 0.2 * blade);
            c = mix(c, scale(dirt, 0.9 + 0.2 * blade.abs()), dirt_amt.clamp(0.0, 1.0));
        }
        if f[F_LAKE] < 1.4 {
            // Sedge and moss down to the water, as at a mountain lake, and a dark wet margin
            // where the bank meets the water.
            let lush = 1.0 - smoothstep(1.02, 1.30, f[F_LAKE] + wobble * 0.03);
            c = mix(c, scale([0.070, 0.100, 0.020], 0.85 + 0.3 * blade.abs()), lush * 0.6);
            let above = f[F_H] - terrain::WATER_LEVEL;
            let wet = 1.0 - smoothstep(0.04, 0.30 + 0.1 * wobble, above);
            c = mix(c, scale([0.028, 0.030, 0.012], 0.8 + 0.4 * blade.abs()), wet);
        }
    }

    // The stream's banks: gravel and stones down to the water, dark and wet at its edge.
    if f[F_STREAM] < 3.0 {
        let wobble = gradient_noise(x * 0.7, z * 0.7) * 0.5;
        let cell = terrain::hash_pub((x * 4.0).floor() as i32, (z * 4.0).floor() as i32);
        let stone = scale(mix([0.13, 0.12, 0.10], [0.24, 0.22, 0.19], cell), 0.8 + 0.3 * blade.abs());
        let bank = 1.0 - smoothstep(1.0, 2.8, f[F_STREAM] + wobble);
        c = mix(c, stone, bank);
        let wet = 1.0 - smoothstep(0.05, 0.4, f[F_H] - f[F_STREAM_LEVEL]);
        c = mix(c, scale(stone, 0.4), wet * bank);
    }

    // A summer meadow under a high sun is a warm yellow-green, less saturated than paint: warm
    // the greens a little and pull them a little towards their grey.
    let lum = c[0] * 0.2126 + c[1] * 0.7152 + c[2] * 0.0722;
    c = mix([lum, lum, lum], [c[0] * 1.25, c[1], c[2] * 0.9], 0.88);
    // The ski run, mown (under the snow in winter), and the runs through the forest, rough meadow.
    c = crate::piste::paint_summer(c, x, z);
    if !crate::environment::winter() {
        c = crate::piste::runs::paint_summer(c, x, z);
    }
    // The loop over the meadows, mown, worn bare down its middle (under the snow in winter).
    if !crate::environment::winter() {
        c = crate::recreation::paint_summer(c, x, z);
    }

    // The village's asphalt streets and paved square, with gravel at their edges.
    let paved = visualization_world::village::paved(x, z);
    if paved > 0.0 {
        let tar = scale([0.055, 0.053, 0.050], 0.9 + 0.2 * blade.abs());
        let gravel = scale([0.15, 0.13, 0.10], 0.85 + 0.3 * blade.abs());
        c = mix(c, gravel, smoothstep(0.0, 0.4, paved));
        c = mix(c, tar, smoothstep(0.5, 1.0, paved));
    }
    // The railway's bed: grey gravel and cinders beside the ballast, oily and dark near it.
    let bed = visualization_world::railway::bed(x, z) * (1.0 - paved);
    if bed > 0.0 && !crate::environment::winter() {
        let cinders = scale([0.10, 0.095, 0.09], 0.8 + 0.4 * fbm(x / 0.6, z / 0.6, 2));
        c = mix(c, cinders, bed * 0.9);
    }
    // The town's footpaths: trodden gravel.
    let walk = walk(x, z, paved);
    if walk > 0.0 {
        let gravel = scale([0.17, 0.15, 0.12], 0.85 + 0.3 * blade.abs());
        c = mix(c, gravel, walk * 0.9);
    }

    // Rock on steep slopes and high ground, with strata; snow above, not on cliffs.
    if f[F_ROCK] > 0.0 {
        let g = gully(x, z, Vec2::new(f[F_DOWN_X], f[F_DOWN_Z]));
        let gully = (1.0 + 1.6 * g).clamp(0.45, 1.6);
        let rock_col = scale(mix([0.14, 0.13, 0.12], [0.20, 0.17, 0.14], f[F_ROCK_TONE]), f[F_STRATA] * gully);
        c = mix(c, rock_col, f[F_ROCK]);
    }
    if f[F_SNOW] > 0.0 {
        c = mix(c, [0.78, 0.80, 0.84], f[F_SNOW]);
    }
    if crate::environment::winter() {
        c = winter(c, x, z, f, paved, walk, blade);
    }
    c
}

/// How much of (x, z) is footpath, farm track, trail or the railway's path and yard, where `paved`
/// of it is street or square.
fn walk(x: f32, z: f32, paved: f32) -> f32 {
    let walk = visualization_world::village::path(x, z).max(visualization_world::farms::track(x, z)) * (1.0 - paved);
    let walk = walk.max(visualization_world::trails::path(x, z)).max(visualization_world::railway::path(x, z));
    walk.max(visualization_world::railway::yard(x, z) * 0.85)
}

/// How much of the ground has no snow on it (0 to 1): the cliffs, and some under the crowns.
fn bare(f: &[f32; NF]) -> f32 {
    let cliff = smoothstep(0.45, 0.62, f[F_SLOPE]) * f[F_ROCK];
    1.0 - (1.0 - cliff) * (1.0 - 0.35 * f[F_CANOPY])
}

/// The ground under snow: everywhere but the cliffs, thinner and greyer under the crowns (where
/// needles have dropped on it), drifted in the open, plowed to grey on the village's streets and
/// trodden down on its footpaths.
fn winter(c: [f32; 3], x: f32, z: f32, f: &[f32; NF], paved: f32, walk: f32, blade: f32) -> [f32; 3] {
    let drift = 0.94 + 0.06 * fbm(x / 9.0 + 4.0, z / 9.0 - 1.0, 3) + 0.02 * blade;
    let snow = scale([0.80, 0.82, 0.86], drift);
    let under = f[F_CANOPY];
    let snow = mix(snow, [0.50, 0.50, 0.50], under * 0.35);
    // In the thick woods of the ski mountain the snow lies deep in the spruce's shade, among their
    // trunks and the needles they drop: from the town the mountain is dark, its runs pale ribbons.
    let woods = (visualization_world::runs::woods(x, z) / 0.9).clamp(0.0, 1.0) * f[F_FOREST];
    let snow = mix(snow, [0.26, 0.28, 0.32], woods * 0.6);
    let c = mix(c, snow, 1.0 - bare(f));
    // The ski runs, groomed, and ski tracks under the lift.
    let c = crate::piste::paint_winter(c, x, z);
    let c = crate::piste::runs::paint_winter(c, x, z);
    // The cross-country trail and the sledging hill.
    let c = crate::recreation::paint_winter(c, x, z);
    // Ploughed streets: packed snow, worn to the dark wet road in the tyre tracks, slush at the kerbs.
    let c = crate::snow::street_snow(c, x, z, paved, blade);
    // Trodden snow: packed, greyer and a little brown with grit, in footprints.
    let trodden = scale([0.40, 0.39, 0.38], 0.85 + 0.2 * fbm(x / 0.8, z / 0.8, 2) + 0.1 * blade);
    mix(c, trodden, walk * 0.95)
}

/// Linear albedo of the ground at (x, z), given height and surface normal.
#[allow(dead_code)]
pub fn surface_color(x: f32, z: f32, h: f32, n: Vec3) -> [f32; 3] {
    fine_color(x, z, &coarse_fields(x, z, h, n))
}

/// A real place: the aerial photo, with fine noise so it doesn't look smeared up close.
fn bake_real(site: &crate::realsite::RealSite, x0: f32, z0: f32, size: f32, res: u32) -> Vec<[f32; 3]> {
    let res = res as usize;
    let mut out = vec![[0.0f32; 3]; res * res];
    let rows_per = res.div_ceil(worker_threads());
    std::thread::scope(|s| {
        for (t, chunk) in out.chunks_mut(rows_per * res).enumerate() {
            s.spawn(move || {
                background_priority();
                for (k, px) in chunk.iter_mut().enumerate() {
                    let (row, col) = (t * rows_per + k / res, k % res);
                    let x = x0 + (col as f32 + 0.5) / res as f32 * size;
                    let z = z0 + (row as f32 + 0.5) / res as f32 * size;
                    let c = site.color(x, z);
                    let grain =
                        0.92 + 0.10 * gradient_noise(x * 2.3, z * 2.3) + 0.05 * gradient_noise(x * 7.9, z * 7.9);
                    *px = c.map(|v| v * grain);
                }
            });
        }
    });
    out
}

/// Bakes one chunk's texture. Slow-varying fields are evaluated on a coarse grid (in
/// parallel) and interpolated; only the cheap detail runs per texel. Rows are baked in parallel.
fn bake_chunk(x0: f32, z0: f32, size: f32, res: u32) -> Vec<[f32; 3]> {
    if let Some(site) = terrain::real() {
        return bake_real(site, x0, z0, size, res);
    }
    let texel = size / res as f32;
    bake(x0, z0, size, res, [0.0; 3], move |x, z, f| fine_color_at(x, z, f, texel))
}

/// The glow texture's size: 56 cm texels, as fine as a pool of light needs.
const GLOW_TEX: u32 = 1024;

/// The warm light on one chunk's ground (its albedo times the light, for an emissive texture),
/// if any light falls on it (`glow`).
fn bake_glow(x0: f32, z0: f32, size: f32) -> Option<Vec<[f32; 3]>> {
    let lights = crate::glow::lights()?;
    let (min, max) = (Vec2::new(x0, z0), Vec2::new(x0 + size, z0 + size));
    if !lights.touches(min, max) {
        return None;
    }
    // Stored at 1/GLOW_HEADROOM, so that where lights overlap the texture does not clip.
    Some(bake(x0, z0, size, GLOW_TEX, [0.0; 3], |x, z, f| {
        let e = lights.at(Vec2::new(x, z));
        if e == [0.0; 3] {
            return e;
        }
        let a = fine_color_at(x, z, f, size / GLOW_TEX as f32);
        [0, 1, 2].map(|i| a[i] * e[i] / GLOW_HEADROOM)
    }))
}

/// How much brighter than the light under one lamp post the glow texture can hold.
const GLOW_HEADROOM: f32 = 2.0;

/// Bakes one chunk's relief into a normal map (see `relief`), over a texel.
fn bake_relief(x0: f32, z0: f32, size: f32, res: u32) -> Vec<[u8; 2]> {
    let step = size / res as f32;
    bake(x0, z0, size, res, [128; 2], |x, z, f| encode_normal(relief_slope_with(x, z, step, f)))
}

/// Bakes one chunk's snow: what kind lies where, and the snowcat's line across the runs (`snow`).
fn bake_surface(x0: f32, z0: f32, size: f32, res: u32) -> crate::snow::Surface {
    let mask = bake(x0, z0, size, res, crate::snow::Kind::default(), |x, z, f| {
        let paved = visualization_world::village::paved(x, z);
        crate::snow::kind(x, z, paved, walk(x, z, paved), bare(f))
    });
    // The snowcat's line across the runs, and how far from the middle of a street, per texel.
    let n = res as usize;
    let lines: Vec<(Option<f32>, f32)> = (0..n * n)
        .map(|k| {
            let (u, v) = ((k % n) as f32 + 0.5, (k / n) as f32 + 0.5);
            let (x, z) = (x0 + u * size / n as f32, z0 + v * size / n as f32);
            let street = visualization_world::village::street(x, z).min(crate::snow::NO_STREET);
            (crate::piste::groomed(x, z).map(|g| g.1), street)
        })
        .collect();
    let any = lines.iter().any(|l| l.0.is_some() || l.1 < crate::snow::NO_STREET);
    let line =
        any.then(|| crate::snow::line_image(&lines.iter().map(|l| [l.0.unwrap_or(0.0), l.1]).collect::<Vec<_>>(), res));
    crate::snow::Surface { mask: crate::snow::mask_image(&mask, res), line }
}

/// Bakes `texel(x, z, fields)` over a chunk, `res` texels square. Slow-varying fields are
/// evaluated on a coarse grid (in parallel) and interpolated; only the detail runs per texel.
/// Rows are baked in parallel.
fn bake<T: Copy + Send>(
    x0: f32,
    z0: f32,
    size: f32,
    res: u32,
    zero: T,
    texel: impl Fn(f32, f32, &[f32; NF]) -> T + Sync,
) -> Vec<T> {
    let g = (res / 8).max(16) as usize; // coarse grid cells
    let threads = worker_threads();
    let gw = g + 1;
    let mut coarse = vec![[0.0f32; NF]; gw * gw];
    let rows_per = gw.div_ceil(threads);
    std::thread::scope(|s| {
        for (t, rows) in coarse.chunks_mut(rows_per * gw).enumerate() {
            s.spawn(move || {
                background_priority();
                for (k, cell) in rows.iter_mut().enumerate() {
                    let (i, j) = (k % gw, t * rows_per + k / gw);
                    let x = x0 + size * i as f32 / g as f32;
                    let z = z0 + size * j as f32 / g as f32;
                    *cell = coarse_fields(x, z, terrain::ground_height(x, z), terrain::ground_normal(x, z));
                }
            });
        }
    });
    let res = res as usize;
    let mut out = vec![zero; res * res];
    let rows_per = res.div_ceil(threads);
    std::thread::scope(|s| {
        for (t, chunk) in out.chunks_mut(rows_per * res).enumerate() {
            let (coarse, texel) = (&coarse, &texel);
            s.spawn(move || {
                background_priority();
                let mut f = [0.0f32; NF];
                for (k, px) in chunk.iter_mut().enumerate() {
                    let row = t * rows_per + k / res;
                    let col = k % res;
                    let u = (col as f32 + 0.5) / res as f32;
                    let v = (row as f32 + 0.5) / res as f32;
                    let (gx, gz) = (u * g as f32, v * g as f32);
                    let (ix, iz) = ((gx as usize).min(g - 1), (gz as usize).min(g - 1));
                    let (fx, fz) = (gx - ix as f32, gz - iz as f32);
                    let (a, b, c, d) = (
                        &coarse[iz * gw + ix],
                        &coarse[iz * gw + ix + 1],
                        &coarse[(iz + 1) * gw + ix],
                        &coarse[(iz + 1) * gw + ix + 1],
                    );
                    for q in 0..NF {
                        f[q] = (a[q] * (1.0 - fx) + b[q] * fx) * (1.0 - fz) + (c[q] * (1.0 - fx) + d[q] * fx) * fz;
                    }
                    *px = texel(x0 + u * size, z0 + v * size, &f);
                }
            });
        }
    });
    out
}

/// A normal map from its texels, with a mip chain (linear, not sRGB: these are directions),
/// repeating or clamped at its edges.
pub(crate) fn normal_image(texels: Vec<[u8; 2]>, res: u32, repeat: bool) -> Image {
    let mut level = texels;
    let mut s = res as usize;
    let mut data = Vec::with_capacity(s * s * 2 * 4 / 3 + 16);
    let mut mips = 0;
    loop {
        for t in &level {
            data.extend_from_slice(t);
        }
        mips += 1;
        if s == 1 {
            break;
        }
        let ns = s / 2;
        let mut next = Vec::with_capacity(ns * ns);
        for y in 0..ns {
            for x in 0..ns {
                let mut acc = [0u32; 2];
                for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                    let p = level[(y * 2 + dy) * s + x * 2 + dx];
                    acc[0] += p[0] as u32;
                    acc[1] += p[1] as u32;
                }
                next.push([((acc[0] + 2) / 4) as u8, ((acc[1] + 2) / 4) as u8]);
            }
        }
        level = next;
        s = ns;
    }
    let mip0 = (res * res * 2) as usize;
    let mut image = Image::new(
        Extent3d { width: res, height: res, depth_or_array_layers: 1 },
        TextureDimension::D2,
        data[..mip0].to_vec(),
        TextureFormat::Rg8Unorm,
        RenderAssetUsages::default(),
    );
    image.data = Some(data);
    image.texture_descriptor.mip_level_count = mips;
    let edge = if repeat { ImageAddressMode::Repeat } else { ImageAddressMode::ClampToEdge };
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: edge,
        address_mode_v: edge,
        mag_filter: ImageFilterMode::Linear,
        min_filter: ImageFilterMode::Linear,
        mipmap_filter: ImageFilterMode::Linear,
        anisotropy_clamp: 16,
        ..ImageSamplerDescriptor::linear()
    });
    image
}

fn to_image(texels: Vec<[f32; 3]>, res: u32) -> Image {
    let to_srgb = |c: f32| {
        let c = c.clamp(0.0, 1.0);
        let s = if c <= 0.0031308 { c * 12.92 } else { 1.055 * c.powf(1.0 / 2.4) - 0.055 };
        (s * 255.0 + 0.5) as u8
    };
    let mut level = texels;
    let mut s = res as usize;
    let mut data = Vec::with_capacity(s * s * 4 * 4 / 3 + 16);
    let mut mips = 0;
    loop {
        for c in &level {
            data.extend_from_slice(&[to_srgb(c[0]), to_srgb(c[1]), to_srgb(c[2]), 255]);
        }
        mips += 1;
        if s == 1 {
            break;
        }
        let ns = s / 2;
        let mut next = Vec::with_capacity(ns * ns);
        for y in 0..ns {
            for x in 0..ns {
                let mut acc = [0.0f32; 3];
                for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                    let p = level[(y * 2 + dy) * s + x * 2 + dx];
                    for i in 0..3 {
                        acc[i] += p[i] * 0.25;
                    }
                }
                next.push(acc);
            }
        }
        level = next;
        s = ns;
    }
    let mip0 = (res * res * 4) as usize;
    let mut image = Image::new(
        Extent3d { width: res, height: res, depth_or_array_layers: 1 },
        TextureDimension::D2,
        data[..mip0].to_vec(),
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::default(),
    );
    image.data = Some(data);
    image.texture_descriptor.mip_level_count = mips;
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::ClampToEdge,
        address_mode_v: ImageAddressMode::ClampToEdge,
        mag_filter: ImageFilterMode::Linear,
        min_filter: ImageFilterMode::Linear,
        mipmap_filter: ImageFilterMode::Linear,
        anisotropy_clamp: 16,
        ..ImageSamplerDescriptor::linear()
    });
    image
}

/// Chunk mesh with analytic normals (seamless across chunks) and edge skirts.
/// Watertight chunk mesh. `neighbours` = cell counts of the chunks across the
/// [z0, z1, x0, x1] edges (0 = world edge). Where a neighbour is coarser, this chunk's extra
/// edge vertices are snapped onto the neighbour's straight edge, so there is no step for
/// the ray tracer to cast slivers of shadow from. Normals are analytic (seamless shading).
fn chunk_mesh(x0: f32, z0: f32, size: f32, cells: usize, neighbours: [usize; 4]) -> Mesh {
    let n = cells + 1;
    let cell = size / cells as f32;
    let mut pos = Vec::with_capacity(n * n);
    let mut nrm = Vec::with_capacity(n * n);
    let mut uv = Vec::with_capacity(n * n);
    let mut idx: Vec<u32> = Vec::with_capacity(cells * cells * 6);
    let e = (cell * 0.5).max(0.5);
    for j in 0..n {
        for i in 0..n {
            let (u, v) = (i as f32 / cells as f32, j as f32 / cells as f32);
            let (x, z) = (x0 + u * size, z0 + v * size);
            pos.push([x, terrain::ground_height(x, z), z]);
            let hx = terrain::ground_height(x + e, z) - terrain::ground_height(x - e, z);
            let hz = terrain::ground_height(x, z + e) - terrain::ground_height(x, z - e);
            nrm.push(Vec3::new(-hx, 2.0 * e, -hz).normalize().to_array());
            uv.push([u, v]);
        }
    }
    // Stitch edges that border a coarser chunk.
    let edges: [Vec<usize>; 4] = [
        (0..n).collect(),                          // z0 edge
        (0..n).map(|i| (n - 1) * n + i).collect(), // z1 edge
        (0..n).map(|j| j * n).collect(),           // x0 edge
        (0..n).map(|j| j * n + n - 1).collect(),   // x1 edge
    ];
    for (edge, &nb) in edges.iter().zip(neighbours.iter()) {
        if nb == 0 || nb >= cells {
            continue;
        }
        debug_assert_eq!(cells % nb, 0, "ring cell counts must divide evenly");
        let r = cells / nb;
        for k in 0..n {
            let m = k % r;
            if m == 0 {
                continue;
            }
            let (k0, k1) = (k - m, k - m + r);
            let t = m as f32 / r as f32;
            let (y0, y1) = (pos[edge[k0]][1], pos[edge[k1]][1]);
            pos[edge[k]][1] = y0 + (y1 - y0) * t;
        }
    }
    for j in 0..cells {
        for i in 0..cells {
            let a = (j * n + i) as u32;
            let b = a + 1;
            let c = a + n as u32;
            let d = c + 1;
            // Counter-clockwise seen from above (+Y).
            idx.extend_from_slice(&[a, c, b, b, c, d]);
        }
    }
    Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default())
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, pos)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, nrm)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uv)
        .with_inserted_indices(Indices::U32(idx))
        .with_generated_tangents()
        .expect("terrain tangents")
}

/// The coarse terrain the winter sun casts its long shadows from (`field::SUN_ONLY`): the whole
/// ground on a grid of this many metres, sunk this far below it so that it never shadows the ground
/// it stands for (the real ground then casts no shadow of its own).
const SUN_TERRAIN_CELL: f32 = 10.0;
const SUN_TERRAIN_SINK: f32 = 1.5;

/// The coarse terrain for the sun's shadow maps (background thread): a few hundred thousand
/// triangles for the whole valley, where the drawn terrain has millions; and the shade it casts.
pub fn sun_terrain() -> (Mesh, crate::shade::ShadeMap) {
    sun_terrain_lit_by(crate::field::sun_dir())
}

/// The coarse terrain and its shade, with the sun towards `sun`.
pub fn sun_terrain_lit_by(sun: Vec3) -> (Mesh, crate::shade::ShadeMap) {
    let half = terrain::half_size();
    let cells = (2.0 * half / SUN_TERRAIN_CELL).ceil() as usize;
    let n = cells + 1;
    let step = 2.0 * half / cells as f32;
    let mut heights = vec![0f32; n * n];
    let rows_per = n.div_ceil(worker_threads());
    std::thread::scope(|s| {
        for (t, rows) in heights.chunks_mut(rows_per * n).enumerate() {
            s.spawn(move || {
                for (k, h) in rows.iter_mut().enumerate() {
                    let (i, j) = (k % n, t * rows_per + k / n);
                    let (x, z) = (-half + i as f32 * step, -half + j as f32 * step);
                    *h = terrain::ground_height(x, z) - SUN_TERRAIN_SINK;
                }
            });
        }
    });
    let shade = crate::shade::ShadeMap::build(&heights, n, Vec2::splat(-half), step, sun);
    let at = |i: usize, j: usize| heights[j.min(n - 1) * n + i.min(n - 1)];
    let mut pos = Vec::with_capacity(n * n);
    let mut nrm = Vec::with_capacity(n * n);
    for j in 0..n {
        for i in 0..n {
            pos.push([-half + i as f32 * step, at(i, j), -half + j as f32 * step]);
            let hx = at(i + 1, j) - at(i.saturating_sub(1), j);
            let hz = at(i, j + 1) - at(i, j.saturating_sub(1));
            nrm.push(Vec3::new(-hx, 2.0 * step, -hz).normalize().to_array());
        }
    }
    // Ground in the shade of other ground casts nothing new: whatever its shadow falls on, the
    // ground that shades it shades too. Only the ground the sun reaches (the peaks and the slopes
    // facing it, most of a summer valley and a little of a winter one) is drawn into the maps.
    let in_shade = |k: usize| shade.top[k] - heights[k] > crate::shade::MARGIN;
    let mut idx: Vec<u32> = Vec::with_capacity(cells * cells * 6);
    for j in 0..cells {
        for i in 0..cells {
            let a = (j * n + i) as u32;
            let (b, c, d) = (a + 1, a + n as u32, a + n as u32 + 1);
            if [a, b, c, d].iter().all(|&k| in_shade(k as usize)) {
                continue;
            }
            idx.extend([a, c, b, b, c, d]);
        }
    }
    let mesh = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default())
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, pos)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, nrm)
        .with_inserted_indices(Indices::U32(idx));
    (mesh, shade)
}

/// CPU work for the whole terrain (background thread): chunk meshes and baked textures.
/// `progress(done, total)` is called after each chunk.
pub fn build_terrain(mut progress: impl FnMut(usize, usize)) -> Vec<Chunk> {
    let t0 = std::time::Instant::now();
    let size = 2.0 * terrain::half_size() / CHUNKS as f32;
    let half = CHUNKS / 2;
    let mut specs = Vec::new();
    for cj in -half..=half {
        for ci in -half..=half {
            let ring = (ci.abs().max(cj.abs()) as usize).min(4);
            let cells_at = |a: i32, b: i32| {
                if a.abs() > half || b.abs() > half { 0 } else { RING_CELLS[(a.abs().max(b.abs()) as usize).min(4)] }
            };
            let neighbours = [cells_at(ci, cj - 1), cells_at(ci, cj + 1), cells_at(ci - 1, cj), cells_at(ci + 1, cj)];
            specs.push((
                (ci as f32 - 0.5) * size,
                (cj as f32 - 0.5) * size,
                RING_CELLS[ring],
                RING_TEX[ring],
                neighbours,
                RING_RELIEF[ring],
                crate::snow::MASK_RES[ring],
            ));
        }
    }
    // Meshes in parallel (the texture bake below is itself multithreaded per chunk).
    let threads = worker_threads();
    let per = specs.len().div_ceil(threads);
    let chunk_meshes: Vec<Mesh> = std::thread::scope(|s| {
        let handles: Vec<_> = specs
            .chunks(per)
            .map(|group| {
                s.spawn(move || {
                    background_priority();
                    group
                        .iter()
                        .map(|&(x0, z0, cells, _, nb, _, _)| chunk_mesh(x0, z0, size, cells, nb))
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        handles.into_iter().flat_map(|h| h.join().unwrap()).collect()
    });
    let total = specs.len();
    let mut texels = 0u64;
    let (mut glows, mut glow_time) = (0, 0.0f32);
    let mut out = Vec::with_capacity(total);
    let snowy = crate::environment::winter() && terrain::real().is_none();
    for (k, (&(x0, z0, _, res, _, relief_res, mask_res), mesh)) in specs.iter().zip(chunk_meshes).enumerate() {
        let relief =
            terrain::real().is_none().then(|| normal_image(bake_relief(x0, z0, size, relief_res), relief_res, false));
        let (mesh, cliffs) = crate::cliff::split(&mesh);
        let t = std::time::Instant::now();
        let glow = bake_glow(x0, z0, size).map(|g| to_image(g, GLOW_TEX));
        glow_time += t.elapsed().as_secs_f32();
        glows += glow.is_some() as usize;
        let surface = snowy.then(|| bake_surface(x0, z0, size, mask_res));
        out.push(Chunk { mesh, color: to_image(bake_chunk(x0, z0, size, res), res), relief, cliffs, glow, surface });
        texels += res as u64 * res as u64;
        progress(k + 1, total);
    }
    info!("terrain: {total} chunks, {:.0} Mtexels baked in {:.1} s", texels as f64 / 1e6, t0.elapsed().as_secs_f32());
    if glows > 0 {
        info!("terrain: light on the snow of {glows} chunks baked in {glow_time:.1} s");
    }
    out
}

/// Main thread: add the baked chunks as assets and spawn them.
pub fn spawn_terrain_chunks(
    chunks: Vec<Chunk>,
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    images: &mut Assets<Image>,
    cliff: &mut Option<Handle<StandardMaterial>>,
    raytracing: bool,
) {
    for Chunk { mesh, color, relief, cliffs, glow, surface } in chunks {
        if let Some(cliffs) = cliffs {
            let rock = cliff
                .get_or_insert_with(|| {
                    materials.add(StandardMaterial {
                        base_color_texture: Some(images.add(crate::cliff::rock_texture())),
                        normal_map_texture: Some(images.add(crate::cliff::rock_normals())),
                        perceptual_roughness: 0.9,
                        reflectance: 0.3,
                        ..default()
                    })
                })
                .clone();
            commands.spawn(rt(meshes.add(cliffs), rock, Transform::IDENTITY));
        }
        let mat = materials.add(StandardMaterial {
            base_color_texture: Some(images.add(color)),
            normal_map_texture: relief.map(|r| images.add(r)),
            // The ray tracer lights the snow with the lamps themselves (`glow`).
            emissive: if glow.is_some() && !raytracing {
                LinearRgba::WHITE * crate::glow::GLOW * GLOW_HEADROOM
            } else {
                LinearRgba::BLACK
            },
            emissive_texture: glow.filter(|_| !raytracing).map(|g| images.add(g)),
            perceptual_roughness: 0.93,
            reflectance: 0.25,
            ..default()
        });
        let ground = commands.spawn(rt(meshes.add(mesh), mat, Transform::IDENTITY)).id();
        // In winter the snow's close-up detail (`snow`): not ray traced, as Solari draws only plain
        // standard materials.
        if let Some(surface) = surface.filter(|_| !raytracing) {
            commands.entity(ground).insert(crate::snow::SnowSurface {
                mask: images.add(surface.mask),
                line: surface.line.map(|l| images.add(l)),
            });
        }
        // The winter sun's shadows are cast by the coarse terrain (`sun_terrain`).
        if crate::field::long_shadows() {
            commands.entity(ground).insert(bevy::light::NotShadowCaster);
        }
    }
}

/// What grows at a spot: used to place 3D grass and flower cards near the camera.
pub struct Cover {
    /// Clumps per square metre.
    pub density: f32,
    /// Typical clump height (m).
    pub height: f32,
    /// 0..1 chance a clump is a flower clump.
    pub flowers: f32,
    /// Which flower: 0 white, 1 yellow, 2 purple.
    pub flower_kind: u32,
    /// 0 lush .. 1 dry.
    pub dry: f32,
}

pub fn ground_cover(x: f32, z: f32) -> Cover {
    let none = Cover { density: 0.0, height: 0.0, flowers: 0.0, flower_kind: 0, dry: 0.0 };
    if let Some(site) = terrain::real() {
        // Grass where the photo shows open ground: greener or drier like the photo.
        return match site.grass(x, z) {
            Some((amount, dry)) => {
                let kind = fbm(x / 40.0 - 2.0, z / 40.0 + 5.0, 2);
                Cover {
                    density: 10.0 * amount,
                    height: 0.12 + 0.18 * fbm(x / 9.0, z / 9.0, 2),
                    flowers: 0.05 * (1.0 - dry),
                    flower_kind: if kind < 0.5 { 0 } else { 1 },
                    dry,
                }
            }
            None => none,
        };
    }
    if terrain::is_runway(x, z) || crate::environment::winter() {
        return none;
    }
    // None on the village's streets and square, or inside its houses.
    if visualization_world::village::paved(x, z) > 0.3
        || visualization_world::village::path(x, z) > 0.3
        || visualization_world::village::indoors(x, z)
        || visualization_world::farms::track(x, z) > 0.6
        || visualization_world::trails::path(x, z) > 0.5
        || visualization_world::railway::bed(x, z) > 0.2
        || visualization_world::railway::path(x, z) > 0.3
        || visualization_world::railway::yard(x, z) > 0.3
    {
        return none;
    }
    let h = terrain::ground_height(x, z);
    // Grass grows to the water's edge.
    if h < terrain::WATER_LEVEL + 0.06 {
        return none;
    }
    let n = terrain::ground_normal(x, z);
    let slope = 1.0 - n.y;
    let r = (x * x + z * z).sqrt();
    let field_edge = 205.0 + 15.0 * gradient_noise(x / 40.0, z / 40.0);
    let field = 1.0 - smoothstep(field_edge - 6.0, field_edge, r);
    let forest = smoothstep(0.1, 0.6, terrain::forest_density(x, z)) * smoothstep(140.0, 180.0, r);
    let p = Vec2::new(x, z);
    let pilot = Vec2::new(terrain::pilot_pos().x, terrain::pilot_pos().z);
    let wobble = gradient_noise(x * 0.9, z * 0.9) * 0.4;
    let path = 1.0 - smoothstep(0.6, 1.1, seg_dist(p, pilot, Vec2::new(34.0, 36.0)) + wobble);
    let pad = 1.0 - smoothstep(2.5, 4.5, p.distance(pilot) + wobble * 2.0);
    let rock = smoothstep(0.30, 0.45, slope) + smoothstep(180.0, 240.0, h);
    // The loop over the meadows: worn bare down its middle, mown short either side.
    let (worn, mown) = crate::recreation::mown(x, z);
    let bare = path.max(pad).max(rock).max(worn).clamp(0.0, 1.0);
    let dryness = smoothstep(0.35, 0.75, fbm(x / 90.0 + 7.0, z / 90.0 - 3.0, 4));
    let meadow_h = 0.22 + 0.25 * fbm(x / 9.0, z / 9.0, 2);
    let height = meadow_h + (0.075 - meadow_h) * field.max(mown);
    // Grass grows in the light: in the gaps between the crowns, hardly under them.
    let density = (1.0 - bare) * (9.0 + 9.0 * field) * (1.0 - 0.25 * forest) * (1.0 - 0.9 * terrain::canopy(x, z));
    let drift = smoothstep(0.50, 0.75, fbm(x / 18.0 + 3.0, z / 18.0 - 8.0, 3)) * (1.0 - field) * (1.0 - forest);
    let kind = fbm(x / 40.0 - 2.0, z / 40.0 + 5.0, 2);
    Cover {
        density,
        height,
        flowers: 0.12 + 0.45 * drift,
        flower_kind: if kind < 0.42 {
            0
        } else if kind < 0.58 {
            1
        } else {
            2
        },
        dry: dryness,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The winter sun's shadows are cast by the ground it reaches: the ground in the mountain's
    /// shade (the town's floor among it) is left out of the shadow maps, most of the valley.
    #[test]
    fn the_winter_sun_terrain_is_only_the_ground_in_the_light() {
        let triangles = |sun: Vec3| sun_terrain_lit_by(sun).0.indices().unwrap().len() / 3;
        let cells = (2.0 * terrain::half_size() / SUN_TERRAIN_CELL).ceil() as usize;
        let (winter, summer) = (triangles(crate::field::sun_at(true)), triangles(crate::field::sun_at(false)));
        assert!(winter * 3 < cells * cells * 2, "{winter} of {} triangles in winter", 2 * cells * cells);
        assert!(summer * 10 > cells * cells * 2 * 8, "{summer} of {} triangles in summer", 2 * cells * cells);
        // The town's square is in the shade, and none of its ground casts.
        let (mesh, shade) = sun_terrain_lit_by(crate::field::sun_at(true));
        let pos = positions(&mesh);
        let square = visualization_world::village::CENTRE;
        let near = mesh.indices().unwrap().iter().filter(|&i| {
            let p = pos[i];
            Vec2::new(p[0], p[2]).distance(square) < 60.0
        });
        assert_eq!(near.count(), 0);
        assert!(shade.shaded(Vec3::new(square.x, terrain::ground_height(square.x, square.y) + 10.0, square.y)));
    }

    fn positions(m: &Mesh) -> Vec<[f32; 3]> {
        match m.attribute(Mesh::ATTRIBUTE_POSITION) {
            Some(bevy::mesh::VertexAttributeValues::Float32x3(v)) => v.clone(),
            _ => unreachable!(),
        }
    }

    /// A 192-cell chunk next to a 96-cell chunk (east side, hilly ground): every vertex on the
    /// fine side of the shared edge must lie exactly on the coarse chunk's edge.
    #[test]
    fn lod_seams_are_watertight() {
        let size = 578.0;
        let (x0, z0) = (900.0, -300.0);
        let fine = positions(&chunk_mesh(x0, z0, size, 192, [0, 0, 0, 96]));
        let coarse = positions(&chunk_mesh(x0 + size, z0, size, 96, [0, 0, 192, 0]));
        let (nf, nc) = (193, 97);
        let mut worst = 0.0f32;
        for k in 0..nf {
            let p = fine[k * nf + nf - 1]; // fine chunk's x1 edge
            let t = k as f32 / 2.0;
            let (i0, i1) = (t.floor() as usize, (t.ceil() as usize).min(nc - 1));
            let (a, b) = (coarse[i0 * nc], coarse[i1 * nc]); // coarse chunk's x0 edge
            let y = a[1] + (b[1] - a[1]) * (t - t.floor());
            worst = worst.max((p[1] - y).abs());
        }
        assert!(worst < 1e-3, "seam gap {worst} m");
    }

    /// Luminance of the ground's albedo at (x, z).
    fn lum(x: f32, z: f32) -> f32 {
        let c = surface_color(x, z, terrain::ground_height(x, z), terrain::ground_normal(x, z));
        0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]
    }

    /// Where a texel is much wider than a flower, no texel is a whole flower (a pale blot on the
    /// grass close up); where it is about a flower's size, the flowers are speckles.
    #[test]
    fn coarse_texels_do_not_blot_the_meadow_with_flowers() {
        let lum_at = |x: f32, z: f32, texel: f32| {
            let c = fine_color_at(
                x,
                z,
                &coarse_fields(x, z, terrain::ground_height(x, z), terrain::ground_normal(x, z)),
                texel,
            );
            0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]
        };
        // Texels `spacing` apart, coloured as if `texel` wide.
        let brightest = |spacing: f32, texel: f32| {
            let mut all = vec![];
            for i in 0..40 {
                for j in 0..40 {
                    all.push(lum_at(495.0 + i as f32 * spacing, 1180.0 + j as f32 * spacing, texel));
                }
            }
            all.sort_by(f32::total_cmp);
            (all[all.len() - 1], all[all.len() / 2])
        };
        let (top, median) = brightest(0.56, 0.56);
        assert!(top < median * 1.8, "a flower blot {top:.3} on a meadow of {median:.3}");
        let (top, median) = brightest(0.56, 0.0);
        assert!(top > median * 2.5, "sampled as if fine, coarse texels are whole flowers ({top:.3} on {median:.3})");
        let (top, median) = brightest(FLOWER_CELL, FLOWER_CELL);
        assert!(top > median * 2.0, "no flower speckles close up ({top:.3} on {median:.3})");
    }

    /// The mean luminance of a `size` m square at (x, z): what a camera sees of it from far
    /// enough that single blades blur together.
    fn patch(x: f32, z: f32, size: f32) -> f32 {
        let n = 12;
        let mut s = 0.0;
        for i in 0..n {
            for j in 0..n {
                s += lum(x + size * (i as f32 + 0.5) / n as f32, z + size * (j as f32 + 0.5) / n as f32);
            }
        }
        s / (n * n) as f32
    }

    /// Coefficient of variation of the patches' luminance on a grid.
    fn variation(points: &[(f32, f32)], size: f32) -> f32 {
        let v: Vec<f32> = points.iter().map(|&(x, z)| patch(x, z, size)).collect();
        let mean = v.iter().sum::<f32>() / v.len() as f32;
        let var = v.iter().map(|a| (a - mean).powi(2)).sum::<f32>() / v.len() as f32;
        var.sqrt() / mean
    }

    /// Points on the mown field round the runway, about 20 m apart.
    fn field() -> Vec<(f32, f32)> {
        (-4..=4).flat_map(|i| (-4..=4).map(move |j| (i as f32 * 21.0 + 3.0, j as f32 * 19.0 - 2.0))).collect()
    }

    /// A real field is not a carpet: it is greener where it's wetter, paler where it's worn or
    /// dry, with clover and weeds in patches. Squares of one whole mowing stripe (12 m), which
    /// hide the stripes, still differ from each other.
    #[test]
    fn a_mown_field_is_patchy_not_a_carpet() {
        let cv = variation(&field(), 12.0);
        assert!(cv >= 0.06, "the field varies by only {:.1}% from square to square", cv * 100.0);
    }

    /// Mowing leaves stripes, but faint ones: grass laid one way or the other, not paint.
    #[test]
    fn mowing_stripes_are_faint() {
        // Each 1 m strip across the stripes, averaged along 80 m of them and over four mowing
        // cycles (48 m across), so the field's patches average out and the stripes are left.
        let strip = |x: f32| {
            let mut s = 0.0;
            for cycle in -2..2 {
                for k in 0..40 {
                    s += patch(x + cycle as f32 * 12.0, -40.0 + k as f32 * 2.0, 1.0);
                }
            }
            s / 160.0
        };
        let strips: Vec<f32> = (0..12).map(|k| strip(k as f32 - 0.5)).collect();
        let (lo, hi) = strips.iter().fold((f32::MAX, 0.0f32), |(a, b), &v| (a.min(v), b.max(v)));
        assert!(hi / lo > 1.02, "there are stripes ({:.3})", hi / lo);
        assert!(hi / lo <= 1.06, "the light stripes are {:.0}% brighter than the dark", (hi / lo - 1.0) * 100.0);
    }

    /// A point at the foot of a tall tree in the woods, and a gap in the same woods (no crown
    /// over it), within 40 m.
    fn crown_and_gap() -> (Vec2, Vec2) {
        for t in terrain::trees() {
            let r = t.pos.x.hypot(t.pos.z);
            if t.dead || !t.conifer || t.height < 16.0 || !(250.0..800.0).contains(&r) {
                continue;
            }
            let foot = Vec2::new(t.pos.x + 0.8, t.pos.z);
            for k in 0..64 {
                let a = k as f32 * 0.7;
                let d = 8.0 + (k % 8) as f32 * 4.0;
                let gap = Vec2::new(t.pos.x + a.cos() * d, t.pos.z + a.sin() * d);
                if terrain::canopy(gap.x, gap.y) == 0.0 && terrain::forest_density(gap.x, gap.y) > 0.3 {
                    return (foot, gap);
                }
            }
        }
        panic!("no tree with a gap beside it");
    }

    fn albedo(p: Vec2) -> [f32; 3] {
        surface_color(p.x, p.y, terrain::ground_height(p.x, p.y), terrain::ground_normal(p.x, p.y))
    }

    /// In real woods the ground under a crown is dark needle litter and moss, and the sunny gaps
    /// between the crowns are grassy: the floor follows the trees, not a smooth blur of them.
    #[test]
    fn the_forest_floor_is_litter_under_the_crowns_and_grass_in_the_gaps() {
        let (foot, gap) = crown_and_gap();
        let (u, g) = (albedo(foot), albedo(gap));
        let l = |c: [f32; 3]| 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
        assert!(l(u) < 0.7 * l(g), "under the crown {u:?} is not darker than the gap {g:?}");
        assert!(u[0] / u[1] > g[0] / g[1], "under the crown {u:?} is not browner than the gap {g:?}");
        assert!(g[1] > 1.6 * g[0], "the gap {g:?} is not green");
    }

    /// A lone tree out in the meadow drops too few needles to bury the grass: there is no brown
    /// disc round it, only a shade darker turf.
    #[test]
    fn a_lone_tree_stands_in_the_grass() {
        let trees = terrain::trees();
        let lone = trees
            .iter()
            .find(|t| {
                !t.dead
                    && t.height > 12.0
                    && terrain::forest_density(t.pos.x, t.pos.z) < -0.2
                    && trees.iter().all(|o| std::ptr::eq(*t, o) || (o.pos - t.pos).length() > 25.0)
            })
            .expect("a lone tree");
        // Averaged over a 1.5 m square, so a flower or two doesn't decide it.
        let around = |p: Vec2| {
            let mut c = [0.0f32; 3];
            for i in 0..25 {
                let a = albedo(p + Vec2::new((i % 5) as f32 * 0.3 - 0.6, (i / 5) as f32 * 0.3 - 0.6));
                (0..3).for_each(|k| c[k] += a[k] / 25.0);
            }
            c
        };
        let (u, g) =
            (around(Vec2::new(lone.pos.x + 1.2, lone.pos.z)), around(Vec2::new(lone.pos.x + 14.0, lone.pos.z)));
        let l = |c: [f32; 3]| 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
        assert!(l(u) > 0.75 * l(g), "under the lone tree {u:?}, in the open {g:?}");
        assert!(u[1] / u[0] > 0.85 * g[1] / g[0], "under the lone tree {u:?} is browner than the open {g:?}");
    }

    /// Grass grows in the light: thick in the gaps between the crowns, sparse under them.
    #[test]
    fn grass_grows_in_the_gaps_more_than_under_the_crowns() {
        let (foot, gap) = crown_and_gap();
        let (under, open) = (ground_cover(foot.x, foot.y).density, ground_cover(gap.x, gap.y).density);
        assert!(open >= 6.0, "the gap has only {open} grass");
        assert!(under < 0.3 * open, "under the crown {under}, in the gap {open}");
    }

    /// Rock faces are not smooth grey: water and falling stones cut gullies and leave ribs
    /// between them, so the rock's colour changes across a face, and more across it than down it.
    /// (The valley's faces are bumpy, and their fall line turns within a few tens of metres, so
    /// the streaks are short ones.)
    #[test]
    fn rock_faces_are_streaked_down_the_fall_line() {
        let mut across_sum = 0.0;
        let mut down_sum = 0.0;
        let mut faces = 0;
        for k in 0..4000 {
            let (x, z) = (-2400.0 + (k % 80) as f32 * 61.0, -2400.0 + (k / 80) as f32 * 97.0);
            let n = terrain::ground_normal(x, z);
            let h = terrain::ground_height(x, z);
            // Bare rock, below the snow.
            if 1.0 - n.y < 0.45 || !(200.0..270.0).contains(&h) {
                continue;
            }
            // Down the slope, and across it, on the ground.
            let down = fall_line(x, z);
            let across = Vec2::new(-down.y, down.x);
            // Only lines that stay on the rock: where a face ends in meadow, the colour changes
            // down the slope for another reason.
            let line = |dir: Vec2| (-6..=6).map(move |i| Vec2::new(x, z) + dir * i as f32 * 2.5);
            let on_rock = |p: Vec2| {
                let h = terrain::ground_height(p.x, p.y);
                coarse_fields(p.x, p.y, h, terrain::ground_normal(p.x, p.y))[F_ROCK] > 0.97
            };
            if !line(down).chain(line(across)).all(on_rock) {
                continue;
            }
            let spread = |dir: Vec2| {
                let v: Vec<f32> = line(dir)
                    .map(|p| {
                        let c = albedo(p);
                        0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]
                    })
                    .collect();
                let m = v.iter().sum::<f32>() / v.len() as f32;
                (v.iter().map(|a| (a - m).powi(2)).sum::<f32>() / v.len() as f32).sqrt() / m
            };
            across_sum += spread(across);
            down_sum += spread(down);
            faces += 1;
            if faces == 30 {
                break;
            }
        }
        assert!(faces >= 15, "only {faces} rock faces");
        let (across, down) = (across_sum / faces as f32, down_sum / faces as f32);
        assert!(across >= 0.12, "across a face the rock varies by only {:.1}%", across * 100.0);
        assert!(across > down, "across {:.3}, down {:.3}: not streaked", across, down);
    }

    /// Bare rock faces, below the snow, whose ±`reach` m stay on the rock.
    fn rock_faces(reach: f32) -> Vec<Vec2> {
        let mut out = vec![];
        for k in 0..4000 {
            let (x, z) = (-2400.0 + (k % 80) as f32 * 61.0, -2400.0 + (k / 80) as f32 * 97.0);
            let n = terrain::ground_normal(x, z);
            let h = terrain::ground_height(x, z);
            if 1.0 - n.y < 0.45 || !(200.0..270.0).contains(&h) {
                continue;
            }
            let on_rock = |p: Vec2| {
                let h = terrain::ground_height(p.x, p.y);
                coarse_fields(p.x, p.y, h, terrain::ground_normal(p.x, p.y))[F_ROCK] > 0.97
            };
            let c = Vec2::new(x, z);
            if [Vec2::X, -Vec2::X, Vec2::Y, -Vec2::Y].iter().all(|d| on_rock(c + *d * reach)) && on_rock(c) {
                out.push(c);
            }
            if out.len() == 30 {
                break;
            }
        }
        out
    }

    /// From a few hundred metres up, a mountainside is not a smooth blob: the rock is broken into
    /// ribs and runnels a few metres across, finer than the far terrain's 6 m mesh cells.
    #[test]
    fn rock_has_relief_finer_than_the_far_mesh() {
        let faces = rock_faces(12.0);
        assert!(faces.len() >= 15, "only {} rock faces", faces.len());
        let (mut tilt, mut change, mut n) = (0.0, 0.0, 0.0);
        for c in faces {
            for i in -12..=12 {
                for dir in [Vec2::X, Vec2::Y] {
                    let p = c + dir * i as f32;
                    let s = relief_slope(p.x, p.y, 1.0);
                    let s3 = relief_slope(p.x + dir.x * 3.0, p.y + dir.y * 3.0, 1.0);
                    tilt += s.length_squared();
                    change += (s3 - s).length_squared();
                    n += 1.0;
                }
            }
        }
        let (tilt, change) = ((tilt / n).sqrt(), (change / n).sqrt());
        assert!(tilt >= 0.2, "the rock's relief tilts by only {:.1}° (rms)", tilt.atan().to_degrees());
        assert!(change >= 0.5 * tilt, "it changes by {change:.2} in 3 m against {tilt:.2}: too smooth");
    }

    /// The runnels on a rock face run down the fall line, like its streaks: the relief rises and
    /// falls more across the face than down it.
    #[test]
    fn rock_relief_is_grooved_down_the_fall_line() {
        let faces = rock_faces(12.0);
        assert!(faces.len() >= 15, "only {} rock faces", faces.len());
        let (mut across, mut down) = (0.0, 0.0);
        for c in faces {
            let d = fall_line(c.x, c.y);
            let a = Vec2::new(-d.y, d.x);
            for i in -12..=12 {
                let p = c + a * i as f32;
                let s = relief_slope(p.x, p.y, 1.0);
                across += s.dot(a).abs();
                down += s.dot(d).abs();
            }
        }
        assert!(across > 1.3 * down, "across {across:.1}, down {down:.1}: not grooved");
    }

    /// The mown field is a lawn: a few centimetres of bumps, no more.
    #[test]
    fn a_mown_field_stays_smooth() {
        for (x, z) in field() {
            let s = relief_slope(x, z, 0.5);
            assert!(s.length() < 0.06, "the field tilts {:.1}° at ({x}, {z})", s.length().atan().to_degrees());
        }
    }

    /// A rise towards +x tilts the normal towards -x, which the map stores below the middle of
    /// its red channel; the map's green channel is +z, along the chunk's v.
    #[test]
    fn the_normal_map_tilts_away_from_the_rise() {
        assert_eq!(encode_normal(Vec2::ZERO), [128, 128]);
        let [x, z] = encode_normal(Vec2::new(0.5, 0.0));
        assert!(x < 100 && z == 128, "a rise along x: [{x}, {z}]");
        let [x, z] = encode_normal(Vec2::new(0.0, -0.5));
        assert!(x == 128 && z > 156, "a fall along z: [{x}, {z}]");
    }
}
