// Shadow data - the lighting group (group 1) at bindings 4-9 and 18
#ifdef HAS_SHADOWS
#import "../light/shadow_types.wgsl"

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
@group(1) @binding(21) var shadow_depth_sampler: sampler;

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

fn shadow_sample_position(world_pos: vec3<f32>, normal: vec3<f32>, normal_bias: f32) -> vec3<f32> {
    return world_pos + normalize(normal) * normal_bias;
}

// Texel-scaled normal offset for directional filtering whose footprint extends
// past hardware `slope_bias`. Hardware `slope_bias` covers at least
// `sqrt(0.5) * slope_bias` texels of surface slope across a rotated map;
// offsetting along the geometric normal by the remaining `filter_texels` times
// `sin(theta)` keeps every tap behind an unobstructed sloped surface without
// `tan(theta)` blowup or light leaking at grazing angles.
fn cascade_filter_normal_offset(
    vp: mat4x4<f32>,
    texel_uv: vec2<f32>,
    geo_normal: vec3<f32>,
    filter_texels: f32,
    slope_bias: f32,
) -> f32 {
    let uncovered_texels = max(filter_texels - 0.70710678 * max(slope_bias, 0.0), 0.0);
    if uncovered_texels <= 0.0 {
        return 0.0;
    }
    let x_row = vec3<f32>(vp[0].x, vp[1].x, vp[2].x);
    let y_row = vec3<f32>(vp[0].y, vp[1].y, vp[2].y);
    let z_row = vec3<f32>(vp[0].z, vp[1].z, vp[2].z);
    let x_len2 = dot(x_row, x_row);
    let y_len2 = dot(y_row, y_row);
    let z_len2 = dot(z_row, z_row);
    if x_len2 <= 1e-12 || y_len2 <= 1e-12 || z_len2 <= 1e-12 {
        return 0.0;
    }
    let texel_world = max(2.0 * texel_uv.x * inverseSqrt(x_len2), 2.0 * texel_uv.y * inverseSqrt(y_len2));
    let cos_theta = clamp(abs(dot(geo_normal, z_row)) * inverseSqrt(z_len2), 0.0, 1.0);
    let sin_theta = sqrt(max(1.0 - cos_theta * cos_theta, 0.0));
    return uncovered_texels * texel_world * sin_theta;
}

fn sample_shadow(world_pos: vec3<f32>, view_depth: f32, normal: vec3<f32>, angular_radius: f32) -> f32 {
    if shadow_uniforms.cascade_count == 0u {
        return 1.0;
    }
    let layer = shadow_cascade_index(shadow_uniforms.split_depths, shadow_uniforms.cascade_count, view_depth);
    let slot_bias = shadow_uniforms.cascade_bias[layer];
    let depth_bias = slot_bias.x;
    let slope_bias = slot_bias.y;
    let normal_bias = slot_bias.z;
    let vp = shadow_uniforms.light_vp[layer];
    let unit_normal = normalize(normal);
    let is_pcf = shadow_uniforms.filter_mode == 1u;
    let is_pcss = shadow_uniforms.filter_mode == 2u && angular_radius > 0.0;
    let texel_uv = cascade_texel(layer);
    let extra_normal = select(0.0, cascade_filter_normal_offset(vp, texel_uv, unit_normal, 2.25, slope_bias), is_pcf);
    let clip = vp * vec4<f32>(world_pos + unit_normal * (normal_bias + extra_normal), 1.0);
    let projected = shadow_project_clip(clip);
    if !projected.valid {
        return 1.0;
    }
    var uv = projected.uv;
    var depth = cascade_biased_depth(projected.depth, vp, depth_bias);
    if !is_pcf && !is_pcss {
        return select(0.0, 1.0, depth <= cascade_depth(uv, layer));
    }

    var radius = 2.0 * texel_uv;
    if is_pcss {
        // Orthographic VP rows convert normalized depth and UV back to metres.
        let world_depth = 1.0 / max(cascade_depth_scale(vp), 0.000001);
        let world_to_uv = 0.5 * vec2<f32>(
            length(vec3<f32>(vp[0].x, vp[1].x, vp[2].x)),
            length(vec3<f32>(vp[0].y, vp[1].y, vp[2].y)));
        let source_slope = tan(clamp(angular_radius, 0.0, 1.55));
        let search = min(vec2<f32>(0.5), max(radius, source_slope * max(depth, 0.0) * world_depth * world_to_uv));
        var separation_sum = 0.0;
        var blockers = 0.0;
        let center = cascade_depth(uv, layer);
        if center < depth {
            separation_sum = depth - center;
            blockers = 1.0;
        }
        for (var i = 0u; i < 16u; i = i + 1u) {
            let blocker = cascade_depth(uv + SHADOW_DISK[i] * search, layer);
            if blocker < depth {
                separation_sum = separation_sum + (depth - blocker);
                blockers = blockers + 1.0;
            }
        }
        if blockers == 0.0 {
            return 1.0;
        }
        let separation = max(separation_sum / blockers, 0.0) * world_depth;
        radius = min(vec2<f32>(0.5), source_slope * separation * world_to_uv);
        let radius_texels = max(radius.x / max(texel_uv.x, 1e-6), radius.y / max(texel_uv.y, 1e-6));
        let pcss_extra = cascade_filter_normal_offset(vp, texel_uv, unit_normal, radius_texels + 0.25, slope_bias);
        if pcss_extra > 0.0 {
            let pcss_world = world_pos + unit_normal * (normal_bias + pcss_extra);
            let pcss_proj = shadow_project_clip(vp * vec4<f32>(pcss_world, 1.0));
            if !pcss_proj.valid {
                return 1.0;
            }
            uv = pcss_proj.uv;
            depth = cascade_biased_depth(pcss_proj.depth, vp, depth_bias);
        }
    }
    var visibility = 0.0;
    for (var i = 0u; i < 16u; i = i + 1u) {
        visibility = visibility + cascade_compare(uv + SHADOW_DISK[i] * radius, layer, depth);
    }
    return visibility / 16.0;
}

fn local_linear_depth(depth: f32, range: f32) -> f32 {
    let near = LOCAL_SHADOW_NEAR_PLANE;
    let far = max(range, near + 0.001);
    return near * far / max(far - depth * (far - near), 0.000001);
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

fn point_blocker_fraction(
    ray: vec3<f32>,
    normal: vec3<f32>,
    plane: f32,
    layer: u32,
    range: f32,
    depth_bias: f32,
) -> f32 {
    let receiver = point_receiver_distance(ray, normal, plane);
    if receiver <= LOCAL_SHADOW_NEAR_PLANE {
        return 0.0;
    }
    let depth = textureSampleLevel(shadow_point_cubes, shadow_depth_sampler, ray, i32(layer), 0);
    if depth < local_project_biased_depth(receiver, range, depth_bias) {
        return local_linear_depth(depth, range) / receiver;
    }
    return 0.0;
}

fn sample_point_shadow(world_pos: vec3<f32>, normal: vec3<f32>, light: GpuLight3D) -> f32 {
    if !local_shadow_enabled(light, 6u) {
        return 1.0;
    }
    let slot = shadow_slot_start(light);
    if slot >= shadow_uniforms.local_shadow_count {
        return 1.0;
    }
    let slot_bias = shadow_uniforms.local_bias[slot];
    let depth_bias = slot_bias.x;
    let normal_bias = slot_bias.z;
    let dir = shadow_sample_position(world_pos, normal, normal_bias) - light.position_range.xyz;
    let distance = length(dir);
    if distance <= LOCAL_SHADOW_NEAR_PLANE {
        return 1.0;
    }
    let range = light.position_range.w;
    let layer = slot / 6u;
    let source_radius = max(light.shape.w, 0.0);
    let center_depth = local_project_biased_depth(cube_axis_distance(dir), range, depth_bias);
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
        var fraction_sum = point_blocker_fraction(n, normal, plane, layer, range, depth_bias);
        // A known center blocker bounds the relevant source footprint. Using
        // the near plane even in contact admits unrelated distant geometry.
        let search_fraction = max(fraction_sum, LOCAL_SHADOW_NEAR_PLANE / distance);
        let search = min(1.0, max(radius,
            source_radius * (1.0 - search_fraction) / (distance * search_fraction)));
        var blockers = select(0.0, 1.0, fraction_sum > 0.0);
        for (var i = 0u; i < 16u; i = i + 1u) {
            let offset = SHADOW_DISK[i] * search;
            let ray = n + tangent * offset.x + bitangent * offset.y;
            let fraction = point_blocker_fraction(ray, normal, plane, layer, range, depth_bias);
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
                shadow_sampler, ray, i32(layer), local_project_biased_depth(receiver, range, depth_bias));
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

// Area maps cover a circular forward cone within their square layer.
// A tap is known only when its actual nearest or comparison-filter texels
// all lie in that cone. Unknown coverage is lit, never a clamped border.
fn projected_shadow_uv_mapped(uv: vec2<f32>, area: bool, comparison: bool) -> bool {
    if !area { return true; }
    let ndc = uv * 2.0 - 1.0;
    if dot(ndc, ndc) > 1.0 { return false; }
    let size = vec2<f32>(textureDimensions(shadow_spot_array));
    var lo = (floor(uv * size) + 0.5) / size;
    var hi = lo;
    if comparison {
        lo = (floor(uv * size - 0.5) + 0.5) / size;
        hi = lo + 1.0 / size;
    }
    if any(lo < vec2<f32>(0.0)) || any(hi > vec2<f32>(1.0)) { return false; }
    let outer = max(abs(lo * 2.0 - 1.0), abs(hi * 2.0 - 1.0));
    return dot(outer, outer) <= 1.0;
}

fn spot_blocker_fraction(
    uv: vec2<f32>,
    vp: mat4x4<f32>,
    normal: vec3<f32>,
    plane: f32,
    layer: u32,
    range: f32,
    area: bool,
    depth_bias: f32,
) -> f32 {
    if !projected_shadow_uv_mapped(uv, area, false) { return 0.0; }
    let tap = spot_uv(uv);
    let receiver = receiver_ray_distance(spot_ray(tap, vp), normal, plane);
    if receiver <= LOCAL_SHADOW_NEAR_PLANE {
        return 0.0;
    }
    let depth = textureSampleLevel(shadow_spot_array, shadow_depth_sampler, tap, i32(layer), 0);
    if depth < local_compare_depth(receiver, range, depth_bias, area) {
        return local_linear_depth(depth, range) / receiver;
    }
    return 0.0;
}

// The emitter's two half axes projected into UV per metre of forward
// distance. Rectangles keep both physical dimensions and their rotation;
// discs use the same axes with equal radii. Punctual sources stay isotropic.
fn local_source_footprint(light: GpuLight3D, vp: mat4x4<f32>) -> mat2x2<f32> {
    let x = vec3<f32>(vp[0].x, vp[1].x, vp[2].x);
    let y = vec3<f32>(vp[0].y, vp[1].y, vp[2].y);
    if light.direction_type.w > 2.5 {
        let half_x = light.shape.xyz;
        let width = length(half_x);
        if width <= 0.0 { return mat2x2<f32>(vec2<f32>(0.0), vec2<f32>(0.0)); }
        let half_y = cross(light.direction_type.xyz, half_x / width) * max(light.shape.w, 0.0);
        return mat2x2<f32>(
            0.5 * vec2<f32>(dot(x, half_x), -dot(y, half_x)),
            0.5 * vec2<f32>(dot(x, half_y), -dot(y, half_y)));
    }
    let radius = 0.5 * max(light.shape.w, 0.0) * vec2<f32>(length(x), length(y));
    return mat2x2<f32>(vec2<f32>(radius.x, 0.0), vec2<f32>(0.0, radius.y));
}

// Keep the existing search floor and half-map bound while preserving the
// source axes. The filter itself has no minimum extent.
fn scaled_source_footprint(source: mat2x2<f32>, factor: f32, minimum: vec2<f32>) -> mat2x2<f32> {
    let extent = abs(source[0]) + abs(source[1]);
    let scale = clamp(extent * factor, minimum, vec2<f32>(0.5)) / max(extent, vec2<f32>(1e-12));
    return mat2x2<f32>(source[0] * scale, source[1] * scale);
}

fn local_source_tap(light: GpuLight3D, index: u32) -> vec2<f32> {
    let tap = SHADOW_DISK[index];
    if light.direction_type.w > 3.5 && shadow_uniforms.filter_mode == 2u {
        // The shared Poisson set spans a square; a disc has no source
        // outside its authored radius.
        return tap * inverseSqrt(max(dot(tap, tap), 1.0));
    }
    return tap;
}

fn sample_spot_shadow(world_pos: vec3<f32>, normal: vec3<f32>, light: GpuLight3D) -> f32 {
    if !local_shadow_enabled(light, 1u) {
        return 1.0;
    }
    let slot = shadow_slot_start(light);
    if slot >= shadow_uniforms.local_shadow_count {
        return 1.0;
    }
    let area = light.direction_type.w > 2.5;
    let slot_bias = shadow_uniforms.local_bias[slot];
    let depth_bias = slot_bias.x;
    let normal_bias = slot_bias.z;
    let vp = shadow_uniforms.local_light_vp[slot];
    let sample_pos = shadow_sample_position(world_pos, normal, normal_bias);
    let clip = vp * vec4<f32>(sample_pos, 1.0);
    let ndc = clip.xyz / clip.w;
    let uv = vec2<f32>(ndc.x * 0.5 + 0.5, -ndc.y * 0.5 + 0.5);
    if clip.w <= 0.0 || ndc.z < 0.0 || ndc.z > 1.0 || any(uv < vec2<f32>(0.0)) || any(uv > vec2<f32>(1.0)) {
        return 1.0;
    }
    if area && dot(ndc.xy, ndc.xy) > 1.0 { return 1.0; }
    let layer = u32(shadow_uniforms.local_uv_rects[slot].x);
    let range = light.position_range.w;
    let source = local_source_footprint(light, vp);
    let source_extent = max(length(source[0]), length(source[1]));
    if shadow_uniforms.filter_mode == 0u || (shadow_uniforms.filter_mode == 2u && source_extent == 0.0) {
        if !projected_shadow_uv_mapped(uv, area, false) { return 1.0; }
        let depth = textureSampleLevel(shadow_spot_array, shadow_depth_sampler, spot_uv(uv), i32(layer), 0);
        return select(0.0, 1.0, local_compare_depth(clip.w, range, depth_bias, area) <= depth);
    }

    let plane = dot(sample_pos - light.position_range.xyz, normal);
    let texel_radius = 2.0 / vec2<f32>(textureDimensions(shadow_spot_array));
    var footprint = mat2x2<f32>(vec2<f32>(texel_radius.x, 0.0), vec2<f32>(0.0, texel_radius.y));
    if shadow_uniforms.filter_mode == 2u {
        var fraction_sum = spot_blocker_fraction(uv, vp, normal, plane, layer, range, area, depth_bias);
        let search_fraction = max(fraction_sum, LOCAL_SHADOW_NEAR_PLANE / clip.w);
        let search = scaled_source_footprint(source,
            (1.0 - search_fraction) / (clip.w * search_fraction), texel_radius);
        var blockers = select(0.0, 1.0, fraction_sum > 0.0);
        for (var i = 0u; i < 16u; i = i + 1u) {
            let fraction = spot_blocker_fraction(
                uv + search * local_source_tap(light, i),
                vp,
                normal,
                plane,
                layer,
                range,
                area,
                depth_bias,
            );
            fraction_sum = fraction_sum + fraction;
            blockers = blockers + select(0.0, 1.0, fraction > 0.0);
        }
        if blockers == 0.0 {
            return 1.0;
        }
        let fraction = clamp(fraction_sum / blockers, 0.000001, 1.0);
        footprint = scaled_source_footprint(source, (1.0 - fraction) / (fraction * clip.w), vec2<f32>(0.0));
    }
    var visibility = 0.0;
    for (var i = 0u; i < 16u; i = i + 1u) {
        let sample_uv = uv + footprint * local_source_tap(light, i);
        if !projected_shadow_uv_mapped(sample_uv, area, true) {
            visibility = visibility + 1.0;
            continue;
        }
        let tap = spot_uv(sample_uv);
        let receiver = receiver_ray_distance(spot_ray(tap, vp), normal, plane);
        if receiver <= LOCAL_SHADOW_NEAR_PLANE {
            visibility = visibility + 1.0;
        } else {
            visibility = visibility + textureSampleCompareLevel(shadow_spot_array, shadow_sampler,
                tap, i32(layer), local_compare_depth(receiver, range, depth_bias, area));
        }
    }
    return visibility / 16.0;
}
#endif
