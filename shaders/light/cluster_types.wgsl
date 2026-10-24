// light/cluster_types.wgsl - The records the light_clusters pass writes
// and lit passes read, as `LightClusterParamsGpu` and `LightClusterGpu`
// in acacia-material's light_clusters.rs lay them out.

struct LightClusterParams {
    tile_size: u32,
    tile_count_x: u32,
    tile_count_y: u32,
    cluster_count_z: u32,
    max_lights_per_cluster: u32,
    light_count: u32,
    viewport_width: u32,
    viewport_height: u32,
    near_plane: f32,
    far_plane: f32,
    reflection_probe_count: u32,
    _pad1: u32,
};

// `count` light buffer indices from `offset` in the index list.
struct LightCluster {
    offset: u32,
    count: u32,
    probe_offset: u32,
    probe_count: u32,
};
