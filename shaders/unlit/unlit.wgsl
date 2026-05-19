// unlit/unlit.wgsl - Unlit material shader
#import "../common/uniforms.wgsl"
#import "../common/vertex.wgsl"

struct MaterialUniforms {
    base_color:   vec4<f32>,
    tiling:       vec2<f32>,
    offset:       vec2<f32>,
    alpha_cutoff: f32,
    has_texture:  u32,
    _padding:     vec2<f32>,
};

@group(3) @binding(0) var<uniform> material: MaterialUniforms;
@group(3) @binding(1) var albedo_texture: texture_2d<f32>;
@group(3) @binding(2) var albedo_sampler: sampler;

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    var color = material.base_color;
    if (material.has_texture != 0u) {
        let uv = in.uv * material.tiling + material.offset;
        color = color * textureSample(albedo_texture, albedo_sampler, uv);
    }
    color = color * in.color;
    if (material.alpha_cutoff > 0.0) {
        if (color.a < material.alpha_cutoff) {
            discard;
        }
    }
    return color;
}
