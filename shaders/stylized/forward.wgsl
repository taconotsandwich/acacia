// stylized/forward.wgsl - Acacia stylized toon material shader
#import "../common/uniforms.wgsl"
#import "../common/material.wgsl"
#import "../common/vertex.wgsl"
#import "../light/types.wgsl"

#ifdef LOD_CROSSFADE
#import "../common/lod_dither.wgsl"
#endif

const TEX_BASE: u32 = 1u << 0u;
const TEX_NORMAL: u32 = 1u << 1u;
const TEX_SHADE: u32 = 1u << 2u;
const TEX_SHADE_MASK: u32 = 1u << 3u;
const TEX_MATCAP: u32 = 1u << 4u;
const TEX_MATCAP_MASK: u32 = 1u << 5u;
const TEX_RIM_MASK: u32 = 1u << 6u;
const TEX_OUTLINE_MASK: u32 = 1u << 7u;

struct StylizedMaterialUniforms {
    base_color:       vec4<f32>,
    shade_color:      vec4<f32>,
    rim_color:        vec4<f32>,
    outline_color:    vec4<f32>,
    tiling:           vec2<f32>,
    offset:           vec2<f32>,
    alpha_cutoff:     f32,
    shadow_strength:  f32,
    shadow_threshold: f32,
    shadow_softness:  f32,
    matcap_strength:  f32,
    rim_strength:     f32,
    rim_width:        f32,
    outline_width:    f32,
    texture_flags:    u32,
    double_sided:     u32,
    _padding:         vec2<u32>,
};

@group(3) @binding(0) var<uniform> material: StylizedMaterialUniforms;
@group(3) @binding(1) var base_texture: texture_2d<f32>;
@group(3) @binding(2) var base_sampler: sampler;
@group(3) @binding(3) var normal_texture: texture_2d<f32>;
@group(3) @binding(4) var normal_sampler: sampler;
@group(3) @binding(5) var matcap_texture: texture_2d<f32>;
@group(3) @binding(6) var matcap_sampler: sampler;
@group(3) @binding(7) var shade_texture: texture_2d<f32>;
@group(3) @binding(8) var shade_sampler: sampler;
@group(3) @binding(9) var shade_mask_texture: texture_2d<f32>;
@group(3) @binding(10) var shade_mask_sampler: sampler;
@group(3) @binding(11) var matcap_mask_texture: texture_2d<f32>;
@group(3) @binding(12) var matcap_mask_sampler: sampler;
@group(3) @binding(13) var rim_mask_texture: texture_2d<f32>;
@group(3) @binding(14) var rim_mask_sampler: sampler;
@group(3) @binding(15) var outline_mask_texture: texture_2d<f32>;
@group(3) @binding(16) var outline_mask_sampler: sampler;

fn resolve_stylized_material(override_slot: u32) -> StylizedMaterialUniforms {
    if (override_slot == 0u) {
        return material;
    }
    let v0 = object_material_uniforms[override_slot + 0u];
    let v1 = object_material_uniforms[override_slot + 1u];
    let v2 = object_material_uniforms[override_slot + 2u];
    let v3 = object_material_uniforms[override_slot + 3u];
    let v4 = object_material_uniforms[override_slot + 4u];
    let v5 = object_material_uniforms[override_slot + 5u];
    let v6 = object_material_uniforms[override_slot + 6u];
    return StylizedMaterialUniforms(
        bitcast<vec4<f32>>(v0),
        bitcast<vec4<f32>>(v1),
        bitcast<vec4<f32>>(v2),
        bitcast<vec4<f32>>(v3),
        bitcast<vec2<f32>>(v4.xy),
        bitcast<vec2<f32>>(v4.zw),
        bitcast<f32>(v5.x),
        bitcast<f32>(v5.y),
        bitcast<f32>(v5.z),
        bitcast<f32>(v5.w),
        bitcast<f32>(v6.x),
        bitcast<f32>(v6.y),
        bitcast<f32>(v6.z),
        bitcast<f32>(v6.w),
        material.texture_flags,
        material.double_sided,
        vec2<u32>(0u),
    );
}

fn has_texture(flag: u32) -> bool {
    return has_texture_flag(material.texture_flags, flag);
}

fn normal_from_map(in: VertexOutput, uv: vec2<f32>, tiling: vec2<f32>) -> vec3<f32> {
    if (!has_texture(TEX_NORMAL)) {
        return normalize(in.world_normal);
    }
    let basis = uv_tangent_basis_for(in.world_normal, in.world_tangent, tiling, 0.0);
    let sampled = textureSample(normal_texture, normal_sampler, uv).xyz * 2.0 - vec3<f32>(1.0);
    return apply_tangent_normal(in.world_normal, basis, sampled);
}

fn matcap_uv(normal: vec3<f32>) -> vec2<f32> {
    let view_normal = normalize((camera.view * vec4<f32>(normal, 0.0)).xyz);
    return view_normal.xy * 0.5 + vec2<f32>(0.5);
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    // Crossfade factor is delivered via the instance storage buffer
    // (commit 2.3). The baseline variant ignores it; the LOD_CROSSFADE
    // variant feeds it through the screen-space dither discard below so
    // the per-pipeline split actually changes fragment behavior.
    let crossfade_factor: f32 = in.crossfade_factor;
#ifdef LOD_CROSSFADE
    if (lod_dither_discard(in.clip_position.xy, crossfade_factor)) {
        discard;
    }
#endif

    let mat = resolve_stylized_material(in.override_slot);
    let uv = in.uv * mat.tiling + mat.offset;

    var base = mat.base_color;
    if (has_texture(TEX_BASE)) {
        let sampled = textureSample(base_texture, base_sampler, uv);
        base = base * vec4<f32>(sampled.rgb, sampled.a);
    }
    base = base * in.color;

    if (mat.alpha_cutoff > 0.0 && base.a < mat.alpha_cutoff) {
        discard;
    }

    let normal = normal_from_map(in, uv, mat.tiling);
    let view_dir = normalize(camera.camera_position - in.world_position);
    var n_dot_l = 1.0;
    var light_color = vec3<f32>(1.0);
    if (light_buffer.count > 0u) {
        var saw_directional = false;
        var matched_directional = false;
        for (var i = 0u; i < light_buffer.count; i = i + 1u) {
            let scene_light = light_buffer.lights[i];
            if (scene_light.direction_type.w != 0.0) {
                break;
            }
            saw_directional = true;
            if (!light_affects_layers(scene_light, in.layer_mask)) {
                continue;
            }
            let light_dir = normalize(-scene_light.direction_type.xyz);
            n_dot_l = dot(normal, light_dir) * 0.5 + 0.5;
            light_color = clamp(
                scene_light.color_intensity.xyz * scene_light.color_intensity.w
                    * atmosphere_light_transmittance(scene_light.direction_type.w, scene_light.params.z),
                vec3<f32>(0.0),
                vec3<f32>(1.0),
            );
            matched_directional = true;
            break;
        }
        if (saw_directional && !matched_directional) {
            light_color = vec3<f32>(0.0);
        }
    }
    let toon = smoothstep(
        mat.shadow_threshold - mat.shadow_softness,
        mat.shadow_threshold + mat.shadow_softness,
        n_dot_l,
    );

    var shade_color = mat.shade_color;
    if (has_texture(TEX_SHADE)) {
        let sampled = textureSample(shade_texture, shade_sampler, uv);
        shade_color = shade_color * vec4<f32>(sampled.rgb, sampled.a);
    }
    var shade_mask = 1.0;
    if (has_texture(TEX_SHADE_MASK)) {
        shade_mask = textureSample(shade_mask_texture, shade_mask_sampler, uv).r;
    }
    let shade_amount = clamp((1.0 - toon) * mat.shadow_strength * shade_mask, 0.0, 1.0);
    let lit_base = base.rgb * light_color;
    var color = mix(lit_base, lit_base * shade_color.rgb, shade_amount);

    if (has_texture(TEX_MATCAP)) {
        var matcap_mask = 1.0;
        if (has_texture(TEX_MATCAP_MASK)) {
            matcap_mask = textureSample(matcap_mask_texture, matcap_mask_sampler, uv).r;
        }
        let matcap = textureSample(matcap_texture, matcap_sampler, matcap_uv(normal)).rgb;
        let matcap_weight = clamp(mat.matcap_strength * matcap_mask, 0.0, 1.0);
        color = color + matcap * matcap_weight;
    }

    let fresnel = pow(clamp(1.0 - max(dot(normal, view_dir), 0.0), 0.0, 1.0), max(mat.rim_width, 0.001));
    var rim_mask = 1.0;
    if (has_texture(TEX_RIM_MASK)) {
        rim_mask = textureSample(rim_mask_texture, rim_mask_sampler, uv).r;
    }
    color = color + mat.rim_color.rgb * mat.rim_strength * fresnel * mat.rim_color.a * rim_mask;

    // Sampled outside the outline branch: an override changes the width per
    // instance, and implicit derivatives need uniform control flow.
    var outline_mask = 1.0;
    if (has_texture(TEX_OUTLINE_MASK)) {
        outline_mask = textureSample(outline_mask_texture, outline_mask_sampler, uv).r;
    }
    if (mat.outline_width > 0.0) {
        let edge = smoothstep(1.0 - mat.outline_width, 1.0, fresnel);
        color = mix(color, mat.outline_color.rgb, edge * mat.outline_color.a * outline_mask);
    }

    // Stylized shading is display-referred, written as authored.
    return apply_vertex_media(in, vec4<f32>(color, base.a));
}
