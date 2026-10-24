// stylized/forward.wgsl - Acacia stylized toon material shader
#import "../common/uniforms.wgsl"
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

fn has_texture(flag: u32) -> bool {
    return (material.texture_flags & flag) != 0u;
}

fn normal_from_map(in: VertexOutput, uv: vec2<f32>) -> vec3<f32> {
    let world_normal = normalize(in.world_normal);
    if (!has_texture(TEX_NORMAL)) {
        return world_normal;
    }
    if (abs(material.tiling.x) <= 1e-6 || abs(material.tiling.y) <= 1e-6) {
        return world_normal;
    }

    let u_sign = select(-1.0, 1.0, material.tiling.x >= 0.0);
    let v_sign = select(-1.0, 1.0, material.tiling.y >= 0.0);
    let source_tangent = normalize(
        in.world_tangent.xyz - world_normal * dot(world_normal, in.world_tangent.xyz)
    );
    let tangent = source_tangent * u_sign;
    let bitangent = normalize(cross(world_normal, source_tangent)) * in.world_tangent.w * v_sign;
    let tbn = mat3x3<f32>(tangent, bitangent, world_normal);
    let sampled = textureSample(normal_texture, normal_sampler, uv).xyz * 2.0 - vec3<f32>(1.0);
    return normalize(tbn * sampled);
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

    let uv = in.uv * material.tiling + material.offset;

    var base = material.base_color;
    if (has_texture(TEX_BASE)) {
        let sampled = textureSample(base_texture, base_sampler, uv);
        base = base * vec4<f32>(sampled.rgb, sampled.a);
    }
    base = base * in.color;

    if (material.alpha_cutoff > 0.0 && base.a < material.alpha_cutoff) {
        discard;
    }

    let normal = normal_from_map(in, uv);
    let view_dir = normalize(camera.camera_position - in.world_position);
    var n_dot_l = 1.0;
    var light_color = vec3<f32>(1.0);
    if (light_buffer.count > 0u && light_buffer.lights[0u].direction_type.w == 0.0) {
        let scene_light = light_buffer.lights[0u];
        let light_dir = normalize(-scene_light.direction_type.xyz);
        n_dot_l = dot(normal, light_dir) * 0.5 + 0.5;
        light_color = clamp(
            scene_light.color_intensity.xyz * scene_light.color_intensity.w
                * atmosphere_light_transmittance(scene_light.direction_type.w, scene_light.params.z),
            vec3<f32>(0.0),
            vec3<f32>(1.0),
        );
    }
    let toon = smoothstep(
        material.shadow_threshold - material.shadow_softness,
        material.shadow_threshold + material.shadow_softness,
        n_dot_l,
    );

    var shade_color = material.shade_color;
    if (has_texture(TEX_SHADE)) {
        let sampled = textureSample(shade_texture, shade_sampler, uv);
        shade_color = shade_color * vec4<f32>(sampled.rgb, sampled.a);
    }
    var shade_mask = 1.0;
    if (has_texture(TEX_SHADE_MASK)) {
        shade_mask = textureSample(shade_mask_texture, shade_mask_sampler, uv).r;
    }
    let shade_amount = clamp((1.0 - toon) * material.shadow_strength * shade_mask, 0.0, 1.0);
    let lit_base = base.rgb * light_color;
    var color = mix(lit_base, lit_base * shade_color.rgb, shade_amount);

    if (has_texture(TEX_MATCAP)) {
        var matcap_mask = 1.0;
        if (has_texture(TEX_MATCAP_MASK)) {
            matcap_mask = textureSample(matcap_mask_texture, matcap_mask_sampler, uv).r;
        }
        let matcap = textureSample(matcap_texture, matcap_sampler, matcap_uv(normal)).rgb;
        let matcap_weight = clamp(material.matcap_strength * matcap_mask, 0.0, 1.0);
        color = color + matcap * matcap_weight;
    }

    let fresnel = pow(clamp(1.0 - max(dot(normal, view_dir), 0.0), 0.0, 1.0), max(material.rim_width, 0.001));
    var rim_mask = 1.0;
    if (has_texture(TEX_RIM_MASK)) {
        rim_mask = textureSample(rim_mask_texture, rim_mask_sampler, uv).r;
    }
    color = color + material.rim_color.rgb * material.rim_strength * fresnel * material.rim_color.a * rim_mask;

    if (material.outline_width > 0.0) {
        var outline_mask = 1.0;
        if (has_texture(TEX_OUTLINE_MASK)) {
            outline_mask = textureSample(outline_mask_texture, outline_mask_sampler, uv).r;
        }
        let edge = smoothstep(1.0 - material.outline_width, 1.0, fresnel);
        color = mix(color, material.outline_color.rgb, edge * material.outline_color.a * outline_mask);
    }

    // Stylized shading is display-referred, written as authored.
    return apply_vertex_media(in, vec4<f32>(color, base.a));
}
