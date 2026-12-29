// light/clusters.wgsl - The lights that reach a pixel, from the clusters
// the light_clusters pass builds into lighting group 1 bindings 1-2. A
// frame that builds none binds an empty grid (cluster_count_z 0), and
// then every light in the buffer reaches every pixel.
#import "../common/uniforms.wgsl"
#import "types.wgsl"
#import "cluster_types.wgsl"

@group(1) @binding(1) var<uniform> light_cluster_params: LightClusterParams;
// Packed cluster buffer: `cluster_count` 4-u32 `LightCluster` headers at
// `[0 .. 4 * cluster_count]` followed by the light and reflection-probe
// indices addressed by each header's `offset` and `probe_offset`.
@group(1) @binding(2) var<storage, read> light_clusters: array<u32>;

// The lights reaching one pixel: `count` entries from `offset` in the
// cluster index list, or the first `count` lights of the buffer when the
// frame builds no clusters.
struct LightList {
    offset: u32,
    count: u32,
    clustered: bool,
};

fn read_light_cluster(cluster_index: u32) -> LightCluster {
    let base = cluster_index * 4u;
    return LightCluster(
        light_clusters[base],
        light_clusters[base + 1u],
        light_clusters[base + 2u],
        light_clusters[base + 3u],
    );
}

// The cluster holding the pixel at `frag_xy` (framebuffer pixels) and
// `view_depth` in front of the camera.
fn light_cluster_index(frag_xy: vec2<f32>, view_depth: f32) -> u32 {
    return light_cluster_index_for(light_cluster_params, frag_xy, view_depth);
}

// The lights reaching the pixel at `frag_xy` and `view_depth`.
fn light_list(frag_xy: vec2<f32>, view_depth: f32) -> LightList {
    if (light_cluster_params.cluster_count_z == 0u) {
        return LightList(0u, light_buffer.count, false);
    }
    let cluster = read_light_cluster(light_cluster_index(frag_xy, view_depth));
    return LightList(cluster.offset, cluster.count, true);
}

// The light buffer index of the `i`th light in `list`.
fn light_list_light(list: LightList, i: u32) -> u32 {
    if (list.clustered) {
        return light_clusters[list.offset + i];
    }
    return i;
}
