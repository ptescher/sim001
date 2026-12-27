//! Volumetric cumulus, for the rasterized and the ray-traced view alike: a pass after the
//! lighting that marches each pixel's ray through a layer of cloud, lights the cloud by the sun
//! (with a cheap stand-in for light bouncing around inside it) and the sky, and lays it over
//! the scene in front of whatever the pixel hit. The same cloud field darkens the ground under
//! it: each lit pixel looks up at the sun through the layer and loses the sun's share of its
//! light by how much cloud is in the way.
//!
//! The clouds are a 3D noise, tiled every few kilometres and thinned by a coverage map at a
//! larger scale, and drift with the wind. Neither the ray tracer nor the shadow maps see them,
//! so they do not show in the lake.

use crate::Wind;
use bevy::anti_alias::taa::temporal_anti_alias;
use bevy::asset::{RenderAssetUsages, embedded_asset, load_embedded_asset};
use bevy::camera::MainPassResolutionOverride;
use bevy::core_pipeline::{
    FullscreenShader,
    schedule::{Core3d, Core3dSystems},
};
use bevy::diagnostic::FrameCount;
use bevy::image::{ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor};
use bevy::prelude::*;
use bevy::render::{
    Render, RenderApp, RenderStartup, RenderSystems,
    extract_component::{
        ComponentUniforms, DynamicUniformIndex, ExtractComponent, ExtractComponentPlugin, UniformComponentPlugin,
    },
    extract_resource::{ExtractResource, ExtractResourcePlugin},
    render_asset::RenderAssets,
    render_resource::{
        AddressMode, BindGroupEntries, BindGroupLayoutDescriptor, BindGroupLayoutEntries, CachedRenderPipelineId,
        ColorTargetState, ColorWrites, Extent3d, FilterMode, FragmentState, LoadOp, Operations, PipelineCache,
        RenderPassColorAttachment, RenderPassDescriptor, RenderPipelineDescriptor, Sampler, SamplerBindingType,
        SamplerDescriptor, ShaderStages, ShaderType, SpecializedRenderPipeline, SpecializedRenderPipelines, StoreOp,
        TextureDescriptor, TextureDimension, TextureFormat, TextureSampleType, TextureUsages,
        binding_types::{sampler, texture_2d, texture_3d, uniform_buffer},
    },
    renderer::{RenderContext, RenderDevice, ViewQuery},
    texture::{CachedTexture, GpuImage, TextureCache},
    view::{ExtractedView, ViewDepthStencilTexture, ViewTarget, prepare_view_targets},
};

/// Put it on a camera to draw clouds in what it sees. `update_clouds` keeps the camera's
/// matrices, the wind's drift and the frame number current.
#[derive(Component, ExtractComponent, Clone, Copy, ShaderType)]
#[extract_app(RenderApp)]
pub struct Clouds {
    pub world_from_clip: Mat4,
    pub camera: Vec3,
    /// Flat cloud bases at this height (m).
    pub base: f32,
    /// Towards the sun.
    pub sun_dir: Vec3,
    /// The tallest tops (m).
    pub top: f32,
    /// Sunlight reaching the clouds, as the view's (pre-exposed) illuminance.
    pub sun: Vec3,
    /// How much of the sky has cloud, 0 to 1.
    pub coverage: f32,
    /// Skylight on the clouds' tops, pre-exposed radiance.
    pub sky_top: Vec3,
    /// Extinction of the densest cloud (per metre).
    pub extinction: f32,
    /// Light from the ground under the clouds, pre-exposed radiance.
    pub sky_bottom: Vec3,
    /// Metres across one tile of the cloud shapes.
    pub shape_scale: f32,
    /// Air between the camera and a far cloud, as in `haze::Haze`.
    pub haze_color: Vec3,
    pub haze_density: f32,
    /// How far the wind has carried the clouds (m, east and south).
    pub drift: Vec2,
    pub haze_scale_height: f32,
    /// The share of a lit surface's light that is left in a cloud's full shadow (the skylight).
    pub shadow_floor: f32,
    /// Changes the ray-march jitter every frame, for the anti-aliasing to average out.
    pub frame: u32,
    /// The haze further off than this (m) is not in the clouds' shadow: it is lit all the way.
    pub air_from: f32,
    /// The size of the picture the passes draw (pixels), which may be a corner of the textures.
    pub view_size: Vec2,
    /// Where the clouds had drifted to the frame before, for the resolve to find them there.
    pub drift_prev: Vec2,
    /// The camera of the frame before (clip from world), for the resolve to reproject with.
    pub clip_from_world_prev: Mat4,
    /// 1 when the frame before drew this view at this size, so its clouds can be reused.
    pub history: u32,
    /// The blue hour's sky (`Twilight`), pre-exposed radiance: at the horizon, and how much of
    /// the sky it replaces (0 by day).
    pub twilight_horizon: Vec3,
    pub twilight: f32,
    /// At the zenith, and the sun's side of the horizon (its warm glow).
    pub twilight_zenith: Vec3,
    pub twilight_glow_width: f32,
    pub twilight_glow: Vec3,
}

/// The blue hour's sky, in winter: Bevy's atmosphere, with the sun a few degrees up and the
/// picture held down for the town's lights, comes out a dark slate grey, olive near the horizon.
/// At blue hour the sky is a luminous deep blue, lighter toward the horizon, with a faint warm
/// glow only on the sun's side. The clouds' composite pass paints it where no ground is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Twilight {
    /// Linear colours, pre-exposed radiance.
    pub horizon: Vec3,
    pub zenith: Vec3,
    pub glow: Vec3,
    /// How far round from the sun's azimuth the glow reaches (the power of its cosine).
    pub glow_width: f32,
}

/// The winter sky at blue hour (None by day: the atmosphere's sky as it is).
pub fn twilight(winter: bool) -> Option<Twilight> {
    winter.then_some(Twilight {
        horizon: Vec3::new(0.30, 0.62, 1.7),
        zenith: Vec3::new(0.05, 0.13, 0.55),
        glow: Vec3::new(1.8, 0.84, 0.36),
        glow_width: 5.0,
    })
}

/// At blue hour in winter the sky has cleared: a few clouds, the sky between them deep blue.
pub const WINTER_COVERAGE: f32 = 0.2;

impl Default for Clouds {
    fn default() -> Self {
        let haze = crate::haze::Haze::default();
        let tw = twilight(crate::environment::winter());
        Clouds {
            world_from_clip: Mat4::IDENTITY,
            camera: Vec3::ZERO,
            // Fair-weather cumulus over the mountains on a summer afternoon: bases at about the
            // same height, tops a kilometre or so higher, a third of the sky covered.
            base: 1700.0,
            top: 3300.0,
            coverage: std::env::var("SIM001_CLOUDS")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(if crate::environment::winter() { WINTER_COVERAGE } else { 0.5 }),
            sun_dir: crate::field::sun_dir(),
            sun: Vec3::new(5.6, 5.4, 5.0),
            sky_top: Vec3::new(0.34, 0.42, 0.56),
            sky_bottom: Vec3::new(0.10, 0.11, 0.11),
            extinction: 0.03,
            shape_scale: 3600.0,
            haze_color: haze.color,
            haze_density: haze.density,
            haze_scale_height: haze.scale_height,
            drift: Vec2::ZERO,
            shadow_floor: 0.3,
            frame: 0,
            // Only a place with something beyond its own square shows that much air.
            air_from: visualization_world::far::of_site().map_or(f32::MAX, |f| f.half),
            view_size: Vec2::ZERO,
            drift_prev: Vec2::ZERO,
            clip_from_world_prev: Mat4::IDENTITY,
            history: 0,
            twilight_horizon: tw.map_or(Vec3::ZERO, |t| t.horizon),
            twilight: if tw.is_some() { 1.0 } else { 0.0 },
            twilight_zenith: tw.map_or(Vec3::ZERO, |t| t.zenith),
            twilight_glow_width: tw.map_or(1.0, |t| t.glow_width),
            twilight_glow: tw.map_or(Vec3::ZERO, |t| t.glow),
        }
    }
}

/// How far the clouds have drifted after `t` seconds: downwind, faster than the wind at the
/// ground (it blows harder up there), and never quite still.
pub fn drift(wind: &Wind, t: f32) -> Vec2 {
    let towards = -Vec2::new(wind.from_dir.sin(), -wind.from_dir.cos());
    towards * (wind.speed * 2.5 + 3.0) * t
}

/// Side of the noise volume, in texels.
const NOISE_SIZE: u32 = 128;

fn hash(c: IVec3, seed: u32) -> Vec3 {
    let mut h = (c.x as u32).wrapping_mul(0x8da6_b343)
        ^ (c.y as u32).wrapping_mul(0xd816_3841)
        ^ (c.z as u32).wrapping_mul(0xcb1a_b31f)
        ^ seed.wrapping_mul(0x9E37_79B1);
    let mut next = || {
        h = (h ^ (h >> 13)).wrapping_mul(0x5bd1_e995);
        h ^= h >> 15;
        (h & 0x00ff_ffff) as f32 / 0x00ff_ffff as f32
    };
    Vec3::new(next(), next(), next())
}

/// Inverted cellular noise over a unit tile with `period` cells each way: 1 on a feature
/// point, falling to 0 a cell away. It wraps at the tile's edges.
pub fn worley(p: Vec3, period: u32) -> f32 {
    let q = p * period as f32;
    let cell = q.floor().as_ivec3();
    let n = period as i32;
    let mut best = f32::MAX;
    for dz in -1..=1 {
        for dy in -1..=1 {
            for dx in -1..=1 {
                let c = cell + IVec3::new(dx, dy, dz);
                let feature = c.as_vec3() + hash(c.rem_euclid(IVec3::splat(n)), 7);
                best = best.min(feature.distance_squared(q));
            }
        }
    }
    1.0 - best.sqrt().min(1.0)
}

fn gradient(c: IVec3, period: i32) -> Vec3 {
    (hash(c.rem_euclid(IVec3::splat(period)), 3) * 2.0 - Vec3::ONE).normalize_or(Vec3::X)
}

/// Gradient noise over a unit tile with `period` lattice cells each way, about -1 to 1.
fn perlin(p: Vec3, period: u32) -> f32 {
    let q = p * period as f32;
    let i = q.floor();
    let f = q - i;
    let u = f * f * f * (f * (f * 6.0 - Vec3::splat(15.0)) + Vec3::splat(10.0));
    let i = i.as_ivec3();
    let n = period as i32;
    let corner = |dx: i32, dy: i32, dz: i32| {
        let o = IVec3::new(dx, dy, dz);
        gradient(i + o, n).dot(f - o.as_vec3())
    };
    let x00 = corner(0, 0, 0) + (corner(1, 0, 0) - corner(0, 0, 0)) * u.x;
    let x10 = corner(0, 1, 0) + (corner(1, 1, 0) - corner(0, 1, 0)) * u.x;
    let x01 = corner(0, 0, 1) + (corner(1, 0, 1) - corner(0, 0, 1)) * u.x;
    let x11 = corner(0, 1, 1) + (corner(1, 1, 1) - corner(0, 1, 1)) * u.x;
    let y0 = x00 + (x10 - x00) * u.y;
    let y1 = x01 + (x11 - x01) * u.y;
    (y0 + (y1 - y0) * u.z) * 1.6
}

/// Octaves of gradient noise, each twice as fine, in 0..1. Wraps at the tile's edges.
pub fn perlin_fbm(p: Vec3, period: u32, octaves: u32) -> f32 {
    let (mut sum, mut amp, mut norm) = (0.0, 1.0, 0.0);
    for o in 0..octaves {
        sum += perlin(p, period << o) * amp;
        norm += amp;
        amp *= 0.5;
    }
    (sum / norm * 0.5 + 0.5).clamp(0.0, 1.0)
}

fn worley_fbm(p: Vec3, period: u32) -> f32 {
    worley(p, period) * 0.625 + worley(p, period * 2) * 0.25 + worley(p, period * 4) * 0.125
}

/// The cloud noise, `size`³ RGBA8: billowy Perlin-Worley for the big shapes in red, and cells
/// at three finer scales in green, blue and alpha to break up and erode their edges.
pub fn cloud_noise(size: u32) -> Vec<u8> {
    let n = size as usize;
    let mut data = vec![0u8; n * n * n * 4];
    let unorm = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    std::thread::scope(|s| {
        for (z, slab) in data.chunks_mut(n * n * 4).enumerate() {
            s.spawn(move || {
                for y in 0..n {
                    for x in 0..n {
                        let p = (Vec3::new(x as f32, y as f32, z as f32) + Vec3::splat(0.5)) / size as f32;
                        let cells = worley_fbm(p, 4);
                        let perlin = perlin_fbm(p, 4, 4);
                        // Perlin-Worley: the gradient noise, pushed up where the cells are.
                        let pw = cells + (perlin - 0.0) * (1.0 - cells);
                        let i = (y * n + x) * 4;
                        slab[i..i + 4].copy_from_slice(&[
                            unorm(pw * pw.sqrt()),
                            unorm(worley_fbm(p, 4)),
                            unorm(worley_fbm(p, 8)),
                            unorm(worley_fbm(p, 16)),
                        ]);
                    }
                }
            });
        }
    });
    data
}

fn noise_image() -> Image {
    let mut image = Image::new(
        Extent3d { width: NOISE_SIZE, height: NOISE_SIZE, depth_or_array_layers: NOISE_SIZE },
        TextureDimension::D3,
        cloud_noise(NOISE_SIZE),
        TextureFormat::Rgba8Unorm,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::Repeat,
        address_mode_v: ImageAddressMode::Repeat,
        address_mode_w: ImageAddressMode::Repeat,
        mag_filter: ImageFilterMode::Linear,
        min_filter: ImageFilterMode::Linear,
        ..ImageSamplerDescriptor::linear()
    });
    image
}

#[derive(Resource, Clone, ExtractResource)]
#[extract_app(RenderApp)]
struct CloudNoise(Handle<Image>);

/// The cloud passes, for the ones that come after to order themselves by.
#[derive(SystemSet, Hash, PartialEq, Eq, Clone, Debug)]
pub struct CloudsSet;

pub struct CloudsPlugin;

impl Plugin for CloudsPlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "clouds.wesl");
        app.add_plugins((
            ExtractComponentPlugin::<Clouds>::default(),
            UniformComponentPlugin::<Clouds>::default(),
            ExtractResourcePlugin::<CloudNoise>::default(),
        ))
        .add_systems(Startup, |mut commands: Commands, mut images: ResMut<Assets<Image>>| {
            commands.insert_resource(CloudNoise(images.add(noise_image())));
        })
        .add_systems(PostUpdate, update_clouds.after(bevy::transform::TransformSystems::Propagate));
        let Some(render_app) = app.get_sub_app_mut(RenderApp) else { return };
        render_app
            .init_resource::<SpecializedRenderPipelines<CloudsPipeline>>()
            .add_systems(RenderStartup, init_pipeline)
            .add_systems(
                Render,
                (
                    (prepare_pipelines, prepare_buffers).in_set(RenderSystems::Prepare),
                    depth_readable.in_set(RenderSystems::PrepareViews).after(prepare_view_targets).ambiguous_with_all(),
                ),
            )
            // Before the anti-aliasing, which averages the ray march's jitter away.
            .add_systems(
                Core3d,
                clouds.in_set(CloudsSet).in_set(Core3dSystems::EarlyPostProcess).before(temporal_anti_alias),
            );
    }
}

fn update_clouds(
    time: Res<Time>,
    frame: Res<FrameCount>,
    scene: Res<crate::Scene>,
    capture: Option<Res<crate::capture::Capture>>,
    mut cameras: Query<(&mut Clouds, &Camera, &GlobalTransform, Option<&crate::upscale::TemporalUpscale>)>,
) {
    for (mut c, cam, t, upscale) in &mut cameras {
        // What the frame before saw, for the resolve to reproject its clouds from.
        let (size_prev, frame_prev) = (c.view_size, c.frame);
        c.clip_from_world_prev = c.world_from_clip.inverse();
        c.drift_prev = c.drift;
        if let Some(full) = cam.physical_viewport_size() {
            c.view_size = upscale.map_or(full, |u| crate::upscale::render_resolution(full, u.scale)).as_vec2();
        }
        c.world_from_clip = t.to_matrix() * cam.clip_from_view().inverse();
        c.camera = t.translation();
        // Pictures of the scenery are of the same sky, however long they took to get to.
        c.drift = if capture.is_some() { Vec2::ZERO } else { drift(&scene.wind, time.elapsed_secs()) };
        c.frame = frame.0;
        // A resized view has new buffers, and a view that missed frames saw something else.
        c.history = u32::from(size_prev == c.view_size && frame_prev + 1 == frame.0 && frame_prev > 0);
    }
}

/// The clouds are kept at a fraction of the view's size each way (a half, or less), and laid over
/// the picture at full size: soft cloud needs few pixels, so a bigger view does not march more of
/// them. At most this many across (`clouds.wesl`'s `divisor` is the same).
const MAX_WIDTH: u32 = 960;

/// What the view's size is divided by for the clouds' (each way): 2, or more for a view wider
/// than twice [`MAX_WIDTH`].
pub fn divisor(width: u32) -> u32 {
    width.div_ceil(MAX_WIDTH).max(2)
}
/// Each frame marches one of these by these of those pixels (a different one each frame, in
/// turn), and the resolve reprojects the others from the frame before: the march, the cost of the
/// clouds, does a quarter of the work, and each pixel is marched afresh every fourth frame. The
/// clouds are kilometres away and change slowly, so the reprojected ones are where they were.
const INTERLEAVE: u32 = 2;

#[derive(Resource)]
struct CloudsPipeline {
    march_layout: BindGroupLayoutDescriptor,
    resolve_layout: BindGroupLayoutDescriptor,
    composite_layout: BindGroupLayoutDescriptor,
    sampler: Sampler,
    fullscreen: FullscreenShader,
    shader: Handle<Shader>,
    march: CachedRenderPipelineId,
    resolve: CachedRenderPipelineId,
}

fn init_pipeline(
    mut commands: Commands,
    device: Res<RenderDevice>,
    fullscreen: Res<FullscreenShader>,
    assets: Res<AssetServer>,
    cache: Res<PipelineCache>,
) {
    let float = |filterable| texture_2d(TextureSampleType::Float { filterable });
    let march_layout = BindGroupLayoutDescriptor::new(
        "clouds_march_layout",
        &BindGroupLayoutEntries::with_indices(
            ShaderStages::FRAGMENT,
            (
                (1, float(false)),
                (3, texture_3d(TextureSampleType::Float { filterable: true })),
                (4, sampler(SamplerBindingType::Filtering)),
                (5, uniform_buffer::<Clouds>(true)),
            ),
        ),
    );
    let resolve_layout = BindGroupLayoutDescriptor::new(
        "clouds_resolve_layout",
        &BindGroupLayoutEntries::with_indices(
            ShaderStages::FRAGMENT,
            (
                (2, sampler(SamplerBindingType::Filtering)),
                (5, uniform_buffer::<Clouds>(true)),
                (8, float(true)),
                (9, float(true)),
                (10, float(true)),
                (11, float(true)),
            ),
        ),
    );
    let composite_layout = BindGroupLayoutDescriptor::new(
        "clouds_composite_layout",
        &BindGroupLayoutEntries::with_indices(
            ShaderStages::FRAGMENT,
            (
                (0, float(true)),
                (1, float(false)),
                (2, sampler(SamplerBindingType::Filtering)),
                (3, texture_3d(TextureSampleType::Float { filterable: true })),
                (4, sampler(SamplerBindingType::Filtering)),
                (5, uniform_buffer::<Clouds>(true)),
                (6, float(true)),
                (7, float(true)),
            ),
        ),
    );
    let shader = load_embedded_asset!(assets.as_ref(), "clouds.wesl");
    let march = cache.queue_render_pipeline(RenderPipelineDescriptor {
        label: Some("clouds_march_pipeline".into()),
        layout: vec![march_layout.clone()],
        vertex: fullscreen.to_vertex_state(),
        fragment: Some(FragmentState {
            shader: shader.clone(),
            entry_point: Some("march".into()),
            targets: vec![
                Some(ColorTargetState { format: LIGHT_FORMAT, blend: None, write_mask: ColorWrites::ALL }),
                Some(ColorTargetState { format: DISTANCE_FORMAT, blend: None, write_mask: ColorWrites::ALL }),
            ],
            ..default()
        }),
        ..default()
    });
    let resolve = cache.queue_render_pipeline(RenderPipelineDescriptor {
        label: Some("clouds_resolve_pipeline".into()),
        layout: vec![resolve_layout.clone()],
        vertex: fullscreen.to_vertex_state(),
        fragment: Some(FragmentState {
            shader: shader.clone(),
            entry_point: Some("resolve".into()),
            targets: vec![
                Some(ColorTargetState { format: LIGHT_FORMAT, blend: None, write_mask: ColorWrites::ALL }),
                Some(ColorTargetState { format: DISTANCE_FORMAT, blend: None, write_mask: ColorWrites::ALL }),
            ],
            ..default()
        }),
        ..default()
    });
    commands.insert_resource(CloudsPipeline {
        march_layout,
        resolve_layout,
        composite_layout,
        sampler: device.create_sampler(&SamplerDescriptor {
            mag_filter: FilterMode::Linear,
            min_filter: FilterMode::Linear,
            address_mode_u: AddressMode::ClampToEdge,
            address_mode_v: AddressMode::ClampToEdge,
            ..default()
        }),
        fullscreen: fullscreen.clone(),
        shader,
        march,
        resolve,
    });
}

/// The march's output: cloud light with its opacity in alpha, and how far away the cloud is.
const LIGHT_FORMAT: TextureFormat = TextureFormat::Rgba16Float;
const DISTANCE_FORMAT: TextureFormat = TextureFormat::R16Float;

impl SpecializedRenderPipeline for CloudsPipeline {
    type Key = TextureFormat;

    fn specialize(&self, format: TextureFormat) -> RenderPipelineDescriptor {
        RenderPipelineDescriptor {
            label: Some("clouds_composite_pipeline".into()),
            layout: vec![self.composite_layout.clone()],
            vertex: self.fullscreen.to_vertex_state(),
            fragment: Some(FragmentState {
                shader: self.shader.clone(),
                entry_point: Some("composite".into()),
                targets: vec![Some(ColorTargetState { format, blend: None, write_mask: ColorWrites::ALL })],
                ..default()
            }),
            ..default()
        }
    }
}

#[derive(Component)]
struct CloudsPipelineId(CachedRenderPipelineId);

/// One view's clouds: this frame's march (a quarter of the pixels of the half size), and the
/// half-size clouds of this frame and the one before (the two pairs swap each frame).
#[derive(Component)]
struct CloudBuffers {
    fresh_light: CachedTexture,
    fresh_distance: CachedTexture,
    light: CachedTexture,
    distance: CachedTexture,
    light_prev: CachedTexture,
    distance_prev: CachedTexture,
}

fn prepare_pipelines(
    mut commands: Commands,
    cache: Res<PipelineCache>,
    mut pipelines: ResMut<SpecializedRenderPipelines<CloudsPipeline>>,
    pipeline: Res<CloudsPipeline>,
    views: Query<(Entity, &ExtractedView), With<Clouds>>,
) {
    for (entity, view) in &views {
        let id = pipelines.specialize(&cache, &pipeline, view.target_format);
        commands.entity(entity).insert(CloudsPipelineId(id));
    }
}

fn prepare_buffers(
    mut commands: Commands,
    mut textures: ResMut<TextureCache>,
    device: Res<RenderDevice>,
    views: Query<(Entity, &ExtractedView, &Clouds, Option<&MainPassResolutionOverride>)>,
) {
    for (entity, view, clouds, resolution) in &views {
        let view_size = resolution.map_or(view.viewport.zw(), |r| r.0);
        let d = divisor(view_size.x);
        let half = UVec2::new(view_size.x.div_ceil(d).max(1), view_size.y.div_ceil(d).max(1));
        let fresh = UVec2::new(half.x.div_ceil(INTERLEAVE), half.y.div_ceil(INTERLEAVE));
        let mut texture = |label, format, size: UVec2| {
            let size = Extent3d { width: size.x, height: size.y, depth_or_array_layers: 1 };
            textures.get(
                &device,
                TextureDescriptor {
                    label: Some(label),
                    size,
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: TextureDimension::D2,
                    format,
                    usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                },
            )
        };
        // The cache gives each label its own texture, the same one each frame: the pairs keep
        // what was drawn in them, and this frame's is the one the frame before read from.
        let (a, b) = (
            (texture("clouds_light_a", LIGHT_FORMAT, half), texture("clouds_distance_a", DISTANCE_FORMAT, half)),
            (texture("clouds_light_b", LIGHT_FORMAT, half), texture("clouds_distance_b", DISTANCE_FORMAT, half)),
        );
        let ((light, distance), (light_prev, distance_prev)) = if clouds.frame % 2 == 0 { (a, b) } else { (b, a) };
        let buffers = CloudBuffers {
            fresh_light: texture("clouds_fresh_light", LIGHT_FORMAT, fresh),
            fresh_distance: texture("clouds_fresh_distance", DISTANCE_FORMAT, fresh),
            light,
            distance,
            light_prev,
            distance_prev,
        };
        commands.entity(entity).insert(buffers);
    }
}

/// The pass reads the depth buffer.
fn depth_readable(mut cameras: Query<&mut Camera3d, With<Clouds>>) {
    for mut c in &mut cameras {
        c.depth_texture_usages.0 |= TextureUsages::TEXTURE_BINDING.bits();
    }
}

fn clouds(
    view: ViewQuery<(
        &ViewTarget,
        &CloudsPipelineId,
        &ViewDepthStencilTexture,
        &DynamicUniformIndex<Clouds>,
        &CloudBuffers,
        Option<&MainPassResolutionOverride>,
    )>,
    pipeline: Res<CloudsPipeline>,
    cache: Res<PipelineCache>,
    uniforms: Res<ComponentUniforms<Clouds>>,
    noise: Option<Res<CloudNoise>>,
    images: Res<RenderAssets<GpuImage>>,
    mut ctx: RenderContext,
) {
    let (target, id, depth, index, buffers, resolution) = view.into_inner();
    let Some(noise) = noise.and_then(|n| images.get(&n.0)) else { return };
    let Some(depth_view) = depth.attachment.depth_stencil_views().depth_only_view() else { return };
    let (Some(march), Some(resolve), Some(composite)) = (
        cache.get_render_pipeline(pipeline.march),
        cache.get_render_pipeline(pipeline.resolve),
        cache.get_render_pipeline(id.0),
    ) else {
        return;
    };
    let Some(settings) = uniforms.uniforms().binding() else { return };

    // March a quarter of the half-size pixels.
    let bind_group = ctx.render_device().create_bind_group(
        Some("clouds_march_bind_group"),
        &cache.get_bind_group_layout(&pipeline.march_layout),
        &BindGroupEntries::with_indices((
            (1, depth_view),
            (3, &noise.texture_view),
            (4, &noise.sampler),
            (5, settings.clone()),
        )),
    );
    let attachment = |view| {
        Some(RenderPassColorAttachment {
            view,
            depth_slice: None,
            resolve_target: None,
            ops: Operations { load: LoadOp::Clear(Default::default()), store: StoreOp::Store },
        })
    };
    {
        let mut pass = ctx.begin_tracked_render_pass(RenderPassDescriptor {
            label: Some("clouds_march"),
            color_attachments: &[
                attachment(&buffers.fresh_light.default_view),
                attachment(&buffers.fresh_distance.default_view),
            ],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_render_pipeline(march);
        pass.set_bind_group(0, &bind_group, &[index.index()]);
        pass.draw(0..3, 0..1);
    }

    // The half-size clouds: the marched pixels, and the others from the frame before.
    let bind_group = ctx.render_device().create_bind_group(
        Some("clouds_resolve_bind_group"),
        &cache.get_bind_group_layout(&pipeline.resolve_layout),
        &BindGroupEntries::with_indices((
            (2, &pipeline.sampler),
            (5, settings.clone()),
            (8, &buffers.fresh_light.default_view),
            (9, &buffers.fresh_distance.default_view),
            (10, &buffers.light_prev.default_view),
            (11, &buffers.distance_prev.default_view),
        )),
    );
    {
        let mut pass = ctx.begin_tracked_render_pass(RenderPassDescriptor {
            label: Some("clouds_resolve"),
            color_attachments: &[attachment(&buffers.light.default_view), attachment(&buffers.distance.default_view)],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_render_pipeline(resolve);
        pass.set_bind_group(0, &bind_group, &[index.index()]);
        pass.draw(0..3, 0..1);
    }

    // Lay it over the picture at full size.
    let post = target.post_process_write();
    let bind_group = ctx.render_device().create_bind_group(
        Some("clouds_composite_bind_group"),
        &cache.get_bind_group_layout(&pipeline.composite_layout),
        &BindGroupEntries::with_indices((
            (0, post.source),
            (1, depth_view),
            (2, &pipeline.sampler),
            (3, &noise.texture_view),
            (4, &noise.sampler),
            (5, settings),
            (6, &buffers.light.default_view),
            (7, &buffers.distance.default_view),
        )),
    );
    let mut pass = ctx.begin_tracked_render_pass(RenderPassDescriptor {
        label: Some("clouds_composite"),
        color_attachments: &[attachment(post.destination)],
        depth_stencil_attachment: None,
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
    });
    pass.set_render_pipeline(composite);
    pass.set_bind_group(0, &bind_group, &[index.index()]);
    // The main pass may fill only a corner of the textures.
    if let Some(MainPassResolutionOverride(size)) = resolution {
        pass.set_viewport(0.0, 0.0, size.x as f32, size.y as f32, 0.0, 1.0);
    }
    pass.draw(0..3, 0..1);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// At blue hour the sky is a luminous deep blue (no olive or violet), lighter toward the
    /// horizon, warm only on the sun's side; by day the atmosphere's sky is left as it is.
    #[test]
    fn the_blue_hour_sky_is_blue_lighter_at_the_horizon_and_warm_only_toward_the_sun() {
        assert_eq!(twilight(false), None);
        assert_eq!(Clouds::default().twilight, 0.0, "the tests are summer: no painted sky");
        let t = twilight(true).expect("a blue hour sky");
        let hue = |c: Vec3| bevy::color::Hsla::from(Color::linear_rgb(c.x, c.y, c.z)).hue;
        for (name, c) in [("horizon", t.horizon), ("zenith", t.zenith)] {
            assert!((205.0..=230.0).contains(&hue(c)), "the {name}'s hue is {:.0}", hue(c));
        }
        let lum = |c: Vec3| c.dot(Vec3::new(0.2126, 0.7152, 0.0722));
        assert!(lum(t.horizon) > 2.5 * lum(t.zenith), "no lighter toward the horizon");
        assert!(t.glow.x > t.glow.y && t.glow.y > t.glow.z, "the sun's side is not warm: {:?}", t.glow);
        assert!(t.glow_width >= 3.0, "the glow reaches all round the sky");
    }

    /// The sim's usual view (half of a 5K window) keeps its half-size clouds; a full-size one
    /// marches no more of them.
    #[test]
    fn the_clouds_are_never_marched_more_than_960_across() {
        assert_eq!(divisor(1600), 2);
        assert_eq!(divisor(800), 2);
        assert_eq!(divisor(3200), 4);
        for w in [640u32, 1600, 1920, 2560, 3200, 5120] {
            assert!(w.div_ceil(divisor(w)) <= MAX_WIDTH, "{w}");
        }
    }

    /// The noise is sampled with repeat addressing, so a cloud never shows a seam: it repeats
    /// exactly one period on, and stays in 0..1.
    #[test]
    fn the_cloud_noise_tiles() {
        for &(x, y, z) in &[(0.1f32, 0.7f32, 0.3f32), (0.95, 0.02, 0.5), (0.5, 0.5, 0.99)] {
            let p = Vec3::new(x, y, z);
            for period in [4u32, 8] {
                let a = worley(p, period);
                let b = worley(p + Vec3::X, period);
                let c = worley(p + Vec3::new(0.0, 1.0, 1.0), period);
                assert!((a - b).abs() < 1e-4 && (a - c).abs() < 1e-4, "worley({p}, {period}) has a seam");
                let a = perlin_fbm(p, period, 4);
                let b = perlin_fbm(p + Vec3::Z, period, 4);
                assert!((a - b).abs() < 1e-4, "perlin({p}, {period}) has a seam");
            }
        }
        let v = cloud_noise(16);
        assert_eq!(v.len(), 16 * 16 * 16 * 4);
        let spread = v.iter().max().unwrap() - v.iter().min().unwrap();
        assert!(spread > 128, "the noise uses its range ({spread} of 255)");
    }

    /// Clouds blow with the wind: from the north means they move south (+Z), faster when it is
    /// windier, and they never stand still.
    #[test]
    fn the_clouds_drift_downwind() {
        let calm = drift(&Wind { from_dir: 0.0, speed: 0.0, ..default() }, 10.0);
        let north = drift(&Wind { from_dir: 0.0, speed: 8.0, ..default() }, 10.0);
        let west = drift(&Wind { from_dir: -std::f32::consts::FRAC_PI_2, speed: 8.0, ..default() }, 10.0);
        assert!(calm.length() > 0.0, "a calm day's clouds still drift");
        assert!(north.y > 0.0 && north.x.abs() < 1e-3, "from the north: south, {north}");
        assert!(west.x > 0.0 && west.y.abs() < 1e-3, "from the west: east, {west}");
        assert!(north.length() > calm.length());
    }

    /// Every camera that draws the scene sees the same sky, clouds and all.
    #[test]
    fn every_scene_camera_has_clouds() {
        let mut world = World::new();
        let e = world.spawn(crate::camera::scene_look()).id();
        assert!(world.get::<Clouds>(e).is_some());
    }
}
