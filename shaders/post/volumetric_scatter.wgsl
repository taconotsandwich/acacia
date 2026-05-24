// post/volumetric_scatter.wgsl - Scatter light contributions into froxel grid
#import "../common/constants.wgsl"
#import "../common/froxel.wgsl"

struct VolumetricParams {
    froxel: FroxelParams,
    inv_view: mat4x4<f32>,
    density: f32,
    scattering: f32,
    absorption: f32,
    shadow_enabled: f32,
};

// Light data (same layout as deferred lighting pass)
struct GpuLight {
    position_range:  vec4<f32>,
    direction_type:  vec4<f32>,
    color_intensity: vec4<f32>,
    spot_angles:     vec4<f32>,
};

struct LightBuffer {
    count: u32,
    _pad0: u32,
    _pad1: u32,
    _pad2: u32,
    lights: array<GpuLight, 256>,
};

// Shadow uniforms - mirror of `ShadowUniforms` in `shaders/pbr/lighting.wgsl`
// and the Rust `ShadowBuffer` struct in `crates/acacia-render/src/shadow.rs`.
struct ShadowUniforms {
    light_vp:           array<mat4x4<f32>, 4>,
    cascade_uv_rects:   array<vec4<f32>, 4>,
    split_depths:       vec4<f32>,
    cascade_count:      u32,
    local_shadow_count: u32,
    bias:               f32,
    normal_bias:        f32,
    filter_radius:      u32,
    _padding0:          u32,
    _padding1:          u32,
    _padding2:          u32,
    local_light_vp:     array<mat4x4<f32>, 64>,
    local_uv_rects:     array<vec4<f32>, 64>,
};

@group(0) @binding(0) var<uniform> params: VolumetricParams;
@group(0) @binding(1) var<storage, read> light_buffer: LightBuffer;
@group(0) @binding(2) var<storage, read_write> froxel_grid: array<vec4<f32>>;
@group(0) @binding(3) var shadow_atlas: texture_depth_2d;
@group(0) @binding(4) var shadow_sampler: sampler_comparison;
@group(0) @binding(5) var<uniform> shadow_uniforms: ShadowUniforms;

// Henyey-Greenstein phase function
fn henyey_greenstein(cos_theta: f32, g: f32) -> f32 {
    let g2 = g * g;
    let denom = 1.0 + g2 - 2.0 * g * cos_theta;
    return (1.0 - g2) / (4.0 * PI * pow(denom, 1.5));
}

// Sample shadow visibility by projecting `light_clip` into the atlas region
// described by `uv_rect`. Mirrors the same-named helper in lighting.wgsl. The
// volumetric pass omits PCF filtering — froxel cells are larger than a screen
// pixel so the cheap 1-tap comparison is sufficient to produce a god-ray
// silhouette.
fn sample_projected_shadow_volumetric(light_clip: vec4<f32>, uv_rect: vec4<f32>) -> f32 {
    if light_clip.w <= 0.0 {
        return 1.0;
    }

    let light_ndc = light_clip.xyz / light_clip.w;
    if light_ndc.z < 0.0 || light_ndc.z > 1.0 {
        return 1.0;
    }

    let local_uv = vec2<f32>(
        light_ndc.x * 0.5 + 0.5,
        -light_ndc.y * 0.5 + 0.5,
    );

    if local_uv.x < 0.0 || local_uv.x > 1.0 || local_uv.y < 0.0 || local_uv.y > 1.0 {
        return 1.0;
    }

    let atlas_uv = uv_rect.xy + local_uv * uv_rect.zw;
    let compare_depth = light_ndc.z - shadow_uniforms.bias;
    // `textureSampleCompareLevel` (LOD-explicit) is required for compute
    // shaders — `textureSampleCompare` (gradient-based) is fragment-only.
    return textureSampleCompareLevel(shadow_atlas, shadow_sampler, atlas_uv, compare_depth);
}

// Pick a cascade by view-space depth and sample its shadow map.
fn sample_directional_shadow(world_pos: vec3<f32>, view_depth: f32) -> f32 {
    if shadow_uniforms.cascade_count == 0u {
        return 1.0;
    }

    var cascade_idx = 0u;
    for (var i = 0u; i < shadow_uniforms.cascade_count; i = i + 1u) {
        if view_depth > shadow_uniforms.split_depths[i] {
            cascade_idx = i + 1u;
        }
    }
    cascade_idx = min(cascade_idx, shadow_uniforms.cascade_count - 1u);

    let light_clip = shadow_uniforms.light_vp[cascade_idx] * vec4<f32>(world_pos, 1.0);
    return sample_projected_shadow_volumetric(light_clip, shadow_uniforms.cascade_uv_rects[cascade_idx]);
}

fn point_shadow_face_index_v(light_to_fragment: vec3<f32>) -> u32 {
    let abs_dir = abs(light_to_fragment);
    if abs_dir.x >= abs_dir.y && abs_dir.x >= abs_dir.z {
        if light_to_fragment.x >= 0.0 {
            return 0u;
        }
        return 1u;
    }
    if abs_dir.y >= abs_dir.z {
        if light_to_fragment.y >= 0.0 {
            return 2u;
        }
        return 3u;
    }
    if light_to_fragment.z >= 0.0 {
        return 4u;
    }
    return 5u;
}

fn sample_local_shadow_slot_v(world_pos: vec3<f32>, slot_idx: u32) -> f32 {
    if slot_idx >= shadow_uniforms.local_shadow_count {
        return 1.0;
    }
    let light_clip = shadow_uniforms.local_light_vp[slot_idx] * vec4<f32>(world_pos, 1.0);
    return sample_projected_shadow_volumetric(light_clip, shadow_uniforms.local_uv_rects[slot_idx]);
}

@compute @workgroup_size(4, 4, 4)
fn cs_main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let grid_size = params.froxel.grid_size;
    if gid.x >= grid_size.x || gid.y >= grid_size.y || gid.z >= grid_size.z {
        return;
    }

    let view_pos = froxel_to_world(gid, params.froxel);
    let view_depth = -view_pos.z;
    let world_pos4 = params.inv_view * vec4<f32>(view_pos, 1.0);
    let world_pos = world_pos4.xyz / world_pos4.w;
    let idx = froxel_linear_index(gid, grid_size);

    var inscatter = vec3<f32>(0.0);
    let extinction = params.absorption + params.scattering;
    let shadows_on = params.shadow_enabled > 0.5;

    // Accumulate light contributions
    for (var i = 0u; i < light_buffer.count; i = i + 1u) {
        let light = light_buffer.lights[i];
        let light_type = light.direction_type.w;
        let light_color = light.color_intensity.xyz * light.color_intensity.w;

        var light_dir: vec3<f32>;
        var attenuation: f32 = 1.0;
        var visibility: f32 = 1.0;

        if light_type < 0.5 {
            // Directional light. Cascade shadows live in `shadow_uniforms.light_vp`.
            light_dir = normalize(-light.direction_type.xyz);
            if shadows_on && light.spot_angles.z >= 0.0 {
                visibility = sample_directional_shadow(world_pos, view_depth);
            }
        } else {
            // Point/Spot light
            let to_light = light.position_range.xyz - world_pos;
            let dist = length(to_light);
            light_dir = to_light / max(dist, 0.001);
            let range = light.position_range.w;
            if range > 0.0 {
                let ratio = dist / range;
                let ratio2 = ratio * ratio;
                let ratio4 = ratio2 * ratio2;
                let falloff = clamp(1.0 - ratio4, 0.0, 1.0);
                attenuation = (falloff * falloff) / max(dist * dist, 0.001);
            }
            if shadows_on && light.spot_angles.z >= 0.0 {
                let slot_start = u32(max(light.spot_angles.z, 0.0));
                let slot_count = u32(max(light.spot_angles.w, 0.0));
                if light_type > 1.5 {
                    // Spot: one slot.
                    if slot_count >= 1u {
                        visibility = sample_local_shadow_slot_v(world_pos, slot_start);
                    }
                } else {
                    // Point: six slots, pick by major axis of light→fragment.
                    if slot_count >= 6u {
                        let face = point_shadow_face_index_v(world_pos - light.position_range.xyz);
                        visibility = sample_local_shadow_slot_v(world_pos, slot_start + face);
                    }
                }
            }
        }

        // Simple isotropic phase function (g=0 for uniform fog)
        let phase = henyey_greenstein(0.0, 0.0); // 1/(4*PI) for isotropic

        inscatter += light_color * attenuation * visibility * phase * params.scattering * params.density;
    }

    // Store inscattered light and extinction
    froxel_grid[idx] = vec4<f32>(inscatter, extinction * params.density);
}
