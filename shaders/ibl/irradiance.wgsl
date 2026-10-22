#import "../sky/rotation.wgsl"

// ibl/irradiance.wgsl
//
// Cosine-convolved diffuse irradiance cubemap for image-based lighting.
//
// For each output direction N (a texel on a cube face) this integrates the
// incoming radiance over the hemisphere around N, weighted by cos(theta),
// producing the Lambertian irradiance. One dispatch fills all 6 faces of the
// single (no mip chain) destination by walking gid.z in [0, 6).
//
// Normalization follows Karis / LearnOpenGL: with phi over [0, 2pi) and theta
// over [0, pi/2), the discrete sum
//   irradiance = PI * avg(L * cos(theta) * sin(theta))
// integrates to L for a constant environment L (the PI and the 1/PI from the
// solid-angle measure cancel). The stored value is therefore E/PI, matching
// the lighting shader which multiplies by albedo without a further 1/PI.

const PI: f32 = 3.14159265358979323846;
// Angular step counts for the hemisphere Riemann sum. 0.025 rad steps give
// ~126 phi samples and ~63 theta samples (~7900 samples per texel) which is
// smooth enough for a 32x32 irradiance cube without visible banding.
const DELTA: f32 = 0.025;

@group(0) @binding(0) var source_cube: texture_cube<f32>;
@group(0) @binding(1) var source_sampler: sampler;
// 2D array view of the single destination mip (6 layers, one per face).
@group(0) @binding(2) var irradiance_face: texture_storage_2d_array<rgba16float, write>;
@group(0) @binding(3) var<uniform> face_size: vec4<f32>;

// Map a face index + 2D coordinate on that face (in [-1, 1]) to a 3D
// direction in cube space. Matches the wgpu face convention:
//   0=+X, 1=-X, 2=+Y, 3=-Y, 4=+Z, 5=-Z. Identical to prefilter_env.wgsl.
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
    let size = u32(face_size.x);
    if gid.x >= size || gid.y >= size {
        return;
    }
    if gid.z >= 6u {
        return;
    }

    let uv = (vec2<f32>(gid.xy) + 0.5) / face_size.x;
    let uv_signed = uv * 2.0 - vec2<f32>(1.0);
    let n = cube_direction(gid.z, uv_signed);

    // Tangent frame around N for the hemisphere walk.
    var up = vec3<f32>(0.0, 0.0, 1.0);
    if abs(n.z) >= 0.999 {
        up = vec3<f32>(1.0, 0.0, 0.0);
    }
    let right = normalize(cross(up, n));
    let forward = cross(n, right);

    var irradiance = vec3<f32>(0.0);
    var sample_count = 0.0;

    for (var phi = 0.0; phi < 2.0 * PI; phi = phi + DELTA) {
        let cos_phi = cos(phi);
        let sin_phi = sin(phi);
        for (var theta = 0.0; theta < 0.5 * PI; theta = theta + DELTA) {
            let cos_theta = cos(theta);
            let sin_theta = sin(theta);
            // Tangent-space sample direction, then to world space.
            let tangent = vec3<f32>(sin_theta * cos_phi, sin_theta * sin_phi, cos_theta);
            let dir = tangent.x * right + tangent.y * forward + tangent.z * n;
            let radiance = textureSampleLevel(source_cube, source_sampler, environment_sample_direction(dir, face_size.y, face_size.z), 0.0).rgb;
            // cos(theta): Lambert weight; sin(theta): solid-angle measure.
            irradiance = irradiance + radiance * cos_theta * sin_theta;
            sample_count = sample_count + 1.0;
        }
    }

    // PI * average(L * cosTheta * sinTheta) == L for a constant environment.
    irradiance = PI * irradiance / max(sample_count, 1.0);

    textureStore(
        irradiance_face,
        vec2<i32>(gid.xy),
        i32(gid.z),
        vec4<f32>(irradiance, 1.0),
    );
}
