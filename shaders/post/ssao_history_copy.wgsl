// post/ssao_history_copy.wgsl - Copy one R32Float texture into another of the
// same dimensions. Used to populate the SSAO persistent history textures
// (resolved AO -> ao_history, current depth -> prev_depth) for the next
// frame's temporal reprojection. Reads channel R; writes channel R.

@group(0) @binding(0) var src_tex: texture_2d<f32>;
@group(0) @binding(1) var dst_tex: texture_storage_2d<r32float, write>;

@compute @workgroup_size(8, 8, 1)
fn cs_main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let dims = textureDimensions(dst_tex);
    if gid.x >= dims.x || gid.y >= dims.y {
        return;
    }
    let v = textureLoad(src_tex, vec2<i32>(gid.xy), 0).r;
    textureStore(dst_tex, vec2<i32>(gid.xy), vec4<f32>(v, 0.0, 0.0, 0.0));
}
