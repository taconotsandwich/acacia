#import "../common/cube_face.wgsl"
#import "sampling.wgsl"

// ibl/prefilter_env.wgsl
//
// Build one mip level of the prefiltered specular environment cubemap by
// GGX-importance-sampling the source environment cube and integrating the
// radiance along the reflection cone for the current mip's roughness.
//
// One dispatch produces a single mip level for all 6 cube faces. Mip 0
// corresponds to roughness=0 (a pure mirror, so no filtering happens,
// just a copy in practice) and mip MAX corresponds to roughness=1 (the
// blurriest, glossiest fallback used by very rough surfaces and by the
// "diffuse approximation" path in deferred lighting).
//
// SAMPLE_COUNT=64 mirrors the BRDF LUT choice; >=32 is the documented
// minimum for clean output, 64 is the safer choice.

struct PrefilterParams {
    // Edge length of the destination mip in pixels.
    face_size: f32,
    // Roughness for this mip level, in [0, 1].
    roughness: f32,
    _pad0: f32,
    _pad1: f32,
};

@group(0) @binding(0) var source_cube: texture_cube<f32>;
@group(0) @binding(1) var source_sampler: sampler;
// 2D array view of one mip level (6 layers, one per cube face). The compute
// pass writes all 6 faces in a single dispatch by indexing with gid.z.
@group(0) @binding(2) var prefilter_mip: texture_storage_2d_array<rgba16float, write>;
@group(0) @binding(3) var<uniform> params: PrefilterParams;

@compute @workgroup_size(8, 8, 1)
fn cs_main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let face_size = u32(params.face_size);
    if gid.x >= face_size || gid.y >= face_size {
        return;
    }
    if gid.z >= 6u {
        return;
    }

    let n = cube_texel_direction(gid.z, gid.xy, face_size);
    // The Karis approximation: view == reflection == normal. This is wrong
    // off-axis (R != N) but the practical IBL prefilter literature accepts
    // it because the alternative requires per-view filtering at runtime.
    let v = n;

    var prefiltered = vec3<f32>(0.0);
    var total_weight = 0.0;

    for (var i = 0u; i < SAMPLE_COUNT; i = i + 1u) {
        let xi = hammersley(i, SAMPLE_COUNT);
        let h = importance_sample_ggx(xi, n, params.roughness);
        let l = normalize(2.0 * dot(v, h) * h - v);
        let n_dot_l = clamp(dot(n, l), 0.0, 1.0);

        if n_dot_l > 0.0 {
            // Sample the source cube at mip 0 — the prefilter integrates
            // the raw environment radiance. Using a higher mip would
            // double-blur.
            let radiance = textureSampleLevel(source_cube, source_sampler, l, 0.0).rgb;
            prefiltered = prefiltered + radiance * n_dot_l;
            total_weight = total_weight + n_dot_l;
        }
    }

    prefiltered = prefiltered / max(total_weight, 1e-4);
    textureStore(
        prefilter_mip,
        vec2<i32>(gid.xy),
        i32(gid.z),
        vec4<f32>(prefiltered, 1.0),
    );
}
