// render/depth_resolve.wgsl - Resolve a multisampled depth attachment into a
// single-sampled one, writing each pixel's nearest sample as its depth.

@group(0) @binding(0) var source: texture_depth_multisampled_2d;

@vertex
fn vs_main(@builtin(vertex_index) vertex_index: u32) -> @builtin(position) vec4<f32> {
    let x = f32(i32(vertex_index & 1u) * 4 - 1);
    let y = f32(i32(vertex_index & 2u) * 2 - 1);
    return vec4<f32>(x, y, 0.0, 1.0);
}

@fragment
fn fs_main(@builtin(position) position: vec4<f32>) -> @builtin(frag_depth) f32 {
    let pixel = vec2<i32>(position.xy);
    // Depth clears to 1 and nearer surfaces pass a less-than test.
    var nearest = 1.0;
    for (var index = 0u; index < textureNumSamples(source); index += 1u) {
        nearest = min(nearest, textureLoad(source, pixel, index));
    }
    return nearest;
}
