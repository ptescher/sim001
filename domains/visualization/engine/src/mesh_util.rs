//! Procedural mesh helpers. Every mesh produced here is Solari-compatible:
//! TriangleList, U32 indices, POSITION/NORMAL/UV_0/TANGENT.

use bevy::asset::RenderAssetUsages;
use bevy::image::{Image, ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor};
use bevy::math::DVec3;
use bevy::mesh::{Indices, Mesh, PrimitiveTopology};
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};

#[derive(Default)]
pub struct GeoBuilder {
    pub pos: Vec<Vec3>,
    pub uv: Vec<Vec2>,
    pub idx: Vec<u32>,
}

impl GeoBuilder {
    pub fn vert(&mut self, p: Vec3, uv: Vec2) -> u32 {
        self.pos.push(p);
        self.uv.push(uv);
        (self.pos.len() - 1) as u32
    }

    /// Adds a triangle, flipping it if needed so its normal faces `outward`.
    pub fn tri(&mut self, a: u32, b: u32, c: u32, outward: Vec3) {
        let (pa, pb, pc) = (self.pos[a as usize], self.pos[b as usize], self.pos[c as usize]);
        let n = (pb - pa).cross(pc - pa);
        if n.length_squared() < 1e-14 {
            return;
        }
        if n.dot(outward) >= 0.0 {
            self.idx.extend([a, b, c]);
        } else {
            self.idx.extend([a, c, b]);
        }
    }

    pub fn quad(&mut self, a: u32, b: u32, c: u32, d: u32, outward: Vec3) {
        self.tri(a, b, c, outward);
        self.tri(a, c, d, outward);
    }

    pub fn build(self) -> Mesh {
        let pos: Vec<[f32; 3]> = self.pos.iter().map(|p| p.to_array()).collect();
        let uv: Vec<[f32; 2]> = self.uv.iter().map(|p| p.to_array()).collect();
        Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default())
            .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, pos)
            .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uv)
            .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, smooth_normals(&self.pos, &self.idx))
            .with_inserted_indices(Indices::U32(self.idx))
            .with_generated_tangents()
            .expect("tangent generation")
    }
}

/// Smooth vertex normals, each face counting by the angle it makes at the vertex. Done in double
/// precision: a model in metres has triangles of a few square millimetres, whose normals
/// underflow single precision, and a vertex with no normal leaves a hole in the shading.
fn smooth_normals(pos: &[Vec3], idx: &[u32]) -> Vec<[f32; 3]> {
    let mut acc = vec![DVec3::ZERO; pos.len()];
    let p = |i: u32| pos[i as usize].as_dvec3();
    for t in idx.as_chunks::<3>().0 {
        let (a, b, c) = (p(t[0]), p(t[1]), p(t[2]));
        let face = (b - a).cross(c - a).normalize_or_zero();
        for (k, (o, x, y)) in [(a, b, c), (b, c, a), (c, a, b)].into_iter().enumerate() {
            let angle = (x - o).normalize_or_zero().dot((y - o).normalize_or_zero()).clamp(-1.0, 1.0).acos();
            acc[t[k] as usize] += face * angle;
        }
    }
    acc.iter().map(|n| n.normalize_or(DVec3::Y).as_vec3().to_array()).collect()
}

/// Body of revolution-ish loft along +Z. Stations: (z, half_width, half_height, center_y).
pub fn loft(stations: &[(f32, f32, f32, f32)], center_x: f32, segments: usize, cap_ends: bool) -> Mesh {
    loft_n(stations, center_x, segments, cap_ends, 2.0)
}

/// A loft whose sections are `|x|^n + |y|^n = 1`: an ellipse for 2, a rounded rectangle for more.
pub fn loft_n(stations: &[(f32, f32, f32, f32)], center_x: f32, segments: usize, cap_ends: bool, n: f32) -> Mesh {
    let mut b = GeoBuilder::default();
    let mut rings = Vec::new();
    for (si, &(z, rx, ry, cy)) in stations.iter().enumerate() {
        let mut ring = Vec::new();
        for j in 0..=segments {
            let t = j as f32 / segments as f32 * std::f32::consts::TAU;
            let (c, s) = (t.cos(), t.sin());
            let p = Vec3::new(
                center_x + rx * c.signum() * c.abs().powf(2.0 / n),
                cy + ry * s.signum() * s.abs().powf(2.0 / n),
                z,
            );
            ring.push(b.vert(p, Vec2::new(j as f32 / segments as f32, si as f32 / (stations.len() - 1) as f32)));
        }
        rings.push(ring);
    }
    for i in 0..stations.len() - 1 {
        for j in 0..segments {
            let (a, bb, c, d) = (rings[i][j], rings[i][j + 1], rings[i + 1][j + 1], rings[i + 1][j]);
            let mid = (b.pos[a as usize] + b.pos[c as usize]) * 0.5;
            let cy = 0.5 * (stations[i].3 + stations[i + 1].3);
            let out = Vec3::new(mid.x - center_x, mid.y - cy, 0.0);
            // Use the slope of the loft for nose/tail-cone tris.
            let dz = (stations[i].1 - stations[i + 1].1).signum() * 0.2;
            b.quad(a, bb, c, d, out.normalize_or_zero() + Vec3::Z * dz);
        }
    }
    if cap_ends {
        for (si, dir) in [(0usize, -1.0f32), (stations.len() - 1, 1.0)] {
            let (z, _, _, cy) = stations[si];
            let center = b.vert(Vec3::new(center_x, cy, z), Vec2::splat(0.5));
            let ring: Vec<u32> = rings[si]
                .iter()
                .map(|&v| {
                    let p = b.pos[v as usize];
                    b.vert(p, Vec2::splat(0.5))
                })
                .collect();
            for j in 0..segments {
                b.tri(center, ring[j], ring[j + 1], Vec3::Z * dir);
            }
        }
    }
    b.build()
}

/// Cambered airfoil (NACA 4-digit style): returns (camber, half thickness) at chord fraction x.
fn airfoil(x: f32, thickness: f32, camber: f32) -> (f32, f32) {
    let p = 0.35;
    let yt =
        5.0 * thickness * (0.2969 * x.sqrt() - 0.126 * x - 0.3516 * x * x + 0.2843 * x.powi(3) - 0.1036 * x.powi(4));
    let yc = if x < p {
        camber / (p * p) * (2.0 * p * x - x * x)
    } else {
        camber / ((1.0 - p) * (1.0 - p)) * ((1.0 - 2.0 * p) + 2.0 * p * x - x * x)
    };
    (yc, yt.max(0.0))
}

pub struct PanelSpec {
    pub root_le: Vec3,
    pub tip_le: Vec3,
    pub root_chord: f32,
    pub tip_chord: f32,
    /// Panel "up" direction (normal of the chord plane).
    pub up: Vec3,
    /// Chord-fraction range of this piece (e.g. 0..0.74 for the wing, 0.74..1 for the aileron).
    pub x0: f32,
    pub x1: f32,
    pub thickness: f32,
    pub camber: f32,
    /// Subtracted from all positions (e.g. a hinge point).
    pub origin: Vec3,
}

/// Builds a lifting-surface piece as (top skin, bottom skin + edge caps).
pub fn airfoil_panel(s: &PanelSpec) -> (Mesh, Mesh) {
    let n = 14;
    let xs: Vec<f32> = (0..=n)
        .map(|i| {
            let t = i as f32 / n as f32;
            let x = 0.5 * (1.0 - (std::f32::consts::PI * t).cos());
            s.x0 + (s.x1 - s.x0) * x
        })
        .collect();
    let span_dir = (s.tip_le - s.root_le).normalize();
    let point = |k: usize, x: f32, top: bool| -> Vec3 {
        let (le, c) = if k == 0 { (s.root_le, s.root_chord) } else { (s.tip_le, s.tip_chord) };
        let (yc, yt) = airfoil(x, s.thickness, s.camber);
        // Keep a finite trailing edge thickness so the TE is not a knife edge.
        let yt = yt.max(0.004 / c);
        let y = if top { yc + yt } else { yc - yt };
        le + Vec3::Z * x * c + s.up * y * c - s.origin
    };

    let mut top = GeoBuilder::default();
    let mut bot = GeoBuilder::default();
    for (mb, is_top) in [(&mut top, true), (&mut bot, false)] {
        let mut rows = [Vec::new(), Vec::new()];
        for (k, row) in rows.iter_mut().enumerate() {
            for (i, &x) in xs.iter().enumerate() {
                row.push(mb.vert(point(k, x, is_top), Vec2::new(i as f32 / n as f32, k as f32)));
            }
        }
        let out = if is_top { s.up } else { -s.up };
        for i in 0..n {
            mb.quad(rows[0][i], rows[0][i + 1], rows[1][i + 1], rows[1][i], out);
        }
    }

    // Root/tip caps and chordwise cut faces go into the bottom mesh.
    for (k, dir) in [(0usize, -span_dir), (1, span_dir)] {
        let ids: Vec<(u32, u32)> = xs
            .iter()
            .map(|&x| (bot.vert(point(k, x, true), Vec2::ZERO), bot.vert(point(k, x, false), Vec2::ZERO)))
            .collect();
        for i in 0..n {
            bot.quad(ids[i].0, ids[i + 1].0, ids[i + 1].1, ids[i].1, dir);
        }
    }
    for (x, dir) in [(s.x0, -Vec3::Z), (s.x1, Vec3::Z)] {
        let a = bot.vert(point(0, x, true), Vec2::ZERO);
        let b = bot.vert(point(1, x, true), Vec2::ZERO);
        let c = bot.vert(point(1, x, false), Vec2::ZERO);
        let d = bot.vert(point(0, x, false), Vec2::ZERO);
        bot.quad(a, b, c, d, dir);
    }
    (top.build(), bot.build())
}

pub fn cuboid(size: Vec3) -> Mesh {
    Cuboid::new(size.x, size.y, size.z).mesh().build().with_generated_tangents().unwrap()
}

pub fn finish(mesh: Mesh) -> Mesh {
    mesh.with_generated_tangents().unwrap()
}

/// Builds an sRGB texture with a full CPU-generated mip chain and a repeating, anisotropic sampler.
pub fn texture(size: u32, f: impl Fn(f32, f32) -> [f32; 3]) -> Image {
    let mut level: Vec<[f32; 3]> = Vec::with_capacity((size * size) as usize);
    for y in 0..size {
        for x in 0..size {
            level.push(f(x as f32 / size as f32, y as f32 / size as f32));
        }
    }
    let to_srgb = |c: f32| {
        let c = c.clamp(0.0, 1.0);
        let s = if c <= 0.0031308 { c * 12.92 } else { 1.055 * c.powf(1.0 / 2.4) - 0.055 };
        (s * 255.0 + 0.5) as u8
    };
    let mut data = Vec::new();
    let mut s = size;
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
        let mut next = Vec::with_capacity((ns * ns) as usize);
        for y in 0..ns {
            for x in 0..ns {
                let mut acc = [0.0f32; 3];
                for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                    let p = level[((y * 2 + dy) * s + x * 2 + dx) as usize];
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
    // `Image::new` validates the data against mip 0 only, so attach the full chain afterwards.
    let mip0_len = (size * size * 4) as usize;
    let mut image = Image::new(
        Extent3d { width: size, height: size, depth_or_array_layers: 1 },
        TextureDimension::D2,
        data[..mip0_len].to_vec(),
        TextureFormat::Rgba8UnormSrgb,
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

/// An sRGB texture `width` by `height` texels (any size, not only square or a power of two) with
/// a full mip chain: `f` gives each texel's linear colour and its alpha, by its column and row. The
/// texels are worked out on every core. With `repeat` the sampler wraps, else it clamps (an
/// atlas).
pub fn texture_rgba(width: u32, height: u32, repeat: bool, f: impl Fn(u32, u32) -> [f32; 4] + Sync) -> Image {
    let (w, h) = (width as usize, height as usize);
    let mut level = vec![[0f32; 4]; w * h];
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get()).max(1);
    let rows = h.div_ceil(threads).max(1);
    std::thread::scope(|scope| {
        for (chunk, out) in level.chunks_mut(rows * w).enumerate() {
            let f = &f;
            scope.spawn(move || {
                for (i, c) in out.iter_mut().enumerate() {
                    *c = f((i % w) as u32, (chunk * rows + i / w) as u32);
                }
            });
        }
    });
    let to_srgb = |c: f32| {
        let c = c.clamp(0.0, 1.0);
        let s = if c <= 0.0031308 { c * 12.92 } else { 1.055 * c.powf(1.0 / 2.4) - 0.055 };
        (s * 255.0 + 0.5) as u8
    };
    let mut data = Vec::new();
    let (mut sw, mut sh, mut mips) = (w, h, 0);
    loop {
        for c in &level {
            data.extend_from_slice(&[
                to_srgb(c[0]),
                to_srgb(c[1]),
                to_srgb(c[2]),
                (c[3].clamp(0.0, 1.0) * 255.0 + 0.5) as u8,
            ]);
        }
        mips += 1;
        if sw == 1 && sh == 1 {
            break;
        }
        let (nw, nh) = ((sw / 2).max(1), (sh / 2).max(1));
        let mut next = Vec::with_capacity(nw * nh);
        for y in 0..nh {
            for x in 0..nw {
                let mut acc = [0.0f32; 4];
                for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                    let p = level[(y * 2 + dy).min(sh - 1) * sw + (x * 2 + dx).min(sw - 1)];
                    for i in 0..4 {
                        acc[i] += p[i] * 0.25;
                    }
                }
                next.push(acc);
            }
        }
        level = next;
        (sw, sh) = (nw, nh);
    }
    let mip0_len = w * h * 4;
    let mut image = Image::new(
        Extent3d { width, height, depth_or_array_layers: 1 },
        TextureDimension::D2,
        data[..mip0_len].to_vec(),
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::default(),
    );
    image.data = Some(data);
    image.texture_descriptor.mip_level_count = mips;
    let mode = if repeat { ImageAddressMode::Repeat } else { ImageAddressMode::ClampToEdge };
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: mode,
        address_mode_v: mode,
        mag_filter: ImageFilterMode::Linear,
        min_filter: ImageFilterMode::Linear,
        mipmap_filter: ImageFilterMode::Linear,
        anisotropy_clamp: 16,
        ..ImageSamplerDescriptor::linear()
    });
    image
}

/// Tangent-space normal map (linear RGBA8) from a tileable height function on [0,1)^2,
/// with a mip chain and a repeating sampler.
pub fn normal_map(size: u32, strength: f32, height: impl Fn(f32, f32) -> f32 + Sync) -> Image {
    let s = size as usize;
    let h: Vec<f32> = (0..s * s).map(|i| height((i % s) as f32 / size as f32, (i / s) as f32 / size as f32)).collect();
    let at = |x: isize, y: isize| h[(y.rem_euclid(s as isize) as usize) * s + x.rem_euclid(s as isize) as usize];
    let mut level: Vec<Vec3> = (0..s * s)
        .map(|i| {
            let (x, y) = ((i % s) as isize, (i / s) as isize);
            let dx = (at(x + 1, y) - at(x - 1, y)) * strength;
            let dy = (at(x, y + 1) - at(x, y - 1)) * strength;
            Vec3::new(-dx, -dy, 1.0).normalize()
        })
        .collect();
    let enc = |v: f32| ((v * 0.5 + 0.5).clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
    let mut data = Vec::new();
    let mut n = s;
    let mut mips = 0;
    loop {
        for v in &level {
            data.extend_from_slice(&[enc(v.x), enc(v.y), enc(v.z), 255]);
        }
        mips += 1;
        if n == 1 {
            break;
        }
        let m = n / 2;
        level = (0..m * m)
            .map(|i| {
                let (x, y) = (i % m, i / m);
                (level[2 * y * n + 2 * x]
                    + level[2 * y * n + 2 * x + 1]
                    + level[(2 * y + 1) * n + 2 * x]
                    + level[(2 * y + 1) * n + 2 * x + 1])
                    .normalize_or(Vec3::Z)
            })
            .collect();
        n = m;
    }
    let mut image = Image::new(
        Extent3d { width: size, height: size, depth_or_array_layers: 1 },
        TextureDimension::D2,
        data[..s * s * 4].to_vec(),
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

/// The side of the tiles a town-wide merged mesh is cut into (m): small enough that the camera
/// and the sun's cascades skip what they do not see (and the mountain's shade takes whole tiles
/// out of the shadow maps, `shade`), big enough to stay a few dozen draws.
pub const TOWN_TILE: f32 = 128.0;

/// Copies of meshes placed in the world, merged into one mesh a material (in the order the
/// materials first come).
#[derive(Default)]
pub struct ByMaterial(Vec<(Handle<StandardMaterial>, Mesh)>);

impl ByMaterial {
    pub fn add(&mut self, mat: &Handle<StandardMaterial>, mesh: &Mesh, at: Transform) {
        let placed = mesh.clone().transformed_by(at);
        match self.0.iter_mut().find(|(m, _)| m == mat) {
            Some((_, merged)) => merged.merge(&placed).expect("meshes built alike merge"),
            None => self.0.push((mat.clone(), placed)),
        }
    }

    pub fn into_parts(self) -> Vec<(Handle<StandardMaterial>, Mesh)> {
        self.0
    }
}

/// A merged mesh cut into square tiles `size` metres a side (in x and z), each triangle going to
/// the tile its centre is in, with every vertex attribute carried over. A mesh with attributes
/// of a kind this does not know is left whole.
pub fn tiles(mesh: Mesh, size: f32) -> Vec<Mesh> {
    use bevy::mesh::VertexAttributeValues as V;
    let Some(Indices::U32(idx)) = mesh.indices() else { return vec![mesh] };
    let Some(V::Float32x3(pos)) = mesh.attribute(Mesh::ATTRIBUTE_POSITION) else { return vec![mesh] };
    let known =
        |v: &V| matches!(v, V::Float32(_) | V::Float32x2(_) | V::Float32x3(_) | V::Float32x4(_) | V::Unorm8x4(_));
    if !mesh.attributes().all(|(_, v)| known(v)) {
        return vec![mesh];
    }
    let mut groups: std::collections::BTreeMap<(i32, i32), Vec<u32>> = Default::default();
    for t in idx.as_chunks::<3>().0 {
        let c = t.iter().fold(Vec3::ZERO, |a, &i| a + Vec3::from(pos[i as usize])) / 3.0;
        groups.entry(((c.x / size).floor() as i32, (c.z / size).floor() as i32)).or_default().extend_from_slice(t);
    }
    if groups.len() <= 1 {
        return vec![mesh];
    }
    groups
        .into_values()
        .map(|tri| {
            // The tile's own vertices, in the order its triangles first use them.
            let mut map = std::collections::HashMap::new();
            let mut keep: Vec<usize> = Vec::new();
            let idx: Vec<u32> = tri
                .iter()
                .map(|&i| {
                    *map.entry(i).or_insert_with(|| {
                        keep.push(i as usize);
                        (keep.len() - 1) as u32
                    })
                })
                .collect();
            let mut out = Mesh::new(PrimitiveTopology::TriangleList, mesh.asset_usage);
            for (attr, values) in mesh.attributes() {
                let picked = match values {
                    V::Float32(a) => V::Float32(keep.iter().map(|&i| a[i]).collect()),
                    V::Float32x2(a) => V::Float32x2(keep.iter().map(|&i| a[i]).collect()),
                    V::Float32x3(a) => V::Float32x3(keep.iter().map(|&i| a[i]).collect()),
                    V::Float32x4(a) => V::Float32x4(keep.iter().map(|&i| a[i]).collect()),
                    V::Unorm8x4(a) => V::Unorm8x4(keep.iter().map(|&i| a[i]).collect()),
                    _ => unreachable!("only known attributes are tiled"),
                };
                out.insert_attribute(*attr, picked);
            }
            out.insert_indices(Indices::U32(idx));
            out
        })
        .collect()
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_merged_mesh_is_cut_into_tiles_with_every_triangle_kept() {
        use super::*;
        // Quads every 50 m along x: 500 m of them in 128 m tiles is four tiles.
        let mut b = GeoBuilder::default();
        for k in 0..10 {
            let x = k as f32 * 50.0 + 1.0;
            let v: Vec<u32> = [
                Vec3::new(x, 0.0, 0.0),
                Vec3::new(x + 1.0, 0.0, 0.0),
                Vec3::new(x + 1.0, 1.0, 0.0),
                Vec3::new(x, 1.0, 0.0),
            ]
            .iter()
            .map(|p| b.vert(*p, Vec2::ZERO))
            .collect();
            b.quad(v[0], v[1], v[2], v[3], Vec3::Z);
        }
        let whole = b.build();
        let names: Vec<_> = whole.attributes().map(|(a, _)| a.id).collect();
        let tiles = tiles(whole, TOWN_TILE);
        assert_eq!(tiles.len(), 4);
        assert_eq!(tiles.iter().map(|t| t.indices().unwrap().len()).sum::<usize>(), 60);
        for t in &tiles {
            assert_eq!(t.attributes().map(|(a, _)| a.id).collect::<Vec<_>>(), names);
            let pos = t.attribute(Mesh::ATTRIBUTE_POSITION).and_then(|a| a.as_float3()).unwrap();
            let lo = pos.iter().map(|p| p[0]).fold(f32::MAX, f32::min);
            let hi = pos.iter().map(|p| p[0]).fold(f32::MIN, f32::max);
            assert!(hi - lo < TOWN_TILE, "a tile spans {lo}..{hi}");
        }
    }

    /// Houses of one material, each placed in the world, are one mesh: every triangle of every
    /// house, where its transform puts it, its normals turned with it.
    #[test]
    fn placed_meshes_merge_by_material_in_the_worlds_frame() {
        use super::*;
        let mut mats = Assets::<StandardMaterial>::default();
        let (a, b) = (mats.add(StandardMaterial::default()), mats.add(StandardMaterial::default()));
        let house = crate::building::house(Vec3::new(12.0, 7.0, 8.0));
        let n = house.walls.indices().unwrap().len();
        let at = [
            Transform::from_xyz(100.0, 5.0, 0.0),
            Transform::from_xyz(-40.0, 0.0, 300.0).with_rotation(Quat::from_rotation_y(1.0)),
            Transform::from_xyz(0.0, 0.0, 0.0),
        ];
        let mut merged = ByMaterial::default();
        merged.add(&a, &house.walls, at[0]);
        merged.add(&a, &house.walls, at[1]);
        merged.add(&b, &house.roof, at[2]);
        let parts = merged.into_parts();
        assert_eq!(parts.len(), 2, "one mesh a material");
        let (mat, walls) = &parts[0];
        assert_eq!(mat, &a);
        assert_eq!(walls.indices().unwrap().len(), 2 * n, "every triangle of both houses");
        let pos = walls.attribute(Mesh::ATTRIBUTE_POSITION).and_then(|v| v.as_float3()).unwrap();
        let nor = walls.attribute(Mesh::ATTRIBUTE_NORMAL).and_then(|v| v.as_float3()).unwrap();
        let src = house.walls.attribute(Mesh::ATTRIBUTE_POSITION).and_then(|v| v.as_float3()).unwrap();
        let src_n = house.walls.attribute(Mesh::ATTRIBUTE_NORMAL).and_then(|v| v.as_float3()).unwrap();
        let k = src.len();
        for (i, p) in src.iter().enumerate() {
            for (h, t) in at[..2].iter().enumerate() {
                let want = t.transform_point(Vec3::from(*p));
                assert!(Vec3::from(pos[h * k + i]).distance(want) < 1e-3, "house {h} vertex {i}");
                let want_n = t.rotation * Vec3::from(src_n[i]);
                assert!(Vec3::from(nor[h * k + i]).distance(want_n) < 1e-4, "house {h} normal {i}");
            }
        }
        let idx: Vec<usize> = walls.indices().unwrap().iter().collect();
        assert!(idx[n..].iter().all(|&i| i >= k), "the second house's triangles use its own vertices");
        assert_eq!(parts[1].1.indices().unwrap().len(), house.roof.indices().unwrap().len());
    }

    /// Parts of a model in metres have triangles of a few square millimetres. Their vertices
    /// still get unit normals: a zero one turns the shading into a hole.
    #[test]
    fn tiny_triangles_still_get_unit_normals() {
        use super::*;
        for size in [1.0f32, 1e-2, 3e-3, 1e-3] {
            let mut b = GeoBuilder::default();
            let v: Vec<u32> = [Vec3::ZERO, Vec3::X * size, Vec3::new(size, size, 0.0), Vec3::Y * size]
                .iter()
                .map(|p| b.vert(*p, Vec2::ZERO))
                .collect();
            b.quad(v[0], v[1], v[2], v[3], Vec3::Z);
            let m = b.build();
            let n = m.attribute(Mesh::ATTRIBUTE_NORMAL).and_then(|a| a.as_float3()).unwrap();
            for p in n {
                assert!((Vec3::from(*p).length() - 1.0).abs() < 1e-3, "size {size}: normal {p:?}");
                assert!(p[2] > 0.99, "size {size}: normal {p:?} does not face out");
            }
        }
    }

    #[test]
    fn mip_chain_keeps_colour() {
        let img = super::texture(64, |_, _| [0.1, 0.3, 0.05]);
        let data = img.data.as_ref().unwrap();
        let mip0 = &data[0..4];
        let last = &data[data.len() - 4..];
        println!("mips {} len {} mip0 {:?} last {:?}", img.texture_descriptor.mip_level_count, data.len(), mip0, last);
        assert_eq!(mip0, last);
    }
}
