// light/shadow_types.wgsl - Shared ShadowUniforms layout and cascade/local projection helpers
#import "data.wgsl"

// Near plane shared by every local (point/spot) shadow projection. Must match
// `LOCAL_SHADOW_NEAR_PLANE` in `acacia-light3d/src/shadow.rs`.
const LOCAL_SHADOW_NEAR_PLANE: f32 = 0.05;

struct ShadowUniforms {
    light_vp:           array<mat4x4<f32>, 4>,
    cascade_uv_rects:   array<vec4<f32>, 4>,
    split_depths:       vec4<f32>,
    cascade_count:      u32,
    local_shadow_count: u32,
    filter_mode:        u32,
    // 1 = directional cascades live in `shadow_cascades` (one per array layer,
    // multiview path); 0 = cascades are tiled into `shadow_atlas` (fallback).
    use_cascade_array:  u32,
    local_light_vp:     array<mat4x4<f32>, 64>,
    local_uv_rects:     array<vec4<f32>, 64>,
    // Per-slot resolved shadow bias [depth, slope, normal, 0.0].
    cascade_bias:       array<vec4<f32>, 4>,
    local_bias:         array<vec4<f32>, 64>,
};

struct ShadowProjected {
    uv: vec2<f32>,
    depth: f32,
    valid: bool,
};

fn shadow_cascade_index(split_depths: vec4<f32>, cascade_count: u32, view_depth: f32) -> u32 {
    var layer = 0u;
    for (var i = 0u; i < cascade_count; i = i + 1u) {
        if view_depth > split_depths[i] {
            layer = i + 1u;
        }
    }
    return min(layer, cascade_count - 1u);
}

fn shadow_project_clip(light_clip: vec4<f32>) -> ShadowProjected {
    if light_clip.w <= 0.0 {
        return ShadowProjected(vec2<f32>(0.0), 0.0, false);
    }
    let ndc = light_clip.xyz / light_clip.w;
    let uv = vec2<f32>(ndc.x * 0.5 + 0.5, -ndc.y * 0.5 + 0.5);
    let valid = ndc.z >= 0.0 && ndc.z <= 1.0 && all(uv >= vec2<f32>(0.0)) && all(uv <= vec2<f32>(1.0));
    return ShadowProjected(uv, ndc.z, valid);
}

// Orthographic cascade Z scale (`1 / depth_range` in 1/metres), derived from
// the Z row of the cascade's view-projection matrix.
fn cascade_depth_scale(vp: mat4x4<f32>) -> f32 {
    return length(vec3<f32>(vp[0].z, vp[1].z, vp[2].z));
}

// Directional cascade depth bias is a distance in metres along the light ray,
// converted to normalized cascade depth by the cascade's orthographic Z scale
// so its world-space size stays constant across cascades.
fn cascade_biased_depth(projected_depth: f32, vp: mat4x4<f32>, depth_bias: f32) -> f32 {
    return projected_depth - depth_bias * cascade_depth_scale(vp);
}

fn shadow_slot_start(light: GpuLight3D) -> u32 {
    return u32(max(light.spot_angles.z, 0.0));
}

fn local_shadow_enabled(light: GpuLight3D, required_slots: u32) -> bool {
    return light.spot_angles.z >= 0.0 && u32(light.spot_angles.w) >= required_slots;
}

// Local maps store perspective depth; blocker distances must be linear
// before deriving a penumbra from the source radius in metres.
fn local_project_depth(distance: f32, range: f32) -> f32 {
    let near = LOCAL_SHADOW_NEAR_PLANE;
    let far = max(range, near + 0.001);
    return far * (1.0 - near / max(distance, near)) / (far - near);
}

// Local perspective depth bias for spot and point maps is a distance in metres
// along the map's forward axis, subtracted before projecting so its world-space
// size stays constant across distance from the light.
fn local_project_biased_depth(distance: f32, range: f32, bias: f32) -> f32 {
    return local_project_depth(max(distance - bias, LOCAL_SHADOW_NEAR_PLANE), range);
}

// Single map-kind decision for local depth bias: spot and point maps subtract
// `bias` in metres before projection, while area maps subtract it from
// projected normalized depth.
fn local_compare_depth(distance: f32, range: f32, bias: f32, area: bool) -> f32 {
    if area {
        return local_project_depth(distance, range) - bias;
    }
    return local_project_biased_depth(distance, range, bias);
}

fn cube_axis_distance(dir: vec3<f32>) -> f32 {
    return max(max(abs(dir.x), abs(dir.y)), abs(dir.z));
}
