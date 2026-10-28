#import "../common/gbuffer_codec.wgsl"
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
//   - Computes the world-space surface normal via the heightmap
//     central-difference gradient (spec §5 "Normal Computation").
//     Mirrors the CPU helper `crate::query::sample_normal_central_difference`
//     so gameplay and rendering agree on the surface orientation.
//     Fragments that fall outside the loaded terrain footprint fall
//     back to `+Y`, matching the same helper's OOB contract.
//     When normal mapping lands, the same `height_blend` weights
//     should drive the per-layer normal accumulation for visual
//     consistency.
//
// Triplanar projection (spec §5 / §11) lands in this slice as a
// runtime-toggleable variant. When `frame.enable_triplanar == 1u`
// and `abs(normal.y) < frame.triplanar_threshold` the fragment
// projects each layer along the world YZ / XZ / XY planes and
// blends by `pow(abs(normal), sharpness)` so steep slopes do not
// stretch the texture. Flat terrain falls back to the cheap planar
// XZ sample — the per-fragment cost is the same as before this
// slice. The blend-weight / per-plane UV helpers
// (`triplanar_blend_weights` and `triplanar_uv_yz/xz/xy`) live in
// `terrain_common.wgsl`; this file owns the per-layer sample loop
// that ties them to the `layer_albedo` binding.

@group(TERRAIN_FRAME_GROUP) @binding(2) var<uniform> layer_params_array: LayerParamsArray;

@group(TERRAIN_TEXTURE_GROUP) @binding(2) var splatmap_tex: texture_2d_array<f32>;
@group(TERRAIN_TEXTURE_GROUP) @binding(3) var splatmap_samp: sampler;
@group(TERRAIN_TEXTURE_GROUP) @binding(4) var layer_albedo: texture_2d_array<f32>;
@group(TERRAIN_TEXTURE_GROUP) @binding(5) var layer_normal: texture_2d_array<f32>;
@group(TERRAIN_TEXTURE_GROUP) @binding(6) var layer_samp: sampler;
// Packed hole-mask bits for every resident tile slot. Per-tile word
// range is `[slot * frame.hole_mask_words_per_slot ..
// (slot + 1) * frame.hole_mask_words_per_slot)`. Bit
// `vy * resolution + vx` set means vertex `(vx, vy)` is a hole; a
// cell with any hole corner is discarded. Always allocated by
// `TerrainGpuStorage::ensure_hole_mask_buffer` so the binding is
// never empty — a terrain with no authored holes uses an all-zeros
// buffer and pays only the bit-test cost.
@group(TERRAIN_TEXTURE_GROUP) @binding(8) var<storage, read> hole_mask_buffer: array<u32>;

// The deferred G-buffer the terrain shares with meshes, encoded as
// shaders/pbr/gbuffer_encode.wgsl encodes it: albedo alpha holds the square
// root of the dielectric F0, and the model target the shading model header.
struct TerrainSurface {
    @location(0) albedo: vec4<f32>,
    @location(1) normal: vec4<f32>,
    @location(2) metallic_roughness: vec2<f32>,
    @location(3) emissive: vec4<f32>,
    @location(4) model: vec4<u32>,
};

// The encoded dielectric F0 of 0.04, which terrain layers do not author.
const GBUFFER_DIELECTRIC_F0: f32 = 0.2;
// The Standard model with no extension.
const GBUFFER_MODEL_STANDARD: vec4<u32> = vec4<u32>(0u);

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

// Detect whether the fragment XZ falls on a tile that is currently
// loaded in the heightmap atlas. Mirrors the OOB checks inside
// `sample_height_multitile` so the fragment can branch to the
// `+Y` fallback before issuing any heightmap samples — keeps the
// normal contract identical to `query::sample_normal_world_xz`'s
// "OOB / unloaded -> Vec3::Y" branch.
fn fragment_tile_loaded(world_xz: vec2<f32>) -> bool {
    return lookup_tile_slot(world_xz) != SLOT_MAP_UNLOADED;
}

// Read a single bit from the packed hole-mask buffer.
// `tile_slot` is the heightmap array-layer slot for the fragment's
// tile (from `tile_slot_map`); `vx` / `vy` are the per-tile vertex
// coordinates of the bit to test. The bit layout mirrors
// `crate::hole_mask::HoleMask`: vertex linear index
// `vy * resolution + vx`, word `index / 32`, bit `index % 32`. The
// per-slot base offset is `slot * frame.hole_mask_words_per_slot`,
// so the absolute word index is
// `slot * words_per_slot + linear_index / 32`. Out-of-range
// coordinates (vx or vy >= resolution) return false so the caller
// never reads past the slot's word range.
fn fragment_vertex_is_hole(tile_slot: u32, vx: u32, vy: u32, resolution: u32) -> bool {
    if (vx >= resolution || vy >= resolution) {
        return false;
    }
    let linear = vy * resolution + vx;
    let word_index = linear / 32u;
    let bit_index = linear % 32u;
    let base = tile_slot * frame.hole_mask_words_per_slot;
    let word = hole_mask_buffer[base + word_index];
    return ((word >> bit_index) & 1u) == 1u;
}

// True when the fragment at `world_xz` lies on a hole cell. The
// fragment's enclosing cell has corners at vertices
// (floor(uv * (res - 1)) + {0,1}, floor(uv * (res - 1)) + {0,1});
// any corner flagged as a hole discards the whole cell, mirroring
// the physics layer's "hole vertex -> HOLE_SENTINEL_HEIGHT" rule
// (see `crate::physics::HOLE_SENTINEL_HEIGHT`). Returns false for
// fragments outside the loaded terrain footprint so the caller
// renders the existing OOB fallback rather than discarding.
fn fragment_is_hole(world_xz: vec2<f32>) -> bool {
    let slot = lookup_tile_slot(world_xz);
    if (slot == SLOT_MAP_UNLOADED) {
        return false;
    }
    if (frame.hole_mask_words_per_slot == 0u) {
        return false;
    }
    // textureDimensions on the heightmap array gives the per-tile
    // vertex resolution. The per-cell resolution is one less, so
    // `floor(tile_uv * (resolution - 1))` is the cell's lower-left
    // vertex coord. Clamp to `resolution - 2` so the upper-right
    // corner stays within the grid even for the edge fragment.
    let resolution = textureDimensions(heightmap_tex).x;
    if (resolution < 2u) {
        return false;
    }
    let lookup = lookup_tile(world_xz);
    let cells = f32(resolution - 1u);
    let vx_f = floor(lookup.tile_uv.x * cells);
    let vy_f = floor(lookup.tile_uv.y * cells);
    let vx = clamp(u32(max(vx_f, 0.0)), 0u, resolution - 2u);
    let vy = clamp(u32(max(vy_f, 0.0)), 0u, resolution - 2u);
    return fragment_vertex_is_hole(slot, vx, vy, resolution)
        || fragment_vertex_is_hole(slot, vx + 1u, vy, resolution)
        || fragment_vertex_is_hole(slot, vx, vy + 1u, resolution)
        || fragment_vertex_is_hole(slot, vx + 1u, vy + 1u, resolution);
}

// World-space surface normal at `world_xz`, computed from the
// heightmap central-difference gradient. Spec §5 "Normal
// Computation"; mirrors `crate::query::sample_normal_central_difference`
// (same formula, evaluated per-fragment instead of per-vertex).
//
// `texel_size` is the per-vertex world-space spacing on the
// heightmap grid (`tile_world_size / (heightmap_resolution - 1)`).
// Cross-fragment, this samples four neighbours at `±texel_size`
// along X and Z, takes finite differences, and returns the
// normalised normal `(-dh/dx, 1, -dh/dz)`.
//
// `sample_height_multitile` handles cross-tile sampling natively
// (the four neighbours may land on different tiles when the
// fragment sits near a tile seam), and falls back to
// `frame.height_min` for unloaded slots. The OOB-loaded check
// has already short-circuited the all-OOB case in `fs_main`, so
// at this point at least one of the four samples lands on real
// terrain — neighbouring `height_min` fallbacks bias the
// gradient toward "downhill toward the edge", which matches
// the visual behaviour of an unloaded ring.
fn compute_world_normal(world_xz: vec2<f32>, texel_size: f32) -> vec3<f32> {
    let h_east  = sample_height_multitile(world_xz + vec2<f32>( texel_size, 0.0));
    let h_west  = sample_height_multitile(world_xz + vec2<f32>(-texel_size, 0.0));
    let h_north = sample_height_multitile(world_xz + vec2<f32>(0.0,  texel_size));
    let h_south = sample_height_multitile(world_xz + vec2<f32>(0.0, -texel_size));
    let dh_dx = (h_east  - h_west)  / (2.0 * texel_size);
    let dh_dz = (h_north - h_south) / (2.0 * texel_size);
    return normalize(vec3<f32>(-dh_dx, 1.0, -dh_dz));
}

// Triplanar layer albedo sample.
//
// Three world-projected samples (YZ / XZ / XY planes) blended by
// `pow(abs(normal), sharpness)` so the dominant axis wins. World
// coordinates are divided by the per-layer `tiling` so the texture
// repeat density matches the planar path's world-space convention. See
// `triplanar_blend_weights` in `terrain_common.wgsl` for the weight
// math and the axis-to-blend convention.
fn sample_layer_albedo_triplanar(
    layer: u32,
    world_pos: vec3<f32>,
    normal: vec3<f32>,
    tiling: vec2<f32>,
) -> vec3<f32> {
    let weights = triplanar_blend_weights(normal, frame.triplanar_sharpness);
    let uv_yz = triplanar_uv_yz(world_pos, tiling);
    let uv_xz = triplanar_uv_xz(world_pos, tiling);
    let uv_xy = triplanar_uv_xy(world_pos, tiling);
    let tex_yz = textureSample(layer_albedo, layer_samp, uv_yz, i32(layer)).rgb;
    let tex_xz = textureSample(layer_albedo, layer_samp, uv_xz, i32(layer)).rgb;
    let tex_xy = textureSample(layer_albedo, layer_samp, uv_xy, i32(layer)).rgb;
    return tex_yz * weights.x + tex_xz * weights.y + tex_xy * weights.z;
}

// True when the fragment should use triplanar projection instead of
// the cheap planar XZ sample. Spec §5 / §11: only when the runtime
// flag is on AND the slope is steep enough (`abs(normal.y) <
// triplanar_threshold`). Default threshold 0.5 -> only slopes past
// ~60° from horizontal go triplanar, so flat ground keeps the
// one-sample-per-layer cost.
fn use_triplanar(normal: vec3<f32>) -> bool {
    return frame.enable_triplanar == 1u
        && abs(normal.y) < frame.triplanar_threshold;
}

// Inline LOD-color overlay tint (spec §11 `TERRAIN_DEBUG_LOD`).
//
// Distinct from the dedicated `terrain_debug.wgsl` replacement-mode
// pipeline, which renders each ring in a flat colour band on a
// separate pass. The inline overlay lives inside the main GBuffer
// fragment so authors can keep the real PBR shading visible while
// still seeing the ring layout — useful for diagnosing
// clipmap-snapping bugs against the actual textured terrain.
//
// Colour assignment matches the task spec's six-band palette:
//
//   LOD 0: blue       (finest)
//   LOD 1: green
//   LOD 2: red
//   LOD 3: yellow
//   LOD 4: magenta
//   LOD 5: cyan       (coarsest of the named bands)
//   LOD 6+: grey      (extras past the spec default of 6 rings)
//
// Note: this palette is intentionally NOT the same as the
// red-orange-yellow-green-blue-purple gradient in
// `terrain_debug.wgsl::lod_colour`. Two different pipelines, two
// different test fixtures: the inline overlay's primary-colour
// palette pops harder against the textured terrain underneath,
// while the replacement-mode palette flows nicely on a colour
// wheel for the dedicated debug pass.
fn lod_overlay_color(lod: u32) -> vec3<f32> {
    if (lod == 0u) { return vec3<f32>(0.0, 0.0, 1.0); }
    if (lod == 1u) { return vec3<f32>(0.0, 1.0, 0.0); }
    if (lod == 2u) { return vec3<f32>(1.0, 0.0, 0.0); }
    if (lod == 3u) { return vec3<f32>(1.0, 1.0, 0.0); }
    if (lod == 4u) { return vec3<f32>(1.0, 0.0, 1.0); }
    if (lod == 5u) { return vec3<f32>(0.0, 1.0, 1.0); }
    return vec3<f32>(0.7, 0.7, 0.7);
}

// 30/70 (tint/real) blend so the underlying terrain stays visible
// underneath the LOD colour. Matches the task spec's "30% tint /
// 70% real shading" call-out.
const LOD_OVERLAY_TINT_RATIO: f32 = 0.3;

// Apply the inline LOD-color overlay to the already-shaded
// albedo when the runtime flag is set. The fragment-stage
// `in.lod_level` is the per-ring constant the vertex shader
// passed through from `RingPushConstants.lod_level` — every
// vertex of a given draw call ships the same value, so flat
// interpolation is the right answer (the linear interpolator
// would still produce a constant, but `@interpolate(flat)`
// documents intent and saves the GPU the float blend).
fn apply_lod_overlay(albedo: vec3<f32>, lod_level: f32) -> vec3<f32> {
    if (frame.debug_lod_overlay != 1u) {
        return albedo;
    }
    let lod = u32(lod_level + 0.5);
    let tint = lod_overlay_color(lod);
    return mix(albedo, tint, LOD_OVERLAY_TINT_RATIO);
}

fn terrain_surface(in: VertexOutput) -> TerrainSurface {
    let world_xz = in.world_position.xz;
    // Hole discard (spec §3 "Hole Mask" + §11 `TERRAIN_HOLES`). A
    // fragment lands on a hole when any of its enclosing cell's four
    // vertices is flagged in the per-tile hole mask. Discard exits
    // the fragment before any further sampling so the gpu does not
    // pay for layer blending on a pixel we are about to throw away.
    if (fragment_is_hole(world_xz)) {
        discard;
    }
    // World-space surface normal.
    //
    // Two sources, gated by `frame.use_precomputed_normals`
    // (spec §5 "Normal Computation" / §11 `TERRAIN_PRECOMPUTED_NORMALS`):
    //
    //   1. Precomputed: the vertex stage sampled the per-tile
    //      normal map and passed the world-space normal through
    //      `in.precomputed_normal` (flat-interpolated, so the
    //      whole triangle gets the provoking vertex's normal). Use
    //      this when the flag is on — gives smoother shading than
    //      the gradient can recover, at the cost of one extra
    //      texture sample per vertex on the upload side.
    //
    //   2. Central-difference gradient: the existing
    //      `compute_world_normal` per-fragment finite-difference
    //      over the heightmap, mirroring
    //      `crate::query::sample_normal_central_difference`. Used
    //      when the flag is off or the fragment falls outside the
    //      loaded terrain footprint (`fragment_tile_loaded` short-
    //      circuits the all-OOB case to `+Y`, matching
    //      `sample_normal_world_xz` on the CPU side).
    var world_normal: vec3<f32>;
    if (frame.use_precomputed_normals == 1u) {
        world_normal = in.precomputed_normal;
    } else if (fragment_tile_loaded(world_xz)) {
        // `textureDimensions` on `texture_2d_array<f32>` returns the
        // per-array-layer (width, height); heightmaps are square, so
        // the X dimension is the per-edge vertex count.
        let heightmap_resolution = textureDimensions(heightmap_tex).x;
        let texel_size = frame.tile_world_size / f32(heightmap_resolution - 1u);
        world_normal = compute_world_normal(world_xz, texel_size);
    } else {
        world_normal = vec3<f32>(0.0, 1.0, 0.0);
    }
    // Mid-roughness is the fallback when no material layer contributes.
    let roughness = 0.5;
    let metallic = 0.0;

    var out: TerrainSurface;
    // The world normal itself, and no occlusion, as the material G-buffer pass
    // writes them: the float target holds a signed normal, which the passes
    // that read the G-buffer take as it is.
    out.normal = vec4<f32>(world_normal, 1.0);
    out.metallic_roughness = vec2<f32>(metallic, roughness);
    out.emissive = vec4<f32>(0.0, 0.0, 0.0, 0.0);
    out.model = GBUFFER_MODEL_STANDARD;

    // No layers configured: render debug grey so the missing material
    // configuration is visible at a glance. Avoids reading the splatmap
    // or layer-albedo arrays, which may be uninitialised when a terrain
    // has been registered but never had layers assigned.
    if (frame.num_layers == 0u) {
        let grey = vec3<f32>(0.5, 0.5, 0.5);
        out.albedo = vec4<f32>(apply_lod_overlay(grey, in.lod_level), GBUFFER_DIELECTRIC_F0);
        return out;
    }

    // Splatmaps are stored as ceil(num_layers / 4) RGBA8 chunks per
    // tile (see §3 Splatmap Format and `upload.rs` :: SPLATMAP_CHUNKS_PER_TILE).
    // Iterate only the chunks the active layer count actually
    // requires — anything past that is unused storage, so sampling it
    // would waste bandwidth and contribute garbage to the blend.
    let num_chunks = (frame.num_layers + 3u) / 4u;

    // Per-fragment tile slot resolution. The splatmap texture array
    // packs chunks for every tile slot end-to-end: chunk `c` of slot
    // `s` lives at array layer `splatmap_array_layer(s, c)` =
    // `s * SPLATMAP_CHUNKS_PER_SLOT + c` (mirrors
    // `crate::upload::splatmap_layer_index`). A multi-tile terrain
    // therefore needs the per-fragment slot lookup so the splatmap
    // sample lands on the right tile — sampling layer `c` directly
    // (the slice-5 single-tile shortcut) only worked because every
    // fragment hit slot 0. Out-of-grid / unloaded fragments fall
    // through to the previously-zeroed `weights[]` array, which
    // `height_blend` collapses to an all-zero result (rendered as
    // opaque black, matching the spec's "no layer painted" branch).
    let splat_slot = lookup_tile_slot(world_xz);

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

    if (splat_slot != SLOT_MAP_UNLOADED) {
        for (var chunk: u32 = 0u; chunk < num_chunks; chunk = chunk + 1u) {
            // One splatmap chunk = one RGBA8 texel = weights for 4 layers,
            // ordered (r, g, b, a) -> (chunk*4+0, +1, +2, +3). The
            // per-fragment tile slot picks the right base array layer
            // — without this multiplication every fragment would
            // sample slot 0's chunks regardless of which tile it
            // actually overlaps (the slice-5 single-tile bug the
            // vertex shader already fixed for height displacement).
            let array_layer = splatmap_array_layer(splat_slot, chunk);
            let chunk_weights = textureSample(splatmap_tex, splatmap_samp, in.splatmap_uv, i32(array_layer));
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
    }

    // Height-weighted blend: the dominant layer (highest combined
    // weight + height_scale) wins; outliers below the soft band fall
    // to zero; surviving weights are renormalised to sum to 1.0. The
    // optional per-texel height map sample lands in a follow-up
    // (spec §3 mentions it as an enhancement; the per-layer
    // `height_scale` is the baseline).
    let blended_weights = height_blend(&weights, &heights, frame.num_layers);

    // Triplanar gate is evaluated once per fragment (uniform across
    // the per-layer loop): keeps the cheap planar path single-sample
    // on flat terrain and lets the dominant-wavefront branch reach
    // the triplanar three-sample path only on steep slopes (spec
    // §5 / §11 Triplanar).
    let triplanar_active = use_triplanar(world_normal);
    var blended_albedo: vec3<f32> = vec3<f32>(0.0);
    var blended_roughness = 0.0;
    var total_material_weight = 0.0;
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
        // `layer_albedo`'s array layer index matches the material
        // layer index — one albedo texture per material layer,
        // shared across every tile slot. Unlike the splatmap (which
        // packs per-tile chunks and needs `splatmap_array_layer`),
        // the per-layer albedo array is indexed only by the
        // material layer.
        //
        // Triplanar path samples three projections (world YZ / XZ /
        // XY) and blends by `pow(abs(normal), sharpness)`; the planar
        // path samples world XZ. Both use `LayerParams.tiling` as the
        // world units per texture cycle.
        let tiling = layer_params_array.params[layer].tiling;
        var albedo: vec3<f32>;
        if (triplanar_active) {
            albedo = sample_layer_albedo_triplanar(
                layer, in.world_position, world_normal, tiling,
            );
        } else {
            albedo = textureSample(
                layer_albedo, layer_samp, in.world_position.xz / tiling, i32(layer),
            ).rgb;
        }
        blended_albedo = blended_albedo + albedo * w;
        blended_roughness = blended_roughness + layer_params_array.params[layer].roughness * w;
        total_material_weight = total_material_weight + w;
    }
    if (total_material_weight > 0.0) {
        out.metallic_roughness.y = blended_roughness / total_material_weight;
    }

    // Final per-fragment albedo. The inline LOD-color overlay (spec
    // §11 `TERRAIN_DEBUG_LOD`) mixes in a per-ring tint when
    // `frame.debug_lod_overlay == 1u`; otherwise this returns
    // `blended_albedo` unchanged and the overlay branch is the
    // same `frame == 0` compare every fragment in the wavefront
    // already pays for the triplanar gate, so the extra cost is
    // negligible.
    out.albedo = vec4<f32>(apply_lod_overlay(blended_albedo, in.lod_level), GBUFFER_DIELECTRIC_F0);
    return out;
}

struct GBufferOutput {
    @location(0) albedo: vec4<u32>,
    @location(1) normal: vec4<u32>,
    @location(2) metallic_roughness: vec2<u32>,
    @location(3) emissive: vec4<f32>,
    @location(4) model: vec4<u32>,
};
@fragment
fn fs_main(in: VertexOutput) -> GBufferOutput {
    let surface = terrain_surface(in);
    return GBufferOutput(gbuffer_pack_albedo(surface.albedo, 0u),
        gbuffer_pack_normal(surface.normal.xyz, vec2<f32>(0.0)),
        gbuffer_pack_mr(surface.metallic_roughness, surface.normal.a), surface.emissive, surface.model);
}
