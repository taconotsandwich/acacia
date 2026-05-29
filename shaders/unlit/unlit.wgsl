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

// Per-material parameters, one entry per bindless slot (same index as the
// texture: `material_index`). This replaces the per-batch group-3 `material`
// uniform on the bindless path so a single GPU-driven draw can mix instances
// with DIFFERENT base colours / tiling / offset / alpha cutoff -- each
// instance reads its own record here rather than every instance sharing one
// uniform. Matches the `MaterialParams` `#[repr(C)]` struct on the Rust side.
struct MaterialParams {
    base_color:   vec4<f32>,
    tiling:       vec2<f32>,
    offset:       vec2<f32>,
    alpha_cutoff: f32,
    has_texture:  u32,
    // `shininess` is unused by the unlit fragment (it has no specular response);
    // it is carried only so the std430 layout matches the shared Rust
    // `MaterialParams` struct the lit bindless path also reads.
    shininess:    f32,
    _pad:         f32,
};
@group(5) @binding(2) var<storage, read> material_params: array<MaterialParams>;

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    // Derive the colour per-material from this instance's slot, mirroring the
    // legacy non-bindless fragment's math EXACTLY (including the `has_texture`
    // gate) so the GPU-driven output is byte-identical to the legacy per-entity
    // draw. The group-3 `material` uniform is NOT read on this path.
    let p = material_params[in.material_index];
    var color = p.base_color;
    if (p.has_texture != 0u) {
        let uv = in.uv * p.tiling + p.offset;
        color = color * textureSample(bindless_textures[in.material_index], bindless_sampler, uv);
    }
    color = color * in.color;
    if (p.alpha_cutoff > 0.0) {
        if (color.a < p.alpha_cutoff) {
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
