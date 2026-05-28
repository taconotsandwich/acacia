// post/ssr_history_copy.wgsl - Copy one Rgba16Float texture into another of the
// same dimensions. Used to populate the SSR persistent reflection-history
// texture (resolved SSR -> ssr_history) for the next frame's temporal
// reprojection. Copies all four channels (RGB reflected colour + A confidence).
//
// The previous-depth copy is R32Float and reuses ssao_history_copy.wgsl
// instead.

@group(0) @binding(0) var src_tex: texture_2d<f32>;
@group(0) @binding(1) var dst_tex: texture_storage_2d<rgba16float, write>;

@compute @workgroup_size(8, 8, 1)
fn cs_main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let dims = textureDimensions(dst_tex);
    if gid.x >= dims.x || gid.y >= dims.y {
        return;
    }
    let v = textureLoad(src_tex, vec2<i32>(gid.xy), 0);
    textureStore(dst_tex, vec2<i32>(gid.xy), v);
}
