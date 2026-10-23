// Shadow data - the lighting group (group 1) at bindings 4-9 and 18
#ifdef HAS_SHADOWS
struct ShadowUniforms {
    light_vp:           array<mat4x4<f32>, 4>,
    cascade_uv_rects:   array<vec4<f32>, 4>,
    split_depths:       vec4<f32>,
    cascade_count:      u32,
    local_shadow_count: u32,
    bias:               f32,
    normal_bias:        f32,
    filter_mode:      u32,
    // 1 = directional cascades live in `shadow_cascades` (one per array layer,
    // multiview path); 0 = cascades are tiled into `shadow_atlas` (fallback).
    use_cascade_array:  u32,
    _padding0:         u32,
    _padding1:         u32,
    local_light_vp:     array<mat4x4<f32>, 64>,
    local_uv_rects:     array<vec4<f32>, 64>,
};

@group(1) @binding(4) var<uniform> shadow_uniforms: ShadowUniforms;
@group(1) @binding(5) var shadow_atlas: texture_depth_2d;
// Directional cascades, one cascade per array layer (multiview path). When the
// fallback atlas path is active, this is bound to a 1-layer dummy so the single
// lit pipeline layout is always satisfied; `use_cascade_array` gates its use.
@group(1) @binding(6) var shadow_cascades: texture_depth_2d_array;
// Persistent point-light maps, with six cube faces per light.
@group(1) @binding(7) var shadow_point_cubes: texture_depth_cube_array;
// Persistent spot maps; local_uv_rects[slot].x is the spot's array layer.
@group(1) @binding(8) var shadow_spot_array: texture_depth_2d_array;
@group(1) @binding(9) var shadow_sampler: sampler_comparison;
@group(1) @binding(18) var shadow_depth_sampler: sampler;

// A fixed disk keeps filtering stable as the camera and frame index change.
const SHADOW_DISK = array<vec2<f32>, 16>(
    vec2<f32>(-0.9420, -0.3991), vec2<f32>(0.9456, -0.7689),
    vec2<f32>(-0.0942, -0.9294), vec2<f32>(0.3450, 0.2939),
    vec2<f32>(-0.9159, 0.4577), vec2<f32>(-0.8154, -0.8791),
    vec2<f32>(-0.3828, 0.2768), vec2<f32>(0.9748, 0.7565),
    vec2<f32>(0.4432, -0.9751), vec2<f32>(0.5374, -0.4737),
    vec2<f32>(-0.2650, -0.4189), vec2<f32>(0.7919, 0.1909),
    vec2<f32>(-0.2419, 0.9971), vec2<f32>(-0.8141, 0.9144),
    vec2<f32>(0.1998, 0.7864), vec2<f32>(0.1438, -0.1410),
);

fn cascade_texel(layer: u32) -> vec2<f32> {
    if shadow_uniforms.use_cascade_array != 0u {
        return 1.0 / vec2<f32>(textureDimensions(shadow_cascades));
    }
    return 1.0 / (vec2<f32>(textureDimensions(shadow_atlas)) *
        shadow_uniforms.cascade_uv_rects[layer].zw);
}

// Clamp every tap to its own map, including the half-texel comparison footprint.
fn cascade_uv(uv: vec2<f32>, layer: u32) -> vec2<f32> {
    let half_texel = cascade_texel(layer) * 0.5;
    return clamp(uv, half_texel, 1.0 - half_texel);
}

fn cascade_depth(uv: vec2<f32>, layer: u32) -> f32 {
    let local_uv = cascade_uv(uv, layer);
    if shadow_uniforms.use_cascade_array != 0u {
        return textureSampleLevel(shadow_cascades, shadow_depth_sampler, local_uv, i32(layer), 0);
    }
    let rect = shadow_uniforms.cascade_uv_rects[layer];
    return textureSampleLevel(shadow_atlas, shadow_depth_sampler, rect.xy + local_uv * rect.zw, 0);
}

fn cascade_compare(uv: vec2<f32>, layer: u32, depth: f32) -> f32 {
    let local_uv = cascade_uv(uv, layer);
    if shadow_uniforms.use_cascade_array != 0u {
        return textureSampleCompareLevel(shadow_cascades, shadow_sampler, local_uv, layer, depth);
    }
    let rect = shadow_uniforms.cascade_uv_rects[layer];
    return textureSampleCompareLevel(shadow_atlas, shadow_sampler,
        rect.xy + local_uv * rect.zw, depth);
}

fn shadow_sample_position(world_pos: vec3<f32>, normal: vec3<f32>) -> vec3<f32> {
    return world_pos + normalize(normal) * shadow_uniforms.normal_bias;
}

fn sample_shadow(world_pos: vec3<f32>, view_depth: f32, normal: vec3<f32>, angular_radius: f32) -> f32 {
    if shadow_uniforms.cascade_count == 0u {
        return 1.0;
    }
    var layer = 0u;
    for (var i = 0u; i < shadow_uniforms.cascade_count; i = i + 1u) {
        if view_depth > shadow_uniforms.split_depths[i] {
            layer = i + 1u;
        }
    }
    layer = min(layer, shadow_uniforms.cascade_count - 1u);
    let vp = shadow_uniforms.light_vp[layer];
    let clip = vp * vec4<f32>(shadow_sample_position(world_pos, normal), 1.0);
    let ndc = clip.xyz / clip.w;
    let uv = vec2<f32>(ndc.x * 0.5 + 0.5, -ndc.y * 0.5 + 0.5);
    if clip.w <= 0.0 || ndc.z < 0.0 || ndc.z > 1.0 || any(uv < vec2<f32>(0.0)) || any(uv > vec2<f32>(1.0)) {
        return 1.0;
    }
    let depth = ndc.z - shadow_uniforms.bias;
    if shadow_uniforms.filter_mode == 0u || (shadow_uniforms.filter_mode == 2u && angular_radius <= 0.0) {
        return select(0.0, 1.0, depth <= cascade_depth(uv, layer));
    }

    var radius = 2.0 * cascade_texel(layer);
    if shadow_uniforms.filter_mode == 2u {
        // Orthographic VP rows convert normalized depth and UV back to metres.
        let world_depth = 1.0 / max(length(vec3<f32>(vp[0].z, vp[1].z, vp[2].z)), 0.000001);
        let world_to_uv = 0.5 * vec2<f32>(
            length(vec3<f32>(vp[0].x, vp[1].x, vp[2].x)),
            length(vec3<f32>(vp[0].y, vp[1].y, vp[2].y)));
        let source_slope = tan(clamp(angular_radius, 0.0, 1.55));
        let search = min(vec2<f32>(0.5), max(radius, source_slope * max(depth, 0.0) * world_depth * world_to_uv));
        var blocker_sum = 0.0;
        var blockers = 0.0;
        let center = cascade_depth(uv, layer);
        if center < depth {
            blocker_sum = center;
            blockers = 1.0;
        }
        for (var i = 0u; i < 16u; i = i + 1u) {
            let blocker = cascade_depth(uv + SHADOW_DISK[i] * search, layer);
            if blocker < depth {
                blocker_sum = blocker_sum + blocker;
                blockers = blockers + 1.0;
            }
        }
        if blockers == 0.0 {
            return 1.0;
        }
        let separation = max(depth - blocker_sum / blockers, 0.0) * world_depth;
        radius = min(vec2<f32>(0.5), source_slope * separation * world_to_uv);
    }
    var visibility = 0.0;
    for (var i = 0u; i < 16u; i = i + 1u) {
        visibility = visibility + cascade_compare(uv + SHADOW_DISK[i] * radius, layer, depth);
    }
    return visibility / 16.0;
}

fn shadow_slot_start(light: GpuLight3D) -> u32 {
    return u32(max(light.spot_angles.z, 0.0));
}

fn local_shadow_enabled(light: GpuLight3D, required_slots: u32) -> bool {
    return light.spot_angles.z >= 0.0 && u32(light.spot_angles.w) >= required_slots;
}

// Near plane shared by every local (point/spot) shadow projection. Must match
// `LOCAL_SHADOW_NEAR_PLANE` in `acacia-light3d/src/shadow.rs`.
const LOCAL_SHADOW_NEAR_PLANE: f32 = 0.05;

// Local maps store perspective depth; blocker distances must be linear
// before deriving a penumbra from the source radius in metres.
fn local_project_depth(distance: f32, range: f32) -> f32 {
    let near = LOCAL_SHADOW_NEAR_PLANE;
    let far = max(range, near + 0.001);
    return far * (1.0 - near / max(distance, near)) / (far - near);
}

fn local_linear_depth(depth: f32, range: f32) -> f32 {
    let near = LOCAL_SHADOW_NEAR_PLANE;
    let far = max(range, near + 0.001);
    return near * far / max(far - depth * (far - near), 0.000001);
}

fn cube_axis_distance(dir: vec3<f32>) -> f32 {
    return max(max(abs(dir.x), abs(dir.y)), abs(dir.z));
}

// A wide filter sees the receiver at different depths. Intersect each tap's
// ray with the receiver plane so an unobstructed slope does not block itself.
fn receiver_ray_distance(ray: vec3<f32>, normal: vec3<f32>, plane: f32) -> f32 {
    let denominator = dot(ray, normal);
    if abs(denominator) < 0.000001 {
        return 0.0;
    }
    return max(plane / denominator, 0.0);
}

fn point_receiver_distance(ray: vec3<f32>, normal: vec3<f32>, plane: f32) -> f32 {
    return receiver_ray_distance(ray, normal, plane) * cube_axis_distance(ray);
}

fn point_blocker_fraction(ray: vec3<f32>, normal: vec3<f32>, plane: f32, layer: u32, range: f32) -> f32 {
    let receiver = point_receiver_distance(ray, normal, plane);
    if receiver <= LOCAL_SHADOW_NEAR_PLANE {
        return 0.0;
    }
    let depth = textureSampleLevel(shadow_point_cubes, shadow_depth_sampler, ray, i32(layer), 0);
    if depth < local_project_depth(receiver, range) - shadow_uniforms.bias {
        return local_linear_depth(depth, range) / receiver;
    }
    return 0.0;
}

fn sample_point_shadow(world_pos: vec3<f32>, normal: vec3<f32>, light: GpuLight3D) -> f32 {
    if !local_shadow_enabled(light, 6u) {
        return 1.0;
    }
    let dir = shadow_sample_position(world_pos, normal) - light.position_range.xyz;
    let distance = length(dir);
    if distance <= LOCAL_SHADOW_NEAR_PLANE {
        return 1.0;
    }
    let range = light.position_range.w;
    let layer = shadow_slot_start(light) / 6u;
    let source_radius = max(light.shape.w, 0.0);
    let center_depth = local_project_depth(cube_axis_distance(dir), range) - shadow_uniforms.bias;
    if shadow_uniforms.filter_mode == 0u || (shadow_uniforms.filter_mode == 2u && source_radius == 0.0) {
        let depth = textureSampleLevel(shadow_point_cubes, shadow_depth_sampler, dir, i32(layer), 0);
        return select(0.0, 1.0, center_depth <= depth);
    }

    let n = dir / distance;
    var up = vec3<f32>(0.0, 1.0, 0.0);
    if abs(n.y) > 0.99 {
        up = vec3<f32>(1.0, 0.0, 0.0);
    }
    let tangent = normalize(cross(up, n));
    let bitangent = cross(n, tangent);
    let plane = dot(dir, normal);
    var radius = 4.0 / f32(textureDimensions(shadow_point_cubes).x);
    if shadow_uniforms.filter_mode == 2u {
        var fraction_sum = point_blocker_fraction(n, normal, plane, layer, range);
        // A known center blocker bounds the relevant source footprint. Using
        // the near plane even in contact admits unrelated distant geometry.
        let search_fraction = max(fraction_sum, LOCAL_SHADOW_NEAR_PLANE / distance);
        let search = min(1.0, max(radius,
            source_radius * (1.0 - search_fraction) / (distance * search_fraction)));
        var blockers = select(0.0, 1.0, fraction_sum > 0.0);
        for (var i = 0u; i < 16u; i = i + 1u) {
            let offset = SHADOW_DISK[i] * search;
            let ray = n + tangent * offset.x + bitangent * offset.y;
            let fraction = point_blocker_fraction(ray, normal, plane, layer, range);
            fraction_sum = fraction_sum + fraction;
            blockers = blockers + select(0.0, 1.0, fraction > 0.0);
        }
        if blockers == 0.0 {
            return 1.0;
        }
        let fraction = clamp(fraction_sum / blockers, 0.000001, 1.0);
        radius = min(1.0, source_radius * (1.0 - fraction) / (fraction * distance));
    }
    var visibility = 0.0;
    for (var i = 0u; i < 16u; i = i + 1u) {
        let offset = SHADOW_DISK[i] * radius;
        let ray = n + tangent * offset.x + bitangent * offset.y;
        // Each cube face measures depth along its own major axis. Recompute
        // it for every tap, including those crossing a face boundary.
        let receiver = point_receiver_distance(ray, normal, plane);
        if receiver <= LOCAL_SHADOW_NEAR_PLANE {
            visibility = visibility + 1.0;
        } else {
            visibility = visibility + textureSampleCompareLevel(shadow_point_cubes,
                shadow_sampler, ray, i32(layer), local_project_depth(receiver, range) - shadow_uniforms.bias);
        }
    }
    return visibility / 16.0;
}

fn spot_uv(uv: vec2<f32>) -> vec2<f32> {
    let half_texel = 0.5 / vec2<f32>(textureDimensions(shadow_spot_array));
    return clamp(uv, half_texel, 1.0 - half_texel);
}

// The perspective VP rows map a world direction to clip x/y/w. Their
// orthogonal directions recover a ray with unit forward-axis distance.
fn spot_ray(uv: vec2<f32>, vp: mat4x4<f32>) -> vec3<f32> {
    let x = vec3<f32>(vp[0].x, vp[1].x, vp[2].x);
    let y = vec3<f32>(vp[0].y, vp[1].y, vp[2].y);
    let forward = vec3<f32>(vp[0].w, vp[1].w, vp[2].w);
    return forward + x / dot(x, x) * (uv.x * 2.0 - 1.0)
        + y / dot(y, y) * (1.0 - uv.y * 2.0);
}

fn spot_blocker_fraction(uv: vec2<f32>, vp: mat4x4<f32>, normal: vec3<f32>, plane: f32, layer: u32, range: f32) -> f32 {
    let tap = spot_uv(uv);
    let receiver = receiver_ray_distance(spot_ray(tap, vp), normal, plane);
    if receiver <= LOCAL_SHADOW_NEAR_PLANE {
        return 0.0;
    }
    let depth = textureSampleLevel(shadow_spot_array, shadow_depth_sampler, tap, i32(layer), 0);
    if depth < local_project_depth(receiver, range) - shadow_uniforms.bias {
        return local_linear_depth(depth, range) / receiver;
    }
    return 0.0;
}

fn sample_spot_shadow(world_pos: vec3<f32>, normal: vec3<f32>, light: GpuLight3D) -> f32 {
    if !local_shadow_enabled(light, 1u) {
        return 1.0;
    }
    let slot = shadow_slot_start(light);
    if slot >= shadow_uniforms.local_shadow_count {
        return 1.0;
    }
    let vp = shadow_uniforms.local_light_vp[slot];
    let sample_pos = shadow_sample_position(world_pos, normal);
    let clip = vp * vec4<f32>(sample_pos, 1.0);
    let ndc = clip.xyz / clip.w;
    let uv = vec2<f32>(ndc.x * 0.5 + 0.5, -ndc.y * 0.5 + 0.5);
    if clip.w <= 0.0 || ndc.z < 0.0 || ndc.z > 1.0 || any(uv < vec2<f32>(0.0)) || any(uv > vec2<f32>(1.0)) {
        return 1.0;
    }
    let layer = u32(shadow_uniforms.local_uv_rects[slot].x);
    let range = light.position_range.w;
    let source_radius = max(light.shape.w, 0.0);
    if shadow_uniforms.filter_mode == 0u || (shadow_uniforms.filter_mode == 2u && source_radius == 0.0) {
        let depth = textureSampleLevel(shadow_spot_array, shadow_depth_sampler, spot_uv(uv), i32(layer), 0);
        return select(0.0, 1.0, ndc.z - shadow_uniforms.bias <= depth);
    }

    let plane = dot(sample_pos - light.position_range.xyz, normal);
    var radius = 2.0 / vec2<f32>(textureDimensions(shadow_spot_array));
    if shadow_uniforms.filter_mode == 2u {
        let projection = 0.5 * vec2<f32>(
            length(vec3<f32>(vp[0].x, vp[1].x, vp[2].x)),
            length(vec3<f32>(vp[0].y, vp[1].y, vp[2].y)));
        var fraction_sum = spot_blocker_fraction(uv, vp, normal, plane, layer, range);
        let search_fraction = max(fraction_sum, LOCAL_SHADOW_NEAR_PLANE / clip.w);
        let search = min(vec2<f32>(0.5), max(radius,
            source_radius * projection * (1.0 - search_fraction) / (clip.w * search_fraction)));
        var blockers = select(0.0, 1.0, fraction_sum > 0.0);
        for (var i = 0u; i < 16u; i = i + 1u) {
            let fraction = spot_blocker_fraction(uv + SHADOW_DISK[i] * search, vp, normal, plane, layer, range);
            fraction_sum = fraction_sum + fraction;
            blockers = blockers + select(0.0, 1.0, fraction > 0.0);
        }
        if blockers == 0.0 {
            return 1.0;
        }
        let fraction = clamp(fraction_sum / blockers, 0.000001, 1.0);
        radius = min(vec2<f32>(0.5), source_radius * projection * (1.0 - fraction) / (fraction * clip.w));
    }
    var visibility = 0.0;
    for (var i = 0u; i < 16u; i = i + 1u) {
        let tap = spot_uv(uv + SHADOW_DISK[i] * radius);
        let receiver = receiver_ray_distance(spot_ray(tap, vp), normal, plane);
        if receiver <= LOCAL_SHADOW_NEAR_PLANE {
            visibility = visibility + 1.0;
        } else {
            visibility = visibility + textureSampleCompareLevel(shadow_spot_array, shadow_sampler,
                tap, i32(layer), local_project_depth(receiver, range) - shadow_uniforms.bias);
        }
    }
    return visibility / 16.0;
}
#endif
