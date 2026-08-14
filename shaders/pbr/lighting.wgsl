// pbr/lighting.wgsl - Deferred lighting pass with Cook-Torrance BRDF
#import "../common/math.wgsl"
#import "brdf.wgsl"
#import "../fullscreen.wgsl"

// GBuffer textures - group 0
// Note: binding 3 (depth) was removed. NDC depth is now packed into
// gbuffer_emissive.a by the GBuffer pass, avoiding Depth32Float binding issues.
@group(0) @binding(0) var gbuffer_albedo: texture_2d<f32>;
@group(0) @binding(1) var gbuffer_normal: texture_2d<f32>;
@group(0) @binding(2) var gbuffer_metallic_roughness: texture_2d<f32>;
@group(0) @binding(3) var gbuffer_emissive: texture_2d<f32>;
@group(0) @binding(4) var gbuffer_sampler: sampler;

// Camera uniforms - group 1 (re-declared here to use group 1 instead of
// the shared uniforms.wgsl group 0, since gbuffer occupies group 0)
struct CameraUniforms {
    view:            mat4x4<f32>,
    proj:            mat4x4<f32>,
    view_proj:       mat4x4<f32>,
    inv_view_proj:   mat4x4<f32>,
    camera_position: vec3<f32>,
    near:            f32,
    far:             f32,
    _padding:        vec3<f32>,
    inv_exposure:    f32,
};

@group(1) @binding(0)
var<uniform> camera: CameraUniforms;

// Light buffer - group 2 (re-declared here to use group 2 instead of
// the shared light/types.wgsl group 1)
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

@group(2) @binding(0)
var<storage, read> light_buffer: LightBuffer;

// Optional: SSAO ambient occlusion - group 4
#ifdef HAS_SSAO
@group(4) @binding(0) var ao_texture: texture_2d<f32>;
@group(4) @binding(1) var ao_sampler: sampler;
#endif

// Optional: Volumetric lighting - group 5
#ifdef HAS_VOLUMETRICS
@group(5) @binding(0) var volumetric_texture: texture_2d<f32>;
@group(5) @binding(1) var volumetric_sampler: sampler;
#endif

// Optional: Image-based lighting (IBL) - group 6
//
// `ibl_prefilter` is a mip-mapped specular cube; each mip is the
// GGX-prefiltered convolution at a specific roughness. The shader picks
// the mip via `lod = roughness * (PREFILTER_MIP_COUNT - 1)`.
//
// `ibl_brdf_lut` is the 2D split-sum (scale, bias) LUT parameterised by
// `(NdotV, roughness)` -- the .rg channels are the split-sum factors,
// .ba are unused (the LUT is stored Rgba16Float because Rg16Float is
// not in the wgpu baseline storage format set).
#ifdef HAS_IBL
struct IblParams {
    // (mip_count - 1) so the shader can avoid a divide.
    mip_max: f32,
    // Multiplier on the IBL contribution. Matches the skybox intensity
    // so an HDR env-map can ramp without clipping the diffuse path.
    intensity: f32,
    _pad0: f32,
    _pad1: f32,
};

@group(6) @binding(0) var ibl_prefilter: texture_cube<f32>;
@group(6) @binding(1) var ibl_prefilter_sampler: sampler;
@group(6) @binding(2) var ibl_brdf_lut: texture_2d<f32>;
@group(6) @binding(3) var ibl_brdf_lut_sampler: sampler;
@group(6) @binding(4) var<uniform> ibl_params: IblParams;
// Cosine-convolved diffuse irradiance cube (stored as E/PI; sample in the
// surface normal direction). Built by `shaders/ibl/irradiance.wgsl`.
@group(6) @binding(5) var ibl_irradiance: texture_cube<f32>;
@group(6) @binding(6) var ibl_irradiance_sampler: sampler;
#endif

// Shadow data - group 3
#ifdef HAS_SHADOWS
struct ShadowUniforms {
    light_vp:           array<mat4x4<f32>, 4>,
    cascade_uv_rects:   array<vec4<f32>, 4>,
    split_depths:       vec4<f32>,
    cascade_count:      u32,
    local_shadow_count: u32,
    bias:               f32,
    normal_bias:        f32,
    filter_radius:      u32,
    // 1 = directional cascades live in `shadow_cascades` (one per array layer,
    // multiview path); 0 = cascades are tiled into `shadow_atlas` (fallback).
    use_cascade_array:  u32,
    // 1 = point lights sample `shadow_point_cubes` (six faces per light, hardware
    // cube selection, multiview path); 0 = point faces are tiled into
    // `shadow_atlas` and `local_uv_rects` selects each face (fallback path).
    use_point_cube_array: u32,
    // 1 = spot lights sample `shadow_spot_array` (one layer per spot, multiview
    // path) with the spot's layer in `local_uv_rects[slot].x`; 0 = spots are
    // tiled into `shadow_atlas` and `local_uv_rects` selects each tile (fallback).
    use_spot_array:     u32,
    local_light_vp:     array<mat4x4<f32>, 64>,
    local_uv_rects:     array<vec4<f32>, 64>,
};

@group(3) @binding(0) var shadow_atlas: texture_depth_2d;
@group(3) @binding(1) var shadow_sampler: sampler_comparison;
@group(3) @binding(2) var<uniform> shadow_uniforms: ShadowUniforms;
// Directional cascades, one cascade per array layer (multiview path). When the
// fallback atlas path is active, this is bound to a 1-layer dummy so the single
// lit pipeline layout is always satisfied; `use_cascade_array` gates its use.
@group(3) @binding(3) var shadow_cascades: texture_depth_2d_array;
// Point-light shadows, six cube faces per light (multiview path). The hardware
// selects the face from the light-space direction; `array_index` selects the
// light. When the fallback atlas path is active, this is bound to a 6-layer 1x1
// dummy so the single lit pipeline layout is always satisfied;
// `use_point_cube_array` gates its use.
@group(3) @binding(4) var shadow_point_cubes: texture_depth_cube_array;
// Spot-light shadows, one perspective view per spot at its array layer
// (multiview path). The spot's layer is read from `local_uv_rects[slot].x`. When
// the fallback atlas path is active, this is bound to a 1-layer 1x1 dummy so the
// single lit pipeline layout is always satisfied; `use_spot_array` gates its use.
@group(3) @binding(5) var shadow_spot_array: texture_depth_2d_array;

fn sample_projected_shadow(light_clip: vec4<f32>, uv_rect: vec4<f32>) -> f32 {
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
    let atlas_size = vec2<f32>(textureDimensions(shadow_atlas));
    let texel = 1.0 / atlas_size;
    let radius = min(shadow_uniforms.filter_radius, 2u);
    if radius == 0u {
        return textureSampleCompare(shadow_atlas, shadow_sampler, atlas_uv, compare_depth);
    }

    var total = 0.0;
    var count = 0.0;
    let signed_radius = i32(radius);
    for (var y = -signed_radius; y <= signed_radius; y = y + 1) {
        for (var x = -signed_radius; x <= signed_radius; x = x + 1) {
            total = total + textureSampleCompare(
                shadow_atlas,
                shadow_sampler,
                atlas_uv + vec2<f32>(f32(x), f32(y)) * texel,
                compare_depth,
            );
            count = count + 1.0;
        }
    }
    return total / max(count, 1.0);
}

// PCF-sample a directional cascade stored at array layer `layer` of the
// `shadow_cascades` depth array. The full layer is the cascade (no atlas tile
// remap), so the light-space NDC maps directly to the layer's UV.
fn sample_cascade_layer(light_clip: vec4<f32>, layer: u32) -> f32 {
    if light_clip.w <= 0.0 {
        return 1.0;
    }

    let light_ndc = light_clip.xyz / light_clip.w;
    if light_ndc.z < 0.0 || light_ndc.z > 1.0 {
        return 1.0;
    }

    let layer_uv = vec2<f32>(
        light_ndc.x * 0.5 + 0.5,
        -light_ndc.y * 0.5 + 0.5,
    );

    if layer_uv.x < 0.0 || layer_uv.x > 1.0 || layer_uv.y < 0.0 || layer_uv.y > 1.0 {
        return 1.0;
    }

    let compare_depth = light_ndc.z - shadow_uniforms.bias;
    let layer_dim = vec2<f32>(textureDimensions(shadow_cascades).xy);
    let texel = 1.0 / layer_dim;
    let radius = min(shadow_uniforms.filter_radius, 2u);
    if radius == 0u {
        return textureSampleCompare(shadow_cascades, shadow_sampler, layer_uv, layer, compare_depth);
    }

    var total = 0.0;
    var count = 0.0;
    let signed_radius = i32(radius);
    for (var y = -signed_radius; y <= signed_radius; y = y + 1) {
        for (var x = -signed_radius; x <= signed_radius; x = x + 1) {
            total = total + textureSampleCompare(
                shadow_cascades,
                shadow_sampler,
                layer_uv + vec2<f32>(f32(x), f32(y)) * texel,
                layer,
                compare_depth,
            );
            count = count + 1.0;
        }
    }
    return total / max(count, 1.0);
}

fn shadow_sample_position(world_pos: vec3<f32>, normal: vec3<f32>) -> vec3<f32> {
    return world_pos + normalize(normal) * shadow_uniforms.normal_bias;
}

fn sample_shadow(world_pos: vec3<f32>, view_depth: f32, normal: vec3<f32>) -> f32 {
    if shadow_uniforms.cascade_count == 0u {
        return 1.0;
    }

    // Select cascade based on view-space depth
    var cascade_idx = 0u;
    for (var i = 0u; i < shadow_uniforms.cascade_count; i = i + 1u) {
        if view_depth > shadow_uniforms.split_depths[i] {
            cascade_idx = i + 1u;
        }
    }
    cascade_idx = min(cascade_idx, shadow_uniforms.cascade_count - 1u);

    // Project world position into light space
    let sample_pos = shadow_sample_position(world_pos, normal);
    let light_clip = shadow_uniforms.light_vp[cascade_idx] * vec4<f32>(sample_pos, 1.0);
    if shadow_uniforms.use_cascade_array != 0u {
        // Multiview path: each cascade occupies a full array layer.
        return sample_cascade_layer(light_clip, cascade_idx);
    }
    // Fallback path: cascades are tiled into the 2D shadow atlas.
    return sample_projected_shadow(light_clip, shadow_uniforms.cascade_uv_rects[cascade_idx]);
}

fn point_shadow_face_index(light_to_fragment: vec3<f32>) -> u32 {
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

fn shadow_slot_start(light: GpuLight) -> u32 {
    return u32(max(light.spot_angles.z, 0.0));
}

fn local_shadow_enabled(light: GpuLight, required_slots: u32) -> bool {
    return light.spot_angles.z >= 0.0 && u32(light.spot_angles.w) >= required_slots;
}

fn sample_local_shadow_slot(world_pos: vec3<f32>, normal: vec3<f32>, slot_idx: u32) -> f32 {
    if slot_idx >= shadow_uniforms.local_shadow_count {
        return 1.0;
    }

    let sample_pos = shadow_sample_position(world_pos, normal);
    let light_clip = shadow_uniforms.local_light_vp[slot_idx] * vec4<f32>(sample_pos, 1.0);
    return sample_projected_shadow(light_clip, shadow_uniforms.local_uv_rects[slot_idx]);
}

// Near plane shared by every local (point/spot) shadow projection. Must match
// `LOCAL_SHADOW_NEAR_PLANE` in `acacia-render/src/shadow.rs`.
const LOCAL_SHADOW_NEAR_PLANE: f32 = 0.05;

// Reconstruct the perspective-projected NDC depth that the point light's face
// view-projection wrote for a fragment, from the cube-space direction and the
// light's range. `compute_point_light_view_proj` builds each face with
// `perspective_rh(FRAC_PI_2, 1, near, far)`, whose looked-down (-Z) axis aligns
// with the cube face's major axis. For such a projection the eye-space distance
// along that axis equals the largest absolute component of the light-space
// direction, and the stored NDC depth is `far*(1 - near/dist)/(far - near)` --
// identical to the engine's `linear_depth_to_ndc`. Reconstructing the same
// value yields a comparison coherent with what hardware cube selection samples.
fn point_cube_compare_depth(local_dir: vec3<f32>, range: f32) -> f32 {
    let near = LOCAL_SHADOW_NEAR_PLANE;
    let far = max(range, near + 0.001);
    let dist = max(max(abs(local_dir.x), abs(local_dir.y)), abs(local_dir.z));
    if dist <= near {
        // Closer than the near plane: nothing can occlude it.
        return 0.0;
    }
    return far * (1.0 - near / dist) / (far - near);
}

// PCF-sample the point light's cube shadow. The hardware selects the cube face
// from `dir`; `array_index` selects the light's six-face block. PCF taps perturb
// the sample direction along two tangents to the dominant axis, matching the
// atlas path's screen-space-equivalent filter footprint.
fn sample_point_cube(dir: vec3<f32>, array_index: u32, compare_depth: f32) -> f32 {
    let radius = min(shadow_uniforms.filter_radius, 2u);
    if radius == 0u {
        return textureSampleCompareLevel(
            shadow_point_cubes,
            shadow_sampler,
            dir,
            i32(array_index),
            compare_depth,
        );
    }

    // Build an orthonormal tangent basis around the sample direction so PCF
    // offsets stay on the cube surface regardless of which face is selected.
    let n = normalize(dir);
    var up = vec3<f32>(0.0, 1.0, 0.0);
    if abs(n.y) > 0.99 {
        up = vec3<f32>(1.0, 0.0, 0.0);
    }
    let tangent = normalize(cross(up, n));
    let bitangent = cross(n, tangent);
    // Offset magnitude scaled to roughly one texel of the cube face.
    let dim = f32(textureDimensions(shadow_point_cubes).x);
    let step = (length(dir) / max(dim, 1.0));

    var total = 0.0;
    var count = 0.0;
    let signed_radius = i32(radius);
    for (var y = -signed_radius; y <= signed_radius; y = y + 1) {
        for (var x = -signed_radius; x <= signed_radius; x = x + 1) {
            let offset = (tangent * f32(x) + bitangent * f32(y)) * step;
            total = total + textureSampleCompareLevel(
                shadow_point_cubes,
                shadow_sampler,
                dir + offset,
                i32(array_index),
                compare_depth,
            );
            count = count + 1.0;
        }
    }
    return total / max(count, 1.0);
}

fn sample_point_shadow(world_pos: vec3<f32>, normal: vec3<f32>, light: GpuLight) -> f32 {
    if !local_shadow_enabled(light, 6u) {
        return 1.0;
    }

    if shadow_uniforms.use_point_cube_array != 0u {
        // Multiview cube-array path: hardware selects the face; the light's six
        // faces live at array index `slot_start / 6`.
        let sample_pos = shadow_sample_position(world_pos, normal);
        let local_dir = sample_pos - light.position_range.xyz;
        let array_index = shadow_slot_start(light) / 6u;
        let compare_depth =
            point_cube_compare_depth(local_dir, light.position_range.w) - shadow_uniforms.bias;
        return sample_point_cube(local_dir, array_index, compare_depth);
    }

    // Fallback path: each face is an atlas tile selected by major axis.
    let light_to_fragment = world_pos - light.position_range.xyz;
    let face_idx = point_shadow_face_index(light_to_fragment);
    return sample_local_shadow_slot(world_pos, normal, shadow_slot_start(light) + face_idx);
}

// PCF-sample a spot shadow stored at array layer `layer` of the
// `shadow_spot_array` depth array (multiview path). The full layer is the spot's
// perspective view (no atlas tile remap), so the light-space NDC maps directly
// to the layer's UV -- the same projection the fallback path's atlas tile uses,
// so both paths shadow identically. Bias and filter behavior match
// `sample_projected_shadow`.
fn sample_spot_layer(light_clip: vec4<f32>, layer: u32) -> f32 {
    if light_clip.w <= 0.0 {
        return 1.0;
    }

    let light_ndc = light_clip.xyz / light_clip.w;
    if light_ndc.z < 0.0 || light_ndc.z > 1.0 {
        return 1.0;
    }

    let layer_uv = vec2<f32>(
        light_ndc.x * 0.5 + 0.5,
        -light_ndc.y * 0.5 + 0.5,
    );

    if layer_uv.x < 0.0 || layer_uv.x > 1.0 || layer_uv.y < 0.0 || layer_uv.y > 1.0 {
        return 1.0;
    }

    let compare_depth = light_ndc.z - shadow_uniforms.bias;
    let layer_dim = vec2<f32>(textureDimensions(shadow_spot_array).xy);
    let texel = 1.0 / layer_dim;
    let radius = min(shadow_uniforms.filter_radius, 2u);
    if radius == 0u {
        return textureSampleCompare(shadow_spot_array, shadow_sampler, layer_uv, layer, compare_depth);
    }

    var total = 0.0;
    var count = 0.0;
    let signed_radius = i32(radius);
    for (var y = -signed_radius; y <= signed_radius; y = y + 1) {
        for (var x = -signed_radius; x <= signed_radius; x = x + 1) {
            total = total + textureSampleCompare(
                shadow_spot_array,
                shadow_sampler,
                layer_uv + vec2<f32>(f32(x), f32(y)) * texel,
                layer,
                compare_depth,
            );
            count = count + 1.0;
        }
    }
    return total / max(count, 1.0);
}

fn sample_spot_shadow(world_pos: vec3<f32>, normal: vec3<f32>, light: GpuLight) -> f32 {
    if !local_shadow_enabled(light, 1u) {
        return 1.0;
    }

    let slot = shadow_slot_start(light);
    if shadow_uniforms.use_spot_array != 0u {
        // Multiview 2D-array path: the spot occupies a full array layer, read
        // from `local_uv_rects[slot].x`. The VP is the same `local_light_vp[slot]`
        // the atlas path projects with, so both paths shadow identically.
        if slot >= shadow_uniforms.local_shadow_count {
            return 1.0;
        }
        let sample_pos = shadow_sample_position(world_pos, normal);
        let light_clip = shadow_uniforms.local_light_vp[slot] * vec4<f32>(sample_pos, 1.0);
        let layer = u32(shadow_uniforms.local_uv_rects[slot].x);
        return sample_spot_layer(light_clip, layer);
    }

    // Fallback path: the spot is an atlas tile.
    return sample_local_shadow_slot(world_pos, normal, slot);
}
#endif

fn distance_attenuation(distance: f32, range: f32) -> f32 {
    if range <= 0.0 {
        return 1.0;
    }
    let ratio = distance / range;
    let ratio2 = ratio * ratio;
    let ratio4 = ratio2 * ratio2;
    let falloff = saturate(1.0 - ratio4);
    return (falloff * falloff) / max(distance * distance, EPSILON);
}

fn spot_attenuation(cos_angle: f32, cos_inner: f32, cos_outer: f32) -> f32 {
    return saturate((cos_angle - cos_outer) / max(cos_inner - cos_outer, EPSILON));
}

fn reconstruct_world_position(uv: vec2<f32>, depth: f32, inv_vp: mat4x4<f32>) -> vec3<f32> {
    let ndc = vec4<f32>(uv * 2.0 - 1.0, depth, 1.0);
    let world = inv_vp * ndc;
    return world.xyz / world.w;
}

@fragment
fn fs_main(in: FullscreenOutput) -> @location(0) vec4<f32> {
    let albedo = textureSample(gbuffer_albedo, gbuffer_sampler, in.uv).rgb;
    let normal_sample = textureSample(gbuffer_normal, gbuffer_sampler, in.uv);
    let normal = normalize(normal_sample.rgb);
    let occlusion = normal_sample.a;
    let mr = textureSample(gbuffer_metallic_roughness, gbuffer_sampler, in.uv).rg;
    let metallic = mr.r;
    let roughness = max(mr.g, 0.04);

    // NDC depth is packed into emissive.a by the gbuffer pass (avoids binding
    // the Depth32Float attachment which cannot be sampled as Float).
    let emissive_sample = textureSample(gbuffer_emissive, gbuffer_sampler, in.uv);
    let emissive = emissive_sample.rgb;
    let depth = emissive_sample.a;
    let world_pos = reconstruct_world_position(in.uv, depth, camera.inv_view_proj);
    let view_dir = normalize(camera.camera_position - world_pos);
    let n_dot_v = max(dot(normal, view_dir), EPSILON);

    // Compute view-space depth for cascade selection
    let view_pos = camera.view * vec4<f32>(world_pos, 1.0);
    let view_depth = -view_pos.z;

    let f0 = mix(vec3<f32>(0.04), albedo, metallic);

    var lo = vec3<f32>(0.0);

    for (var i = 0u; i < light_buffer.count; i = i + 1u) {
        let light = light_buffer.lights[i];
        let light_type = light.direction_type.w;
        let light_color = light.color_intensity.xyz * light.color_intensity.w;

        var light_dir: vec3<f32>;
        var attenuation: f32 = 1.0;

        if light_type < 0.5 {
            light_dir = normalize(-light.direction_type.xyz);

            #ifdef HAS_SHADOWS
            if light.spot_angles.z >= 0.0 {
                attenuation = attenuation * sample_shadow(world_pos, view_depth, normal);
            }
            #endif
        } else {
            let to_light = light.position_range.xyz - world_pos;
            let dist = length(to_light);
            light_dir = to_light / max(dist, EPSILON);
            attenuation = distance_attenuation(dist, light.position_range.w);

            if light_type > 1.5 {
                let cos_angle = dot(-light_dir, normalize(light.direction_type.xyz));
                attenuation = attenuation * spot_attenuation(
                    cos_angle,
                    light.spot_angles.x,
                    light.spot_angles.y,
                );
            }

            #ifdef HAS_SHADOWS
            if light_type > 1.5 {
                attenuation = attenuation * sample_spot_shadow(world_pos, normal, light);
            } else {
                attenuation = attenuation * sample_point_shadow(world_pos, normal, light);
            }
            #endif
        }

        let n_dot_l = max(dot(normal, light_dir), 0.0);
        if n_dot_l <= 0.0 { continue; }

        let half_vec = normalize(view_dir + light_dir);
        let n_dot_h = max(dot(normal, half_vec), 0.0);
        let h_dot_v = max(dot(half_vec, view_dir), 0.0);

        let d = distribution_ggx(n_dot_h, roughness);
        let f = fresnel_schlick(h_dot_v, f0);
        let g = geometry_smith(n_dot_v, n_dot_l, roughness);

        let numerator = d * f * g;
        let denominator = 4.0 * n_dot_v * n_dot_l;
        let specular = numerator / max(denominator, EPSILON);

        let ks = f;
        let kd = (vec3<f32>(1.0) - ks) * (1.0 - metallic);
        let diffuse = kd * albedo / PI;

        lo = lo + (diffuse + specular) * light_color * attenuation * n_dot_l;
    }

    // emissive already sampled above (emissive.a holds packed NDC depth)
    var ambient = vec3<f32>(0.03) * albedo * occlusion;

#ifdef HAS_IBL
    // Image-based lighting via split-sum approximation:
    //
    //   L_specular ~= prefilter(R, roughness) * (F0 * scale + bias)
    //
    // where (scale, bias) come from the precomputed BRDF LUT keyed by
    // (NdotV, roughness). Replaces the flat 0.03 ambient when an IBL
    // environment is bound; the constant ambient is kept as a fallback
    // for entities lit without IBL (e.g. forward materials elsewhere in
    // the engine that don't share this code path).
    let reflect_dir = reflect(-view_dir, normal);
    let prefilter_lod = roughness * ibl_params.mip_max;
    let prefilter_color = textureSampleLevel(
        ibl_prefilter,
        ibl_prefilter_sampler,
        reflect_dir,
        prefilter_lod,
    ).rgb;
    let brdf_lut_uv = vec2<f32>(n_dot_v, roughness);
    let brdf = textureSampleLevel(
        ibl_brdf_lut,
        ibl_brdf_lut_sampler,
        brdf_lut_uv,
        0.0,
    ).rg;
    let ibl_specular = prefilter_color * (f0 * brdf.x + vec3<f32>(brdf.y));

    // Diffuse IBL: sample the cosine-convolved irradiance cube in the
    // surface normal direction. The cube already stores E/PI, so the
    // Lambertian outgoing radiance is just irradiance * albedo with the
    // energy-conserving (1 - F) factor.
    let diffuse_irradiance = textureSample(
        ibl_irradiance,
        ibl_irradiance_sampler,
        normal,
    ).rgb;
    let f_ibl = fresnel_schlick(n_dot_v, f0);
    let kd_ibl = (vec3<f32>(1.0) - f_ibl) * (1.0 - metallic);
    let ibl_diffuse = kd_ibl * diffuse_irradiance * albedo;

    ambient = (ibl_diffuse + ibl_specular) * occlusion * ibl_params.intensity;
#endif

#ifdef HAS_SSAO
    let ao = textureSample(ao_texture, ao_sampler, in.uv).r;
    ambient = ambient * ao;
#endif

    // Direct light is luminance, while probe irradiance must remain exposure-sensitive
    // until environments declare a unit; only authored emissive is display-referred.
    var color = ambient + lo + emissive * camera.inv_exposure;

#ifdef HAS_VOLUMETRICS
    let vol = textureSample(volumetric_texture, volumetric_sampler, in.uv);
    // Inscattered light is additive, transmittance is multiplicative
    color = color * (1.0 - vol.a) + vol.rgb;
#endif

    return vec4<f32>(color, 1.0);
}
