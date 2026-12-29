// Volumetric cumulus and their shadows: see clouds.rs.

import bevy_core_pipeline::fullscreen_vertex_shader::FullscreenVertexOutput;

struct Clouds {
    world_from_clip: mat4x4<f32>,
    camera: vec3<f32>,
    base: f32,
    sun_dir: vec3<f32>,
    top: f32,
    sun: vec3<f32>,
    coverage: f32,
    sky_top: vec3<f32>,
    extinction: f32,
    sky_bottom: vec3<f32>,
    shape_scale: f32,
    haze_color: vec3<f32>,
    haze_density: f32,
    drift: vec2<f32>,
    haze_scale_height: f32,
    shadow_floor: f32,
    frame: u32,
    air_from: f32,
    view_size: vec2<f32>,
    drift_prev: vec2<f32>,
    clip_from_world_prev: mat4x4<f32>,
    history: u32,
    twilight_horizon: vec3<f32>,
    twilight: f32,
    twilight_zenith: vec3<f32>,
    twilight_glow_width: f32,
    twilight_glow: vec3<f32>,
}

@group(0) @binding(0) var screen: texture_2d<f32>;
@group(0) @binding(1) var depth: texture_2d<f32>;
@group(0) @binding(2) var screen_sampler: sampler;
@group(0) @binding(3) var noise: texture_3d<f32>;
@group(0) @binding(4) var noise_sampler: sampler;
@group(0) @binding(5) var<uniform> clouds: Clouds;
// The march's half-size result: cloud light with its opacity in alpha, and how far away it is.
@group(0) @binding(6) var low_light: texture_2d<f32>;
@group(0) @binding(7) var low_distance: texture_2d<f32>;
// The resolve's inputs: this frame's march (a quarter of the half-size pixels), and the
// half-size clouds of the frame before.
@group(0) @binding(8) var fresh_light: texture_2d<f32>;
@group(0) @binding(9) var fresh_distance: texture_2d<f32>;
@group(0) @binding(10) var prev_light: texture_2d<f32>;
@group(0) @binding(11) var prev_distance: texture_2d<f32>;

const PI: f32 = 3.14159265;
// Primary steps through the layer, and steps towards the sun from each.
const STEPS: i32 = 48;
const MAX_ITERATIONS: i32 = 64;
const LIGHT_STEPS: i32 = 4;
// The ground reads cloud shadow through fewer steps: shadows are soft.
const SHADOW_STEPS: i32 = 3;
const MULTIPLE_SCATTERING: f32 = 2.5;
// Clouds further than this are lost in the haze anyway.
const MAX_DISTANCE: f32 = 60000.0;

fn remap(v: f32, a: f32, b: f32, c: f32, d: f32) -> f32 {
    return c + (v - a) / (b - a) * (d - c);
}

// Where the wind has carried the cloud field: positions are looked up upwind.
fn field(p: vec3<f32>) -> vec3<f32> {
    return vec3<f32>(p.x - clouds.drift.x, p.y, p.z - clouds.drift.y);
}

// How much cloud a column of air has, 0 to 1: the big cells of the noise at a larger scale,
// cut off so that `coverage` of the sky has some.
fn weather(q: vec3<f32>) -> f32 {
    let uv = q.xz / (clouds.shape_scale * 3.3);
    let w = textureSampleLevel(noise, noise_sampler, vec3<f32>(uv, 0.37), 0.0).r;
    return saturate(remap(w, 1.0 - clouds.coverage, 1.0, 0.0, 1.0));
}

// Cumulus in height: a flat base, rising fast, rounded towards a top that is higher where the
// column has more cloud.
fn height_profile(h: f32, cover: f32) -> f32 {
    let top = mix(0.4, 1.0, sqrt(cover));
    return saturate(h / 0.03) * saturate((top - h) / (top * 0.7));
}

// Cloud density, 0 to 1, at a point. `detail` erodes the edges with the finer noise.
fn density(p: vec3<f32>, detail: bool) -> f32 {
    let h = (p.y - clouds.base) / (clouds.top - clouds.base);
    if h <= 0.0 || h >= 1.0 {
        return 0.0;
    }
    let q = field(p);
    let cover = weather(q);
    if cover <= 0.0 {
        return 0.0;
    }
    let n = textureSampleLevel(noise, noise_sampler, q / clouds.shape_scale, 0.0);
    let cells = n.g * 0.625 + n.b * 0.25 + n.a * 0.125;
    var d = remap(n.r, cells - 1.0, 1.0, 0.0, 1.0) * height_profile(h, cover);
    d = saturate(remap(d, 1.0 - cover, 1.0, 0.0, 1.0)) * cover;
    if d <= 0.0 || !detail {
        return d;
    }
    // Wisps at the base, cauliflower at the tops.
    let m = textureSampleLevel(noise, noise_sampler, q / (clouds.shape_scale * 0.1), 0.0);
    let fine = m.g * 0.625 + m.b * 0.25 + m.a * 0.125;
    let erode = mix(fine, 1.0 - fine, saturate(h * 6.0));
    return saturate(remap(d, erode * 0.5, 1.0, 0.0, 1.0));
}

fn hg(cos_t: f32, g: f32) -> f32 {
    let g2 = g * g;
    return (1.0 - g2) / (4.0 * PI * pow(1.0 + g2 - 2.0 * g * cos_t, 1.5));
}

// Strong forward scattering (the silver lining) and a little back towards the sun.
fn phase(cos_t: f32, k: f32) -> f32 {
    return mix(hg(cos_t, 0.8 * k), hg(cos_t, -0.3 * k), 0.3);
}

// Where a ray from `o` along `d` is between the layer's base and top: (enter, leave), or
// enter >= leave if it never is.
fn slab(o: vec3<f32>, d: vec3<f32>) -> vec2<f32> {
    if abs(d.y) < 1e-5 {
        if o.y > clouds.base && o.y < clouds.top {
            return vec2<f32>(0.0, MAX_DISTANCE);
        }
        return vec2<f32>(1.0, 0.0);
    }
    let a = (clouds.base - o.y) / d.y;
    let b = (clouds.top - o.y) / d.y;
    return vec2<f32>(max(min(a, b), 0.0), max(a, b));
}

// Optical depth of cloud towards the sun from `p`, in steps that grow away from it.
fn sun_depth(p: vec3<f32>, detail: bool, steps: i32) -> f32 {
    let span = slab(p, clouds.sun_dir);
    var t = span.x;
    var step = (span.y - span.x) / f32((1 << u32(steps)) - 1);
    var tau = 0.0;
    for (var i = 0; i < steps; i++) {
        let s = p + clouds.sun_dir * (t + step * 0.5);
        tau += density(s, detail) * clouds.extinction * step;
        t += step;
        step *= 2.0;
    }
    return tau;
}

// Optical depth of air along a straight ray, as in haze.wesl.
fn air_depth(o: vec3<f32>, ray: vec3<f32>) -> f32 {
    let dist = length(ray);
    let h0 = o.y / clouds.haze_scale_height;
    let dh = ray.y / clouds.haze_scale_height;
    var thin = exp(-h0);
    if abs(dh) > 1e-3 {
        thin = exp(-h0) * (1.0 - exp(-dh)) / dh;
    }
    return clouds.haze_density * dist * thin;
}

fn interleaved_gradient(px: vec2<f32>, frame: u32) -> f32 {
    let p = px + 5.588238 * f32(frame % 64u);
    return fract(52.9829189 * fract(dot(p, vec2<f32>(0.06711056, 0.00583715))));
}

struct MarchOut {
    @location(0) light: vec4<f32>,
    @location(1) distance: f32,
}

// Where the world is behind the pixel at full-size coordinates `px`: distance from the camera,
// or MAX_DISTANCE for sky.
fn scene_distance(px: vec2<i32>, ndc_xy: vec2<f32>) -> f32 {
    let d = textureLoad(depth, px, 0).x;
    if d <= 0.0 {
        return MAX_DISTANCE;
    }
    let w = clouds.world_from_clip * vec4<f32>(ndc_xy, d, 1.0);
    return length(w.xyz / w.w - clouds.camera);
}

// What the view's size is divided by for the clouds (each way): 2, or more for a view wider than
// twice 960 pixels, so that they are never marched more than 960 across (`clouds.rs`'s `divisor`).
fn divisor() -> i32 {
    return max((i32(clouds.view_size.x) + 959) / 960, 2);
}

// The cloud picture's size (pixels): the view's, divided (the "half size", though it may be less).
fn half_size() -> vec2<i32> {
    let d = divisor();
    return (vec2<i32>(clouds.view_size) + vec2<i32>(d - 1)) / d;
}

// Which pixel of each 2 by 2 block of the half size this frame marches: all four in turn, the
// diagonals first.
fn interleave(frame: u32) -> vec2<i32> {
    switch frame % 4u {
        case 0u: { return vec2<i32>(0, 0); }
        case 1u: { return vec2<i32>(1, 1); }
        case 2u: { return vec2<i32>(1, 0); }
        default: { return vec2<i32>(0, 1); }
    }
}

// The view's direction through the centre of half-size pixel `h`.
fn half_dir(h: vec2<i32>) -> vec3<f32> {
    let uv = (vec2<f32>(h) + 0.5) / vec2<f32>(half_size());
    let near = clouds.world_from_clip * vec4<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, 1.0, 1.0);
    return normalize(near.xyz / near.w - clouds.camera);
}

// Marches the cloud layer for one half-size pixel in four (`interleave`). The depth limit is the
// furthest of the full-size pixels the half-size one covers, so the composite can cut it
// back per pixel.
@fragment
fn march(in: FullscreenVertexOutput) -> MarchOut {
    let h = vec2<i32>(in.position.xy) * 2 + interleave(clouds.frame);
    if any(h >= half_size()) {
        return MarchOut(vec4<f32>(0.0), 0.0);
    }
    let d = divisor();
    let base = h * d;
    let size = vec2<i32>(clouds.view_size);
    var limit = 0.0;
    for (var k = 0; k < d * d; k++) {
        let q = min(base + vec2<i32>(k % d, k / d), size - vec2<i32>(1));
        let uv = (vec2<f32>(q) + 0.5) / vec2<f32>(size);
        limit = max(limit, scene_distance(q, vec2<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0)));
    }
    let dir = half_dir(h);
    let px = vec2<f32>(h);
    let span = slab(clouds.camera, dir);
    let t0 = span.x;
    let t1 = min(span.y, limit);
    if t0 >= t1 {
        return MarchOut(vec4<f32>(0.0), 0.0);
    }
    let cos_t = dot(dir, clouds.sun_dir);
    let jitter = interleaved_gradient(px, clouds.frame);
    // Big steps through clear air until a cloud is found, then short ones inside it: light
    // gets only a few tens of metres into a cloud, so a step longer than that lands in the
    // cloud's own shadow and greys it.
    let coarse = max((t1 - t0) / f32(STEPS), 80.0);
    var t = t0 + jitter * coarse;
    var inside = false;
    var empty = 0;
    var transmittance = 1.0;
    var light = vec3<f32>(0.0);
    var weighted_t = 0.0;
    for (var i = 0; i < MAX_ITERATIONS; i++) {
        if t >= t1 || transmittance < 0.01 {
            break;
        }
        let p = clouds.camera + dir * t;
        if !inside {
            if density(p, false) > 0.0 {
                inside = true;
                empty = 0;
                t = max(t - coarse, t0);
            } else {
                t += coarse;
            }
            continue;
        }
        // Finer near the camera, where a step covers more of the picture.
        let step = clamp(t * 0.012, 40.0, coarse) * (0.75 + 0.5 * jitter);
        let rho = density(p, t < 9000.0);
        if rho <= 0.0 {
            empty++;
            if empty > 6 {
                inside = false;
            }
            t += step;
            continue;
        }
        empty = 0;
        let sigma = rho * clouds.extinction;
        let tau_sun = sun_depth(p, false, LIGHT_STEPS);
        // Light bounced around inside the cloud: each octave sees less of the shadow and
        // scatters less sharply forward (Wrenninge's approximation).
        var sun = 0.0;
        var a = 1.0;
        var b = 1.0;
        for (var o = 0; o < 4; o++) {
            sun += b * exp(-tau_sun * a) * phase(cos_t, a);
            a *= 0.5;
            b *= 0.7;
        }
        // The octaves above stand in for many bounces; a cloud's albedo is near 1, so the light
        // they lose out of the sides comes back from its neighbours.
        sun *= MULTIPLE_SCATTERING;
        let h = saturate((p.y - clouds.base) / (clouds.top - clouds.base));
        let sky = mix(clouds.sky_bottom, clouds.sky_top, h);
        // Little light reaches the inside of a thick cloud's near edge yet (the dark
        // edges of a sunlit cumulus).
        let powder = 1.0 - exp(-2.0 * sigma * 60.0);
        let source = (clouds.sun * sun * mix(0.6, 1.0, powder) + sky) * sigma;
        // Integrated exactly over the step (Hillaire).
        let step_t = exp(-sigma * step);
        light += transmittance * source * (1.0 - step_t) / sigma;
        weighted_t += transmittance * (1.0 - step_t) * t;
        transmittance *= step_t;
        t += step;
    }
    let opacity = 1.0 - transmittance;
    if opacity <= 0.0 {
        return MarchOut(vec4<f32>(0.0), 0.0);
    }
    // Far clouds fade into the haze along the horizon.
    let t_mean = weighted_t / opacity;
    let seen = exp(-air_depth(clouds.camera, dir * t_mean));
    let cloud = light * seen + clouds.haze_color * (1.0 - seen) * opacity;
    return MarchOut(vec4<f32>(cloud, opacity), t_mean);
}

// The half-size clouds: the pixel this frame marched, or the frame before's cloud where it is now
// (by its distance, the camera's move and the wind's), kept within what the marched pixels round
// it saw so that nothing lingers where a cloud has gone.
@fragment
fn resolve(in: FullscreenVertexOutput) -> MarchOut {
    let h = vec2<i32>(in.position.xy);
    let o = interleave(clouds.frame);
    let fresh_size = vec2<i32>(textureDimensions(fresh_light));
    let q = h / 2;
    if all((h & vec2<i32>(1)) == o) {
        return MarchOut(textureLoad(fresh_light, q, 0), textureLoad(fresh_distance, q, 0).x);
    }
    // The marched pixels, spread back over the half size.
    let fuv = ((vec2<f32>(h - o)) * 0.5 + 0.5) / vec2<f32>(fresh_size);
    let est = textureSampleLevel(fresh_light, screen_sampler, fuv, 0.0);
    let est_t = textureSampleLevel(fresh_distance, screen_sampler, fuv, 0.0).x;
    if clouds.history == 0u {
        return MarchOut(est, est_t);
    }
    // Where this pixel's cloud was a frame ago.
    let dir = half_dir(h);
    var t = est_t;
    if t <= 0.0 {
        // No cloud nearby now: look where the layer is.
        let span = slab(clouds.camera, dir);
        t = select(10000.0, span.x, span.x < span.y);
    }
    let moved = clouds.drift - clouds.drift_prev;
    let p = clouds.camera + dir * t - vec3<f32>(moved.x, 0.0, moved.y);
    let c = clouds.clip_from_world_prev * vec4<f32>(p, 1.0);
    let ndc = c.xy / c.w;
    let prev_uv = vec2<f32>(ndc.x * 0.5 + 0.5, 0.5 - ndc.y * 0.5);
    if c.w <= 0.0 || any(prev_uv < vec2<f32>(0.0)) || any(prev_uv > vec2<f32>(1.0)) {
        return MarchOut(est, est_t);
    }
    let then = textureSampleLevel(prev_light, screen_sampler, prev_uv, 0.0);
    let then_t = textureSampleLevel(prev_distance, screen_sampler, prev_uv, 0.0).x;
    var lo = vec4<f32>(1e9);
    var hi = vec4<f32>(-1e9);
    for (var y = -1; y <= 1; y++) {
        for (var x = -1; x <= 1; x++) {
            let s = textureLoad(fresh_light, clamp(q + vec2<i32>(x, y), vec2<i32>(0), fresh_size - vec2<i32>(1)), 0);
            lo = min(lo, s);
            hi = max(hi, s);
        }
    }
    return MarchOut(clamp(then, lo, hi), select(est_t, then_t, then_t > 0.0));
}

// The blue hour's sky (`clouds.rs`'s `Twilight`) in direction `dir`: deep blue overhead, lighter
// toward the horizon, warm low on the sun's side.
fn twilight_sky(dir: vec3<f32>) -> vec3<f32> {
    let up = clamp(dir.y, 0.0, 1.0);
    var sky = mix(clouds.twilight_horizon, clouds.twilight_zenith, pow(up, 0.45));
    let flat_dir = normalize(vec2(dir.x, dir.z) + vec2(1e-5, 0.0));
    let flat_sun = normalize(vec2(clouds.sun_dir.x, clouds.sun_dir.z) + vec2(1e-5, 0.0));
    let toward = max(dot(flat_dir, flat_sun), 0.0);
    sky += clouds.twilight_glow * pow(toward, clouds.twilight_glow_width) * exp(-up * 6.0);
    return sky;
}

// Lays the half-size cloud over the picture, and darkens the ground under it. At blue hour it
// paints the sky first, where no ground is.
@fragment
fn composite(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    // Pixels, not uvs: the picture may fill only a corner of the textures.
    let px = vec2<i32>(in.position.xy);
    var colour = textureLoad(screen, px, 0);
    let d = textureLoad(depth, px, 0).x;
    if d <= 0.0 && clouds.twilight > 0.0 {
        let near = clouds.world_from_clip * vec4<f32>(in.uv.x * 2.0 - 1.0, 1.0 - in.uv.y * 2.0, 1.0, 1.0);
        let dir = normalize(near.xyz / near.w - clouds.camera);
        colour = vec4(mix(colour.rgb, twilight_sky(dir), clouds.twilight), colour.a);
    }
    if clouds.coverage <= 0.0 {
        return colour;
    }
    var scene = colour.rgb;
    var dist = MAX_DISTANCE;
    if d > 0.0 {
        let ndc = vec4<f32>(in.uv.x * 2.0 - 1.0, 1.0 - in.uv.y * 2.0, d, 1.0);
        let w = clouds.world_from_clip * ndc;
        let p = w.xyz / w.w;
        dist = length(p - clouds.camera);
        // The ground in a cloud's shadow keeps only its skylight.
        let lit = exp(-sun_depth(p, false, SHADOW_STEPS) * 0.8);
        // The haze in front of a far shore is not in that shadow: only the light that comes from the
        // shore itself is darkened.
        let through = exp(-2.0 * clouds.haze_density * max(dist - clouds.air_from, 0.0));
        scene *= 1.0 - (1.0 - mix(clouds.shadow_floor, 1.0, lit)) * through;
    }
    let cloud = textureSampleLevel(low_light, screen_sampler, in.uv, 0.0);
    let cloud_t = textureSampleLevel(low_distance, screen_sampler, in.uv, 0.0).x;
    // Not over something that is nearer than the cloud (a ridge in front of it).
    if cloud.a <= 0.0 || dist < cloud_t {
        return vec4<f32>(scene, colour.a);
    }
    return vec4<f32>(scene * (1.0 - cloud.a) + cloud.rgb, colour.a);
}
