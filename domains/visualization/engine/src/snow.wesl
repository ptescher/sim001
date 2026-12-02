// Winter snow close up (`snow.rs`): wind-worked detail, corduroy, footprints, wet tyre tracks and a
// faint glitter on the ground's standard material, faded out by `fade.y` metres from the camera.

import bevy_pbr::render::{
    forward_io::{VertexOutput, FragmentOutput},
    mesh_view_bindings::view,
    pbr_fragment::pbr_input_from_standard_material,
    pbr_functions::{apply_pbr_lighting, main_pass_post_lighting_processing},
};

struct SnowParams {
    fade: vec4<f32>,
    layer_a: vec4<f32>,
    layer_b: vec4<f32>,
    mix: vec4<f32>,
    strength: vec4<f32>,
    cord: vec4<f32>,
    glint: vec4<f32>,
    tracks: vec4<f32>,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<uniform> snow: SnowParams;
@group(constants::MATERIAL_BIND_GROUP) @binding(101) var detail_texture: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(102) var detail_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(103) var mask_texture: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(104) var mask_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(105) var line_texture: texture_2d<f32>;

const TAU: f32 = 6.2831853;

fn hash(p: vec2<i32>) -> u32 {
    var h = (bitcast<u32>(p.x) * 0x8da6b343u) ^ (bitcast<u32>(p.y) * 0xd8163841u);
    h = (h ^ (h >> 15u)) * 0x2c1b3c6du;
    h = (h ^ (h >> 12u)) * 0x297a2d39u;
    return h ^ (h >> 15u);
}

fn unit(h: u32) -> f32 {
    return f32(h & 0xffffu) / 65535.0;
}

// Value noise, 0 to 1.
fn noise(p: vec2<f32>) -> f32 {
    let i = vec2<i32>(floor(p));
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    let a = unit(hash(i));
    let b = unit(hash(i + vec2(1, 0)));
    let c = unit(hash(i + vec2(0, 1)));
    let d = unit(hash(i + vec2(1, 1)));
    return mix(mix(a, b, u.x), mix(c, d, u.x), u.y);
}

// A slope (rise per metre along the tile's s and t) from two bytes of an encoded normal.
fn decode(n: vec2<f32>) -> vec2<f32> {
    let xy = n * 2.0 - 1.0;
    return -xy / sqrt(max(1.0 - dot(xy, xy), 1e-4));
}

struct Slopes {
    wind: vec2<f32>,
    feet: vec2<f32>,
}

// One laying of the detail texture: its slopes at the world's (x, z) `p`, along the world's x and z.
fn layer(p: vec2<f32>, l: vec4<f32>) -> Slopes {
    // Turned by the layer's angle, scaled to its period.
    let q = vec2(l.x * p.x + l.y * p.y, -l.y * p.x + l.x * p.y) * l.z;
    let t = textureSampleBias(detail_texture, detail_sampler, q, view.mip_bias);
    // The tile's slopes are for DETAIL_TILE metres; this layer stretches it to its period.
    let w = decode(t.rg) * l.w;
    let f = decode(t.ba) * l.w;
    // Back to the world's axes.
    var s: Slopes;
    s.wind = vec2(l.x * w.x - l.y * w.y, l.y * w.x + l.x * w.y);
    s.feet = vec2(l.x * f.x - l.y * f.y, l.y * f.x + l.x * f.y);
    return s;
}

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    var pbr_input = pbr_input_from_standard_material(in, is_front);
    let p = in.world_position.xz;
    let dist = distance(in.world_position.xyz, view.world_position);
    let fade = 1.0 - smoothstep(snow.fade.x, snow.fade.y, dist);
    let cord_fade = 1.0 - smoothstep(snow.fade.z, snow.fade.w, dist);
    // Groomed, street, trodden, bare.
    let mask = textureSample(mask_texture, mask_sampler, in.uv);
    let lines = textureSample(line_texture, mask_sampler, in.uv);
    let across = lines.r;
    let from_street = lines.g;
    let dpx = dpdx(p);
    let dpy = dpdy(p);
    let dacross = vec2(dpdx(across), dpdy(across));
    // How big a pixel is on the ground (m).
    let footprint = max(length(dpx), length(dpy));

    // Sampled before any branch: the samples need their neighbours' coordinates.
    let a = layer(p, snow.layer_a);
    let b = layer(p, snow.layer_b);
    // Tyre tracks on the streets: worn through the packed snow to the dark, wet, glossy road, soft
    // bands as wide as a pixel at the least (so they do not shimmer far off).
    if mask.g > 0.01 && from_street < 4.5 {
        let wander = (noise(p / 9.0 + vec2(3.0, -5.0)) - 0.5) * 2.0 * snow.tracks.w;
        let soft = max(footprint, 0.06);
        let half = snow.tracks.z;
        let d = from_street + wander;
        let t0 = 1.0 - smoothstep(half - 0.12, half + soft, abs(d - snow.tracks.x));
        let t1 = 1.0 - smoothstep(half - 0.12, half + soft, abs(d - snow.tracks.y));
        // Packed snow left in streaks in them.
        let streak = smoothstep(0.65, 0.85, noise(p * 0.25 + vec2(7.0, -2.0))) * 0.3;
        let track = max(t0, t1) * (1.0 - streak) * mask.g * (1.0 - step(4.0, from_street));
        let grit = 0.9 + 0.2 * noise(p * 3.0);
        pbr_input.material.base_color = vec4(
            mix(pbr_input.material.base_color.rgb, vec3(0.065, 0.062, 0.060) * grit, track * 0.95),
            pbr_input.material.base_color.a,
        );
        pbr_input.material.perceptual_roughness = mix(pbr_input.material.perceptual_roughness, 0.3, track);
    }

    if fade > 0.0 {
        let snow_ = 1.0 - mask.a;
        // A slow noise mixes the layers and makes the snow lumpier in some places than others.
        let m = noise(p * snow.mix.x);
        let lumpy = 0.55 + 0.9 * noise(p * snow.mix.x * 0.61 + vec2(17.0, 3.0));
        let wind = (a.wind * (0.3 + 1.1 * m) + b.wind * (1.4 - 1.1 * m)) * 0.6 * lumpy;
        let feet = (a.feet + b.feet) * 0.7;
        let open = max(1.0 - mask.r - mask.g - mask.b, 0.0);
        let k = snow.strength.x * open + snow.strength.y * mask.r + snow.strength.z * mask.g
            + snow.strength.w * mask.b;
        var s = (wind * k + feet * mask.b) * fade * snow_;

        // Corduroy: ribs along the driver's line, CORD apart, gone where a pixel is wider than a rib.
        if mask.r > 0.01 && cord_fade > 0.0 {
            // The across coordinate's slope on the ground: from its change over the pixel.
            let det = dpx.x * dpy.y - dpx.y * dpy.x;
            if abs(det) > 1e-10 {
                let g = vec2(dpy.y * dacross.x - dpx.y * dacross.y, -dpy.x * dacross.x + dpx.x * dacross.y) / det;
                let dir = g / max(length(g), 1e-4);
                // The ribs wave gently along the line, a few centimetres either way.
                let wave = (noise(p * 0.35) - 0.5) * 0.8 + (noise(p * 1.3 + vec2(5.0, 9.0)) - 0.5) * 0.25;
                let phase = across * snow.cord.x + wave;
                // Each rib a little deeper or shallower than the next.
                let depth = snow.cord.y * (0.45 + 1.1 * unit(hash(vec2(i32(floor(phase)), 7))));
                // Now and then a skier's track wanders across them and smooths them out.
                let ski = (1.0 - smoothstep(0.008, 0.03, abs(noise(p * 0.16 + vec2(3.0, 1.0)) - 0.5)))
                    * smoothstep(0.55, 0.7, noise(p * 0.05 + vec2(11.0, 2.0)));
                // Gone, slowly, where a pixel is wider than a rib.
                let aa = 1.0 - smoothstep(0.1, 0.7, footprint * snow.cord.x);
                let rib = -depth * TAU * snow.cord.x * sin(TAU * phase);
                s += dir * rib * aa * mask.r * cord_fade * snow_ * (1.0 - 0.85 * ski);
            }
        }

        // Tilt the normal by the slopes, in the ground's own plane.
        let n = pbr_input.N;
        let t = vec3(s.x, 0.0, s.y);
        pbr_input.N = normalize(n - (t - n * dot(n, t)));

        // Wet in the slush: dark street is glossy.
        let lum = dot(pbr_input.material.base_color.rgb, vec3(0.2126, 0.7152, 0.0722));
        let wet = mask.g * (1.0 - smoothstep(0.05, 0.22, lum)) * fade;
        pbr_input.material.perceptual_roughness = mix(pbr_input.material.perceptual_roughness, 0.32, wet);

        // Glitter: a few grains of fresh snow are facets that catch the light toward the eye.
        let fresh = snow_ * open * smoothstep(0.35, 0.6, lum);
        if fresh > 0.0 {
            let cell = vec2<i32>(floor(p / snow.cord.z));
            let h = hash(cell);
            if unit(h) < snow.cord.w {
                let r1 = unit(h >> 7u);
                let r2 = unit(hash(cell + vec2(311, 97)));
                let r3 = unit(hash(cell + vec2(-53, 719)));
                let facet = normalize(vec3(r1 - 0.5, 0.6 + r3, r2 - 0.5));
                let r = reflect(-pbr_input.V, facet);
                // Toward the light above (the lamps, the sky).
                let catch_ = smoothstep(0.93, 0.99, r.y);
                // A grain smaller than a pixel shares it with the rest of the pixel.
                let size = min(snow.cord.z / max(footprint, 1e-4), 1.0);
                let lamp = dot(pbr_input.material.emissive.rgb, vec3(0.333));
                let gain = (snow.glint.x * lamp + snow.glint.y) * catch_ * size * size * fresh * fade;
                pbr_input.material.emissive = vec4(
                    pbr_input.material.emissive.rgb + vec3(gain) * vec3(1.0, 0.97, 0.92),
                    pbr_input.material.emissive.a,
                );
            }
        }
    }

    var out: FragmentOutput;
    out.color = apply_pbr_lighting(pbr_input);
    out.color = main_pass_post_lighting_processing(pbr_input, out.color);
    return out;
}
