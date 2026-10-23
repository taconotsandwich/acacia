// render/depth_resolve.wgsl - Resolve a multisampled depth attachment into a
// single-sampled one, writing each pixel's nearest sample as its depth. With
// MOTION, the motion drawn against that depth resolves with it: each pixel
// takes its nearest sample's motion, the motion of the surface it shows.

@group(0) @binding(0) var source: texture_depth_multisampled_2d;
@group(0) @binding(1) var companion: texture_multisampled_2d<u32>;

#ifdef MOTION
@group(0) @binding(1) var source_motion: texture_multisampled_2d<f32>;

struct Resolved {
    @builtin(frag_depth) depth: f32,
    @location(0) motion: vec2<f32>,
};
#endif

@vertex
fn vs_main(@builtin(vertex_index) vertex_index: u32) -> @builtin(position) vec4<f32> {
    let x = f32(i32(vertex_index & 1u) * 4 - 1);
    let y = f32(i32(vertex_index & 2u) * 2 - 1);
    return vec4<f32>(x, y, 0.0, 1.0);
}

#ifdef MOTION
@fragment
fn fs_main(@builtin(position) position: vec4<f32>) -> Resolved {
    let pixel = vec2<i32>(position.xy);
    // Nearer surfaces pass a less-than test; the first of equally near
    // samples wins.
    var nearest = textureLoad(source, pixel, 0);
    var nearest_sample = 0u;
    for (var index = 1u; index < textureNumSamples(source); index += 1u) {
        let depth = textureLoad(source, pixel, index);
        if depth < nearest {
            nearest = depth;
            nearest_sample = index;
        }
    }
    return Resolved(nearest, textureLoad(source_motion, pixel, nearest_sample).xy);
}
#else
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
#endif
