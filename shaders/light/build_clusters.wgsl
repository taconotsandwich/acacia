// light/build_clusters.wgsl - Lists the lights reaching each cluster of the
// view: every directional light first, so local lights cannot crowd it out,
// then the point, spot, rect and disc lights whose range reaches the cluster.
// Acute spot lights also test their cone against the cluster bounding sphere,
// and rect and disc lights must face some corner of it. When more lights reach
// a cluster than `max_lights_per_cluster`, directional lights keep their slots
// and the remaining slots retain the strongest local lights by upper-bound
// illuminance over the cluster.
#import "../common/math.wgsl"
#import "../common/uniforms.wgsl"
#import "types.wgsl"
#import "cluster_types.wgsl"
#import "reflection_types.wgsl"

@group(2) @binding(0)
var<storage, read> cluster_params: LightClusterParams;
@group(2) @binding(1)
var<storage, read_write> clusters: array<u32>;
@group(2) @binding(2) var<uniform> reflection_probes: ReflectionProbeTable;

fn cluster_z_range(z_slice: u32) -> vec2<f32> {
    let near_plane = max(cluster_params.near_plane, 0.0001);
    let far_plane = max(cluster_params.far_plane, near_plane + 0.0001);
    let z0 = f32(z_slice) / f32(cluster_params.cluster_count_z);
    let z1 = f32(z_slice + 1u) / f32(cluster_params.cluster_count_z);
    return vec2<f32>(
        mix(near_plane, far_plane, z0),
        mix(near_plane, far_plane, z1),
    );
}

// A cluster in view space: its eight corners, the near four first, and the
// box around them.
struct ClusterBounds {
    corners: array<vec3<f32>, 8>,
    box_min: vec3<f32>,
    box_max: vec3<f32>,
};

// The view-space point at `depth` in front of the camera on its ray
// through `pixel`, in viewport pixels from the top left. Unprojecting two
// points of the ray serves perspective and orthographic cameras alike.
fn cluster_corner(
    inv_proj: mat4x4<f32>,
    pixel: vec2<f32>,
    viewport: vec2<f32>,
    depths: vec2<f32>,
) -> array<vec3<f32>, 2> {
    let ndc = vec2<f32>(pixel.x / viewport.x * 2.0 - 1.0, 1.0 - pixel.y / viewport.y * 2.0);
    let a = inv_proj * vec4<f32>(ndc, 0.25, 1.0);
    let b = inv_proj * vec4<f32>(ndc, 0.75, 1.0);
    let start = a.xyz / a.w;
    let step = b.xyz / b.w - start;
    let t = (-depths - vec2<f32>(start.z)) / step.z;
    return array<vec3<f32>, 2>(start + step * t.x, start + step * t.y);
}

fn cluster_bounds(tile_xy: vec2<u32>, z_slice: u32) -> ClusterBounds {
    let inv_proj = camera.view * camera.inv_view_proj;
    let viewport = vec2<f32>(
        f32(cluster_params.viewport_width),
        f32(cluster_params.viewport_height),
    );
    let depths = cluster_z_range(z_slice);
    let tile_min = vec2<f32>(tile_xy * cluster_params.tile_size);
    let tile_max = tile_min + vec2<f32>(f32(cluster_params.tile_size));
    let c00 = cluster_corner(inv_proj, tile_min, viewport, depths);
    let c10 = cluster_corner(inv_proj, vec2<f32>(tile_max.x, tile_min.y), viewport, depths);
    let c01 = cluster_corner(inv_proj, vec2<f32>(tile_min.x, tile_max.y), viewport, depths);
    let c11 = cluster_corner(inv_proj, tile_max, viewport, depths);
    var bounds: ClusterBounds;
    bounds.corners = array<vec3<f32>, 8>(
        c00[0], c10[0], c01[0], c11[0],
        c00[1], c10[1], c01[1], c11[1],
    );
    bounds.box_min = bounds.corners[0];
    bounds.box_max = bounds.corners[0];
    for (var i = 1u; i < 8u; i = i + 1u) {
        bounds.box_min = min(bounds.box_min, bounds.corners[i]);
        bounds.box_max = max(bounds.box_max, bounds.corners[i]);
    }
    return bounds;
}

// Conservative sphere-vs-cone test for an acute spot light (`cos_outer > 0`)
// at view-space `centre`. Keeps the cluster whenever the light sits inside its
// bounding sphere or when `cos_outer <= 0`.
fn spot_cone_overlaps_cluster(light: GpuLight3D, centre: vec3<f32>, bounds: ClusterBounds) -> bool {
    let cos_outer = light.spot_angles.y;
    if (cos_outer <= 0.0) {
        return true;
    }
    let dir_v = (camera.view * vec4<f32>(light.direction_type.xyz, 0.0)).xyz;
    let dir_len_sq = dot(dir_v, dir_v);
    if (dir_len_sq <= EPSILON) {
        return true;
    }
    let axis = dir_v * inverseSqrt(dir_len_sq);
    let sphere_center = 0.5 * (bounds.box_min + bounds.box_max);
    let sphere_radius = length(0.5 * (bounds.box_max - bounds.box_min));
    let v = sphere_center - centre;
    if (dot(v, v) <= sphere_radius * sphere_radius) {
        return true;
    }
    let along = dot(v, axis);
    if (along < -sphere_radius) {
        return false;
    }
    let perp = length(v - axis * along);
    let sin_outer = sqrt(max((1.0 - cos_outer) * (1.0 + cos_outer), 0.0));
    return cos_outer * perp - sin_outer * along <= sphere_radius;
}

// Whether `light` may light something in the cluster `bounds` holds: its
// range reaches the box around the cluster, an acute spot cone reaches its
// bounding sphere, and a rect or disc light faces some corner of it. Lights
// with no range reach nothing.
fn light_overlaps_cluster(light: GpuLight3D, bounds: ClusterBounds) -> bool {
    let range = light.position_range.w;
    if (range <= 0.0) {
        return false;
    }
    let centre = (camera.view * vec4<f32>(light.position_range.xyz, 1.0)).xyz;
    let gap = centre - clamp(centre, bounds.box_min, bounds.box_max);
    if (dot(gap, gap) > range * range) {
        return false;
    }
    if (light.direction_type.w < 1.5) {
        return true;
    }
    if (light.direction_type.w < 2.5) {
        return spot_cone_overlaps_cluster(light, centre, bounds);
    }
    // A one-sided emitter lights only what lies in front of it, and the
    // cluster lies in front where one of its corners does.
    let facing = (camera.view * vec4<f32>(light.direction_type.xyz, 0.0)).xyz;
    var corners = bounds.corners;
    for (var i = 0u; i < 8u; i = i + 1u) {
        if (dot(corners[i] - centre, facing) > 0.0) {
            return true;
        }
    }
    return false;
}

// Upper bound on the illuminance `light` can deliver anywhere in `bounds`, on
// one scale across point, spot, rect and disc lights. Spot lights ignore cone
// falloff so the bound never underestimates lighting inside the cluster.
fn light_cluster_score(light: GpuLight3D, bounds: ClusterBounds) -> f32 {
    let color_peak = max(
        max(light.color_intensity.r, light.color_intensity.g),
        max(light.color_intensity.b, 0.0),
    );
    let strength = color_peak * max(light.color_intensity.w, 0.0);
    let range = light.position_range.w;
    let centre = (camera.view * vec4<f32>(light.position_range.xyz, 1.0)).xyz;
    let gap = centre - clamp(centre, bounds.box_min, bounds.box_max);
    let dist = length(gap);
    if (light.direction_type.w < 2.5) {
        return strength * light_attenuation(dist, range);
    }
    var area: f32;
    var emitter_radius: f32;
    if (light.direction_type.w < 3.5) {
        let half_w = length(light.shape.xyz);
        let half_h = light.shape.w;
        area = 4.0 * half_w * half_h;
        emitter_radius = length(vec2<f32>(half_w, half_h));
    } else {
        let radius = light.shape.w;
        area = PI * radius * radius;
        emitter_radius = radius;
    }
    let surface_dist = max(dist - emitter_radius, 0.0);
    let bound = min(
        PI * light_range_window(dist, range),
        area * light_attenuation(surface_dist, range),
    );
    return strength * bound;
}

struct WeakestLight {
    slot: u32,
    score: f32,
};

// Weakest stored local light in `clusters[offset + start .. offset + end]`.
// Ties break by evicting the larger `light_buffer` index so the kept top-K set
// is deterministic.
fn weakest_local_light(offset: u32, start: u32, end: u32, bounds: ClusterBounds) -> WeakestLight {
    var min_slot = start;
    var min_idx = clusters[offset + start];
    var min_score = light_cluster_score(light_buffer.lights[min_idx], bounds);
    for (var s = start + 1u; s < end; s = s + 1u) {
        let stored_idx = clusters[offset + s];
        let stored_score = light_cluster_score(light_buffer.lights[stored_idx], bounds);
        if (stored_score < min_score || (stored_score == min_score && stored_idx > min_idx)) {
            min_slot = s;
            min_idx = stored_idx;
            min_score = stored_score;
        }
    }
    return WeakestLight(min_slot, min_score);
}

@compute @workgroup_size(64)
fn cs_main(@builtin(global_invocation_id) global_id: vec3<u32>) {
    let tile_count_x = cluster_params.tile_count_x;
    let tile_count_y = cluster_params.tile_count_y;
    let cluster_count_z = cluster_params.cluster_count_z;
    let cluster_count = tile_count_x * tile_count_y * cluster_count_z;
    let cluster_index = global_id.x;
    if (cluster_index >= cluster_count) {
        return;
    }

    let tile_xy = vec2<u32>(
        cluster_index % tile_count_x,
        (cluster_index / tile_count_x) % tile_count_y,
    );
    let z_slice = cluster_index / (tile_count_x * tile_count_y);
    let max_count = cluster_params.max_lights_per_cluster;
    let header_words = cluster_count * 4u;
    let offset = header_words + cluster_index * (max_count + cluster_params.reflection_probe_count);
    var count = 0u;
    let light_count = min(light_buffer.count, cluster_params.light_count);
    let bounds = cluster_bounds(tile_xy, z_slice);

    for (var i = 0u; i < light_count && count < max_count; i = i + 1u) {
        if (light_buffer.lights[i].direction_type.w < 0.5) {
            clusters[offset + count] = i;
            count = count + 1u;
        }
    }
    let local_start = count;
    var weakest_ready = false;
    var weakest = WeakestLight(local_start, 0.0);
    for (var i = 0u; i < light_count; i = i + 1u) {
        let light = light_buffer.lights[i];
        if (light.direction_type.w < 0.5 || !light_overlaps_cluster(light, bounds)) {
            continue;
        }
        if (count < max_count) {
            clusters[offset + count] = i;
            count = count + 1u;
            continue;
        }
        if (local_start >= max_count) {
            break;
        }
        let candidate_score = light_cluster_score(light, bounds);
        if (!weakest_ready) {
            weakest = weakest_local_light(offset, local_start, max_count, bounds);
            weakest_ready = true;
        }
        if (candidate_score > weakest.score) {
            clusters[offset + weakest.slot] = i;
            weakest = weakest_local_light(offset, local_start, max_count, bounds);
        }
    }

    let probe_offset = offset + max_count;
    var probe_count = 0u;
    for (var i = 0u; i < min(cluster_params.reflection_probe_count, reflection_probes.count); i++) {
        let bound = reflection_probes.probes[i].world_center_radius;
        let centre = (camera.view * vec4<f32>(bound.xyz, 1.0)).xyz;
        let gap = centre - clamp(centre, bounds.box_min, bounds.box_max);
        if dot(gap, gap) <= bound.w * bound.w {
            clusters[probe_offset + probe_count] = i;
            probe_count++;
        }
    }
    let header_base = cluster_index * 4u;
    clusters[header_base] = offset;
    clusters[header_base + 1u] = count;
    clusters[header_base + 2u] = select(0u, probe_offset, probe_count > 0u);
    clusters[header_base + 3u] = probe_count;
}
