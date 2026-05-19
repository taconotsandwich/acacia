// post/hiz_build.wgsl - Build min-depth HiZ pyramid from depth texture
// Each dispatch processes one mip level, taking the min of 2x2 parent texels

@group(0) @binding(0) var src_mip: texture_2d<f32>;
@group(0) @binding(1) var dst_mip: texture_storage_2d<r32float, write>;

@compute @workgroup_size(8, 8, 1)
fn cs_main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let dst_dims = textureDimensions(dst_mip);
    if gid.x >= dst_dims.x || gid.y >= dst_dims.y {
        return;
    }

    let src_coord = vec2<i32>(gid.xy) * 2;
    let d00 = textureLoad(src_mip, src_coord + vec2<i32>(0, 0), 0).r;
    let d10 = textureLoad(src_mip, src_coord + vec2<i32>(1, 0), 0).r;
    let d01 = textureLoad(src_mip, src_coord + vec2<i32>(0, 1), 0).r;
    let d11 = textureLoad(src_mip, src_coord + vec2<i32>(1, 1), 0).r;

    let min_depth = min(min(d00, d10), min(d01, d11));
    textureStore(dst_mip, vec2<i32>(gid.xy), vec4<f32>(min_depth, 0.0, 0.0, 0.0));
}
