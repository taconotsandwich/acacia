// pbr/scene_color.wgsl - Opaque scene-color snapshot copy + mip pyramid build
//
// Runs after all opaque content is in `hdr` (deferred lighting + forward
// opaque + skybox) and before the forward transmissive pass. cs_copy seeds
// mip 0 of the self-managed scene_color texture from the graph's hdr texture;
// cs_down box-averages a 2x2 block of mip i-1 into mip i. The transmissive
// fragment shader then samples the pyramid with a roughness-selected mip so
// rough transmission appears blurred (same downsample idiom as the bloom and
// HiZ pyramids).
//
// Both entry points share one bind group layout: binding 0 is the source
// (the hdr sampled texture for cs_copy, a single-mip view of scene_color for
// cs_down) and binding 1 the destination mip's storage view. Dimensions come
// from textureDimensions(), so no params uniform is needed. Source reads in
// cs_down are clamped so odd-sized parents stay in bounds.

@group(0) @binding(0) var src_texture: texture_2d<f32>;
@group(0) @binding(1) var dst_texture: texture_storage_2d<rgba16float, write>;

@compute @workgroup_size(8, 8, 1)
fn cs_copy(@builtin(global_invocation_id) gid: vec3<u32>) {
    let dims = textureDimensions(dst_texture);
    if (gid.x >= dims.x || gid.y >= dims.y) {
        return;
    }
    let color = textureLoad(src_texture, vec2<i32>(gid.xy), 0);
    textureStore(dst_texture, vec2<i32>(gid.xy), color);
}

@compute @workgroup_size(8, 8, 1)
fn cs_down(@builtin(global_invocation_id) gid: vec3<u32>) {
    let dst_dims = textureDimensions(dst_texture);
    if (gid.x >= dst_dims.x || gid.y >= dst_dims.y) {
        return;
    }
    let src_dims = textureDimensions(src_texture);
    let max_x = src_dims.x - 1u;
    let max_y = src_dims.y - 1u;
    let x0 = min(gid.x * 2u, max_x);
    let y0 = min(gid.y * 2u, max_y);
    let x1 = min(gid.x * 2u + 1u, max_x);
    let y1 = min(gid.y * 2u + 1u, max_y);

    let c00 = textureLoad(src_texture, vec2<i32>(i32(x0), i32(y0)), 0);
    let c10 = textureLoad(src_texture, vec2<i32>(i32(x1), i32(y0)), 0);
    let c01 = textureLoad(src_texture, vec2<i32>(i32(x0), i32(y1)), 0);
    let c11 = textureLoad(src_texture, vec2<i32>(i32(x1), i32(y1)), 0);

    textureStore(dst_texture, vec2<i32>(gid.xy), (c00 + c10 + c01 + c11) * 0.25);
}
