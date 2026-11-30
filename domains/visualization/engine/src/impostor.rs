//! Impostors: the trees of the middle distance (90 to 700 m) as one picture each.
//!
//! Out there a tree is a few dozen pixels tall, but its reduced mesh is still hundreds of alpha-cut
//! cards, and the depth prepass tests every texel of every layer of them. An impostor is the same
//! tree drawn beforehand, on the CPU while the loading screen shows: each tree variant from
//! [`AZIMUTHS`] directions round it at each of [`ROWS`] heights, into one layer of a texture array
//! each (the colour, and the normal in the tree's own frame). In the view a tree is then one quad
//! that turns about the vertical to face the camera ([`impostor.wesl`]), showing the picture taken
//! from nearest the camera's direction. It is lit as the cards are, by its normals.
//!
//! A picture taken from above is the tree projected along the view onto the vertical plane through
//! its axis (an oblique projection), so that the upright quad, seen from that height, covers what
//! the tree would. Its top and bottom reach past the tree's by `r tan(elevation)` to make room.
//!
//! `SIM001_IMPOSTORS=0` draws the reduced trees instead, to compare.

use bevy::asset::{RenderAssetUsages, embedded_asset};
use bevy::image::{ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor};
use bevy::mesh::{Indices, MeshVertexBufferLayoutRef, PrimitiveTopology};
use bevy::pbr::{ExtendedMaterial, MaterialExtension, MaterialExtensionKey, MaterialExtensionPipeline};
use bevy::prelude::*;
use bevy::render::render_resource::{
    AsBindGroup, Extent3d, RenderPipelineDescriptor, SpecializedMeshPipelineError, TextureDimension, TextureFormat,
    TextureViewDescriptor, TextureViewDimension,
};
use bevy::shader::ShaderRef;
use std::f32::consts::TAU;

/// Directions round a tree it is pictured from.
pub const AZIMUTHS: usize = 8;
/// Heights it is pictured from: 0°, 20° and 40° above the horizontal (in its own proportions).
pub const ROWS: usize = 3;
pub const ROW_STEP: f32 = 20.0 * std::f32::consts::PI / 180.0;
pub const FRAMES: usize = AZIMUTHS * ROWS;
/// A picture's size: a 20 m tree is about 380 pixels tall at 90 m (at full scale), where the
/// impostor takes over, but by then TAA and the haze soften it; 256 looks the same there.
pub const WIDTH: usize = 128;
pub const HEIGHT: usize = 256;
/// Each texel is the mean of this many samples a side.
const SUPER: usize = 2;
/// The cards' alpha cut.
const CUT: f32 = 0.5;

/// Whether the middle distance is drawn as impostors.
pub fn enabled() -> bool {
    std::env::var("SIM001_IMPOSTORS").map_or(true, |v| v != "0")
}

/// What one tree variant is made of: its wood and its cards, with their textures.
pub struct Source<'a> {
    pub wood: &'a Mesh,
    pub bark: &'a Image,
    /// The bark material's UV scale.
    pub bark_scale: Vec2,
    /// None for a bare tree (an aspen in winter).
    pub foliage: Option<(&'a Mesh, &'a Image)>,
}

/// How far a variant reaches: its radius about its axis, and its lowest and highest point (in its
/// mesh's units).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shape {
    pub r: f32,
    pub ymin: f32,
    pub ymax: f32,
}

impl Shape {
    /// The picture's top and bottom from a row's height (its tangent): room for the oblique view.
    fn span(&self, tan_e: f32) -> (f32, f32) {
        (self.ymax + self.r * tan_e, self.ymin - self.r * tan_e)
    }
}

/// The pictures of every variant, ready to upload: layer `variant * FRAMES + row * AZIMUTHS + k`.
pub struct ImpostorBake {
    pub shapes: Vec<Shape>,
    albedo: Vec<u8>,
    normal: Vec<u8>,
    mips: u32,
}

/// A texture as the bake reads it: level 0, nearest texel, repeating.
struct Tex<'a> {
    data: &'a [u8],
    w: usize,
    h: usize,
    scale: Vec2,
}

impl<'a> Tex<'a> {
    fn of(image: &'a Image, scale: Vec2) -> Self {
        let (w, h) = (image.width() as usize, image.height() as usize);
        let data = image.data.as_deref().unwrap_or(&[]);
        assert!(data.len() >= w * h * 4, "an RGBA8 texture");
        Tex { data, w, h, scale }
    }

    fn sample(&self, uv: Vec2) -> [u8; 4] {
        let u = (uv.x * self.scale.x).rem_euclid(1.0);
        let v = (uv.y * self.scale.y).rem_euclid(1.0);
        let x = ((u * self.w as f32) as usize).min(self.w - 1);
        let y = ((v * self.h as f32) as usize).min(self.h - 1);
        let i = (y * self.w + x) * 4;
        [self.data[i], self.data[i + 1], self.data[i + 2], self.data[i + 3]]
    }
}

/// A mesh's triangles, with the texture they are painted with and whether it is cut.
struct Part<'a> {
    pos: &'a [[f32; 3]],
    nrm: &'a [[f32; 3]],
    uv: &'a [[f32; 2]],
    idx: Vec<u32>,
    tex: Tex<'a>,
    cut: bool,
}

impl<'a> Part<'a> {
    fn of(mesh: &'a Mesh, tex: Tex<'a>, cut: bool) -> Self {
        use bevy::mesh::VertexAttributeValues as V;
        let pos = match mesh.attribute(Mesh::ATTRIBUTE_POSITION) {
            Some(V::Float32x3(p)) => p.as_slice(),
            _ => &[],
        };
        let nrm = match mesh.attribute(Mesh::ATTRIBUTE_NORMAL) {
            Some(V::Float32x3(n)) => n.as_slice(),
            _ => &[],
        };
        let uv = match mesh.attribute(Mesh::ATTRIBUTE_UV_0) {
            Some(V::Float32x2(t)) => t.as_slice(),
            _ => &[],
        };
        let idx = match mesh.indices() {
            Some(Indices::U32(i)) => i.clone(),
            Some(Indices::U16(i)) => i.iter().map(|&k| k as u32).collect(),
            None => (0..pos.len() as u32).collect(),
        };
        assert!(nrm.len() == pos.len() && uv.len() == pos.len(), "a tree mesh has normals and UVs");
        Part { pos, nrm, uv, idx, tex, cut }
    }
}

fn srgb_to_linear(c: u8) -> f32 {
    let c = c as f32 / 255.0;
    if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
}

fn linear_to_srgb(c: f32) -> u8 {
    let c = c.clamp(0.0, 1.0);
    let s = if c <= 0.0031308 { c * 12.92 } else { 1.055 * c.powf(1.0 / 2.4) - 0.055 };
    (s * 255.0 + 0.5) as u8
}

/// A variant's reach, from all its vertices.
fn shape(parts: &[Part]) -> Shape {
    let mut s = Shape { r: 0.0, ymin: f32::MAX, ymax: f32::MIN };
    for p in parts.iter().flat_map(|p| p.pos) {
        s.r = s.r.max((p[0] * p[0] + p[2] * p[2]).sqrt());
        s.ymin = s.ymin.min(p[1]);
        s.ymax = s.ymax.max(p[1]);
    }
    s
}

/// The direction a frame is pictured from (from the tree towards the camera), its right, and the
/// horizontal normal of the plane the tree is projected onto, in the tree's frame.
pub fn frame_axes(k: usize, row: usize) -> (Vec3, Vec3, Vec3) {
    let theta = k as f32 * TAU / AZIMUTHS as f32;
    let e = row as f32 * ROW_STEP;
    let (s, c) = theta.sin_cos();
    let d = Vec3::new(s * e.cos(), e.sin(), c * e.cos());
    let n = Vec3::new(s, 0.0, c);
    (d, Vec3::Y.cross(n), n)
}

/// One picture at `SUPER` times the size: linear colour and alpha, and the normal.
fn render(parts: &[Part], shape: Shape, k: usize, row: usize) -> (Vec<[f32; 4]>, Vec<Vec3>) {
    let (w, h) = (WIDTH * SUPER, HEIGHT * SUPER);
    let (d, right, n) = frame_axes(k, row);
    let tan_e = (row as f32 * ROW_STEP).tan();
    let (top, bottom) = shape.span(tan_e);
    let to_px = |p: Vec3| -> Vec3 {
        let u = p.dot(right);
        let v = p.y - p.dot(n) * tan_e;
        Vec3::new((u + shape.r) / (2.0 * shape.r) * w as f32, (top - v) / (top - bottom) * h as f32, p.dot(d))
    };
    let mut colour = vec![[0.0f32; 4]; w * h];
    let mut normal = vec![Vec3::ZERO; w * h];
    let mut depth = vec![f32::MIN; w * h];
    for part in parts {
        for t in part.idx.as_chunks::<3>().0 {
            let i = [t[0] as usize, t[1] as usize, t[2] as usize];
            let s = i.map(|i| to_px(Vec3::from(part.pos[i])));
            let area = (s[1].x - s[0].x) * (s[2].y - s[0].y) - (s[2].x - s[0].x) * (s[1].y - s[0].y);
            if area.abs() < 1e-9 {
                continue;
            }
            let x0 = s.iter().map(|p| p.x).fold(f32::MAX, f32::min).floor().max(0.0) as usize;
            let x1 = (s.iter().map(|p| p.x).fold(f32::MIN, f32::max).ceil() as usize).min(w);
            let y0 = s.iter().map(|p| p.y).fold(f32::MAX, f32::min).floor().max(0.0) as usize;
            let y1 = (s.iter().map(|p| p.y).fold(f32::MIN, f32::max).ceil() as usize).min(h);
            for y in y0..y1 {
                for x in x0..x1 {
                    let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
                    let edge = |a: Vec3, b: Vec3| (b.x - a.x) * (py - a.y) - (px - a.x) * (b.y - a.y);
                    let b0 = edge(s[1], s[2]) / area;
                    let b1 = edge(s[2], s[0]) / area;
                    let b2 = 1.0 - b0 - b1;
                    if b0 < 0.0 || b1 < 0.0 || b2 < 0.0 {
                        continue;
                    }
                    let z = b0 * s[0].z + b1 * s[1].z + b2 * s[2].z;
                    let o = y * w + x;
                    if z <= depth[o] {
                        continue;
                    }
                    let uv = Vec2::from(part.uv[i[0]]) * b0
                        + Vec2::from(part.uv[i[1]]) * b1
                        + Vec2::from(part.uv[i[2]]) * b2;
                    let texel = part.tex.sample(uv);
                    if part.cut && (texel[3] as f32 / 255.0) < CUT {
                        continue;
                    }
                    let nv = Vec3::from(part.nrm[i[0]]) * b0
                        + Vec3::from(part.nrm[i[1]]) * b1
                        + Vec3::from(part.nrm[i[2]]) * b2;
                    depth[o] = z;
                    colour[o] = [srgb_to_linear(texel[0]), srgb_to_linear(texel[1]), srgb_to_linear(texel[2]), 1.0];
                    normal[o] = nv.normalize_or(Vec3::Z);
                }
            }
        }
    }
    (colour, normal)
}

/// A level from the one above (or from the supersampled picture), averaging `f`×`f` blocks: the
/// colour and the normal weighted by alpha, so the clear texels do not darken the edges.
fn reduce(colour: &[[f32; 4]], normal: &[Vec3], w: usize, h: usize, f: usize) -> (Vec<[f32; 4]>, Vec<Vec3>) {
    let (nw, nh) = ((w / f).max(1), (h / f).max(1));
    let mut c = vec![[0.0f32; 4]; nw * nh];
    let mut n = vec![Vec3::ZERO; nw * nh];
    for y in 0..nh {
        for x in 0..nw {
            let (mut rgb, mut a, mut wsum, mut nv) = (Vec3::ZERO, 0.0, 0.0, Vec3::ZERO);
            let mut count = 0.0;
            for dy in 0..f {
                for dx in 0..f {
                    let o = (y * f + dy).min(h - 1) * w + (x * f + dx).min(w - 1);
                    let p = colour[o];
                    // A clear texel still carries its dilated colour, at a small weight.
                    let wt = p[3] + 1e-3;
                    rgb += Vec3::new(p[0], p[1], p[2]) * wt;
                    nv += normal[o] * wt;
                    wsum += wt;
                    a += p[3];
                    count += 1.0;
                }
            }
            let rgb = rgb / wsum;
            c[y * nw + x] = [rgb.x, rgb.y, rgb.z, a / count];
            n[y * nw + x] = nv.normalize_or(Vec3::Z);
        }
    }
    (c, n)
}

/// Gives the clear texels the colour and normal of the leaves next to them, so that filtering at
/// a leaf's edge blends with leaf, not black.
fn dilate(colour: &mut [[f32; 4]], normal: &mut [Vec3], w: usize, h: usize) {
    let mut filled: Vec<bool> = colour.iter().map(|p| p[3] > 0.0).collect();
    for _ in 0..8 {
        let mut next = filled.clone();
        for y in 0..h {
            for x in 0..w {
                let o = y * w + x;
                if filled[o] {
                    continue;
                }
                let (mut rgb, mut nv, mut k) = (Vec3::ZERO, Vec3::ZERO, 0.0);
                for (dx, dy) in [(-1i32, 0i32), (1, 0), (0, -1), (0, 1)] {
                    let (nx, ny) = (x as i32 + dx, y as i32 + dy);
                    if nx < 0 || ny < 0 || nx >= w as i32 || ny >= h as i32 {
                        continue;
                    }
                    let q = ny as usize * w + nx as usize;
                    if filled[q] {
                        rgb += Vec3::new(colour[q][0], colour[q][1], colour[q][2]);
                        nv += normal[q];
                        k += 1.0;
                    }
                }
                if k > 0.0 {
                    let rgb = rgb / k;
                    colour[o] = [rgb.x, rgb.y, rgb.z, 0.0];
                    normal[o] = nv.normalize_or(Vec3::Z);
                    next[o] = true;
                }
            }
        }
        filled = next;
    }
}

/// One layer, every level: the colour (sRGB) and the normal (`n * 0.5 + 0.5`), with the alpha of
/// each level scaled so the area past the cut stays as at level 0 (the trees do not thin out).
fn layer(parts: &[Part], shape: Shape, k: usize, row: usize) -> (Vec<u8>, Vec<u8>, u32) {
    let (colour, normal) = render(parts, shape, k, row);
    let (mut c, mut n) = reduce(&colour, &normal, WIDTH * SUPER, HEIGHT * SUPER, SUPER);
    let (mut w, mut h) = (WIDTH, HEIGHT);
    let coverage = |px: &[[f32; 4]], s: f32| px.iter().filter(|p| p[3] * s >= CUT).count() as f32 / px.len() as f32;
    let target = coverage(&c, 1.0);
    let (mut albedo, mut normals) = (Vec::new(), Vec::new());
    let mut mips = 0;
    loop {
        dilate(&mut c, &mut n, w, h);
        let scale = if mips == 0 {
            1.0
        } else {
            let (mut lo, mut hi) = (0.5f32, 8.0f32);
            for _ in 0..16 {
                let mid = 0.5 * (lo + hi);
                if coverage(&c, mid) < target {
                    lo = mid;
                } else {
                    hi = mid;
                }
            }
            hi
        };
        for (p, nv) in c.iter().zip(&n) {
            let a = ((p[3] * scale).clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
            albedo.extend_from_slice(&[linear_to_srgb(p[0]), linear_to_srgb(p[1]), linear_to_srgb(p[2]), a]);
            let e = |x: f32| ((x * 0.5 + 0.5).clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
            normals.extend_from_slice(&[e(nv.x), e(nv.y), e(nv.z), a]);
        }
        mips += 1;
        if w == 1 && h == 1 {
            break;
        }
        (c, n) = reduce(&c, &n, w, h, 2);
        (w, h) = ((w / 2).max(1), (h / 2).max(1));
    }
    (albedo, normals, mips)
}

/// Pictures every variant from every frame's direction, on all the cores.
pub fn bake(sources: &[Source]) -> ImpostorBake {
    let variants: Vec<Vec<Part>> = sources
        .iter()
        .map(|s| {
            let mut parts = vec![Part::of(s.wood, Tex::of(s.bark, s.bark_scale), false)];
            if let Some((mesh, image)) = s.foliage {
                parts.push(Part::of(mesh, Tex::of(image, Vec2::ONE), true));
            }
            parts
        })
        .collect();
    let shapes: Vec<Shape> = variants.iter().map(|p| shape(p)).collect();
    let jobs = variants.len() * FRAMES;
    let next = std::sync::atomic::AtomicUsize::new(0);
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get());
    let mut layers: Vec<Option<(Vec<u8>, Vec<u8>, u32)>> = (0..jobs).map(|_| None).collect();
    let done: Vec<Vec<(usize, (Vec<u8>, Vec<u8>, u32))>> = std::thread::scope(|scope| {
        let handles: Vec<_> = (0..threads)
            .map(|_| {
                scope.spawn(|| {
                    let mut out = Vec::new();
                    loop {
                        let j = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        if j >= jobs {
                            break;
                        }
                        let (v, f) = (j / FRAMES, j % FRAMES);
                        out.push((j, layer(&variants[v], shapes[v], f % AZIMUTHS, f / AZIMUTHS)));
                    }
                    out
                })
            })
            .collect();
        handles.into_iter().map(|h| h.join().expect("an impostor bake thread")).collect()
    });
    for (j, l) in done.into_iter().flatten() {
        layers[j] = Some(l);
    }
    let (mut albedo, mut normal, mut mips) = (Vec::new(), Vec::new(), 0);
    for (a, n, m) in layers.into_iter().flatten() {
        albedo.extend(a);
        normal.extend(n);
        mips = m;
    }
    ImpostorBake { shapes, albedo, normal, mips }
}

impl ImpostorBake {
    fn layers(&self) -> u32 {
        (self.shapes.len() * FRAMES) as u32
    }

    fn image(&self, data: Vec<u8>, format: TextureFormat) -> Image {
        let level0 = WIDTH * HEIGHT * 4;
        // Bevy's image takes level 0 of one layer to describe; the rest is set after.
        let mut img = Image::new(
            Extent3d { width: WIDTH as u32, height: HEIGHT as u32, depth_or_array_layers: self.layers() },
            TextureDimension::D2,
            vec![0; level0 * self.layers() as usize],
            format,
            RenderAssetUsages::RENDER_WORLD,
        );
        img.data = Some(data);
        img.texture_descriptor.mip_level_count = self.mips;
        img.texture_view_descriptor =
            Some(TextureViewDescriptor { dimension: Some(TextureViewDimension::D2Array), ..default() });
        img.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
            address_mode_u: ImageAddressMode::ClampToEdge,
            address_mode_v: ImageAddressMode::ClampToEdge,
            mag_filter: ImageFilterMode::Linear,
            min_filter: ImageFilterMode::Linear,
            mipmap_filter: ImageFilterMode::Linear,
            ..ImageSamplerDescriptor::linear()
        });
        img
    }

    /// The colour and normal arrays, and a quad for each variant.
    pub fn upload(mut self, images: &mut Assets<Image>, meshes: &mut Assets<Mesh>) -> ImpostorHandles {
        let quads = self.shapes.iter().enumerate().map(|(v, s)| meshes.add(quad(v, *s))).collect();
        let (albedo, normal) = (std::mem::take(&mut self.albedo), std::mem::take(&mut self.normal));
        let albedo = images.add(self.image(albedo, TextureFormat::Rgba8UnormSrgb));
        let normal = images.add(self.image(normal, TextureFormat::Rgba8Unorm));
        ImpostorHandles { quads, albedo, normal }
    }
}

/// The quad of variant `v`: its corners at the variant's reach (the shader turns it to the camera
/// and stretches it to the row's span). The variant's index is in the U coordinate (`4 v + 1 + u`),
/// and two more points, which no triangle uses, widen its bounds to wherever it can turn.
pub fn quad(v: usize, s: Shape) -> Mesh {
    let max_tan = ((ROWS - 1) as f32 * ROW_STEP).tan();
    let (top, bottom) = s.span(max_tan);
    let base = 4.0 * v as f32 + 1.0;
    let pos = vec![
        [-s.r, s.ymax, 0.0],
        [s.r, s.ymax, 0.0],
        [s.r, s.ymin, 0.0],
        [-s.r, s.ymin, 0.0],
        [0.0, top, s.r],
        [0.0, bottom, -s.r],
    ];
    let uv = vec![[base, 0.0], [base + 1.0, 0.0], [base + 1.0, 1.0], [base, 1.0], [base, 0.0], [base, 1.0]];
    Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD)
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, pos)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0, 0.0, 1.0]; 6])
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uv)
        .with_inserted_indices(Indices::U32(vec![0, 3, 2, 0, 2, 1]))
}

/// The impostors on the GPU.
#[derive(Clone)]
pub struct ImpostorHandles {
    pub quads: Vec<Handle<Mesh>>,
    pub albedo: Handle<Image>,
    pub normal: Handle<Image>,
}

impl ImpostorHandles {
    /// A material for the pictures with a card material's tint and surface.
    pub fn material(&self, base: &StandardMaterial) -> ImpostorMaterial {
        ExtendedMaterial {
            base: StandardMaterial {
                base_color: base.base_color,
                emissive: base.emissive,
                perceptual_roughness: base.perceptual_roughness,
                reflectance: base.reflectance,
                alpha_mode: AlphaMode::Mask(CUT),
                cull_mode: None,
                ..default()
            },
            extension: Impostor { albedo: self.albedo.clone(), normal: self.normal.clone() },
        }
    }
}

pub type ImpostorMaterial = ExtendedMaterial<StandardMaterial, Impostor>;

/// The pictures a quad shows.
#[derive(Asset, AsBindGroup, Reflect, Debug, Clone)]
pub struct Impostor {
    #[texture(100, dimension = "2d_array")]
    #[sampler(101)]
    albedo: Handle<Image>,
    #[texture(102, dimension = "2d_array")]
    normal: Handle<Image>,
}

const SHADER: &str = "embedded://visualization_engine/impostor.wesl";

impl MaterialExtension for Impostor {
    fn vertex_shader() -> ShaderRef {
        SHADER.into()
    }
    fn fragment_shader() -> ShaderRef {
        SHADER.into()
    }
    fn prepass_vertex_shader() -> ShaderRef {
        SHADER.into()
    }
    fn prepass_fragment_shader() -> ShaderRef {
        SHADER.into()
    }

    fn specialize(
        _pipeline: &MaterialExtensionPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        _layout: &MeshVertexBufferLayoutRef,
        key: MaterialExtensionKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        // Lit once, as the cards are: the prepass cuts, the main pass draws where it left its depth.
        crate::cards::lit_once_pipeline(descriptor, key.mesh_key);
        Ok(())
    }
}

pub fn impostor_plugin(app: &mut App) {
    embedded_asset!(app, "impostor.wesl");
    app.add_plugins(MaterialPlugin::<ImpostorMaterial>::default());
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tex(w: usize, h: usize, px: [u8; 4]) -> Image {
        let mut img = Image::new(
            Extent3d { width: w as u32, height: h as u32, depth_or_array_layers: 1 },
            TextureDimension::D2,
            px.repeat(w * h),
            TextureFormat::Rgba8UnormSrgb,
            RenderAssetUsages::default(),
        );
        img.sampler = ImageSampler::Default;
        img
    }

    /// A card standing in the XY plane, facing +Z: x in [-1, 1], y in [0, 4].
    fn card() -> Mesh {
        Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default())
            .with_inserted_attribute(
                Mesh::ATTRIBUTE_POSITION,
                vec![[-1.0, 0.0, 0.0], [1.0, 0.0, 0.0], [1.0, 4.0, 0.0], [-1.0, 4.0, 0.0]],
            )
            .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0, 0.0, 1.0f32]; 4])
            .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, vec![[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0f32]])
            .with_inserted_indices(Indices::U32(vec![0, 1, 2, 0, 2, 3]))
    }

    fn empty() -> Mesh {
        Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default())
            .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, Vec::<[f32; 3]>::new())
            .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, Vec::<[f32; 3]>::new())
            .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, Vec::<[f32; 2]>::new())
            .with_inserted_indices(Indices::U32(vec![]))
    }

    fn alpha(data: &[u8], x: usize, y: usize) -> u8 {
        data[(y * WIDTH + x) * 4 + 3]
    }

    /// Seen face on (frame 0, level), a card fills its picture; seen edge on (a quarter turn), it
    /// is a sliver; the clear half of a cut texture leaves nothing.
    #[test]
    fn a_card_is_pictured_face_on_and_edge_on() {
        let bark = tex(4, 4, [200, 100, 50, 255]);
        let leaves = tex(4, 4, [40, 160, 40, 255]);
        let (wood, foliage) = (empty(), card());
        let bake =
            bake(&[Source { wood: &wood, bark: &bark, bark_scale: Vec2::ONE, foliage: Some((&foliage, &leaves)) }]);
        assert_eq!(bake.shapes[0], Shape { r: 1.0, ymin: 0.0, ymax: 4.0 });
        let per_layer = bake.albedo.len() / FRAMES;
        let face = &bake.albedo[..per_layer];
        assert_eq!(alpha(face, WIDTH / 2, HEIGHT / 2), 255, "face on, the middle is leaf");
        assert_eq!(alpha(face, 1, 1), 255, "and the corners");
        let colour = &face[(HEIGHT / 2 * WIDTH + WIDTH / 2) * 4..][..3];
        assert_eq!(colour, &[40, 160, 40], "in the leaves' colour");
        let normal = &bake.normal[(HEIGHT / 2 * WIDTH + WIDTH / 2) * 4..][..3];
        assert_eq!(normal, &[128, 128, 255], "facing the camera");
        let side = &bake.albedo[2 * per_layer..3 * per_layer];
        let covered = (0..WIDTH).filter(|&x| alpha(side, x, HEIGHT / 2) > 0).count();
        assert!(covered <= 2, "edge on, a sliver ({covered} texels)");
        let clear = tex(4, 4, [40, 160, 40, 0]);
        let bake = bake_one(&wood, &bark, &foliage, &clear);
        assert!(bake.albedo.chunks(4).all(|p| p[3] == 0), "a clear texture leaves nothing");
    }

    fn bake_one(wood: &Mesh, bark: &Image, foliage: &Mesh, leaves: &Image) -> ImpostorBake {
        bake(&[Source { wood, bark, bark_scale: Vec2::ONE, foliage: Some((foliage, leaves)) }])
    }

    /// Seen from above, the picture is the oblique projection onto the upright plane: a card lying
    /// flat in front of the axis (z > 0, towards the camera) shows below its height, as the near
    /// side of anything does looking down, and one behind it above.
    #[test]
    fn from_above_the_near_side_is_lower_in_the_picture() {
        let flat = |z: f32| {
            Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default())
                .with_inserted_attribute(
                    Mesh::ATTRIBUTE_POSITION,
                    vec![
                        [-0.2, 2.0, z - 0.2],
                        [0.2, 2.0, z - 0.2],
                        [0.2, 2.0, z + 0.2],
                        [-0.2, 2.0, z + 0.2],
                        [0.0, 0.0, 0.0],
                        [0.0, 4.0, 0.0],
                        [1.0, 2.0, 0.0],
                    ],
                )
                .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0, 1.0, 0.0f32]; 7])
                .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, vec![[0.5, 0.5f32]; 7])
                .with_inserted_indices(Indices::U32(vec![0, 1, 2, 0, 2, 3]))
        };
        let bark = tex(1, 1, [255, 255, 255, 255]);
        let leaves = tex(1, 1, [255, 255, 255, 255]);
        let row_of = |mesh: &Mesh| {
            let bake = bake_one(&empty(), &bark, mesh, &leaves);
            let per_layer = bake.albedo.len() / FRAMES;
            // Frame 0 of the top row: looking along -Z from above.
            let layer = &bake.albedo[(2 * AZIMUTHS) * per_layer..][..WIDTH * HEIGHT * 4];
            let rows: Vec<usize> = (0..HEIGHT).filter(|&y| alpha(layer, WIDTH / 2, y) > 0).collect();
            rows.iter().sum::<usize>() as f32 / rows.len() as f32
        };
        let (top, bottom) = Shape { r: 1.0, ymin: 0.0, ymax: 4.0 }.span((2.0 * ROW_STEP).tan());
        let at_height = (top - 2.0) / (top - bottom) * HEIGHT as f32;
        let (near, far) = (row_of(&flat(0.6)), row_of(&flat(-0.6)));
        assert!(near > at_height + 10.0, "the near card is lower in the picture ({near} vs {at_height})");
        assert!(far < at_height - 10.0, "the far one higher ({far})");
    }

    /// The quad's bounds hold it wherever it turns, and at the top row's span.
    #[test]
    fn the_quad_is_bounded_wherever_it_turns() {
        let s = Shape { r: 3.0, ymin: -0.5, ymax: 20.0 };
        let q = quad(5, s);
        use bevy::mesh::VertexAttributeValues as V;
        let Some(V::Float32x3(pos)) = q.attribute(Mesh::ATTRIBUTE_POSITION) else { panic!() };
        let (lo, hi) =
            pos.iter().fold((Vec3::MAX, Vec3::MIN), |(lo, hi), p| (lo.min((*p).into()), hi.max((*p).into())));
        let (top, bottom) = s.span((2.0 * ROW_STEP).tan());
        assert!((hi.y - top).abs() < 1e-4 && (lo.y - bottom).abs() < 1e-4);
        assert!(hi.z >= 3.0 && lo.z <= -3.0 && hi.x >= 3.0);
        let Some(V::Float32x2(uv)) = q.attribute(Mesh::ATTRIBUTE_UV_0) else { panic!() };
        assert!(uv[..4].iter().all(|t| (t[0] / 4.0).floor() == 5.0), "the variant is in U");
    }
}
