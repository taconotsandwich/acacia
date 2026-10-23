#import "../common/motion.wgsl"

struct FullscreenOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> FullscreenOutput {
    let x = f32(i32(index & 1u) * 4 - 1);
    let y = f32(i32(index & 2u) * 2 - 1);
    return FullscreenOutput(vec4<f32>(x, y, 0.0, 1.0), vec2<f32>((x + 1.0) * 0.5, (1.0 - y) * 0.5));
}

struct MotionBlurParams {
    inv_view_proj: mat4x4<f32>,
    unjittered_view_proj: mat4x4<f32>,
    prev_view_proj: mat4x4<f32>,
    camera_position: vec3<f32>,
    perspective: u32,
    view_size: vec2<f32>,
    jitter_uv: vec2<f32>,
    amount: f32,
    max_radius: f32,
    sample_count: u32,
    has_motion: u32,
    has_reactive: u32,
    tile_size: u32,
    near: f32,
    far: f32,
};

@group(0) @binding(0) var<uniform> params: MotionBlurParams;
@group(0) @binding(1) var depth_tex: texture_depth_2d;
@group(0) @binding(2) var motion_tex: texture_2d<f32>;
@group(0) @binding(3) var reactive_tex: texture_2d<f32>;
@group(0) @binding(4) var velocity_tex: texture_2d<f32>;
@group(0) @binding(5) var scene_tex: texture_2d<f32>;
@group(0) @binding(6) var linear_clamp: sampler;

fn linear_depth(depth: f32) -> f32 {
    if params.perspective == 0u { return mix(params.near, params.far, depth); }
    return params.near * params.far / max(params.far - depth * (params.far - params.near), 1e-5);
}

// xy is the half-extent of the blur in view pixels; z is linear depth and
// w marks reactive coverage. Motion and depth stay at render resolution.
fn surface(uv: vec2<f32>) -> vec4<f32> {
    let size = vec2<i32>(textureDimensions(depth_tex));
    let sample_uv = clamp(uv + params.jitter_uv, vec2<f32>(0.0), vec2<f32>(1.0));
    let pixel = clamp(vec2<i32>(sample_uv * vec2<f32>(size)), vec2<i32>(0), size - 1);
    let depth = textureLoad(depth_tex, pixel, 0);
    var reactive = 0.0;
    if params.has_reactive != 0u { reactive = textureLoad(reactive_tex, pixel, 0).r; }
    if reactive >= 0.5 { return vec4<f32>(0.0, 0.0, linear_depth(depth), reactive); }
    var motion = vec2<f32>(0.0);
    if params.has_motion != 0u { motion = textureLoad(motion_tex, pixel, 0).xy; }
    if all(motion == vec2<f32>(0.0)) {
        let pixel_uv = (vec2<f32>(pixel) + 0.5) / vec2<f32>(size);
        motion = camera_motion_between(params.inv_view_proj, params.unjittered_view_proj,
            params.prev_view_proj, params.camera_position, params.perspective != 0u, pixel_uv, depth);
    }
    var velocity = motion * params.view_size * (0.5 * params.amount);
    velocity *= min(1.0, params.max_radius * params.view_size.y / max(length(velocity), 1e-6));
    return vec4<f32>(velocity, linear_depth(depth), reactive);
}

@fragment
fn fs_tile(in: FullscreenOutput) -> @location(0) vec2<f32> {
    let base = vec2<u32>(in.position.xy) * params.tile_size;
    var longest = vec2<f32>(0.0);
    for (var y = 0u; y < params.tile_size; y++) {
        for (var x = 0u; x < params.tile_size; x++) {
            let pixel = base + vec2<u32>(x, y);
            if any(pixel >= vec2<u32>(params.view_size)) { continue; }
            let velocity = surface((vec2<f32>(pixel) + 0.5) / params.view_size).xy;
            if dot(velocity, velocity) > dot(longest, longest) { longest = velocity; }
        }
    }
    return longest;
}

@fragment
fn fs_neighbour(in: FullscreenOutput) -> @location(0) vec2<f32> {
    let size = vec2<i32>(textureDimensions(velocity_tex));
    let center = vec2<i32>(in.position.xy);
    var longest = vec2<f32>(0.0);
    for (var y = -1; y <= 1; y++) {
        for (var x = -1; x <= 1; x++) {
            let velocity = textureLoad(velocity_tex, clamp(center + vec2<i32>(x, y), vec2<i32>(0), size - 1), 0).xy;
            if dot(velocity, velocity) > dot(longest, longest) { longest = velocity; }
        }
    }
    return longest;
}

fn cone(distance: f32, radius: f32) -> f32 {
    return saturate(1.0 - distance / max(radius, 1e-6));
}

fn cylinder(distance: f32, radius: f32) -> f32 {
    if radius <= 1e-6 { return 0.0; }
    return 1.0 - smoothstep(radius * 0.95, radius * 1.05, distance);
}

fn nearer(a: f32, b: f32) -> f32 {
    return saturate(1.0 - (a - b) / max(0.01 * min(a, b), 1e-4));
}

@fragment
fn fs_reconstruct(in: FullscreenOutput) -> @location(0) vec4<f32> {
    let center = textureSampleLevel(scene_tex, linear_clamp, in.uv, 0.0);
    let current = surface(in.uv);
    let size = vec2<i32>(textureDimensions(velocity_tex));
    let tile = clamp(vec2<i32>(in.uv * params.view_size / f32(params.tile_size)), vec2<i32>(0), size - 1);
    let dominant = textureLoad(velocity_tex, tile, 0).xy;
    if length(dominant) < 0.5 || current.w >= 0.5 { return center; }
    let current_radius = length(current.xy);
    var total = 1.0 / max(current_radius, 1.0);
    var sum = center.rgb * total;
    for (var i = 0u; i < params.sample_count; i++) {
        let t = (f32(i) + 0.5) * (2.0 / f32(params.sample_count)) - 1.0;
        let offset = dominant * t;
        let uv = in.uv + offset / params.view_size;
        if any(uv < vec2<f32>(0.0)) || any(uv > vec2<f32>(1.0)) { continue; }
        let other = surface(uv);
        if other.w >= 0.5 { continue; }
        let distance = length(offset);
        let other_radius = length(other.xy);
        // A nearer sample spreads its own motion over this pixel; a farther
        // sample is uncovered by the center's motion. Surfaces sharing a
        // motion footprint contribute the overlapping cylinder term.
        let weight = nearer(other.z, current.z) * cone(distance, other_radius)
            + nearer(current.z, other.z) * cone(distance, current_radius)
            + 2.0 * cylinder(distance, other_radius) * cylinder(distance, current_radius);
        sum += textureSampleLevel(scene_tex, linear_clamp, uv, 0.0).rgb * weight;
        total += weight;
    }
    return vec4<f32>(sum / max(total, 1e-6), center.a);
}
