// post/history_copy.wgsl - Shared 8x8 fullscreen copy for depth and SSAO/SSR history textures

#ifdef COPY_DEPTH
@group(0) @binding(0) var depth_tex: texture_depth_2d;
@group(0) @binding(1) var output_tex: texture_storage_2d<r32float, write>;
#else
@group(0) @binding(0) var src_tex: texture_2d<f32>;
#ifdef COPY_RGBA16F
@group(0) @binding(1) var dst_tex: texture_storage_2d<rgba16float, write>;
#else
@group(0) @binding(1) var dst_tex: texture_storage_2d<r32float, write>;
#endif
#endif

@compute @workgroup_size(8, 8, 1)
fn cs_main(@builtin(global_invocation_id) gid: vec3<u32>) {
#ifdef COPY_DEPTH
    let dims = textureDimensions(depth_tex);
    if gid.x >= dims.x || gid.y >= dims.y {
        return;
    }
    let depth = textureLoad(depth_tex, vec2<i32>(gid.xy), 0);
    textureStore(output_tex, vec2<i32>(gid.xy), vec4<f32>(depth, 0.0, 0.0, 0.0));
#else
    let dims = textureDimensions(dst_tex);
    if gid.x >= dims.x || gid.y >= dims.y {
        return;
    }
#ifdef COPY_RGBA16F
    let v = textureLoad(src_tex, vec2<i32>(gid.xy), 0);
    textureStore(dst_tex, vec2<i32>(gid.xy), v);
#else
    let v = textureLoad(src_tex, vec2<i32>(gid.xy), 0).r;
    textureStore(dst_tex, vec2<i32>(gid.xy), vec4<f32>(v, 0.0, 0.0, 0.0));
#endif
#endif
}
