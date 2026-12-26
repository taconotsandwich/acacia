#import "../fullscreen.wgsl"

#ifdef CLEAR_OUTPUT_DEPTH
#else
@group(0) @binding(0) var scene_depth: texture_depth_2d;
@group(0) @binding(1) var<uniform> source_uv: vec4<f32>;
#endif

@fragment
fn fs_main(in: FullscreenOutput) -> @builtin(frag_depth) f32 {
#ifdef CLEAR_OUTPUT_DEPTH
    return 1.0;
#else
    let size = vec2<i32>(textureDimensions(scene_depth));
    let uv = mix(source_uv.xy, source_uv.zw, in.uv);
    let pixel = clamp(vec2<i32>(floor(uv * vec2<f32>(size))), vec2<i32>(0), size - vec2<i32>(1));
    return textureLoad(scene_depth, pixel, 0);
#endif
}
