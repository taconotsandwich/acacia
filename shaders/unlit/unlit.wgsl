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

#ifdef BINDLESS
// Bindless albedo array on a dedicated group (5) so groups 0-4 keep the exact
// bindings the non-bindless pipelines use. Each GPU-driven instance indexes
// this array by its own `material_index`, so a single draw of N instances can
// sample N distinct textures with no per-draw rebind. Non-uniform indexing is
// required because the index varies per fragment across the draw.
@group(5) @binding(0) var bindless_textures: binding_array<texture_2d<f32>>;
@group(5) @binding(1) var bindless_sampler: sampler;

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    let uv = in.uv * material.tiling + material.offset;
    var color = material.base_color
        * textureSample(bindless_textures[in.material_index], bindless_sampler, uv);
    color = color * in.color;
    if (material.alpha_cutoff > 0.0) {
        if (color.a < material.alpha_cutoff) {
            discard;
        }
    }
    return color;
}
#else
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
#endif
