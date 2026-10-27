#import "../common/uniforms.wgsl"
#import "../common/gbuffer_codec.wgsl"
#import "types.wgsl"

struct ContactParams {
    length: f32,
    max_distance: f32,
    thickness: f32,
    steps: u32,
    light_count: u32,
    backside_enabled: u32,
    padding1: u32,
    padding2: u32,
    light_indices: array<vec4<u32>, 8>,
};

@group(2) @binding(0) var scene_depth: texture_2d<f32>;
@group(2) @binding(1) var scene_normal: texture_2d<u32>;
@group(2) @binding(2) var contact_mask: texture_storage_2d<rg32uint, write>;
@group(2) @binding(3) var<uniform> params: ContactParams;

fn world_homogeneous(uv: vec2<f32>, depth: f32) -> vec4<f32> {
    let clip = vec4<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, depth, 1.0);
    return camera.inv_view_proj * clip;
}

fn world_position(uv: vec2<f32>, depth: f32) -> vec3<f32> {
    let world = world_homogeneous(uv, depth);
    return world.xyz / world.w;
}

// Backside self-hit rejection uses geometry, not a possibly mapped normal.
// Prefer the nearer one-sided depth derivative. Device depth of a plane
// is affine at equal texel offsets in both perspective and orthographic
// views. Validate its continuation on the second ray in world metres;
// perpendicular distance to a steep discontinuity is not a safe metric.
// A same-depth neighbor is already safe. Background/edges are rejected.
fn receiver_axis(position: vec3<f32>, depth: f32, pixel: vec2<i32>, axis: vec2<i32>,
    size: vec2<i32>, view_axis: vec3<f32>, bias: f32) -> vec4<f32> {
    var best = vec4<f32>(0.0);
    var best_jump = 3e38;
    for (var side = -1; side <= 1; side += 2) {
        let p1 = pixel + axis * side;
        if any(p1 < vec2<i32>(0)) || any(p1 >= size) { continue; }
        let d1 = textureLoad(scene_depth, p1, 0).x;
        if d1 >= 1.0 { continue; }
        let one = world_position((vec2<f32>(p1) + 0.5) / vec2<f32>(size), d1) - position;
        let span = length(one);
        if span <= 0.0 { continue; }
        let jump = abs(dot(one, view_axis));
        var consistent = jump <= bias;
        let p2 = pixel + axis * (2 * side);
        if !consistent && all(p2 >= vec2<i32>(0)) && all(p2 < size) {
            let d2 = textureLoad(scene_depth, p2, 0).x;
            if d2 < 1.0 {
                let predicted_depth = 2.0 * d1 - depth;
                if predicted_depth >= 0.0 && predicted_depth <= 1.0 {
                    let uv2 = (vec2<f32>(p2) + 0.5) / vec2<f32>(size);
                    let predicted = world_homogeneous(uv2, predicted_depth);
                    let actual = world_homogeneous(uv2, d2);
                    if all(abs(predicted) < vec4<f32>(3e38)) && predicted.w > 0.0
                        && all(abs(actual) < vec4<f32>(3e38)) && actual.w > 0.0 {
                        let difference = actual.xyz / actual.w - predicted.xyz / predicted.w;
                        if all(abs(difference) < vec3<f32>(3e38)) {
                            consistent = length(difference) <= bias;
                        }
                    }
                }
            }
        }
        if consistent && jump < best_jump {
            best_jump = jump;
            best = vec4<f32>(one * f32(side), 1.0);
        }
    }
    return best;
}

fn receiver_plane(position: vec3<f32>, depth: f32, normal: vec3<f32>, pixel: vec2<i32>,
    size: vec2<i32>, bias: f32) -> vec4<f32> {
    let view_axis = normalize(vec3<f32>(camera.view[0][2], camera.view[1][2], camera.view[2][2]));
    let dx = receiver_axis(position, depth, pixel, vec2<i32>(1, 0), size, view_axis, bias);
    let dy = receiver_axis(position, depth, pixel, vec2<i32>(0, 1), size, view_axis, bias);
    let product = cross(dx.xyz, dy.xyz);
    let magnitude = dot(product, product);
    if dx.w > 0.0 && dy.w > 0.0 && magnitude > 0.0 && magnitude < 3e38 {
        let plane = product * inverseSqrt(magnitude);
        return vec4<f32>(select(-plane, plane, dot(plane, normal) >= 0.0), 1.0);
    }
    // No plane is inferred from unrelated/insufficient neighboring geometry.
    // The marcher still rejects the exact origin texel, then tests real depth.
    return vec4<f32>(normal, 0.0);
}

fn occluded(position: vec3<f32>, normal: vec3<f32>, plane: vec4<f32>,
    origin: vec2<i32>, light: GpuLight3D, backside: bool) -> bool {
    var direction = -light.direction_type.xyz;
    var ray_length = params.length;
    if light.direction_type.w > 0.5 {
        let delta = light.position_range.xyz - position;
        let distance = length(delta);
        if distance <= 0.000001 { return false; }
        direction = delta / distance;
        ray_length = min(ray_length, distance);
        if light.position_range.w > 0.0 && distance > light.position_range.w { return false; }
    } else {
        direction = normalize(direction);
    }
    if !backside && dot(normal, direction) <= 0.0 { return false; }
    if backside && dot(normal, direction) >= 0.0 { return false; }
    let bias = max(0.001, params.thickness * 0.05);
    var offset_normal = normal;
    if backside { offset_normal = select(plane.xyz, -plane.xyz, dot(plane.xyz, direction) < 0.0); }
    let start = position + offset_normal * bias;
    let size = vec2<i32>(textureDimensions(scene_depth));
    for (var step = 1u; step <= params.steps; step = step + 1u) {
        let point = start + direction * (ray_length * f32(step) / f32(params.steps));
        let clip = camera.view_proj * vec4<f32>(point, 1.0);
        if clip.w <= 0.0 { break; }
        let ndc = clip.xyz / clip.w;
        let uv = vec2<f32>(ndc.x * 0.5 + 0.5, 0.5 - ndc.y * 0.5);
        if any(uv < vec2<f32>(0.0)) || any(uv >= vec2<f32>(1.0)) || ndc.z < 0.0 || ndc.z > 1.0 { break; }
        let texel = clamp(vec2<i32>(uv * vec2<f32>(size)), vec2<i32>(0), size - 1);
        let depth = textureLoad(scene_depth, texel, 0).x;
        if depth >= 1.0 { continue; }
        let scene = world_position((vec2<f32>(texel) + 0.5) / vec2<f32>(size), depth);
        if backside {
            if all(texel == origin) { continue; }
            if plane.w > 0.0 && abs(dot(scene - position, plane.xyz)) <= bias { continue; }
        }
        let ray_depth = -(camera.view * vec4<f32>(point, 1.0)).z;
        let surface_depth = -(camera.view * vec4<f32>(scene, 1.0)).z;
        let gap = ray_depth - surface_depth;
        if gap > 0.001 && gap < params.thickness { return true; }
    }
    return false;
}

@compute @workgroup_size(8, 8, 1)
fn cs_main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let output_size = textureDimensions(contact_mask);
    if any(gid.xy >= output_size) { return; }
    let depth_size = textureDimensions(scene_depth);
    let uv = (vec2<f32>(gid.xy) + 0.5) / vec2<f32>(output_size);
    let texel = min(vec2<i32>(uv * vec2<f32>(depth_size)), vec2<i32>(depth_size) - 1);
    let depth = textureLoad(scene_depth, texel, 0).x;
    var mask = 0u;
    var back_mask = 0u;
    if depth < 1.0 && params.length > 0.0 && params.thickness > 0.0 {
        let position = world_position((vec2<f32>(texel) + 0.5) / vec2<f32>(depth_size), depth);
        let view_depth = -(camera.view * vec4<f32>(position, 1.0)).z;
        let decoded_normal = gbuffer_normal(textureLoad(scene_normal, texel, 0));
        let normal = decoded_normal * inverseSqrt(max(dot(decoded_normal, decoded_normal), 1e-20));
        var plane = vec4<f32>(normal, 0.0);
        if params.backside_enabled != 0u {
            plane = receiver_plane(position, depth, normal, texel, vec2<i32>(depth_size), max(0.001, params.thickness * 0.05));
        }
        if view_depth <= params.max_distance {
            for (var i = 0u; i < min(params.light_count, 32u); i = i + 1u) {
                let index = params.light_indices[i / 4u][i % 4u];
                if index >= light_buffer.count { continue; }
                let light = light_buffer.lights[index];
                if light.params.y < 32u {
                    if occluded(position, normal, plane, texel, light, false) {
                        mask = mask | (1u << light.params.y);
                    }
                    if params.backside_enabled != 0u && occluded(position, normal, plane, texel, light, true) {
                        back_mask = back_mask | (1u << light.params.y);
                    }
                }
            }
        }
    }
    textureStore(contact_mask, vec2<i32>(gid.xy), vec4<u32>(mask, back_mask, 0u, 0u));
}
