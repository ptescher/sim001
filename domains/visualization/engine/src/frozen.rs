//! The lake in winter: frozen, and snowed on.
//!
//! A mountain lake in December is mostly white: snow lies on the ice, blown into low ripples
//! across the wind and banked up along the shore. The wind sweeps some of it clear, and there the
//! ice shows dark and glossy; pressure cracks run across it, a grey line with the snow ridged
//! along it. On the Alpine Valley's lake people have been out: a rink is swept (its own glossy
//! mesh, see `lakeside`), sledges have worn tracks out to the ice-fishing huts, footpaths are
//! trodden from the shore to the rink, and the snow round the huts is trampled.
//!
//! All of that is painted, once, into three textures laid over the whole lake: the colour, the
//! roughness (matte snow, smoother swept ice) and the snow's drifts as a normal map. [`ice_at`] and
//! [`drift_height`] are what they sample. Nothing is tiled: a texture repeated every few metres
//! shows as a checker from the air. And nothing off the rink is glossy: the swept ice is dusted
//! and scuffed, so the low winter sun does not glare off it.

use crate::terrain::{self, fbm, gradient_noise, smoothstep};
use bevy::asset::RenderAssetUsages;
use bevy::image::{ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor};
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use visualization_world::lakeside::{self, Lakeside};

/// The top of the frozen lake at a point: linear albedo and perceptual roughness.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ice {
    pub colour: [f32; 3],
    pub rough: f32,
}

/// Snow on the ice: a touch bluer and greyer than the land's (`terrain_render::winter`), which it
/// meets at the shore.
const SNOW: [f32; 3] = [0.76, 0.80, 0.86];
const LAND_SNOW: [f32; 3] = [0.80, 0.82, 0.86];
/// Dark ice, where the wind has swept the snow off: grey-blue under a dusting of snow.
const CLEAR: [f32; 3] = [0.09, 0.12, 0.155];
/// The swept ice's roughness: dusted and scuffed, not a mirror (only the rink is polished).
const SWEPT_ROUGH: f32 = 0.38;
/// Snow packed down by boots and runners: greyer, and smoother.
const TRODDEN: [f32; 3] = [0.56, 0.59, 0.64];
/// Slush in a crack or round a hole.
const SLUSH: [f32; 3] = [0.30, 0.35, 0.42];
/// The swept rink's ice (`lakeside` draws it on its own mesh with [`rink_texture`]).
pub const RINK: [f32; 3] = [0.040, 0.062, 0.085];

fn mix(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * t)
}

fn scale(a: [f32; 3], k: f32) -> [f32; 3] {
    a.map(|c| c * k)
}

/// Distance from `p` to the polyline `line`.
fn line_dist(p: Vec2, line: &[Vec2]) -> f32 {
    line.windows(2)
        .map(|w| {
            let (a, b) = (w[0], w[1]);
            let t = ((p - a).dot(b - a) / (b - a).length_squared().max(1e-6)).clamp(0.0, 1.0);
            p.distance(a.lerp(b, t))
        })
        .fold(f32::MAX, f32::min)
}

/// The lake `p` is on: its centre and radius.
fn lake_of(p: Vec2) -> (Vec2, f32) {
    terrain::lakes()
        .into_iter()
        .min_by(|a, b| (a.0.distance(p) / a.1).total_cmp(&(b.0.distance(p) / b.1)))
        .unwrap_or((terrain::LAKE_CENTER, terrain::LAKE_RADIUS))
}

/// The pressure cracks' signed distance at `p` (m): a few long wandering lines across the lake,
/// laid relative to its centre and radius.
fn crack_dist(p: Vec2, c: Vec2, r: f32) -> f32 {
    [(-0.30f32, 0.35f32), (0.22, 1.45), (0.55, -0.70), (-0.62, 2.30)]
        .iter()
        .enumerate()
        .map(|(k, &(off, ang))| {
            let n = Vec2::from_angle(ang);
            let q = p - c;
            let along = q.dot(n.perp());
            let s = q.dot(n) - off * r
                + 2.2 * (along / 11.0 + k as f32).sin()
                + 0.9 * (along / 3.7 + 2.0 * k as f32).sin()
                + 0.35 * (along / 1.3).sin();
            s.abs()
        })
        .fold(f32::MAX, f32::min)
}

/// The wind (from the west-north-west) and across it: `p` on those axes.
fn wind_axes(p: Vec2) -> (f32, f32) {
    let wind = Vec2::new(0.94, -0.34);
    (p.dot(wind), p.dot(wind.perp()))
}

/// Smooth noise in about -1 to 1 with no grid to it: three octaves of gradient noise, each turned
/// and shifted (one lattice, unturned, shows as faint squares across a flat white lake).
fn soft_noise(p: Vec2) -> f32 {
    let mut sum = 0.0;
    for (k, (turn, scale, amp)) in [(0.0f32, 1.0f32, 0.55f32), (1.13, 2.17, 0.3), (2.41, 4.63, 0.15)].iter().enumerate()
    {
        let q = Vec2::from_angle(*turn).rotate(p * *scale) + Vec2::new(17.3 * k as f32, -9.1 * k as f32);
        sum += amp * gradient_noise(q.x, q.y);
    }
    sum * 1.6
}

/// The snow's drifts at `p`: the ripples across the wind (-1 to 1), their crests wandering and
/// their spacing changing from place to place, and the broader lumps (about -1 to 1).
fn drifts(p: Vec2) -> (f32, f32) {
    let (a, b) = wind_axes(p);
    let spacing = 1.0 + 0.35 * soft_noise(Vec2::new(a / 40.0 - 6.0, b / 25.0 + 2.0));
    let wander = 3.0 * soft_noise(Vec2::new(a / 15.0 + 3.0, b / 6.0 - 2.0));
    let ripple = (a / (1.9 * spacing) + wander).sin();
    let lumps = soft_noise(Vec2::new(a / 21.0 + 5.0, b / 10.0 - 3.0));
    (ripple, lumps)
}

/// The height of the snow's drifts over the ice at (x, z) (m, about ±0.05): the frozen lake's
/// normal map.
pub fn drift_height(x: f32, z: f32) -> f32 {
    let (ripple, lumps) = drifts(Vec2::new(x, z));
    0.018 * ripple + 0.035 * lumps
}

/// The frozen lake's top at (x, z), with the lakeside's rink, tracks, paths and huts if `l`.
pub fn ice_at(x: f32, z: f32, l: Option<&Lakeside>) -> Ice {
    let p = Vec2::new(x, z);
    let (c, r) = lake_of(p);
    let shore = terrain::lake_factor(x, z);

    // Snow, rippled across the wind into low drifts: brighter on their crests, and thinner, a
    // little greyer, in broad patches where the wind has scoured it.
    let (a, b) = wind_axes(p);
    let (ripple, lumps) = drifts(p);
    let thin = smoothstep(0.15, 0.6, soft_noise(p / 55.0 + Vec2::new(4.0, -7.0)));
    let drift = (0.97 + 0.05 * lumps + 0.03 * ripple) * (1.0 - 0.09 * thin);
    let mut col = scale(SNOW, drift);
    let mut rough = 0.88;

    // Deeper snow banked along the shore: as white as the land's, into which it runs.
    let bank = smoothstep(0.86, 0.99, shore + 0.04 * fbm(x / 5.0, z / 5.0, 2));
    col = mix(col, scale(LAND_SNOW, 1.0 + 0.03 * ripple * bank), bank);

    // Wind-cleared ice, away from the shore: long patches along the wind, a skim of snow streaking
    // across them and thinning out at their edges.
    let field = fbm(a / 60.0 + 11.0, b / 24.0 - 5.0, 3);
    let open = smoothstep(0.61, 0.69, field) * (1.0 - smoothstep(0.72, 0.84, shore));
    let streak = smoothstep(0.1, 0.7, soft_noise(Vec2::new(a / 9.0 + 1.0, b / 2.2)));
    let skim = (streak * 0.45 + (1.0 - smoothstep(0.61, 0.68, field)) * 0.6).min(1.0);
    let cleared = mix(CLEAR, scale(SNOW, 0.85), skim);
    col = mix(col, cleared, open);
    rough += (SWEPT_ROUGH + 0.5 * skim - rough) * open;

    // Pressure cracks: a grey line of slush, white where it crosses black ice, with the snow pushed
    // up in a low ridge either side.
    if shore < 0.97 {
        let d = crack_dist(p, c, r);
        let core = 1.0 - smoothstep(0.06, 0.22, d);
        let ridge = smoothstep(0.15, 0.4, d) * (1.0 - smoothstep(0.4, 1.4, d));
        let line = mix(SLUSH, [0.55, 0.60, 0.66], open);
        col = mix(scale(col, 1.0 + 0.05 * ridge * (1.0 - open)), line, core * 0.85);
        rough = rough.max(0.5 * core);
    }

    if let Some(l) = l {
        // Trampled round the huts, slush at the holes.
        for h in &l.huts {
            let t = (1.0 - smoothstep(2.5, 5.5, h.at.distance(p))) * 0.7;
            col = mix(col, TRODDEN, t);
            rough = rough.min(1.0 - 0.3 * t);
        }
        for h in &l.holes {
            let s = 1.0 - smoothstep(0.4, 0.9, h.distance(p));
            col = mix(col, SLUSH, s);
        }
        // Footpaths: a trodden band, mottled with footprints.
        let prints = 0.88 + 0.2 * fbm(x / 0.5, z / 0.5, 2);
        for f in &l.footpaths {
            let t = 1.0 - smoothstep(0.35, 0.75, line_dist(p, f));
            col = mix(col, scale(TRODDEN, prints), t * 0.9);
            rough -= 0.2 * t;
        }
        // Sledge tracks: a trodden lane with the two runners' grooves pressed into it.
        for tr in &l.tracks {
            let d = line_dist(p, tr);
            let lane = 1.0 - smoothstep(0.45, 0.9, d);
            let groove = 1.0 - smoothstep(0.04, 0.14, (d - 0.28).abs());
            col = mix(col, scale(TRODDEN, 1.05 * prints), lane * 0.75);
            col = mix(col, scale(TRODDEN, 0.8), groove * 0.8);
            rough -= 0.25 * lane;
        }
        // Packed snow and scuffed ice where paths cross: smoother, but still no mirror.
        rough = rough.max(SWEPT_ROUGH - 0.05);
        // The rink: swept black ice, the snow off it banked round it.
        let rink = l.rink;
        if rink.contains(p, 4.0) {
            let local = {
                let (sin, cos) = rink.yaw.sin_cos();
                let d = p - rink.centre;
                Vec2::new(d.x * cos - d.y * sin, d.x * sin + d.y * cos)
            };
            let out = (local.abs() - rink.half).max_element();
            let swept = 1.0 - smoothstep(-0.2, 0.2, out);
            let banked = smoothstep(0.0, 0.6, out) * (1.0 - smoothstep(1.8, 3.6, out));
            col = mix(col, scale(LAND_SNOW, 1.04), banked);
            col = mix(col, RINK, swept);
            rough += (0.1 - rough) * swept;
        }
    }
    Ice { colour: col.map(|v| v.clamp(0.0, 1.0)), rough: rough.clamp(0.05, 1.0) }
}

/// The square the lake's textures cover: its low corner and side (m).
pub fn extent(centre: Vec2, radius: f32) -> (Vec2, f32) {
    let half = radius * 1.4;
    (centre - Vec2::splat(half), half * 2.0)
}

/// Pixels across the lake's textures.
pub const TEXELS: u32 = 2048;

/// The lake's colour (sRGB), roughness (linear, in green) and normal map (its drifts) textures,
/// over [`extent`], `size` pixels across.
pub fn textures(centre: Vec2, radius: f32, size: u32) -> (Image, Image, Image) {
    let (lo, side) = extent(centre, radius);
    let l = lakeside::lakeside().filter(|l| lake_of(l.rink.centre).0 == centre);
    let n = size as usize;
    let mut px = vec![(Ice { colour: [0.0; 3], rough: 0.0 }, 0.0f32); n * n];
    let rows_per = n.div_ceil(crate::terrain_render::worker_threads());
    std::thread::scope(|s| {
        for (t, chunk) in px.chunks_mut(rows_per * n).enumerate() {
            s.spawn(move || {
                crate::terrain_render::background_priority();
                for (k, out) in chunk.iter_mut().enumerate() {
                    let (row, col) = (t * rows_per + k / n, k % n);
                    let x = lo.x + (col as f32 + 0.5) / size as f32 * side;
                    let z = lo.y + (row as f32 + 0.5) / size as f32 * side;
                    *out = (ice_at(x, z, l), drift_height(x, z));
                }
            });
        }
    });
    let colour = image(size, px.iter().map(|i| i.0.colour).collect(), true);
    let rough = image(size, px.iter().map(|i| [0.0, i.0.rough, 0.0]).collect(), false);
    // The drifts' slopes (the texel is `side / size` metres), as a normal map in the mesh's
    // tangent frame (u along x, v along z).
    let h: Vec<f32> = px.iter().map(|i| i.1).collect();
    let at = |x: usize, y: usize| h[y.min(n - 1) * n + x.min(n - 1)];
    let k = size as f32 / side / 2.0;
    let normals: Vec<[f32; 3]> = (0..n * n)
        .map(|i| {
            let (x, y) = (i % n, i / n);
            let dx = (at(x + 1, y) - at(x.saturating_sub(1), y)) * k;
            let dy = (at(x, y + 1) - at(x, y.saturating_sub(1))) * k;
            Vec3::new(-dx, -dy, 1.0).normalize().to_array().map(|c| c * 0.5 + 0.5)
        })
        .collect();
    (colour, rough, image(size, normals, false))
}

/// The swept rink's ice: dark, with the faint white arcs skates scratch into it. Tiles; laid at
/// 4 m a tile.
pub fn rink_texture(size: u32) -> Image {
    let arcs: Vec<(Vec2, f32, f32, f32)> = (0..45)
        .map(|k| {
            let h = |j: i32| terrain::hash_pub(k * 13 + j, k * 7 - j * 3 + 101);
            // Centre in the tile, radius (tiles), the arc's start angle and its length.
            (Vec2::new(h(1), h(2)), 0.12 + 0.6 * h(3), h(4) * std::f32::consts::TAU, 0.6 + 2.2 * h(5))
        })
        .collect();
    let px = 1.0 / size as f32;
    let mut level = Vec::with_capacity((size * size) as usize);
    for j in 0..size {
        for i in 0..size {
            let p = Vec2::new(i as f32, j as f32) * px;
            let mut scratch = 0.0f32;
            for (k, &(c, r, a0, len)) in arcs.iter().enumerate() {
                for oy in [-1.0, 0.0, 1.0] {
                    for ox in [-1.0, 0.0, 1.0] {
                        let q = p - c - Vec2::new(ox, oy);
                        let d = (q.length() - r).abs();
                        if d > 2.0 * px {
                            continue;
                        }
                        let ang = (q.y.atan2(q.x) - a0).rem_euclid(std::f32::consts::TAU);
                        if ang < len {
                            let w = if k % 3 == 0 { 0.28 } else { 0.12 };
                            scratch = scratch.max(w * (1.0 - d / (2.0 * px)));
                        }
                    }
                }
            }
            let cloud = 0.9 + 0.2 * terrain::hash_pub(i as i32 / 8, j as i32 / 8);
            level.push(mix(scale(RINK, cloud), [0.42, 0.47, 0.54], scratch));
        }
    }
    let mut img = image(size, level, true);
    img.sampler = sampler(ImageAddressMode::Repeat);
    img
}

fn sampler(mode: ImageAddressMode) -> ImageSampler {
    ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: mode,
        address_mode_v: mode,
        mag_filter: ImageFilterMode::Linear,
        min_filter: ImageFilterMode::Linear,
        mipmap_filter: ImageFilterMode::Linear,
        anisotropy_clamp: 16,
        ..ImageSamplerDescriptor::linear()
    })
}

/// An RGBA8 image (sRGB or linear) from linear colours, with a mip chain, clamped at its edges.
fn image(size: u32, mut level: Vec<[f32; 3]>, srgb: bool) -> Image {
    let enc = |c: f32| {
        let c = c.clamp(0.0, 1.0);
        let s = if !srgb {
            c
        } else if c <= 0.0031308 {
            c * 12.92
        } else {
            1.055 * c.powf(1.0 / 2.4) - 0.055
        };
        (s * 255.0 + 0.5) as u8
    };
    let mut data = Vec::new();
    let (mut s, mut mips) = (size, 0);
    loop {
        for c in &level {
            data.extend_from_slice(&[enc(c[0]), enc(c[1]), enc(c[2]), 255]);
        }
        mips += 1;
        if s == 1 {
            break;
        }
        let ns = s / 2;
        level = (0..ns * ns)
            .map(|k| {
                let (x, y) = (k % ns, k / ns);
                let mut acc = [0.0f32; 3];
                for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                    let p = level[((y * 2 + dy) * s + x * 2 + dx) as usize];
                    for i in 0..3 {
                        acc[i] += p[i] * 0.25;
                    }
                }
                acc
            })
            .collect();
        s = ns;
    }
    let mip0 = (size * size * 4) as usize;
    let mut image = Image::new(
        Extent3d { width: size, height: size, depth_or_array_layers: 1 },
        TextureDimension::D2,
        data[..mip0].to_vec(),
        if srgb { TextureFormat::Rgba8UnormSrgb } else { TextureFormat::Rgba8Unorm },
        RenderAssetUsages::default(),
    );
    image.data = Some(data);
    image.texture_descriptor.mip_level_count = mips;
    image.sampler = sampler(ImageAddressMode::ClampToEdge);
    image
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terrain::{LAKE_CENTER, LAKE_RADIUS};

    fn l() -> &'static Lakeside {
        lakeside::lakeside().expect("the Alpine Valley has its lakeside")
    }

    fn lum(c: [f32; 3]) -> f32 {
        0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]
    }

    /// Points on the lake, on a grid, away from the lakeside's works.
    fn open_lake() -> Vec<Vec2> {
        let mut v = vec![];
        for j in -20..=20 {
            for i in -20..=20 {
                let p = LAKE_CENTER + Vec2::new(i as f32, j as f32) * LAKE_RADIUS / 20.0;
                let busy = l().rink.contains(p, 6.0)
                    || l().huts.iter().any(|h| h.at.distance(p) < 8.0)
                    || l().tracks.iter().chain(&l().footpaths).any(|t| line_dist(p, t) < 2.0);
                if terrain::lake_factor(p.x, p.y) < 0.95 && !busy {
                    v.push(p);
                }
            }
        }
        v
    }

    #[test]
    fn most_of_the_frozen_lake_is_matte_snow() {
        let pts = open_lake();
        let snowy = pts
            .iter()
            .filter(|p| {
                let i = ice_at(p.x, p.y, Some(l()));
                lum(i.colour) > 0.6 && i.rough > 0.7
            })
            .count();
        let share = snowy as f32 / pts.len() as f32;
        assert!(share > 0.75, "only {:.0} % of the lake is snowy", share * 100.0);
    }

    #[test]
    fn the_wind_clears_a_few_patches_of_dark_glossy_ice() {
        let pts = open_lake();
        let clear = pts
            .iter()
            .filter(|p| {
                let i = ice_at(p.x, p.y, Some(l()));
                lum(i.colour) < 0.25 && i.rough < 0.4
            })
            .count();
        let share = clear as f32 / pts.len() as f32;
        assert!((0.02..0.15).contains(&share), "{:.1} % of the lake is clear ice", share * 100.0);
    }

    #[test]
    fn the_snow_meets_the_shore_as_white_as_the_land() {
        for deg in (0..360).step_by(15) {
            let (w, out) = lakeside::shore((deg as f32).to_radians());
            let p = w - out * 0.5;
            let c = ice_at(p.x, p.y, None).colour;
            for i in 0..3 {
                assert!((c[i] - LAND_SNOW[i]).abs() < 0.06, "at the shore at {deg}°: {c:?}");
            }
        }
    }

    #[test]
    fn pressure_cracks_run_across_the_lake() {
        let (c, r) = (LAKE_CENTER, LAKE_RADIUS);
        // Along a line across the lake, some points fall on a crack (dark) and most do not.
        let on =
            (-1600..1600).map(|k| c + Vec2::new(0.0, k as f32 * 0.05)).filter(|p| crack_dist(*p, c, r) < 0.1).count();
        assert!(on >= 1, "no crack crosses the lake");
        let mut seen = false;
        for k in 0..4000 {
            let p = c + Vec2::new((k % 63) as f32 - 31.0, (k / 63) as f32 - 31.0) * 1.3;
            if crack_dist(p, c, r) < 0.05 && terrain::lake_factor(p.x, p.y) < 0.9 {
                let i = ice_at(p.x, p.y, None);
                let off = ice_at(p.x + 3.0, p.y + 3.0, None);
                if crack_dist(Vec2::new(p.x + 3.0, p.y + 3.0), c, r) > 2.0 {
                    assert!(lum(i.colour) < lum(off.colour) || lum(off.colour) < 0.25, "a crack no darker than snow");
                    seen = true;
                }
            }
        }
        assert!(seen);
    }

    #[test]
    fn the_rink_is_dark_glossy_ice_with_a_snow_bank_round_it() {
        let r = l().rink;
        let mid = ice_at(r.centre.x, r.centre.y, Some(l()));
        assert!(lum(mid.colour) < 0.1 && mid.rough < 0.2, "the rink: {mid:?}");
        let bank = r.to_world(Vec2::new(0.0, r.half.y + 1.2));
        let b = ice_at(bank.x, bank.y, Some(l()));
        assert!(lum(b.colour) > 0.75 && b.rough > 0.7, "the bank: {b:?}");
    }

    #[test]
    fn tracks_and_footpaths_are_trodden_darker_than_the_snow_round_them() {
        for line in l().tracks.iter().chain(&l().footpaths) {
            let mut darker = 0;
            let mut n = 0;
            for w in line.windows(2) {
                let p = (w[0] + w[1]) / 2.0;
                if terrain::lake_factor(p.x, p.y) > 0.9 || l().rink.contains(p, 4.0) {
                    continue;
                }
                let side = (w[1] - w[0]).perp().normalize() * 3.0;
                let on = lum(ice_at(p.x, p.y, Some(l())).colour);
                let off = lum(ice_at(p.x + side.x, p.y + side.y, Some(l())).colour);
                n += 1;
                darker += (on < off - 0.08) as i32;
            }
            assert!(n > 0 && darker * 10 >= n * 7, "{darker} of {n} points along a path are trodden");
        }
    }

    /// Even the swept ice is dusted and scuffed, not a mirror: off the rink nothing on the lake is
    /// glossy enough to glare back at the low sun.
    #[test]
    fn nothing_but_the_rink_glares() {
        let r = l().rink;
        for j in -60..=60 {
            for i in -60..=60 {
                let p = LAKE_CENTER + Vec2::new(i as f32, j as f32) * LAKE_RADIUS / 60.0;
                if terrain::lake_factor(p.x, p.y) > 1.0 || r.contains(p, 0.5) {
                    continue;
                }
                let ice = ice_at(p.x, p.y, Some(l()));
                assert!(ice.rough >= 0.3, "glossy ice at {p}: {ice:?}");
            }
        }
    }

    fn texel(img: &Image, size: u32, x: u32, y: u32) -> [u8; 4] {
        let k = ((y * size + x) * 4) as usize;
        let d = img.data.as_ref().unwrap();
        [d[k], d[k + 1], d[k + 2], d[k + 3]]
    }

    /// The snow's drifts and grain (the normal map) and its colour are laid over the whole lake,
    /// not tiled: no stretch of the lake repeats another a tile away, which from the air shows
    /// as a checker.
    #[test]
    fn the_snow_does_not_repeat_across_the_lake() {
        let size = 512u32;
        let (colour, _, normals) = textures(LAKE_CENTER, LAKE_RADIUS, size);
        let (_, side) = extent(LAKE_CENTER, LAKE_RADIUS);
        let diff = |img: &Image, (dx, dy): (u32, u32)| {
            let mut sum = 0.0f32;
            let mut n = 0;
            // The middle of the lake, clear of the shore.
            for y in (size * 3 / 8..size * 5 / 8).step_by(3) {
                for x in (size * 3 / 8..size * 5 / 8).step_by(3) {
                    let (a, b) = (texel(img, size, x, y), texel(img, size, x + dx, y + dy));
                    sum += (0..3).map(|i| (a[i] as f32 - b[i] as f32).abs()).sum::<f32>();
                    n += 1;
                }
            }
            sum / n as f32
        };
        let px = |m: f32| (m / side * size as f32).round() as u32;
        for img in [&normals, &colour] {
            let far = diff(img, (px(37.0), px(23.0)));
            for lag in [6.0, 12.0, 24.0] {
                for off in [(px(lag), 0), (0, px(lag))] {
                    let near = diff(img, off);
                    assert!(near > 0.5 * far, "it repeats {lag} m away ({off:?}): {near} against {far}");
                }
            }
        }
    }

    #[test]
    fn the_textures_cover_the_lake_and_the_rink_tiles() {
        let (lo, side) = extent(LAKE_CENTER, LAKE_RADIUS);
        assert!(side > LAKE_RADIUS * 2.6);
        for deg in (0..360).step_by(10) {
            let (w, _) = lakeside::shore((deg as f32).to_radians());
            assert!(w.x > lo.x && w.y > lo.y && w.x < lo.x + side && w.y < lo.y + side, "the shore at {w} off the map");
        }
        let (c, r, _) = textures(LAKE_CENTER, LAKE_RADIUS, 32);
        assert_eq!(c.texture_descriptor.format, TextureFormat::Rgba8UnormSrgb);
        assert_eq!(r.texture_descriptor.format, TextureFormat::Rgba8Unorm);
        let rink = rink_texture(64);
        assert!(matches!(&rink.sampler, ImageSampler::Descriptor(d) if d.address_mode_u == ImageAddressMode::Repeat));
    }
}
