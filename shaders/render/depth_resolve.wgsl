// Resolve depth, motion and integer material data from the same nearest sample.
#import "../common/gbuffer_header.wgsl"
@group(0) @binding(0) var source: texture_depth_multisampled_2d;

#ifdef MOTION
@group(0) @binding(1) var source_motion: texture_multisampled_2d<f32>;
struct Resolved {
    @builtin(frag_depth) depth: f32,
    @location(0) motion: vec2<f32>,
};
#else
#ifdef NEAREST_ALPHA
@group(0) @binding(1) var companion: texture_multisampled_2d<f32>;
@group(0) @binding(2) var source_model: texture_multisampled_2d<u32>;
#else
@group(0) @binding(1) var companion: texture_multisampled_2d<u32>;
#endif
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

#ifdef NEAREST_ALPHA
@fragment
fn fs_companion(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    let pixel = vec2<i32>(position.xy);
    // RGB was averaged by the render pass's ordinary resolve. The pipeline
    // loads that target and writes alpha alone, preserving RGB exactly.
    let nearest = nearest_sample(pixel);
    if gbuffer_has_subsurface_payload(textureLoad(source_model, pixel, nearest).r) {
        return vec4<f32>(vec3<f32>(0.0), textureLoad(companion, pixel, nearest).a);
    }
    var ordinary = 0.0;
    var packed = false;
    for (var index = 0u; index < textureNumSamples(source); index += 1u) {
        if gbuffer_has_subsurface_payload(textureLoad(source_model, pixel, index).r) {
            packed = true;
        } else {
            ordinary += textureLoad(companion, pixel, index).a;
        }
    }
    // Preserve the native alpha too when no packed data needs correction.
    if !packed { discard; }
    return vec4<f32>(vec3<f32>(0.0), ordinary / f32(textureNumSamples(source)));
}
#else
@fragment
fn fs_companion(@builtin(position) position: vec4<f32>) -> @location(0) vec4<u32> {
    let pixel = vec2<i32>(position.xy);
    return textureLoad(companion, pixel, nearest_sample(pixel));
}
#endif
#endif
