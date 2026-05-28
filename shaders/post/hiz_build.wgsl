// post/hiz_build.wgsl - Build a min-depth HiZ pyramid into a flat storage buffer
//
// The pyramid is packed as a contiguous mip chain (mip 0 first). For mip `m`:
//   dims   = (max(base_w >> m, 1), max(base_h >> m, 1))
//   offset = sum over i in [0, m) of dims(i).x * dims(i).y
//   index  = offset + y * dims.x + x
// This layout matches sample_hiz() in shaders/cull/gpu_cull.wgsl so the cull
// pass can read it without a copy.
//
// Two entry points: cs_mip0 seeds mip 0 from the linear depth texture; cs_down
// reduces a 2x2 block of the source mip into the destination mip. Source reads
// are clamped to the source extent so odd-sized parents stay conservative and
// in-bounds.

struct HiZParams {
    src_offset: u32,
    dst_offset: u32,
    src_dims: vec2<u32>,
    dst_dims: vec2<u32>,
};

@group(0) @binding(0) var<uniform> params: HiZParams;
@group(0) @binding(1) var<storage, read_write> pyramid: array<f32>;
@group(0) @binding(2) var depth_tex: texture_2d<f32>;

@compute @workgroup_size(8, 8, 1)
fn cs_mip0(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x >= params.dst_dims.x || gid.y >= params.dst_dims.y {
        return;
    }
    let depth = textureLoad(depth_tex, vec2<i32>(gid.xy), 0).r;
    pyramid[params.dst_offset + gid.y * params.dst_dims.x + gid.x] = depth;
}

@compute @workgroup_size(8, 8, 1)
fn cs_down(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x >= params.dst_dims.x || gid.y >= params.dst_dims.y {
        return;
    }

    let max_x = params.src_dims.x - 1u;
    let max_y = params.src_dims.y - 1u;
    let x0 = min(gid.x * 2u, max_x);
    let y0 = min(gid.y * 2u, max_y);
    let x1 = min(gid.x * 2u + 1u, max_x);
    let y1 = min(gid.y * 2u + 1u, max_y);

    let d00 = pyramid[params.src_offset + y0 * params.src_dims.x + x0];
    let d10 = pyramid[params.src_offset + y0 * params.src_dims.x + x1];
    let d01 = pyramid[params.src_offset + y1 * params.src_dims.x + x0];
    let d11 = pyramid[params.src_offset + y1 * params.src_dims.x + x1];

    let min_depth = min(min(d00, d10), min(d01, d11));
    pyramid[params.dst_offset + gid.y * params.dst_dims.x + gid.x] = min_depth;
}
