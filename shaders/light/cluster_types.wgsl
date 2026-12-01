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

// Cluster holding framebuffer pixel `frag_xy` at positive view-space depth `view_depth`.
fn light_cluster_index_for(params: LightClusterParams, frag_xy: vec2<f32>, view_depth: f32) -> u32 {
    let tiles = vec2<u32>(params.tile_count_x, params.tile_count_y);
    let tile = min(vec2<u32>(frag_xy) / params.tile_size, tiles - 1u);
    let near_plane = max(params.near_plane, 0.0001);
    let far_plane = max(params.far_plane, near_plane + 0.0001);
    let depth = clamp(view_depth, near_plane, far_plane);
    let z_norm = clamp((depth - near_plane) / (far_plane - near_plane), 0.0, 0.99999);
    let z_slice = min(u32(z_norm * f32(params.cluster_count_z)), params.cluster_count_z - 1u);
    return (z_slice * tiles.y + tile.y) * tiles.x + tile.x;
}
