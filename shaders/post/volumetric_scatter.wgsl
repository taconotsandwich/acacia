// post/volumetric_scatter.wgsl - Scatter light contributions into froxel grid
#import "../common/constants.wgsl"
#import "../common/math.wgsl"
#import "../common/froxel.wgsl"
#import "../common/sh_l2.wgsl"
#import "../public/render/environment.wgsl"
#import "../light/data.wgsl"
#import "../light/shadow_types.wgsl"

struct VolumetricParams {
    froxel: FroxelParams,
    inv_view: mat4x4<f32>,
    density: f32,
    scattering: f32,
    absorption: f32,
    shadow_enabled: f32,
    anisotropy: f32,
};

struct SkyIrradiance { coefficients: array<vec4<f32>, 9>, };
@group(1) @binding(18) var<uniform> sky_irradiance: SkyIrradiance;

@group(0) @binding(0) var<uniform> params: VolumetricParams;
@group(0) @binding(1) var<storage, read> light_buffer: LightBuffer3D;
@group(0) @binding(2) var<storage, read_write> froxel_grid: array<vec4<f32>>;
@group(0) @binding(3) var shadow_atlas: texture_depth_2d;
@group(0) @binding(4) var shadow_sampler: sampler_comparison;
@group(0) @binding(5) var<uniform> shadow_uniforms: ShadowUniforms;
@group(0) @binding(9) var shadow_cascades: texture_depth_2d_array;
@group(0) @binding(10) var shadow_point_cubes: texture_depth_cube_array;
@group(0) @binding(11) var shadow_spot_array: texture_depth_2d_array;

#ifdef CLUSTERED_LIGHTS
#import "../light/cluster_types.wgsl"

@group(0) @binding(6) var<uniform> forward_plus_params: LightClusterParams;
@group(0) @binding(7) var<storage, read> forward_plus_clusters: array<u32>;

fn volumetric_cluster_index(pixel_xy: vec2<f32>, view_z: f32) -> u32 {
    return light_cluster_index_for(forward_plus_params, pixel_xy, -view_z);
}
#endif

// Henyey-Greenstein phase function
fn henyey_greenstein(cos_theta: f32, g: f32) -> f32 {
    let g2 = g * g;
    let denom = 1.0 + g2 - 2.0 * g * cos_theta;
    return (1.0 - g2) / (4.0 * PI * pow(denom, 1.5));
}

// Project into a cascade atlas tile or a full cascade array layer. The
// volumetric pass omits PCF filtering — froxel cells are larger than a screen
// pixel so the cheap 1-tap comparison is sufficient to produce a god-ray
// silhouette.
fn sample_projected_shadow_volumetric(
    light_clip: vec4<f32>,
    vp: mat4x4<f32>,
    uv_rect: vec4<f32>,
    array_kind: u32,
    layer: u32,
    depth_bias: f32,
) -> f32 {
    let projected = shadow_project_clip(light_clip);
    if !projected.valid {
        return 1.0;
    }
    let local_uv = projected.uv;
    let compare_depth = cascade_biased_depth(projected.depth, vp, depth_bias);
    if array_kind == 1u {
        return textureSampleCompareLevel(shadow_cascades, shadow_sampler, local_uv, layer, compare_depth);
    }
    let atlas_uv = uv_rect.xy + local_uv * uv_rect.zw;
    return textureSampleCompareLevel(shadow_atlas, shadow_sampler, atlas_uv, compare_depth);
}

// Pick a cascade by view-space depth and sample its shadow map.
fn sample_directional_shadow(world_pos: vec3<f32>, view_depth: f32) -> f32 {
    if shadow_uniforms.cascade_count == 0u {
        return 1.0;
    }
    let cascade_idx = shadow_cascade_index(shadow_uniforms.split_depths, shadow_uniforms.cascade_count, view_depth);
    let vp = shadow_uniforms.light_vp[cascade_idx];
    let light_clip = vp * vec4<f32>(world_pos, 1.0);
    let depth_bias = shadow_uniforms.cascade_bias[cascade_idx].x;
    return sample_projected_shadow_volumetric(
        light_clip,
        vp,
        shadow_uniforms.cascade_uv_rects[cascade_idx],
        shadow_uniforms.use_cascade_array,
        cascade_idx,
        depth_bias,
    );
}

fn sample_spot_shadow_volumetric(world_pos: vec3<f32>, light: GpuLight3D, slot: u32) -> f32 {
    if slot >= shadow_uniforms.local_shadow_count {
        return 1.0;
    }
    let light_clip = shadow_uniforms.local_light_vp[slot] * vec4<f32>(world_pos, 1.0);
    let projected = shadow_project_clip(light_clip);
    if !projected.valid {
        return 1.0;
    }
    let layer = u32(shadow_uniforms.local_uv_rects[slot].x);
    let depth_bias = shadow_uniforms.local_bias[slot].x;
    let compare_depth = local_project_biased_depth(light_clip.w, light.position_range.w, depth_bias);
    return textureSampleCompareLevel(shadow_spot_array, shadow_sampler, projected.uv, layer, compare_depth);
}

fn sample_point_shadow_volumetric(world_pos: vec3<f32>, light: GpuLight3D, slot: u32) -> f32 {
    if slot >= shadow_uniforms.local_shadow_count {
        return 1.0;
    }
    let dir = world_pos - light.position_range.xyz;
    let distance = cube_axis_distance(dir);
    if distance <= LOCAL_SHADOW_NEAR_PLANE {
        return 1.0;
    }
    let layer = u32(shadow_uniforms.local_uv_rects[slot].x);
    let depth_bias = shadow_uniforms.local_bias[slot].x;
    let compare_depth = local_project_biased_depth(distance, light.position_range.w, depth_bias);
    return textureSampleCompareLevel(shadow_point_cubes, shadow_sampler, dir, i32(layer), compare_depth);
}

// Single-light inscatter contribution for one froxel cell. Holds the directional
// vs point/spot branching, attenuation, shadow sampling and phase function. Used
// by both the flat-buffer fallback and the clustered path so the math stays
// identical between them.
fn scatter_light(light: GpuLight3D, world_pos: vec3<f32>, view_depth: f32, shadows_on: bool) -> vec3<f32> {
    let light_type = light.direction_type.w;
    // Rect and disc lights do not scatter yet.
    if light_type > 2.5 {
        return vec3<f32>(0.0);
    }
    let volumetric_intensity = bitcast<f32>(light.extra.w);
    if !(volumetric_intensity > 0.0) {
        return vec3<f32>(0.0);
    }
    let light_color = light.color_intensity.xyz * light.color_intensity.w * volumetric_intensity
        * atmosphere_light_transmittance(light_type, light.params.z);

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
        attenuation = light_attenuation(dist, light.position_range.w);
        if shadows_on && light.spot_angles.z >= 0.0 {
            let slot_start = u32(max(light.spot_angles.z, 0.0));
            let slot_count = u32(max(light.spot_angles.w, 0.0));
            if light_type > 1.5 {
                // Spot: one slot.
                if slot_count >= 1u {
                    visibility = sample_spot_shadow_volumetric(world_pos, light, slot_start);
                }
            } else {
                // Point: six contiguous layers selected as one cube.
                if slot_count >= 6u {
                    visibility = sample_point_shadow_volumetric(world_pos, light, slot_start);
                }
            }
        }
    }

    // Incoming and outgoing propagation directions both oppose these rays.
    let eye = params.inv_view[3].xyz / params.inv_view[3].w;
    let view_ray = normalize(world_pos - eye);
    let phase = henyey_greenstein(dot(light_dir, view_ray), params.anisotropy);

    return light_color * attenuation * visibility * phase * params.scattering * params.density;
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

    let view_ray = normalize((params.inv_view * vec4<f32>(view_pos, 0.0)).xyz);
    var inscatter = sh_l2_phase(sky_irradiance.coefficients, view_ray, params.anisotropy)
        * params.scattering * params.density;
    let extinction = params.absorption + params.scattering;
    let shadows_on = params.shadow_enabled > 0.5;

#ifdef CLUSTERED_LIGHTS
    // Directional lights are global (not clustered): scan the flat buffer and
    // accumulate only directional entries.
    for (var i = 0u; i < light_buffer.count; i = i + 1u) {
        let light = light_buffer.lights[i];
        if light.direction_type.w < 0.5 {
            inscatter += scatter_light(light, world_pos, view_depth, shadows_on);
        }
    }

    // Local (point/spot) lights: only those assigned to this froxel's Forward+
    // cluster. Reconstruct the screen-space pixel from the froxel XY (the same
    // mapping `froxel_to_world` uses for screen UV) and clamp the cluster lookup
    // to in-bounds tiles/slices via `volumetric_cluster_index`.
    let pixel_xy = (vec2<f32>(gid.xy) + 0.5) / vec2<f32>(grid_size.xy)
        * params.froxel.viewport_size;
    let cluster_base = volumetric_cluster_index(pixel_xy, view_depth) * 4u;
    let cluster_offset = forward_plus_clusters[cluster_base];
    let cluster_count = forward_plus_clusters[cluster_base + 1u];
    for (var i = 0u; i < cluster_count; i = i + 1u) {
        let light_index = forward_plus_clusters[cluster_offset + i];
        let light = light_buffer.lights[light_index];
        if light.direction_type.w >= 0.5 {
            inscatter += scatter_light(light, world_pos, view_depth, shadows_on);
        }
    }
#else
    // Accumulate light contributions
    for (var i = 0u; i < light_buffer.count; i = i + 1u) {
        let light = light_buffer.lights[i];
        inscatter += scatter_light(light, world_pos, view_depth, shadows_on);
    }
#endif

    // Store inscattered light and extinction
    froxel_grid[idx] = vec4<f32>(inscatter, extinction * params.density);
}
