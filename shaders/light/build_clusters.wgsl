// light/build_clusters.wgsl - Lists the lights reaching each cluster of the
// view: every directional light first, so local lights cannot crowd it
// out, then the point, spot, rect and disc lights whose range reaches the
// cluster. A rect or disc light also has to face some of it.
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

// Whether `light` may light something in the cluster `bounds` holds: its
// range reaches the box around the cluster, and a rect or disc light faces
// some corner of it. Lights with no range reach nothing.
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
    if (light.direction_type.w < 2.5) {
        return true;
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
    for (var i = 0u; i < light_count && count < max_count; i = i + 1u) {
        let light = light_buffer.lights[i];
        if (light.direction_type.w >= 0.5 && light_overlaps_cluster(light, bounds)) {
            clusters[offset + count] = i;
            count = count + 1u;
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
