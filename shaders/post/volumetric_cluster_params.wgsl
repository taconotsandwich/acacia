// post/volumetric_cluster_params.wgsl - Copy the Forward+ cluster params from
// their storage buffer into a uniform-capable buffer the volumetric scatter
// pass can bind as a uniform. This keeps the scatter pass within the device's
// `max_storage_buffers_per_shader_stage` limit (the clustered scatter shader
// already binds light_buffer, froxel_grid, clusters and light_indices as
// storage). The output buffer is bit-identical to `forward_plus_params`.

#import "../light/cluster_types.wgsl"

@group(0) @binding(0) var<storage, read> src_params: LightClusterParams;
@group(0) @binding(1) var<storage, read_write> dst_params: LightClusterParams;

@compute @workgroup_size(1)
fn cs_main() {
    dst_params = src_params;
}
