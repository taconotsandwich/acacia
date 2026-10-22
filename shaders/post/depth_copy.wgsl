// post/depth_copy.wgsl - Copy the depth buffer's NDC depth into R32Float

@group(0) @binding(0) var depth_tex: texture_depth_2d;
@group(0) @binding(1) var output_tex: texture_storage_2d<r32float, write>;

@compute @workgroup_size(8, 8, 1)
fn cs_main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let dims = textureDimensions(depth_tex);
    if gid.x >= dims.x || gid.y >= dims.y {
        return;
    }
    let depth = textureLoad(depth_tex, vec2<i32>(gid.xy), 0);
    textureStore(output_tex, vec2<i32>(gid.xy), vec4<f32>(depth, 0.0, 0.0, 0.0));
}
