// post/hiz_build.wgsl - Build a HiZ pyramid into a flat storage buffer
//
// The pyramid is packed as a contiguous mip chain (mip 0 first). For mip `m`:
//   dims   = (max(base_w >> m, 1), max(base_h >> m, 1))
//   offset = sum over i in [0, m) of dims(i).x * dims(i).y
//   index  = offset + y * dims.x + x
// This layout matches hiz_mip_dims/hiz_mip_offset in shaders/common/hiz.wgsl.
//
// Three entry points: cs_mip0 seeds mip 0 from the linear depth texture;
// cs_down reduces a 2x2 min-depth block for SSR ray marching; cs_down_max
// reduces a conservative max-depth block (folding odd trailing rows/columns)
// for occlusion culling against standard [0, 1] depth.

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

@compute @workgroup_size(8, 8, 1)
fn cs_down_max(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x >= params.dst_dims.x || gid.y >= params.dst_dims.y {
        return;
    }

    let max_x = params.src_dims.x - 1u;
    let max_y = params.src_dims.y - 1u;
    let x0 = min(gid.x * 2u, max_x);
    let y0 = min(gid.y * 2u, max_y);
    let x1 = min(gid.x * 2u + 1u, max_x);
    let y1 = min(gid.y * 2u + 1u, max_y);

    // Odd source dimensions drop one trailing texel under floor(src / 2);
    // fold that trailing row/column into the final destination texel so
    // conservative max depth never misses border occludees.
    let has_extra_x = (gid.x + 1u == params.dst_dims.x) && (params.src_dims.x > params.dst_dims.x * 2u);
    let has_extra_y = (gid.y + 1u == params.dst_dims.y) && (params.src_dims.y > params.dst_dims.y * 2u);
    let x2 = select(x1, min(gid.x * 2u + 2u, max_x), has_extra_x);
    let y2 = select(y1, min(gid.y * 2u + 2u, max_y), has_extra_y);

    let d00 = pyramid[params.src_offset + y0 * params.src_dims.x + x0];
    let d10 = pyramid[params.src_offset + y0 * params.src_dims.x + x1];
    let d20 = pyramid[params.src_offset + y0 * params.src_dims.x + x2];
    let d01 = pyramid[params.src_offset + y1 * params.src_dims.x + x0];
    let d11 = pyramid[params.src_offset + y1 * params.src_dims.x + x1];
    let d21 = pyramid[params.src_offset + y1 * params.src_dims.x + x2];
    let d02 = pyramid[params.src_offset + y2 * params.src_dims.x + x0];
    let d12 = pyramid[params.src_offset + y2 * params.src_dims.x + x1];
    let d22 = pyramid[params.src_offset + y2 * params.src_dims.x + x2];

    let max_row0 = max(d00, max(d10, d20));
    let max_row1 = max(d01, max(d11, d21));
    let max_row2 = max(d02, max(d12, d22));
    pyramid[params.dst_offset + gid.y * params.dst_dims.x + gid.x] =
        max(max_row0, max(max_row1, max_row2));
}
