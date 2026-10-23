// Resolve depth, motion and integer material data from the same nearest sample.
@group(0) @binding(0) var source: texture_depth_multisampled_2d;

#ifdef MOTION
@group(0) @binding(1) var source_motion: texture_multisampled_2d<f32>;
struct Resolved {
    @builtin(frag_depth) depth: f32,
    @location(0) motion: vec2<f32>,
};
#else
@group(0) @binding(1) var companion: texture_multisampled_2d<u32>;
#endif

@vertex
fn vs_main(@builtin(vertex_index) vertex_index: u32) -> @builtin(position) vec4<f32> {
    let x = f32(i32(vertex_index & 1u) * 4 - 1);
    let y = f32(i32(vertex_index & 2u) * 2 - 1);
    return vec4<f32>(x, y, 0.0, 1.0);
}

// The first of equally nearest samples wins, including uncovered pixels.
fn nearest_sample(pixel: vec2<i32>) -> u32 {
    var nearest = textureLoad(source, pixel, 0u);
    var sample = 0u;
    for (var index = 1u; index < textureNumSamples(source); index += 1u) {
        let depth = textureLoad(source, pixel, index);
        if depth < nearest {
            nearest = depth;
            sample = index;
        }
    }
    return sample;
}

#ifdef MOTION
@fragment
fn fs_main(@builtin(position) position: vec4<f32>) -> Resolved {
    let pixel = vec2<i32>(position.xy);
    let sample = nearest_sample(pixel);
    return Resolved(textureLoad(source, pixel, sample),
        textureLoad(source_motion, pixel, sample).xy);
}
#else
@fragment
fn fs_main(@builtin(position) position: vec4<f32>) -> @builtin(frag_depth) f32 {
    let pixel = vec2<i32>(position.xy);
    return textureLoad(source, pixel, nearest_sample(pixel));
}

@fragment
fn fs_companion(@builtin(position) position: vec4<f32>) -> @location(0) vec4<u32> {
    let pixel = vec2<i32>(position.xy);
    return textureLoad(companion, pixel, nearest_sample(pixel));
}
#endif
