// post/volumetric_cluster_params.wgsl - Copy the Forward+ cluster params from
// their storage buffer into a uniform-capable buffer the volumetric scatter
// pass can bind as a uniform. This keeps the scatter pass within the device's
// `max_storage_buffers_per_shader_stage` limit (the clustered scatter shader
// already binds light_buffer, froxel_grid, clusters and light_indices as
// storage). The output buffer is bit-identical to `forward_plus_params`.

struct ForwardPlusParams {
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
    _pad0: u32,
    _pad1: u32,
};

@group(0) @binding(0) var<storage, read> src_params: ForwardPlusParams;
@group(0) @binding(1) var<storage, read_write> dst_params: ForwardPlusParams;

@compute @workgroup_size(1)
fn cs_main() {
    dst_params = src_params;
}
