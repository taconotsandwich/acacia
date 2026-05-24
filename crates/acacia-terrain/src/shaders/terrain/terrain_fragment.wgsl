// Terrain fragment stage — writes the GBuffer.
//
// Spec the design notes §11.3. Samples up to 4 splatmaps (16 layers
// total via RGBA channels), blends layer albedos using
// height-weighted blending, and writes to the GBuffer attachments
// (albedo, normal, metallic-roughness).
//
// What this stage does today:
//   - Reads up to `frame.num_layers` layers across all four RGBA8
//     splatmap chunks (per §3 Splatmap Format).
//   - Blends each layer's albedo by the splatmap weight and
//     renormalises so the result is a partition of unity, since
//     painter strokes across multiple chunks aren't guaranteed to
//     sum to 1.0.
//   - Outputs a flat upward normal (full normal-from-heightmap
//     gradient lands with the LOD-blend quality pass in slice 10).
//
// Triplanar projection (steep slopes) and the height-weighted
// blend math are deferred. The spec calls these out as quality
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
    // Normal: flat upward for slice 5a. The heightmap-gradient normal
    // computation lands with slice 10 (LOD blend quality pass).
    let world_normal = vec3<f32>(0.0, 1.0, 0.0);
    // Roughness: per-layer roughness via the LayerParams uniform lands
    // in slice 5b; default to mid-rough for now.
    let roughness = 0.5;
    let metallic = 0.0;

    var out: GBufferOutput;
    out.normal = vec4<f32>(world_normal * 0.5 + vec3<f32>(0.5, 0.5, 0.5), 1.0);
    out.metallic_roughness = vec2<f32>(metallic, roughness);

    // No layers configured: render debug grey so the missing material
    // configuration is visible at a glance. Avoids reading the splatmap
    // or layer-albedo arrays, which may be uninitialised when a terrain
    // has been registered but never had layers assigned.
    if (frame.num_layers == 0u) {
        out.albedo = vec4<f32>(0.5, 0.5, 0.5, 1.0);
        return out;
    }

    // Splatmaps are stored as ceil(num_layers / 4) RGBA8 chunks per
    // tile (see §3 Splatmap Format and `upload.rs` :: SPLATMAP_CHUNKS_PER_TILE).
    // Iterate only the chunks the active layer count actually
    // requires — anything past that is unused storage, so sampling it
    // would waste bandwidth and contribute garbage to the blend.
    let num_chunks = (frame.num_layers + 3u) / 4u;

    var weight_sum: f32 = 0.0;
    var blended_albedo: vec3<f32> = vec3<f32>(0.0);

    // NOTE: this samples splatmap array layers 0..num_chunks, which
    // implicitly targets tile slot 0 (since chunks for tile slot N
    // live at array layers N*4 .. N*4+3; see `splatmap_layer_index`).
    // The per-fragment multi-tile lookup that translates world XZ to
    // the correct tile slot is a separate deferred gap — when it
    // lands, the array-layer index becomes
    // `slot * SPLATMAP_CHUNKS_PER_TILE + chunk`. The loop body here
    // doesn't change; only the index expression does.
    for (var chunk: u32 = 0u; chunk < num_chunks; chunk = chunk + 1u) {
        // One splatmap chunk = one RGBA8 texel = weights for 4 layers,
        // ordered (r, g, b, a) -> (chunk*4+0, +1, +2, +3).
        let weights = textureSample(splatmap_tex, splatmap_samp, in.splatmap_uv, i32(chunk));
        for (var channel: u32 = 0u; channel < 4u; channel = channel + 1u) {
            let layer = chunk * 4u + channel;
            // The final chunk may have fewer than 4 valid layers
            // (e.g. num_layers == 5 -> chunk 1 only uses channel 0).
            // Anything past num_layers is unused channel storage and
            // must not contribute to the blend.
            if (layer >= frame.num_layers) {
                break;
            }
            let w = weights[channel];
            // layer_albedo's array layer index matches the material
            // layer index — one albedo texture per layer. Tiling via
            // a per-layer LayerParams entry lands in slice 5b.
            let albedo = textureSample(layer_albedo, layer_samp, in.splatmap_uv, i32(layer)).rgb;
            weight_sum = weight_sum + w;
            blended_albedo = blended_albedo + albedo * w;
        }
    }

    // Renormalise to a partition of unity. Cross-chunk splat painters
    // don't guarantee `sum(weights) == 1.0` (per-chunk strokes drift
    // independently), so the accumulated blend can be over- or
    // under-saturated. The floored divisor keeps the all-zero edge
    // case from producing NaN — it just falls through to black, which
    // makes a "no layer painted this texel" issue visible instead of
    // silently masking it with a layer-0 fallback.
    blended_albedo = blended_albedo / max(weight_sum, 1e-6);

    out.albedo = vec4<f32>(blended_albedo, 1.0);
    return out;
}
