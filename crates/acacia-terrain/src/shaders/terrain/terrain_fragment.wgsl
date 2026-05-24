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
//   - Blends each layer's albedo with the height-weighted algorithm
//     (`height_blend` below — mirror of `crate::blend::height_blend`).
//     The dominant layer (highest `weight + height_scale`) "punches
//     through" within a soft band; layers outside the band are
//     squashed to zero. Surviving weights are renormalised to sum to
//     1.0, so the result is a partition of unity.
//   - Outputs a flat upward normal (full normal-from-heightmap
//     gradient lands with the LOD-blend quality pass in slice 10).
//     When normal mapping lands, the same `height_blend` weights
//     should drive the per-layer normal accumulation for visual
//     consistency.
//
// Triplanar projection (steep slopes) is deferred. The spec calls
// it out as a quality feature in §15.

@group(1) @binding(2) var<uniform> layer_params_array: LayerParamsArray;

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

// Height-weighted blend, in-place mirror of `crate::blend::height_blend`.
//
// Algorithm:
//
//   max_h    = max_i (heights[i] + weights[i])           for i in 0..count
//   raw[i]   = max(heights[i] + weights[i] - max_h + HEIGHT_BLEND_RANGE, 0)
//              * weights[i]
//   total    = sum_i raw[i]
//   out[i]   = raw[i] / total                            if total > 0
//   out[i]   = 0                                         otherwise
//
// Spec the design notes §3 (height-weighted blending) and §11.3
// (fragment shader). The Rust mirror runs as a no-GPU regression
// test under `crate::blend::tests::height_blend_snapshot_with_4_layers`;
// any divergence between this WGSL implementation and that snapshot
// breaks the Phase Gate splatmap-blend test.
fn height_blend(
    weights: ptr<function, array<f32, 16>>,
    heights: ptr<function, array<f32, 16>>,
    count: u32,
) -> array<f32, 16> {
    var result: array<f32, 16>;
    // Defensive default: every entry zeroed. `array<f32, 16>` is not
    // guaranteed to be value-initialised at declaration on every
    // backend, and the `i >= count` branch below would otherwise
    // leave stale entries.
    for (var i: u32 = 0u; i < 16u; i = i + 1u) {
        result[i] = 0.0;
    }
    if (count == 0u) {
        return result;
    }

    // First pass: find the maximum (height + weight) across active
    // layers. Initialised to -1.0 so a single layer with combined
    // value 0 still wins (matches the Rust reference).
    var max_h: f32 = -1.0;
    for (var i: u32 = 0u; i < count; i = i + 1u) {
        let combined = (*heights)[i] + (*weights)[i];
        if (combined > max_h) {
            max_h = combined;
        }
    }

    // Second pass: compute raw blend weights, accumulating the
    // normaliser. Layers whose combined value falls outside the
    // soft band (>= HEIGHT_BLEND_RANGE below the max) clamp to
    // zero via the `max(..., 0)` term.
    var total: f32 = 0.0;
    for (var i: u32 = 0u; i < count; i = i + 1u) {
        let combined = (*heights)[i] + (*weights)[i];
        let raw = max(combined - max_h + HEIGHT_BLEND_RANGE, 0.0) * (*weights)[i];
        result[i] = raw;
        total = total + raw;
    }

    // Third pass: renormalise so the surviving weights sum to 1.0.
    // `total == 0.0` only when every weight is zero (all-zero splatmap
    // texel); pass through unchanged so the "no layer painted here"
    // case is visible as black instead of being silently masked.
    if (total > 0.0) {
        for (var i: u32 = 0u; i < count; i = i + 1u) {
            result[i] = result[i] / total;
        }
    }
    return result;
}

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

    // Gather raw splatmap weights and per-layer height biases into
    // local arrays so `height_blend` can run once over the whole set.
    // The flat-blend path (now removed) folded both passes into one
    // loop; height-blend needs the global max across all layers
    // before any weight can be normalised, so we have to materialise
    // the per-layer values first.
    var weights: array<f32, 16>;
    var heights: array<f32, 16>;
    for (var i: u32 = 0u; i < 16u; i = i + 1u) {
        weights[i] = 0.0;
        heights[i] = 0.0;
    }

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
        let chunk_weights = textureSample(splatmap_tex, splatmap_samp, in.splatmap_uv, i32(chunk));
        for (var channel: u32 = 0u; channel < 4u; channel = channel + 1u) {
            let layer = chunk * 4u + channel;
            // The final chunk may have fewer than 4 valid layers
            // (e.g. num_layers == 5 -> chunk 1 only uses channel 0).
            // Anything past num_layers is unused channel storage and
            // must not contribute to the blend.
            if (layer >= frame.num_layers) {
                break;
            }
            weights[layer] = chunk_weights[channel];
            heights[layer] = layer_params_array.params[layer].height_scale;
        }
    }

    // Height-weighted blend: the dominant layer (highest combined
    // weight + height_scale) wins; outliers below the soft band fall
    // to zero; surviving weights are renormalised to sum to 1.0. The
    // optional per-texel height map sample lands in a follow-up
    // (spec §3 mentions it as an enhancement; the per-layer
    // `height_scale` is the baseline).
    let blended_weights = height_blend(&weights, &heights, frame.num_layers);

    var blended_albedo: vec3<f32> = vec3<f32>(0.0);
    for (var layer: u32 = 0u; layer < frame.num_layers; layer = layer + 1u) {
        let w = blended_weights[layer];
        // Skip layers the blend squashed to zero: saves one
        // texture sample per fragment when the dominant layer is
        // clear. The texture sample itself is the expensive op;
        // the `if` runs in scalar uniform branch when the blend
        // weights are uniform across the wavefront.
        if (w <= 0.0) {
            continue;
        }
        // layer_albedo's array layer index matches the material
        // layer index — one albedo texture per layer. Tiling via
        // a per-layer LayerParams entry lands in slice 5b.
        let albedo = textureSample(layer_albedo, layer_samp, in.splatmap_uv, i32(layer)).rgb;
        blended_albedo = blended_albedo + albedo * w;
    }

    out.albedo = vec4<f32>(blended_albedo, 1.0);
    return out;
}
