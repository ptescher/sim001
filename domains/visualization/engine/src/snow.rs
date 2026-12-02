//! Winter snow close up: the surface detail the baked ground (`terrain_render`) is too coarse for.
//!
//! The ground's colour is baked at 14 to 56 cm a texel and its relief at 56 cm, so up close the
//! snow was a smooth plastic sheet. In winter (when the ground is not ray traced: Solari draws only
//! a plain [`StandardMaterial`]) each terrain chunk's material becomes a [`SnowMaterial`], whose
//! shader (`snow.wesl`) adds, near the camera and faded out by [`FADE_END`]:
//!
//! - **wind-worked snow**: ripples, lumps and sastrugi from one tiling normal texture
//!   ([`detail_texture`]), laid on the ground twice at incommensurate sizes and turned to different
//!   angles ([`LAYERS`]), mixed by a slow noise, so that it never visibly repeats;
//! - **corduroy** on the piste and the runs: the snowcat's tiller ribs, [`CORD`] apart, running
//!   along the driver's line (down the fall line), from a per-chunk map of where each point is
//!   across that line ([`crate::piste::groomed`]);
//! - **trodden snow** on the town's paths and its square: footprints, from the same texture;
//! - **packed snow** on the streets, smoother, and wet and glossy in the tyre tracks and the slush
//!   along the kerbs, which the ground's colour paints ([`tyre_track`], [`slush`]);
//! - a faint **glitter**: here and there a grain of fresh snow catches the lamps' light (and, much
//!   more faintly, the sky's) and winks as the camera moves.
//!
//! What is where comes from a small per-chunk mask ([`Surface`]), baked with the ground. In summer
//! nothing changes.

use bevy::asset::{RenderAssetUsages, embedded_asset};
use bevy::image::{ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor};
use bevy::pbr::{ExtendedMaterial, MaterialExtension};
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, Extent3d, ShaderType, TextureDimension, TextureFormat};
use bevy::shader::ShaderRef;
use std::f32::consts::TAU;
use visualization_world::village;

/// The detail is at full strength out to this far from the camera (m) and gone by [`FADE_END`].
pub const FADE_START: f32 = 45.0;
pub const FADE_END: f32 = 95.0;
/// The corduroy fades slowly, over a long way, so that no edge shows where it ends: still more
/// than half there down a run at 60 m.
pub const CORD_FADE_START: f32 = 35.0;
pub const CORD_FADE_END: f32 = 95.0;

/// The detail texture's size (texels), and the size of ground (m) its heights and slopes are made
/// for: each layer stretches it to its own [`Layer::period`].
pub const DETAIL_RES: u32 = 512;
pub const DETAIL_TILE: f32 = 6.0;

/// One laying of the detail texture on the ground: how big a tile of it is (m) and how far it is
/// turned (radians, about +Y).
#[derive(Clone, Copy, Debug)]
pub struct Layer {
    pub period: f32,
    pub angle: f32,
}

/// The two layings: sizes in the ratio of the golden mean (as far from any ratio of small whole
/// numbers as a ratio can be) and turned 47° apart, so that their tiles never line up again near
/// the camera ([`repeat_distance`]).
pub const LAYERS: [Layer; 2] =
    [Layer { period: 6.1, angle: 0.41 }, Layer { period: 6.1 * std::f32::consts::GOLDEN_RATIO, angle: 1.23 }];
/// The slow noise that mixes the two layers, and varies how lumpy the snow is, changes over this
/// many metres.
pub const MIX_SCALE: f32 = 23.0;

/// The snowcat's tiller combs ribs this far apart (m), about this deep (m, crest to trough / 2):
/// shallow, so that they show mostly in grazing light. Each rib is a little deeper or shallower than
/// the next, they wave gently along the line, and here and there a skier's track breaks them
/// (`snow.wesl`).
pub const CORD: f32 = 0.1;
pub const CORD_DEPTH: f32 = 0.0015;

/// A grain of snow (m): the size of the cells that may glint.
pub const GRAIN: f32 = 0.025;
/// The share of grains that are a facet able to glint.
pub const GLINT_SHARE: f32 = 0.03;
/// How bright a glint is, as a multiple of the lamps' light on the snow around it, and the glint
/// the sky gives a grain where no lamp shines (emissive units, as `glow::GLOW`).
pub const GLINT_LAMP: f32 = 5.0;
pub const GLINT_SKY: f32 = 1.2;

/// How much a detail layer counts on each kind of ground: open snow, groomed, the street's packed
/// snow and the trodden paths (the footprints count fully there).
pub const OPEN: f32 = 1.0;
pub const GROOMED: f32 = 0.3;
pub const PACKED: f32 = 0.6;
pub const TRODDEN: f32 = 0.3;

/// How much of the detail is left at `dist` metres from the camera (`snow.wesl`'s `fade`).
pub fn fade(dist: f32) -> f32 {
    1.0 - smoothstep(FADE_START, FADE_END, dist)
}

/// How much of the corduroy is left at `dist` metres from the camera.
pub fn cord_fade(dist: f32) -> f32 {
    1.0 - smoothstep(CORD_FADE_START, CORD_FADE_END, dist)
}

fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// The shortest shift of the ground (m), within `reach`, that brings both layers' tiles back to
/// within `tolerance` of where they were (the detail would repeat over it), or `None`.
pub fn repeat_distance(layers: &[Layer; 2], reach: f32, tolerance: f32) -> Option<f32> {
    let [a, b] = layers;
    let n = (reach / a.period).ceil() as i32;
    let (ca, sa) = (a.angle.cos(), a.angle.sin());
    let (cb, sb) = (b.angle.cos(), b.angle.sin());
    let mut best: Option<f32> = None;
    for i in -n..=n {
        for j in -n..=n {
            if i == 0 && j == 0 {
                continue;
            }
            // A shift that repeats layer a: whole tiles along its own (turned) axes.
            let (u, v) = (i as f32 * a.period, j as f32 * a.period);
            let shift = Vec2::new(ca * u - sa * v, sa * u + ca * v);
            if shift.length() > reach {
                continue;
            }
            // The same shift in layer b's tiles: how far from whole ones.
            let local = Vec2::new(cb * shift.x + sb * shift.y, -sb * shift.x + cb * shift.y) / b.period;
            let off = (local - local.round()) * b.period;
            if off.length() < tolerance {
                best = Some(best.map_or(shift.length(), |d: f32| d.min(shift.length())));
            }
        }
    }
    best
}

// --- The streets ---------------------------------------------------------------------------------

/// The wheels' tracks, out from the middle of a street (m): two lanes, two wheels in each.
pub const TRACKS: [f32; 2] = [1.15, 2.75];
/// A tyre track's half width (m), and how far the wheels wander from their line (m, either way).
pub const TRACK_HALF: f32 = 0.26;
pub const WANDER: f32 = 0.06;
/// The slush along the kerb: this far in from the street's edge (m).
pub const SLUSH: f32 = 0.9;

/// How much of (x, z) is a tyre track in a street's snow, 0 to 1: the wheels keep to two lines in
/// each lane, give or take a hand's breadth, and wear through to the dark wet road. The shader
/// draws them (`snow.wesl`'s `tyre_track`, from the distance to the street's middle the chunk's
/// line map holds), as continuous soft bands at any texel size.
pub fn tyre_track(x: f32, z: f32) -> f32 {
    let wander = 2.0 * WANDER * crate::terrain::gradient_noise(x / 9.0 + 3.0, z / 9.0 - 5.0);
    track_at(village::street(x, z), wander)
}

/// How much of a point `d` metres from a street's middle is a tyre track, with the wheels `wander`
/// metres off their lines (as the shader).
pub fn track_at(d: f32, wander: f32) -> f32 {
    if d > village::STREET_HALF_WIDTH {
        return 0.0;
    }
    TRACKS
        .iter()
        .map(|&t| 1.0 - smoothstep(TRACK_HALF - 0.12, TRACK_HALF + 0.06, (d + wander - t).abs()))
        .fold(0.0, f32::max)
}

/// How much of (x, z) is slush along a street's kerb, 0 to 1: grey, wet, pushed there by the
/// plough and the wheels.
pub fn slush(x: f32, z: f32) -> f32 {
    let d = village::street(x, z);
    let half = village::STREET_HALF_WIDTH;
    if d > half {
        return 0.0;
    }
    let ragged = 0.25 * crate::terrain::fbm(x / 1.7, z / 1.7, 2);
    smoothstep(half - SLUSH, half - SLUSH * 0.4, d + ragged)
}

/// The street's snow at (x, z), on top of the colour `c` of the ground under it, where `paved` of
/// it (0 to 1) is street, square or car park: packed snow, darker along the kerbs where the slush
/// lies; on the square and in the car park, packed and trodden. `blade` is the ground's fine noise.
/// The tyre tracks are drawn over it by the shader ([`tyre_track`]).
pub fn street_snow(c: [f32; 3], x: f32, z: f32, paved: f32, blade: f32) -> [f32; 3] {
    if paved <= 0.0 {
        return c;
    }
    let mottle = 0.88 + 0.2 * crate::terrain::fbm(x / 2.2 + 7.0, z / 2.2 - 2.0, 2) + 0.06 * blade;
    let packed = [0.33 * mottle, 0.335 * mottle, 0.35 * mottle];
    let grey = [0.17, 0.16, 0.15].map(|v| v * mottle);
    let s = mix(packed, grey, slush(x, z) * 0.85);
    mix(c, s, paved * 0.95)
}

fn mix(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t]
}

// --- The per-chunk mask --------------------------------------------------------------------------

/// What kind of snow (x, z) is, as the chunk's mask holds it ([`Surface`]): groomed, street, trodden
/// (0 to 1 each), and how bare of snow it is (the cliffs; less snow under the trees).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Kind {
    pub groomed: f32,
    pub street: f32,
    pub trodden: f32,
    pub bare: f32,
}

/// The kind of snow at (x, z), where `walk` of it is footpath (0 to 1), `paved` street, square or
/// car park, and `bare` of it has no snow.
pub fn kind(x: f32, z: f32, paved: f32, walk: f32, bare: f32) -> Kind {
    let groomed = crate::piste::groomed(x, z).map_or(0.0, |g| g.0);
    // Wheels on the streets; feet on the square, the car park and the forecourts.
    let street = if village::street(x, z) < village::STREET_HALF_WIDTH + 0.5 { paved } else { 0.0 };
    Kind { groomed, street, trodden: walk.max(paved - street), bare }
}

/// A chunk's mask and the line its corduroy runs along, baked with its ground.
pub struct Surface {
    /// Groomed, street, trodden and bare (`Kind`), 0 to 1 each.
    pub mask: Image,
    /// Where each point is across the snowcat's line (m), and how far it is from the middle of a
    /// street (m, up to [`NO_STREET`]), where any of the chunk is groomed or street.
    pub line: Option<Image>,
}

/// The mask's size per ring of chunks (texels).
pub const MASK_RES: [u32; 5] = [512, 512, 256, 128, 128];
/// The distance from a street the line map holds where there is none near (m).
pub const NO_STREET: f32 = 40.0;

/// A mask image from its texels.
pub fn mask_image(texels: &[Kind], res: u32) -> Image {
    let q = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    let data = texels.iter().flat_map(|k| [q(k.groomed), q(k.street), q(k.trodden), q(k.bare)]).collect();
    let mut img = Image::new(
        Extent3d { width: res, height: res, depth_or_array_layers: 1 },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba8Unorm,
        RenderAssetUsages::default(),
    );
    img.sampler = clamped();
    img
}

/// A line image from its texels: (m across the snowcat's line, 0 off the runs; m from the middle of
/// a street).
pub fn line_image(texels: &[[f32; 2]], res: u32) -> Image {
    let data = texels.iter().flatten().flat_map(|&v| f16_bits(v).to_le_bytes()).collect();
    let mut img = Image::new(
        Extent3d { width: res, height: res, depth_or_array_layers: 1 },
        TextureDimension::D2,
        data,
        TextureFormat::Rg16Float,
        RenderAssetUsages::default(),
    );
    img.sampler = clamped();
    img
}

/// A float as a half float's bits (rounded to nearest; tiny values flush to zero).
pub fn f16_bits(v: f32) -> u16 {
    let b = v.to_bits();
    let sign = ((b >> 16) & 0x8000) as u16;
    let exp = ((b >> 23) & 0xff) as i32 - 127 + 15;
    let mant = b & 0x7f_ffff;
    if exp <= 0 {
        return sign;
    }
    if exp >= 31 {
        return sign | 0x7c00;
    }
    let bits = ((exp as u32) << 10 | mant >> 13) + ((mant >> 12) & 1);
    sign | bits.min(0x7bff) as u16
}

fn clamped() -> ImageSampler {
    ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::ClampToEdge,
        address_mode_v: ImageAddressMode::ClampToEdge,
        mag_filter: ImageFilterMode::Linear,
        min_filter: ImageFilterMode::Linear,
        ..ImageSamplerDescriptor::linear()
    })
}

// --- The detail texture --------------------------------------------------------------------------

/// Gradient noise that repeats every `period` lattice cells along each axis.
fn tiled_noise(x: f32, y: f32, px: i32, py: i32) -> f32 {
    let (ix, iy) = (x.floor() as i32, y.floor() as i32);
    let (fx, fy) = (x - x.floor(), y - y.floor());
    let grad = |cx: i32, cy: i32, dx: f32, dy: f32| {
        let a = crate::terrain::hash_pub(cx.rem_euclid(px), cy.rem_euclid(py) + 977) * TAU;
        a.cos() * dx + a.sin() * dy
    };
    let s = |t: f32| t * t * t * (t * (t * 6.0 - 15.0) + 10.0);
    let (u, v) = (s(fx), s(fy));
    let a = grad(ix, iy, fx, fy);
    let b = grad(ix + 1, iy, fx - 1.0, fy);
    let c = grad(ix, iy + 1, fx, fy - 1.0);
    let d = grad(ix + 1, iy + 1, fx - 1.0, fy - 1.0);
    let ab = a + (b - a) * u;
    let cd = c + (d - c) * u;
    ab + (cd - ab) * v
}

/// The wind-worked snow's height (m) at (s, t) in a tile (0 to 1 each, [`DETAIL_TILE`] metres
/// across): sastrugi (ridges drawn out along the wind, along s), lumps, ripples across the wind and
/// a fine grain. It repeats with the tile.
pub fn wind_height(s: f32, t: f32) -> f32 {
    let n = |f: i32, g: i32, dx: f32| tiled_noise(s * f as f32 + dx, t * g as f32 - dx, f, g);
    let sastrugi = 0.022 * (1.0 - 2.0 * n(3, 9, 0.3).abs()) + 0.012 * n(5, 14, 4.1);
    let lumps = 0.028 * n(8, 8, 2.7) + 0.009 * n(19, 19, 8.2);
    let ripples = 0.0025 * (TAU * (s * 31.0 + 0.9 * n(4, 4, 1.1) + 0.3 * n(9, 9, 6.6))).sin();
    let grain = 0.0012 * n(64, 64, 3.3);
    sastrugi + lumps + ripples + grain
}

/// Footprints in a tile (0 to 1 each, as [`wind_height`]): the height (m) of trodden snow, dented
/// by boots heading this way and that, packed between them. It repeats with the tile.
pub fn footprint_height(s: f32, t: f32) -> f32 {
    const CELLS: i32 = 22; // 27 cm cells at the tile's size
    let (x, y) = (s * CELLS as f32, t * CELLS as f32);
    let (ix, iy) = (x.floor() as i32, y.floor() as i32);
    let mut h = 0.006 * tiled_noise(s * 12.0, t * 12.0, 12, 12);
    for dy in -1..=1 {
        for dx in -1..=1 {
            let (cx, cy) = (ix + dx, iy + dy);
            let (wx, wy) = (cx.rem_euclid(CELLS), cy.rem_euclid(CELLS));
            let r = |k: i32| crate::terrain::hash_pub(wx * 7 + k, wy * 13 - k);
            if r(1) > 0.62 {
                continue;
            }
            // Mostly along the paths one way or the other, some across.
            let heading = if r(2) < 0.75 { 0.25 * (r(3) - 0.5) } else { TAU * r(3) }
                + (r(4) > 0.5) as i32 as f32 * std::f32::consts::PI;
            let centre = Vec2::new(cx as f32 + 0.2 + 0.6 * r(5), cy as f32 + 0.2 + 0.6 * r(6));
            let d = Vec2::new(x, y) - centre;
            let (c, sn) = (heading.cos(), heading.sin());
            // Boot frame: 28 by 11 cm, the heel deeper than the toe.
            let cell_m = DETAIL_TILE / CELLS as f32;
            let along = (c * d.x + sn * d.y) * cell_m / 0.14;
            let across = (-sn * d.x + c * d.y) * cell_m / 0.055;
            let e = (along * along + across * across).sqrt();
            if e > 1.6 {
                continue;
            }
            let depth = 0.022 * (0.7 + 0.6 * r(7)) * (1.0 + 0.25 * along.clamp(-1.0, 1.0));
            let dent = -depth * (1.0 - smoothstep(0.75, 1.0, e)) + 0.004 * (1.0 - ((e - 1.15) / 0.3).powi(2)).max(0.0);
            h = if dent < 0.0 { h.min(dent) } else { h + dent };
        }
    }
    h
}

/// The slope (rise per metre along s and t) of a tile's `height` at texel (i, j), wrapping round.
fn slope(height: &[f32], i: usize, j: usize) -> Vec2 {
    let n = DETAIL_RES as usize;
    let at = |i: usize, j: usize| height[(j % n) * n + i % n];
    let texel = DETAIL_TILE / n as f32;
    Vec2::new(at(i + 1, j) - at(i + n - 1, j), at(i, j + 1) - at(i, j + n - 1)) / (2.0 * texel)
}

/// A slope as a normal's x and z, mapped to a byte each (as `terrain_render`'s normal maps).
fn encode(slope: Vec2) -> [u8; 2] {
    let n = Vec3::new(-slope.x, -slope.y, 1.0).normalize();
    [((n.x * 0.5 + 0.5) * 255.0).round() as u8, ((n.y * 0.5 + 0.5) * 255.0).round() as u8]
}

/// The slope a texel of the detail texture holds: (r, g) the wind-worked snow's, (b, a) the
/// footprints'.
pub fn decode(texel: [u8; 2]) -> Vec2 {
    let n = Vec2::new(texel[0] as f32, texel[1] as f32) / 255.0 * 2.0 - Vec2::ONE;
    -n / (1.0 - n.length_squared()).max(1e-4).sqrt()
}

/// The detail texture's texels: the slopes of the wind-worked snow (r, g) and the footprints (b, a)
/// of a tile, [`DETAIL_RES`] square.
pub fn detail_texels() -> Vec<[u8; 4]> {
    let n = DETAIL_RES as usize;
    let grid = |f: fn(f32, f32) -> f32| -> Vec<f32> {
        (0..n * n).map(|k| f((k % n) as f32 / n as f32, (k / n) as f32 / n as f32)).collect()
    };
    let (wind, feet) = (grid(wind_height), grid(footprint_height));
    (0..n * n)
        .map(|k| {
            let (i, j) = (k % n, k / n);
            let (a, b) = (encode(slope(&wind, i, j)), encode(slope(&feet, i, j)));
            [a[0], a[1], b[0], b[1]]
        })
        .collect()
}

/// The detail texture: [`detail_texels`] with a mip chain, repeating.
pub fn detail_texture() -> Image {
    let mut level = detail_texels();
    let mut s = DETAIL_RES as usize;
    let mut data = Vec::new();
    let mut mips = 0;
    loop {
        data.extend(level.iter().flatten());
        mips += 1;
        if s == 1 {
            break;
        }
        let ns = s / 2;
        level = (0..ns * ns)
            .map(|k| {
                let (x, y) = (k % ns, k / ns);
                let mut acc = [0u32; 4];
                for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                    let p = level[(y * 2 + dy) * s + x * 2 + dx];
                    for c in 0..4 {
                        acc[c] += p[c] as u32;
                    }
                }
                acc.map(|v| ((v + 2) / 4) as u8)
            })
            .collect();
        s = ns;
    }
    let res = DETAIL_RES;
    let mut image = Image::new(
        Extent3d { width: res, height: res, depth_or_array_layers: 1 },
        TextureDimension::D2,
        data[..(res * res * 4) as usize].to_vec(),
        TextureFormat::Rgba8Unorm,
        RenderAssetUsages::default(),
    );
    image.data = Some(data);
    image.texture_descriptor.mip_level_count = mips;
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::Repeat,
        address_mode_v: ImageAddressMode::Repeat,
        mag_filter: ImageFilterMode::Linear,
        min_filter: ImageFilterMode::Linear,
        mipmap_filter: ImageFilterMode::Linear,
        anisotropy_clamp: 16,
        ..ImageSamplerDescriptor::linear()
    });
    image
}

// --- The material --------------------------------------------------------------------------------

/// The ground in winter: its [`StandardMaterial`] with the snow's detail ([`Snow`]).
pub type SnowMaterial = ExtendedMaterial<StandardMaterial, Snow>;

/// The numbers the shader works with (see the constants above).
#[derive(Clone, Copy, Debug, ShaderType, Reflect)]
pub struct SnowParams {
    /// Fade start and end (m), the corduroy's fade start and end.
    pub fade: Vec4,
    /// Each layer: cos and sin of its angle, 1 / its period, and the tile's size over its period.
    pub layer_a: Vec4,
    pub layer_b: Vec4,
    /// 1 / [`MIX_SCALE`]; open, groomed, packed and trodden strengths below.
    pub mix: Vec4,
    pub strength: Vec4,
    /// 1 / [`CORD`], its depth, and the grain's size and share.
    pub cord: Vec4,
    /// Glint gains (lamp, sky), and 2 unused.
    pub glint: Vec4,
    /// The tyre tracks: the two lines out from a street's middle, their half width, the wander.
    pub tracks: Vec4,
}

impl Default for SnowParams {
    fn default() -> Self {
        let layer = |l: Layer| Vec4::new(l.angle.cos(), l.angle.sin(), 1.0 / l.period, DETAIL_TILE / l.period);
        Self {
            fade: Vec4::new(FADE_START, FADE_END, CORD_FADE_START, CORD_FADE_END),
            layer_a: layer(LAYERS[0]),
            layer_b: layer(LAYERS[1]),
            mix: Vec4::new(1.0 / MIX_SCALE, 0.0, 0.0, 0.0),
            strength: Vec4::new(OPEN, GROOMED, PACKED, TRODDEN),
            cord: Vec4::new(1.0 / CORD, CORD_DEPTH, GRAIN, GLINT_SHARE),
            glint: Vec4::new(GLINT_LAMP, GLINT_SKY, 0.0, 0.0),
            tracks: Vec4::new(TRACKS[0], TRACKS[1], TRACK_HALF, WANDER),
        }
    }
}

/// The snow's detail on a chunk of ground: the shared detail texture, the chunk's mask and its line.
#[derive(Asset, AsBindGroup, Reflect, Debug, Clone)]
pub struct Snow {
    #[uniform(100)]
    pub params: SnowParams,
    #[texture(101)]
    #[sampler(102)]
    pub detail: Handle<Image>,
    #[texture(103)]
    #[sampler(104)]
    pub mask: Handle<Image>,
    #[texture(105)]
    pub line: Handle<Image>,
}

const SHADER: &str = "embedded://visualization_engine/snow.wesl";

impl MaterialExtension for Snow {
    fn fragment_shader() -> ShaderRef {
        SHADER.into()
    }
}

/// A chunk of ground whose material is to become a [`SnowMaterial`]: its mask and line, uploaded.
#[derive(Component)]
pub struct SnowSurface {
    pub mask: Handle<Image>,
    pub line: Option<Handle<Image>>,
}

/// The detail texture and the empty line, shared by every chunk.
#[derive(Resource)]
struct Shared {
    detail: Handle<Image>,
    no_line: Handle<Image>,
}

/// Each newly spawned chunk with a [`SnowSurface`]: its standard material, with the snow's detail.
fn dress(
    mut commands: Commands,
    chunks: Query<(Entity, &MeshMaterial3d<StandardMaterial>, &SnowSurface)>,
    standard: Res<Assets<StandardMaterial>>,
    mut snow: ResMut<Assets<SnowMaterial>>,
    mut images: ResMut<Assets<Image>>,
    shared: Option<Res<Shared>>,
) {
    if chunks.is_empty() {
        return;
    }
    let shared = match shared {
        Some(s) => Shared { detail: s.detail.clone(), no_line: s.no_line.clone() },
        None => {
            let s = Shared {
                detail: images.add(detail_texture()),
                no_line: images.add(line_image(&[[0.0, NO_STREET]], 1)),
            };
            commands.insert_resource(Shared { detail: s.detail.clone(), no_line: s.no_line.clone() });
            s
        }
    };
    for (e, mat, surface) in &chunks {
        let Some(base) = standard.get(&mat.0) else { continue };
        let m = snow.add(ExtendedMaterial {
            base: base.clone(),
            extension: Snow {
                params: SnowParams::default(),
                detail: shared.detail.clone(),
                mask: surface.mask.clone(),
                line: surface.line.clone().unwrap_or_else(|| shared.no_line.clone()),
            },
        });
        commands.entity(e).remove::<(MeshMaterial3d<StandardMaterial>, SnowSurface)>().insert(MeshMaterial3d(m));
    }
}

pub fn snow_plugin(app: &mut App) {
    embedded_asset!(app, "snow.wesl");
    app.add_plugins(MaterialPlugin::<SnowMaterial>::default()).add_systems(Update, dress);
}

/// Whether the ground gets the snow's detail: in winter, when it is not ray traced (Solari draws
/// only plain standard materials).
pub fn wanted(winter: bool, raytracing: bool) -> bool {
    winter && !raytracing
}

#[cfg(test)]
mod tests {
    use super::*;
    use visualization_world::runs;

    /// A previous normal map on the lake repeated every 12 m and showed as a checker: the two
    /// layers' tiles never come back into step within 40 m of each other.
    #[test]
    fn the_detail_does_not_repeat_within_forty_metres() {
        assert_eq!(repeat_distance(&LAYERS, 40.0, 0.15), None);
        // Each layer alone would (the test can tell).
        let same = [LAYERS[0], Layer { period: LAYERS[0].period * 2.0, angle: LAYERS[0].angle }];
        assert!(repeat_distance(&same, 40.0, 0.15).is_some_and(|d| d < 2.5 * LAYERS[0].period));
        // And the ratio of their sizes is not near a ratio of small whole numbers.
        let r = LAYERS[1].period / LAYERS[0].period;
        for q in 1..=8 {
            let p = (r * q as f32).round();
            assert!((r * q as f32 - p).abs() > 0.05, "{r} is near {p}/{q}");
        }
    }

    /// The detail is all there near the camera, fading from about 45 m, half gone by 70 m and gone
    /// by 100 m (so from the air it does not show); the corduroy still shows at 60 m.
    #[test]
    fn the_detail_fades_out_by_a_hundred_metres() {
        assert_eq!(fade(0.0), 1.0);
        assert_eq!(fade(40.0), 1.0);
        assert!((0.3..0.8).contains(&fade(70.0)), "{}", fade(70.0));
        assert_eq!(fade(100.0), 0.0);
        assert_eq!(fade(400.0), 0.0);
        assert_eq!(cord_fade(30.0), 1.0);
        assert!(cord_fade(60.0) > 0.5, "{}", cord_fade(60.0));
        // Slowly: no step of more than a sixth over 5 m, so no edge shows.
        for d in 0..20 {
            let d = d as f32 * 5.0;
            assert!(cord_fade(d) - cord_fade(d + 5.0) < 1.0 / 6.0, "at {d} m");
        }
        assert_eq!(cord_fade(100.0), 0.0);
        // A corduroy rib is still two pixels or more at 60 m, across a 1920-pixel 50° view.
        let pixel = 60.0 * 2.0 * (25.0f32).to_radians().tan() / 1920.0;
        assert!(CORD / pixel >= 2.0, "{} pixels", CORD / pixel);
    }

    /// The detail tiles seamlessly (no seam each tile), and it has relief: the wind's lumps and
    /// ripples and the footprints tilt the snow by a few degrees, not tens.
    #[test]
    fn the_detail_tiles_and_has_relief() {
        for k in 0..20 {
            let t = k as f32 / 20.0;
            for f in [wind_height, footprint_height] {
                assert!((f(0.0, t) - f(1.0, t)).abs() < 1e-3, "seam along s at {t}");
                assert!((f(t, 0.0) - f(t, 1.0)).abs() < 1e-3, "seam along t at {t}");
            }
        }
        let texels = detail_texels();
        let mean =
            |c: usize| texels.iter().map(|t| decode([t[c], t[c + 1]]).length()).sum::<f32>() / texels.len() as f32;
        let (wind, feet) = (mean(0), mean(2));
        assert!((0.03..0.35).contains(&wind), "wind-worked snow's mean slope {wind}");
        assert!((0.05..0.5).contains(&feet), "footprints' mean slope {feet}");
    }

    /// The corduroy's ribs run along the run, the way the snowcat drives down it: across them the
    /// snowcat's line changes a metre a metre, along them hardly at all, and the way they run goes
    /// down the hill.
    #[test]
    fn corduroy_lines_follow_the_runs_fall_line() {
        let r = runs::runs().expect("the runs");
        let (mut n, mut downhill, mut along) = (0, 0, 0);
        let mut off = vec![];
        for run in &r.runs {
            let mut s = 20.0;
            while s < run.length() - 20.0 {
                let (p, d, _) = run.at(s);
                s += 25.0;
                let Some((cover, line)) = crate::piste::groomed(p.x, p.y) else { continue };
                // Not where runs meet, or come down onto the piste (its own line, along it).
                let alone = runs::on(p.x, p.y).is_some_and(|o| std::ptr::eq(&r.runs[o.run], run));
                if cover < 0.99 || !alone || crate::piste::groom(p.x, p.y).is_some_and(|g| g.0 > 0.0) {
                    continue;
                }
                let e = 0.5;
                let at = |q: Vec2| crate::piste::groomed(q.x, q.y).unwrap().1;
                let grad = Vec2::new(at(p + Vec2::X * e) - line, at(p + Vec2::Y * e) - line) / e;
                // The ribs run square to the line's gradient: along the run.
                let rib = grad.perp().normalize();
                along += 1;
                if rib.dot(d).abs() < 0.97 || (grad.length() - 1.0).abs() > 0.1 {
                    off.push(format!("{} at {s}: ribs {rib} the run {d} grad {grad}", run.name));
                }
                // And the run, so the ribs, goes down the hill.
                let h = |q: Vec2| crate::terrain::ground_height(q.x, q.y);
                let fall = -Vec2::new(h(p + Vec2::X) - h(p - Vec2::X), h(p + Vec2::Y) - h(p - Vec2::Y));
                if fall.length() > 0.1 {
                    n += 1;
                    downhill += (d.dot(fall.normalize()) > 0.0) as usize;
                }
            }
        }
        assert!(off.len() * 20 <= along, "{} of {along} points off the run's line: {off:#?}", off.len());
        assert!(n > 50, "{n} points on the runs");
        // Where the slope is too steep to ski straight the runs sweep across it, but they always
        // go down: the ribs never run along the contour.
        assert!(downhill * 10 >= n * 9, "the ribs go down the hill at only {downhill} of {n} points");
    }

    /// Along every street the wheels wear two tracks in each lane, well inside its edges; the
    /// tracks are darker than the packed snow between them, and slush lies along the kerbs.
    #[test]
    fn tyre_tracks_lie_inside_the_street() {
        let v = village::village().expect("the village");
        let half = village::STREET_HALF_WIDTH;
        let (mut on, mut all) = (0, 0);
        for &(a, b) in v.streets.iter().step_by(3) {
            let d = (b - a).normalize_or_zero();
            let m = (a + b) * 0.5;
            if village::paved(m.x, m.y) < 0.9 || (b - a).length() < 4.0 {
                continue;
            }
            for k in -80..=80 {
                let p = m + d.perp() * (k as f32 * 0.1);
                let off = village::street(p.x, p.y);
                let t = tyre_track(p.x, p.y);
                if t > 0.01 {
                    assert!(off < half - 0.7, "a tyre track {off:.2} m out from the street's middle at {p}");
                }
                if off < half {
                    all += 1;
                    on += (t > 0.5) as usize;
                }
                let s = slush(p.x, p.y);
                if s > 0.5 {
                    assert!(off > half - SLUSH - 0.4 && off < half, "slush {off:.2} m out at {p}");
                }
            }
        }
        assert!(all > 1000, "{all} samples");
        let share = on as f32 / all as f32;
        assert!((0.12..0.4).contains(&share), "tracks over {share:.2} of the streets");
        // The shader's tracks are continuous bands: across one, from nothing to full and back.
        let across: Vec<f32> = (0..=100).map(|k| track_at(TRACKS[0] - 0.5 + k as f32 * 0.01, 0.0)).collect();
        assert!(across[50] == 1.0 && across[0] == 0.0 && across[100] == 0.0);
        assert!(across.windows(2).all(|w| (w[1] - w[0]).abs() < 0.15), "a hard edge");
    }

    /// Summer keeps its plain ground; so does the ray-traced view, which Solari draws only with
    /// plain standard materials.
    #[test]
    fn summer_has_no_snow_detail() {
        assert!(!wanted(false, false));
        assert!(!wanted(false, true));
        assert!(!wanted(true, true));
        assert!(wanted(true, false));
        assert!(!crate::environment::winter(), "the tests run in the summer valley");
    }

    /// The street's snow is the kind the mask says: wheels on the streets, feet on the square.
    #[test]
    fn the_mask_tells_streets_from_the_square() {
        let v = village::village().expect("the village");
        let (a, b) = v.streets[0];
        let m = (a + b) * 0.5;
        let street = kind(m.x, m.y, 1.0, 0.0, 0.0);
        assert_eq!((street.street, street.trodden), (1.0, 0.0));
        let c = village::CENTRE;
        let square = kind(c.x, c.y, 1.0, 0.0, 0.0);
        if village::street(c.x, c.y) > village::STREET_HALF_WIDTH + 0.5 {
            assert_eq!((square.street, square.trodden), (0.0, 1.0));
        }
    }

    #[test]
    fn half_floats_round_trip() {
        for v in [0.0f32, 1.0, -2.5, 31.75, -47.125, 0.1] {
            let b = f16_bits(v);
            let sign = if b & 0x8000 != 0 { -1.0 } else { 1.0 };
            let exp = ((b >> 10) & 0x1f) as i32;
            let back = if exp == 0 { 0.0 } else { sign * (1.0 + (b & 0x3ff) as f32 / 1024.0) * 2f32.powi(exp - 15) };
            assert!((back - v).abs() <= v.abs() / 1000.0, "{v} came back {back}");
        }
    }
}
