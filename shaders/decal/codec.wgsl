#import "../common/gbuffer_codec.wgsl"
#ifdef MULTISAMPLED
#ifdef DECODE
@group(0) @binding(0) var albedo: texture_multisampled_2d<u32>;
@group(0) @binding(1) var normal: texture_multisampled_2d<u32>;
@group(0) @binding(2) var mr: texture_multisampled_2d<u32>;
#else
@group(0) @binding(0) var albedo: texture_multisampled_2d<f32>;
@group(0) @binding(1) var normal: texture_multisampled_2d<f32>;
@group(0) @binding(2) var mr: texture_multisampled_2d<f32>;
@group(0) @binding(3) var metadata: texture_multisampled_2d<u32>;
@group(0) @binding(4) var original_normal: texture_multisampled_2d<u32>;
@group(0) @binding(5) var normal_hit: texture_multisampled_2d<u32>;
#endif
#else
#ifdef DECODE
@group(0) @binding(0) var albedo: texture_2d<u32>;
@group(0) @binding(1) var normal: texture_2d<u32>;
@group(0) @binding(2) var mr: texture_2d<u32>;
#else
@group(0) @binding(0) var albedo: texture_2d<f32>;
@group(0) @binding(1) var normal: texture_2d<f32>;
@group(0) @binding(2) var mr: texture_2d<f32>;
@group(0) @binding(3) var metadata: texture_2d<u32>;
@group(0) @binding(4) var original_normal: texture_2d<u32>;
@group(0) @binding(5) var normal_hit: texture_2d<u32>;
#endif
#endif

@vertex fn vs_main(@builtin(vertex_index) index: u32) -> @builtin(position) vec4<f32> {
    return vec4<f32>(f32(i32(index & 1u) * 4 - 1), f32(i32(index & 2u) * 2 - 1), 0.0, 1.0);
}
#ifdef DECODE
struct Output {
    @location(0) albedo: vec4<f32>,
    @location(1) normal: vec4<f32>,
    @location(2) mr: vec2<f32>,
    @location(3) metadata: vec4<u32>,
    @location(4) original_normal: vec2<u32>,
    @location(5) normal_hit: u32,
};
#else
struct Output {
    @location(0) albedo: vec4<u32>,
    @location(1) normal: vec4<u32>,
    @location(2) mr: vec2<u32>,
};
#endif
@fragment fn fs_main(@builtin(position) position: vec4<f32>, @builtin(sample_index) sample: u32) -> Output {
    let pixel = vec2<i32>(position.xy);
#ifdef MULTISAMPLED
    let index = sample;
#else
    let index = 0;
#endif
    let a = textureLoad(albedo, pixel, index);
    let n = textureLoad(normal, pixel, index);
    let m = textureLoad(mr, pixel, index);
#ifdef DECODE
    let continuous = gbuffer_mr(m);
    return Output(gbuffer_albedo(a), vec4<f32>(gbuffer_normal(n), continuous.z), continuous.xy,
        vec4<u32>(a.zw, gbuffer_uv_bits(n)), n.xy, 0u);
#else
    let packed_metadata = textureLoad(metadata, pixel, index);
    let original = textureLoad(original_normal, pixel, index).xy;
    let hit = textureLoad(normal_hit, pixel, index).r != 0u;
    let direction = select(original, gbuffer_pack_direction(n.xyz), hit);
    return Output(gbuffer_pack_albedo(a, packed_metadata.x | (packed_metadata.y << 16u)), vec4<u32>(direction, packed_metadata.zw), gbuffer_pack_mr(m.xy, n.a));
#endif
}
