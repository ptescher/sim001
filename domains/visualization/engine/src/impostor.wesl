// Impostors (`impostor.rs`): a tree as one quad that turns about the vertical to face the camera,
// showing the picture of it taken from nearest the camera's direction.

import bevy_pbr::render::{
    mesh_functions,
    mesh_view_bindings::view,
    view_transformations::position_world_to_clip,
};

@if(PREPASS_PIPELINE)
import bevy_pbr::prepass::io::{Vertex, VertexOutput, FragmentOutput, decompress_vertex};
@else
import bevy_pbr::render::forward_io::{Vertex, VertexOutput, FragmentOutput, decompress_vertex};

@if(PREPASS_PIPELINE && MOTION_VECTOR_PREPASS)
import bevy_pbr::render::pbr_prepass_functions::calculate_motion_vector;

@if(!PREPASS_PIPELINE)
import bevy_pbr::render::{
    pbr_fragment::pbr_input_from_standard_material,
    pbr_functions::{apply_pbr_lighting, main_pass_post_lighting_processing},
};

@group(constants::MATERIAL_BIND_GROUP) @binding(100) var albedo_texture: texture_2d_array<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(101) var impostor_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(102) var normal_texture: texture_2d_array<f32>;

// As in impostor.rs.
const AZIMUTHS: f32 = 8.0;
const ROWS: f32 = 3.0;
const ROW_STEP: f32 = 0.34906585; // 20°
const FRAMES: f32 = 24.0;
const TAU: f32 = 6.2831853;

struct Billboard {
    world: vec3<f32>,
    // The picture's layer in U (`4 layer + 1 + u`), and V.
    uv: vec2<f32>,
    // The tree's own x axis, in the world (for its normals).
    x_axis: vec3<f32>,
}

// Where a corner of the quad goes, and which picture it shows. The quad's corners are at the
// variant's radius and its lowest and highest point, and its U holds the variant.
fn billboard(position: vec3<f32>, uv: vec2<f32>, world_from_local: mat4x4<f32>) -> Billboard {
    let base = world_from_local[3].xyz;
    let sx = length(world_from_local[0].xyz);
    let sy = length(world_from_local[1].xyz);
    let x_axis = world_from_local[0].xyz / sx;
    let z_axis = normalize(world_from_local[2].xyz);
    let variant = floor(uv.x * 0.25);
    let u = uv.x - 4.0 * variant - 1.0;

    let to_camera = view.world_position - base;
    let dist = max(length(to_camera.xz), 0.001);
    let flat = vec3(to_camera.x, 0.0, to_camera.z) / dist;
    let right = cross(vec3(0.0, 1.0, 0.0), flat);

    // The camera's height above the horizontal, in the tree's own proportions (it is narrower or
    // wider than the variant was grown).
    let tan_local = max(to_camera.y / dist, 0.0) * sx / sy;
    let row = clamp(round(atan(tan_local) / ROW_STEP), 0.0, ROWS - 1.0);
    let theta = atan2(dot(flat, x_axis), dot(flat, z_axis));
    let k = (round(theta / (TAU / AZIMUTHS)) + AZIMUTHS) % AZIMUTHS;

    // The row's span: past the top and bottom by r tan(elevation).
    let r = abs(position.x);
    let reach = r * tan(row * ROW_STEP);
    let y = position.y + select(-reach, reach, uv.y < 0.5);

    var out: Billboard;
    out.world = base + right * (position.x * sx) + vec3(0.0, y * sy, 0.0);
    let layer = variant * FRAMES + row * AZIMUTHS + k;
    out.uv = vec2(4.0 * layer + 1.0 + u, uv.y);
    out.x_axis = x_axis;
    return out;
}

@vertex
fn vertex(vertex_in: Vertex) -> VertexOutput {
    let vertex = decompress_vertex(vertex_in, vertex_in.instance_index);
    let world_from_local = mesh_functions::get_world_from_local(vertex_in.instance_index);
    let b = billboard(vertex.position, vertex.uv, world_from_local);
    var out: VertexOutput;
    out.world_position = vec4(b.world, 1.0);
    out.position = position_world_to_clip(b.world);
    out.uv = b.uv;
@if(!PREPASS_PIPELINE || NORMAL_PREPASS_OR_DEFERRED_PREPASS)
    out.world_normal = b.x_axis;
@if(PREPASS_PIPELINE && MOTION_VECTOR_PREPASS) {
    // The trees stand still: last frame's position is this one (the camera's motion is the view's).
    out.previous_world_position = out.world_position;
}
@if(PREPASS_PIPELINE && UNCLIPPED_DEPTH_ORTHO_EMULATION) {
    out.unclipped_depth = out.position.z;
    out.position.z = min(out.position.z, 1.0);
}
@if(VERTEX_OUTPUT_INSTANCE_INDEX)
    out.instance_index = vertex_in.instance_index;
    return out;
}

struct Texel {
    uv: vec2<f32>,
    layer: i32,
}

fn texel(uv: vec2<f32>) -> Texel {
    let layer = floor(uv.x * 0.25);
    var t: Texel;
    t.uv = vec2(uv.x - 4.0 * layer - 1.0, uv.y);
    t.layer = i32(layer);
    return t;
}

// The picture's normal (in the tree's frame) in the world.
fn world_normal(t: Texel, x_axis: vec3<f32>) -> vec3<f32> {
    let n = textureSampleBias(normal_texture, impostor_sampler, t.uv, t.layer, view.mip_bias).xyz * 2.0 - 1.0;
    let y_axis = vec3(0.0, 1.0, 0.0);
    let z_axis = cross(x_axis, y_axis);
    return normalize(x_axis * n.x + y_axis * n.y + z_axis * n.z);
}

@if(PREPASS_PIPELINE)
@fragment
fn fragment(in: VertexOutput) -> FragmentOutput {
    let t = texel(in.uv);
    let colour = textureSampleBias(albedo_texture, impostor_sampler, t.uv, t.layer, view.mip_bias);
    if colour.a < 0.5 {
        discard;
    }
    var out: FragmentOutput;
@if(NORMAL_PREPASS)
    out.normal = vec4(world_normal(t, normalize(in.world_normal)) * 0.5 + vec3(0.5), 1.0);
@if(MOTION_VECTOR_PREPASS)
    out.motion_vector = calculate_motion_vector(in.world_position, in.previous_world_position);
@if(UNCLIPPED_DEPTH_ORTHO_EMULATION)
    out.frag_depth = in.unclipped_depth;
    return out;
}

@if(!PREPASS_PIPELINE)
@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    let t = texel(in.uv);
    let colour = textureSampleBias(albedo_texture, impostor_sampler, t.uv, t.layer, view.mip_bias);
    // With a depth prepass the main pass draws only where the prepass kept a texel (`cards.rs`).
@if(MAY_DISCARD)
    if colour.a < 0.5 {
        discard;
    }
    let n = world_normal(t, normalize(in.world_normal));
    var shading = in;
    shading.world_normal = n;
    var pbr_input = pbr_input_from_standard_material(shading, true);
    pbr_input.material.base_color = vec4(colour.rgb * pbr_input.material.base_color.rgb, 1.0);
    pbr_input.world_normal = n;
    pbr_input.N = n;
    var out: FragmentOutput;
    out.color = apply_pbr_lighting(pbr_input);
    out.color = main_pass_post_lighting_processing(pbr_input, out.color);
    return out;
}
