// light/clusters.wgsl - The lights that reach a pixel, from the clusters
// the light_clusters pass builds into lighting group 1 bindings 1-3. A
// frame that builds none binds an empty grid (cluster_count_z 0), and
// then every light in the buffer reaches every pixel.
#import "../common/uniforms.wgsl"
#import "types.wgsl"
#import "cluster_types.wgsl"

@group(1) @binding(1) var<storage, read> light_cluster_params: LightClusterParams;
@group(1) @binding(2) var<storage, read> light_clusters: array<LightCluster>;
@group(1) @binding(3) var<storage, read> light_cluster_indices: array<u32>;

// The lights reaching one pixel: `count` entries from `offset` in the
// cluster index list, or the first `count` lights of the buffer when the
// frame builds no clusters.
struct LightList {
    offset: u32,
    count: u32,
    clustered: bool,
};

// The cluster holding the pixel at `frag_xy` (framebuffer pixels) and
// `view_depth` in front of the camera.
fn light_cluster_index(frag_xy: vec2<f32>, view_depth: f32) -> u32 {
    let params = light_cluster_params;
    let tiles = vec2<u32>(params.tile_count_x, params.tile_count_y);
    let tile = min(vec2<u32>(frag_xy) / params.tile_size, tiles - 1u);
    let near_plane = max(params.near_plane, 0.0001);
    let far_plane = max(params.far_plane, near_plane + 0.0001);
    let depth = clamp(view_depth, near_plane, far_plane);
    let z_norm = clamp((depth - near_plane) / (far_plane - near_plane), 0.0, 0.99999);
    let z_slice = min(u32(z_norm * f32(params.cluster_count_z)), params.cluster_count_z - 1u);
    return (z_slice * tiles.y + tile.y) * tiles.x + tile.x;
}

// The lights reaching the pixel at `frag_xy` and `view_depth`.
fn light_list(frag_xy: vec2<f32>, view_depth: f32) -> LightList {
    if (light_cluster_params.cluster_count_z == 0u) {
        return LightList(0u, light_buffer.count, false);
    }
    let cluster = light_clusters[light_cluster_index(frag_xy, view_depth)];
    return LightList(cluster.offset, cluster.count, true);
}

// The light buffer index of the `i`th light in `list`.
fn light_list_light(list: LightList, i: u32) -> u32 {
    if (list.clustered) {
        return light_cluster_indices[list.offset + i];
    }
    return i;
}
