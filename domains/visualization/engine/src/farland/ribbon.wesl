// Thin things far away as ribbons that face the camera: see ribbon.rs.

import bevy_pbr::render::{
    mesh_view_bindings::view,
    view_transformations::position_world_to_clip,
};

@if(PREPASS_PIPELINE)
import bevy_pbr::prepass::io::{Vertex, VertexOutput, decompress_vertex};
@else
import bevy_pbr::render::forward_io::{Vertex, VertexOutput, decompress_vertex};

// As in ribbon.rs.
const MIN_PIXELS: f32 = 1.1;

struct Edge {
    world: vec3<f32>,
    // How much of the ribbon the strut fills.
    fill: f32,
}

// Out from the strut's axis to the ribbon's edge. (The meshes are in the world's coordinates.)
fn edge(p: vec3<f32>, axis: vec3<f32>, half: f32) -> Edge {
    let to_camera = view.world_position - p;
    let across = cross(axis, to_camera);
    let side = across / max(length(across), 1e-3);
    // The height of a pixel at that distance.
    let pixel = 2.0 * length(to_camera) / (view.clip_from_view[1][1] * view.viewport.w);
    let least = 0.5 * MIN_PIXELS * pixel;
    let drawn = max(abs(half), least);
    var out: Edge;
    out.world = p + side * drawn * sign(half);
    out.fill = abs(half) / drawn;
    return out;
}

@vertex
fn vertex(vertex_in: Vertex) -> VertexOutput {
    let v = decompress_vertex(vertex_in, vertex_in.instance_index);
    let e = edge(v.position, v.color.xyz, v.uv_b.x);
    var out: VertexOutput;
    out.world_position = vec4(e.world, 1.0);
    out.position = position_world_to_clip(e.world);
    out.uv = v.uv;
    out.uv_b = v.uv_b;
    // The standard material multiplies its colour by this.
    out.color = vec4(1.0, 1.0, 1.0, select(1.0, max(e.fill, v.uv_b.y), v.uv_b.y > 0.0));
@if(!PREPASS_PIPELINE || NORMAL_PREPASS_OR_DEFERRED_PREPASS)
    out.world_normal = v.normal;
@if(PREPASS_PIPELINE && MOTION_VECTOR_PREPASS) {
    // Bridges stand still.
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
