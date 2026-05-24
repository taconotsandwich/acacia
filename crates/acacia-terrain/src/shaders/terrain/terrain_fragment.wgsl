// Terrain fragment stage — writes the GBuffer.
//
// Spec the design notes §11.3. Samples up to 4 splatmaps (16 layers
// total via RGBA channels), blends layer albedos using
// height-weighted blending, and writes to the GBuffer attachments
// (albedo, normal, metallic-roughness).
//
// Slice 5a ships a minimal blend that:
//   - Samples splatmap 0 only (one RGBA8 chunk = 4 channels = 4 layers)
//   - Skips height-weighted blending (uses raw splatmap weights)
//   - Outputs a flat upward normal (full normal-from-heightmap lands
//     with the LOD-blend quality pass in slice 10)
//
// Triplanar projection (steep slopes), additional splatmaps, and the
// height-blend math are deferred. The spec calls these out as quality
// features in §15.

@group(2) @binding(2) var splatmap_tex: texture_2d_array<f32>;
@group(2) @binding(3) var splatmap_samp: sampler;
@group(2) @binding(4) var layer_albedo: texture_2d_array<f32>;
@group(2) @binding(5) var layer_normal: texture_2d_array<f32>;
@group(2) @binding(6) var layer_samp: sampler;

struct GBufferOutput {
    @location(0) albedo: vec4<f32>,
    @location(1) normal: vec4<f32>,
    @location(2) metallic_roughness: vec2<f32>,
};

@fragment
fn fs_main(in: VertexOutput) -> GBufferOutput {
    // Splatmap 0 contains layer weights for layers 0..=3 in RGBA.
    let weights = textureSample(splatmap_tex, splatmap_samp, in.splatmap_uv, 0).rgba;
    let weight_sum = weights.r + weights.g + weights.b + weights.a;
    let normalised = select(
        vec4<f32>(1.0, 0.0, 0.0, 0.0),
        weights / max(weight_sum, 1e-6),
        weight_sum > 0.0,
    );

    // Sample each layer's albedo. layer_albedo[i] is texture-array
    // index = i; tiling comes from a per-layer LayerParams entry in
    // slice 5b.
    let albedo0 = textureSample(layer_albedo, layer_samp, in.splatmap_uv, 0).rgb;
    let albedo1 = textureSample(layer_albedo, layer_samp, in.splatmap_uv, 1).rgb;
    let albedo2 = textureSample(layer_albedo, layer_samp, in.splatmap_uv, 2).rgb;
    let albedo3 = textureSample(layer_albedo, layer_samp, in.splatmap_uv, 3).rgb;

    let blended_albedo =
        albedo0 * normalised.r
        + albedo1 * normalised.g
        + albedo2 * normalised.b
        + albedo3 * normalised.a;

    // Normal: flat upward for slice 5a. The heightmap-gradient normal
    // computation lands with slice 10 (LOD blend quality pass).
    let world_normal = vec3<f32>(0.0, 1.0, 0.0);
    // Roughness: per-layer roughness via the LayerParams uniform lands
    // in slice 5b; default to mid-rough for now.
    let roughness = 0.5;
    let metallic = 0.0;

    var out: GBufferOutput;
    out.albedo = vec4<f32>(blended_albedo, 1.0);
    out.normal = vec4<f32>(world_normal * 0.5 + vec3<f32>(0.5, 0.5, 0.5), 1.0);
    out.metallic_roughness = vec2<f32>(metallic, roughness);
    return out;
}
