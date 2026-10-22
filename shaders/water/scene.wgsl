// water/scene.wgsl - Copy what the scene drew before the water, its colour
// and its depth, for the water to read while it draws into both.

@group(0) @binding(0) var scene_color: texture_2d<f32>;
@group(0) @binding(1) var scene_depth: texture_depth_2d;
@group(0) @binding(2) var color_copy: texture_storage_2d<rgba16float, write>;
@group(0) @binding(3) var depth_copy: texture_storage_2d<r32float, write>;

@compute @workgroup_size(8, 8, 1)
fn copy(@builtin(global_invocation_id) id: vec3<u32>) {
    if (any(id.xy >= textureDimensions(color_copy))) {
        return;
    }
    let texel = vec2<i32>(id.xy);
    textureStore(color_copy, texel, textureLoad(scene_color, texel, 0));
    textureStore(depth_copy, texel, vec4<f32>(textureLoad(scene_depth, texel, 0), 0.0, 0.0, 1.0));
}
