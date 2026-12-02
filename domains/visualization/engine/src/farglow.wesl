// Far windows glow brighter (`farglow.rs`): the walls' emissive, scaled by the camera's distance.

import bevy_pbr::render::{
    forward_io::{VertexOutput, FragmentOutput},
    mesh_view_bindings::view,
    pbr_fragment::pbr_input_from_standard_material,
    pbr_functions::{apply_pbr_lighting, main_pass_post_lighting_processing},
};

// x: up to here as the material says; y: from here `z` times as bright (as in farglow.rs).
@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<uniform> ramp: vec4<f32>;

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    var pbr_input = pbr_input_from_standard_material(in, is_front);
    let d = distance(in.world_position.xyz, view.world_position);
    let k = mix(1.0, ramp.z, smoothstep(ramp.x, ramp.y, d));
    pbr_input.material.emissive = vec4(pbr_input.material.emissive.rgb * k, pbr_input.material.emissive.a);
    var out: FragmentOutput;
    out.color = apply_pbr_lighting(pbr_input);
    out.color = main_pass_post_lighting_processing(pbr_input, out.color);
    return out;
}
