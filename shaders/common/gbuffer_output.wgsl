// common/gbuffer_output.wgsl - Shared G-buffer fragment outputs

struct GBufferOutput {
    // alpha is the encoded dielectric F0.
    @location(0) albedo: vec4<u32>,
    // alpha is the occlusion.
    @location(1) normal: vec4<u32>,
    @location(2) metallic_roughness: vec2<u32>,
    // alpha is the extension slab's T.
    @location(3) emissive: vec4<f32>,
    @location(4) model: vec4<u32>,
#ifdef ALPHA_TO_COVERAGE
    @builtin(sample_mask) coverage: u32,
#endif
};
