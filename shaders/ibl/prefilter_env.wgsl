#import "../sky/rotation.wgsl"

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

const SAMPLE_COUNT: u32 = 64u;
const PI: f32 = 3.14159265358979323846;

struct PrefilterParams {
    // Roughness for this mip level, in [0, 1].
    roughness: f32,
    // Edge length of the destination mip in pixels.
    face_size: f32,
    rotation_sin: f32,
    rotation_cos: f32,
};

@group(0) @binding(0) var source_cube: texture_cube<f32>;
@group(0) @binding(1) var source_sampler: sampler;
// 2D array view of one mip level (6 layers, one per cube face). The compute
// pass writes all 6 faces in a single dispatch by indexing with gid.z.
@group(0) @binding(2) var prefilter_mip: texture_storage_2d_array<rgba16float, write>;
@group(0) @binding(3) var<uniform> params: PrefilterParams;

fn radical_inverse_vdc(bits_in: u32) -> f32 {
    var bits = bits_in;
    bits = (bits << 16u) | (bits >> 16u);
    bits = ((bits & 0x55555555u) << 1u) | ((bits & 0xAAAAAAAAu) >> 1u);
    bits = ((bits & 0x33333333u) << 2u) | ((bits & 0xCCCCCCCCu) >> 2u);
    bits = ((bits & 0x0F0F0F0Fu) << 4u) | ((bits & 0xF0F0F0F0u) >> 4u);
    bits = ((bits & 0x00FF00FFu) << 8u) | ((bits & 0xFF00FF00u) >> 8u);
    return f32(bits) * 2.3283064365386963e-10;
}

fn hammersley(i: u32, n: u32) -> vec2<f32> {
    return vec2<f32>(f32(i) / f32(n), radical_inverse_vdc(i));
}

fn importance_sample_ggx(xi: vec2<f32>, n: vec3<f32>, roughness: f32) -> vec3<f32> {
    let a = roughness * roughness;
    let phi = 2.0 * PI * xi.x;
    let cos_theta = sqrt((1.0 - xi.y) / (1.0 + (a * a - 1.0) * xi.y));
    let sin_theta = sqrt(1.0 - cos_theta * cos_theta);

    let h_ts = vec3<f32>(
        sin_theta * cos(phi),
        sin_theta * sin(phi),
        cos_theta,
    );

    var up = vec3<f32>(0.0, 0.0, 1.0);
    if abs(n.z) >= 0.999 {
        up = vec3<f32>(1.0, 0.0, 0.0);
    }
    let tangent = normalize(cross(up, n));
    let bitangent = cross(n, tangent);
    return normalize(tangent * h_ts.x + bitangent * h_ts.y + n * h_ts.z);
}

// Map a face index + 2D coordinate on that face (in [-1, 1]) to a 3D
// direction in cube space. Face order matches the wgpu convention:
//   0=+X, 1=-X, 2=+Y, 3=-Y, 4=+Z, 5=-Z.
fn cube_direction(face: u32, uv: vec2<f32>) -> vec3<f32> {
    let s = uv.x;
    let t = uv.y;
    switch face {
        case 0u: { return normalize(vec3<f32>( 1.0, -t, -s)); }
        case 1u: { return normalize(vec3<f32>(-1.0, -t,  s)); }
        case 2u: { return normalize(vec3<f32>( s,  1.0,  t)); }
        case 3u: { return normalize(vec3<f32>( s, -1.0, -t)); }
        case 4u: { return normalize(vec3<f32>( s, -t,  1.0)); }
        default: { return normalize(vec3<f32>(-s, -t, -1.0)); }
    }
}

@compute @workgroup_size(8, 8, 1)
fn cs_main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let face_size = u32(params.face_size);
    if gid.x >= face_size || gid.y >= face_size {
        return;
    }
    if gid.z >= 6u {
        return;
    }

    // Texel center in [-1, 1] across the face.
    let uv = (vec2<f32>(gid.xy) + 0.5) / params.face_size;
    let uv_signed = uv * 2.0 - vec2<f32>(1.0);
    let n = cube_direction(gid.z, uv_signed);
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
            let radiance = textureSampleLevel(source_cube, source_sampler, environment_sample_direction(l, params.rotation_sin, params.rotation_cos), 0.0).rgb;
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
