// post/ssao.wgsl - Ground Truth Ambient Occlusion (GTAO)
#import "../common/screen_uv.wgsl"
#import "../common/gbuffer_codec.wgsl"

const PI: f32 = 3.14159265358979323846;
const EPSILON: f32 = 1e-6;

struct SsaoParams {
    inv_proj: mat4x4<f32>,
    proj: mat4x4<f32>,
    // GBuffer normals are written in world space (see shaders/pbr/gbuffer.wgsl);
    // the SSAO shader needs the view matrix to transform them into the
    // view-space frame used by the hemisphere kernel dot product below.
    view: mat4x4<f32>,
    radius: f32,
    bias: f32,
    sample_count: u32,
    viewport_size: vec2<f32>,
    _padding: vec2<f32>,
};

@group(0) @binding(0) var depth_tex: texture_2d<f32>;
@group(0) @binding(1) var normal_tex: texture_2d<u32>;
@group(0) @binding(2) var output_tex: texture_storage_2d<r32float, write>;
@group(0) @binding(3) var<uniform> params: SsaoParams;

/// Interleaved gradient noise - deterministic, screen-space noise pattern.
fn interleaved_gradient_noise(pixel: vec2<f32>) -> f32 {
    let magic = vec3<f32>(0.06711056, 0.00583715, 52.9829189);
    return fract(magic.z * fract(dot(pixel, magic.xy)));
}

/// Generate a 2D rotation angle from pixel position using IGN.
fn noise_rotation_angle(pixel: vec2<f32>) -> f32 {
    return interleaved_gradient_noise(pixel) * 6.28318530718;
}

fn reconstruct_view_pos(uv: vec2<f32>, depth: f32) -> vec3<f32> {
    let ndc = vec4<f32>(uv_to_ndc(uv), depth, 1.0);
    let view_pos = params.inv_proj * ndc;
    return view_pos.xyz / view_pos.w;
}

// Generate hemisphere sample direction using cosine-weighted distribution.
// All directions satisfy dot(dir, (0,0,1)) >= 0 (hemisphere-oriented).
fn sample_hemisphere(i: u32, count: u32, noise_angle: f32) -> vec2<f32> {
    let angle = (f32(i) + 0.5) / f32(count) * PI + noise_angle;
    return vec2<f32>(cos(angle), sin(angle));
}

@compute @workgroup_size(8, 8, 1)
fn cs_main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let output_dims = textureDimensions(output_tex);
    if gid.x >= output_dims.x || gid.y >= output_dims.y {
        return;
    }

    // Handle degenerate sample count: no occlusion
    if params.sample_count == 0u {
        textureStore(output_tex, vec2<i32>(gid.xy), vec4<f32>(1.0, 0.0, 0.0, 0.0));
        return;
    }

    // Map output texel to full-res depth/normal coordinates (output is half-res)
    let full_coord = vec2<i32>(gid.xy) * 2;
    let depth_dims = textureDimensions(depth_tex);
    let uv = (vec2<f32>(full_coord) + 0.5) / vec2<f32>(depth_dims);

    let depth = textureLoad(depth_tex, full_coord, 0).r;

    // Skip sky pixels (depth at far plane)
    if depth >= 1.0 || depth <= 0.0 {
        textureStore(output_tex, vec2<i32>(gid.xy), vec4<f32>(1.0, 0.0, 0.0, 0.0));
        return;
    }

    let view_pos = reconstruct_view_pos(uv, depth);
    // GBuffer stores world-space normals (see shaders/pbr/gbuffer.wgsl), so
    // transform into view-space for the hemisphere kernel dot product below.
    // params.view is a rigid (rotation+translation) matrix, so the .xyz of
    // (view * vec4(n, 0)) is the correctly rotated normal without scale.
    let world_normal = gbuffer_normal(textureLoad(normal_tex, full_coord, 0));
    if dot(world_normal, world_normal) == 0.0 { textureStore(output_tex, vec2<i32>(gid.xy), vec4<f32>(1.0, 0.0, 0.0, 0.0)); return; }
    let normal = normalize((params.view * vec4<f32>(world_normal, 0.0)).xyz);

    // Noise-based rotation for temporal/spatial variation
    let noise = noise_rotation_angle(vec2<f32>(gid.xy));

    // GTAO: Integrate visibility over the hemisphere.
    //
    // The visibility accumulator sums bounded [0,1] terms (dot of unit vectors
    // times a [0,1] range falloff) over `sample_count` (~16) samples, so it
    // stays well within half-precision range. Run the accumulation in `hf`
    // (identity under the f32 prelude). Screen-space radius/offset math and the
    // view-space position/direction reconstruction stay f32: they have wide
    // dynamic range and select which texels are sampled.
    var occlusion = hf(0.0);
    let radius_pixels = params.radius * params.viewport_size.y * params.proj[1][1] / (-view_pos.z);
    let clamped_radius = max(radius_pixels, 1.0);

    for (var i = 0u; i < params.sample_count; i = i + 1u) {
        let dir = sample_hemisphere(i, params.sample_count, noise);

        // Offset in screen space
        let offset_scale = (f32(i) + 0.5) / f32(params.sample_count);
        let offset_pixels = dir * clamped_radius * offset_scale;
        let sample_coord = full_coord + vec2<i32>(offset_pixels);

        // Bounds check
        if sample_coord.x < 0 || sample_coord.y < 0 ||
           sample_coord.x >= i32(depth_dims.x) || sample_coord.y >= i32(depth_dims.y) {
            continue;
        }

        let sample_depth = textureLoad(depth_tex, sample_coord, 0).r;
        if sample_depth >= 1.0 || sample_depth <= 0.0 {
            continue;
        }

        let sample_uv = (vec2<f32>(sample_coord) + 0.5) / vec2<f32>(depth_dims);
        let sample_view = reconstruct_view_pos(sample_uv, sample_depth);

        let diff = sample_view - view_pos;
        let dist = length(diff);
        let sample_dir = diff / max(dist, EPSILON);

        // Hemisphere test + range check
        let n_dot_d = dot(normal, sample_dir);
        let range_check = smoothstep(0.0, 1.0, params.radius / max(dist, EPSILON));

        if n_dot_d > params.bias {
            occlusion += hf(n_dot_d) * hf(range_check);
        }
    }

    var ao = 1.0 - (f32(occlusion) / f32(params.sample_count));
    ao = clamp(ao, 0.0, 1.0);

    textureStore(output_tex, vec2<i32>(gid.xy), vec4<f32>(ao, 0.0, 0.0, 0.0));
}
