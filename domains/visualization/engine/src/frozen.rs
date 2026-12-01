//! The lake in winter: frozen, and snowed on.
//!
//! A mountain lake in December is mostly white: snow lies on the ice, blown into low ripples
//! across the wind and banked up along the shore. The wind sweeps some of it clear, and there the
//! ice shows dark and glossy; pressure cracks run across it, a grey line with the snow ridged
//! along it. On the Alpine Valley's lake people have been out: a rink is swept (its own glossy
//! mesh, see `lakeside`), sledges have worn tracks out to the ice-fishing huts, footpaths are
//! trodden from the shore to the rink, and the snow round the huts is trampled.
//!
//! All of that is painted, once, into two textures laid over the whole lake: the colour, and the
//! roughness (matte snow, glossy ice). [`ice_at`] is what they sample.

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
/// Clear black ice, where the wind has swept the snow off.
const CLEAR: [f32; 3] = [0.035, 0.055, 0.075];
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

/// The frozen lake's top at (x, z), with the lakeside's rink, tracks, paths and huts if `l`.
pub fn ice_at(x: f32, z: f32, l: Option<&Lakeside>) -> Ice {
    let p = Vec2::new(x, z);
    let (c, r) = lake_of(p);
    let shore = terrain::lake_factor(x, z);

    // Snow, rippled across the wind (from the west-north-west) into low drifts.
    let wind = Vec2::new(0.94, -0.34);
    let (a, b) = (p.dot(wind), p.dot(wind.perp()));
    let ripple = (a / 1.9 + 3.0 * gradient_noise(a / 15.0 + 3.0, b / 6.0 - 2.0)).sin();
    // (Gradient noise on the wind's axes: value noise shows its grid across a flat white lake.)
    let lumps =
        0.6 * gradient_noise(a / 23.0 + 5.0, b / 11.0 - 3.0) + 0.4 * gradient_noise(b / 7.0 - 1.0, a / 9.0 + 2.0);
    let drift = 0.97 + 0.06 * lumps + 0.03 * ripple;
    let mut col = scale(SNOW, drift);
    let mut rough = 0.88;

    // Deeper snow banked along the shore: as white as the land's, into which it runs.
    let bank = smoothstep(0.86, 0.99, shore + 0.04 * fbm(x / 5.0, z / 5.0, 2));
    col = mix(col, scale(LAND_SNOW, 1.0 + 0.03 * ripple * bank), bank);

    // Wind-cleared ice, away from the shore: long patches along the wind, a skim of snow streaking
    // across them and thinning out at their edges.
    let field = fbm(a / 60.0 + 11.0, b / 24.0 - 5.0, 3);
    let open = smoothstep(0.62, 0.68, field) * (1.0 - smoothstep(0.72, 0.84, shore));
    let streak = smoothstep(0.45, 0.85, fbm(a / 7.0 + 1.0, b / 0.8, 2));
    let skim = (streak * 0.55 + (1.0 - smoothstep(0.62, 0.67, field)) * 0.6).min(1.0);
    let cleared = mix(CLEAR, scale(SNOW, 0.85), skim);
    col = mix(col, cleared, open);
    rough += (0.10 + 0.6 * skim - rough) * open;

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

/// The lake's colour (sRGB) and roughness (linear, in green) textures, over [`extent`], `size`
/// pixels across.
pub fn textures(centre: Vec2, radius: f32, size: u32) -> (Image, Image) {
    let (lo, side) = extent(centre, radius);
    let l = lakeside::lakeside().filter(|l| lake_of(l.rink.centre).0 == centre);
    let n = size as usize;
    let mut px = vec![Ice { colour: [0.0; 3], rough: 0.0 }; n * n];
    let rows_per = n.div_ceil(crate::terrain_render::worker_threads());
    std::thread::scope(|s| {
        for (t, chunk) in px.chunks_mut(rows_per * n).enumerate() {
            s.spawn(move || {
                crate::terrain_render::background_priority();
                for (k, out) in chunk.iter_mut().enumerate() {
                    let (row, col) = (t * rows_per + k / n, k % n);
                    let x = lo.x + (col as f32 + 0.5) / size as f32 * side;
                    let z = lo.y + (row as f32 + 0.5) / size as f32 * side;
                    *out = ice_at(x, z, l);
                }
            });
        }
    });
    let colour = image(size, px.iter().map(|i| i.colour).collect(), true);
    let rough = image(size, px.iter().map(|i| [0.0, i.rough, 0.0]).collect(), false);
    (colour, rough)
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

    #[test]
    fn the_textures_cover_the_lake_and_the_rink_tiles() {
        let (lo, side) = extent(LAKE_CENTER, LAKE_RADIUS);
        assert!(side > LAKE_RADIUS * 2.6);
        for deg in (0..360).step_by(10) {
            let (w, _) = lakeside::shore((deg as f32).to_radians());
            assert!(w.x > lo.x && w.y > lo.y && w.x < lo.x + side && w.y < lo.y + side, "the shore at {w} off the map");
        }
        let (c, r) = textures(LAKE_CENTER, LAKE_RADIUS, 32);
        assert_eq!(c.texture_descriptor.format, TextureFormat::Rgba8UnormSrgb);
        assert_eq!(r.texture_descriptor.format, TextureFormat::Rgba8Unorm);
        let rink = rink_texture(64);
        assert!(matches!(&rink.sampler, ImageSampler::Descriptor(d) if d.address_mode_u == ImageAddressMode::Repeat));
    }
}
