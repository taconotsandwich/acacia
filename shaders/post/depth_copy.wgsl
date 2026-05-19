// post/depth_copy.wgsl - Extract NDC depth from emissive.a into R32Float

@group(0) @binding(0) var emissive_tex: texture_2d<f32>;
@group(0) @binding(1) var output_tex: texture_storage_2d<r32float, write>;

@compute @workgroup_size(8, 8, 1)
fn cs_main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let dims = textureDimensions(emissive_tex);
    if gid.x >= dims.x || gid.y >= dims.y {
        return;
    }
    let depth = textureLoad(emissive_tex, vec2<i32>(gid.xy), 0).a;
    textureStore(output_tex, vec2<i32>(gid.xy), vec4<f32>(depth, 0.0, 0.0, 0.0));
}
