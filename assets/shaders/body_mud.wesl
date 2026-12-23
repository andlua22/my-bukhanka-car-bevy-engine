// The van's paint (`mud.rs`): Bevy's standard material, then mud caked from
// the ground up. UV1 of each vertex is (height in the van, 1 if outside).

import bevy_pbr::render::{
    pbr_fragment::pbr_input_from_standard_material,
    pbr_functions::{alpha_discard, apply_pbr_lighting, main_pass_post_lighting_processing},
    forward_io::{VertexOutput, FragmentOutput},
};

// x: how much mud, 0..1. y: the height it reaches when thickest.
@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<uniform> mud: vec4<f32>;

fn hash2(p: vec2<f32>) -> f32 {
    return fract(sin(dot(p, vec2(127.1, 311.7))) * 43758.5453);
}

fn noise2(p: vec2<f32>) -> f32 {
    let c = floor(p);
    let f = p - c;
    let u = f * f * (3.0 - 2.0 * f);
    return mix(mix(hash2(c), hash2(c + vec2(1.0, 0.0)), u.x), mix(hash2(c + vec2(0.0, 1.0)), hash2(c + vec2(1.0, 1.0)), u.x), u.y);
}

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    var pbr_input = pbr_input_from_standard_material(in, is_front);
    pbr_input.material.base_color = alpha_discard(
        pbr_input.material.flags,
        pbr_input.material.alpha_cutoff,
        pbr_input.material.base_color,
    );
    // The inside of a panel is the same mesh: only the face outward is splashed.
    @if(VERTEX_UVS_B) {
        if (mud.x > 0.0 && is_front) {
            // Over the paint's own unwrap, so the splashes stay where they are.
            let n = noise2(in.uv * 220.0) * 0.6 + noise2(in.uv * 700.0) * 0.4;
            let top = mix(0.55, mud.y, mud.x);
            let cover = in.uv_b.y * saturate(mud.x * 1.5) * (1.0 - smoothstep(top - 0.35, top, in.uv_b.x + (n - 0.5) * 0.3));
            let c = pbr_input.material.base_color;
            pbr_input.material.base_color = vec4(mix(c.rgb, vec3(0.07, 0.045, 0.025), cover), c.a);
            pbr_input.material.perceptual_roughness = mix(pbr_input.material.perceptual_roughness, 0.92, cover);
            pbr_input.material.clearcoat = mix(pbr_input.material.clearcoat, 0.0, cover);
        }
    }
    var out: FragmentOutput;
    out.color = apply_pbr_lighting(pbr_input);
    out.color = main_pass_post_lighting_processing(pbr_input, out.color);
    return out;
}
