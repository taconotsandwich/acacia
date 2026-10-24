// light/build_clusters.wgsl - Lists the lights reaching each cluster of the
// view: every directional light first, so local lights cannot crowd it
// out, then the point and spot lights whose range overlaps the cluster.
// Area lights (range 0) stay out of the lists.
#import "../common/uniforms.wgsl"
#import "types.wgsl"
#import "cluster_types.wgsl"

@group(2) @binding(0)
var<storage, read> cluster_params: LightClusterParams;
@group(2) @binding(1)
var<storage, read_write> clusters: array<LightCluster>;
@group(2) @binding(2)
var<storage, read_write> cluster_indices: array<u32>;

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

fn light_overlaps_cluster(light: GpuLight3D, tile_xy: vec2<u32>, z_slice: u32) -> bool {
    let range = light.position_range.w;
    if (range <= 0.0) {
        return false;
    }

    let view_pos = camera.view * vec4<f32>(light.position_range.xyz, 1.0);
    let depth = -view_pos.z;
    let z_range = cluster_z_range(z_slice);
    if ((depth + range) < z_range.x || (depth - range) > z_range.y) {
        return false;
    }

    let clip = camera.view_proj * vec4<f32>(light.position_range.xyz, 1.0);
    if (clip.w <= 0.0001) {
        return false;
    }

    let ndc = clip.xy / clip.w;
    let viewport = vec2<f32>(
        f32(cluster_params.viewport_width),
        f32(cluster_params.viewport_height),
    );
    let screen = vec2<f32>(
        (ndc.x * 0.5 + 0.5) * viewport.x,
        (0.5 - ndc.y * 0.5) * viewport.y,
    );
    let radius_pixels = range / max(abs(depth), 0.0001) * viewport.y;

    let tile_min = vec2<f32>(tile_xy * cluster_params.tile_size);
    let tile_max = tile_min + vec2<f32>(f32(cluster_params.tile_size));
    if ((screen.x + radius_pixels) < tile_min.x || (screen.x - radius_pixels) > tile_max.x) {
        return false;
    }
    if ((screen.y + radius_pixels) < tile_min.y || (screen.y - radius_pixels) > tile_max.y) {
        return false;
    }

    return true;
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
    let offset = cluster_index * max_count;
    var count = 0u;
    let light_count = min(light_buffer.count, cluster_params.light_count);

    for (var i = 0u; i < light_count && count < max_count; i = i + 1u) {
        if (light_buffer.lights[i].direction_type.w < 0.5) {
            cluster_indices[offset + count] = i;
            count = count + 1u;
        }
    }
    for (var i = 0u; i < light_count && count < max_count; i = i + 1u) {
        let light = light_buffer.lights[i];
        if (light.direction_type.w >= 0.5 && light_overlaps_cluster(light, tile_xy, z_slice)) {
            cluster_indices[offset + count] = i;
            count = count + 1u;
        }
    }

    clusters[cluster_index] = LightCluster(offset, count, 0u, 0u);
}
