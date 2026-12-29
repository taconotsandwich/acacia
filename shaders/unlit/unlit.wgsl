// unlit/unlit.wgsl - Unlit material shader
#ifdef BINDLESS
enable wgpu_binding_array;
#endif
#import "../common/uniforms.wgsl"
#import "../common/vertex.wgsl"
#import "../common/material.wgsl"

struct MaterialUniforms {
    base_color:   vec4<f32>,
    tiling:       vec2<f32>,
    offset:       vec2<f32>,
    alpha_cutoff: f32,
    has_texture:  u32,
    uv_rotation:  f32,
    _padding:     f32,
};

#ifdef BINDLESS
// Bindless materials use group 3 in place of the per-draw material bindings.
// Each instance selects its texture and parameters through material_index.
@group(3) @binding(0) var bindless_textures: binding_array<texture_2d<f32>>;
@group(3) @binding(1) var bindless_sampler: sampler;
@group(3) @binding(2) var<storage, read> material_params: array<MaterialParams>;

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
    // Unlit colour is display-referred, written as authored.
    return apply_vertex_media(in, color);
}
#else
@group(3) @binding(0) var<uniform> material: MaterialUniforms;
@group(3) @binding(1) var albedo_texture: texture_2d<f32>;
@group(3) @binding(2) var albedo_sampler: sampler;

fn resolve_unlit_material(override_slot: u32) -> MaterialUniforms {
    if (override_slot == 0u) {
        return material;
    }
    let v0 = object_material_uniforms[override_slot + 0u];
    let v1 = object_material_uniforms[override_slot + 1u];
    let v2 = object_material_uniforms[override_slot + 2u];
    return MaterialUniforms(
        bitcast<vec4<f32>>(v0),
        bitcast<vec2<f32>>(v1.xy),
        bitcast<vec2<f32>>(v1.zw),
        bitcast<f32>(v2.x),
        material.has_texture,
        bitcast<f32>(v2.z),
        0.0,
    );
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    let mat = resolve_unlit_material(in.override_slot);
    var color = mat.base_color;
    if (mat.has_texture != 0u) {
        let uv = transform_uv(in.uv, mat.tiling, mat.offset, mat.uv_rotation);
        color = color * textureSample(albedo_texture, albedo_sampler, uv);
    }
    color = color * in.color;
    if (mat.alpha_cutoff > 0.0) {
        if (color.a < mat.alpha_cutoff) {
            discard;
        }
    }
    // Unlit colour is display-referred, written as authored.
    return apply_vertex_media(in, color);
}
#endif
