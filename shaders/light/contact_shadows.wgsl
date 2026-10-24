#import "../common/uniforms.wgsl"
#import "types.wgsl"

struct ContactParams {
    length: f32,
    max_distance: f32,
    thickness: f32,
    steps: u32,
    light_count: u32,
    padding0: u32,
    padding1: u32,
    padding2: u32,
    light_indices: array<vec4<u32>, 8>,
};

@group(2) @binding(0) var scene_depth: texture_2d<f32>;
@group(2) @binding(1) var scene_normal: texture_2d<f32>;
@group(2) @binding(2) var contact_mask: texture_storage_2d<r32uint, write>;
@group(2) @binding(3) var<uniform> params: ContactParams;

fn world_position(uv: vec2<f32>, depth: f32) -> vec3<f32> {
    let clip = vec4<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, depth, 1.0);
    let world = camera.inv_view_proj * clip;
    return world.xyz / world.w;
}

fn occluded(position: vec3<f32>, normal: vec3<f32>, light: GpuLight3D) -> bool {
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
    if dot(normal, direction) <= 0.0 { return false; }
    let start = position + normal * max(0.001, params.thickness * 0.05);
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
    if depth < 1.0 && params.length > 0.0 && params.thickness > 0.0 {
        let position = world_position((vec2<f32>(texel) + 0.5) / vec2<f32>(depth_size), depth);
        let view_depth = -(camera.view * vec4<f32>(position, 1.0)).z;
        let normal = normalize(textureLoad(scene_normal, texel, 0).xyz);
        if view_depth <= params.max_distance {
            for (var i = 0u; i < min(params.light_count, 32u); i = i + 1u) {
                let index = params.light_indices[i / 4u][i % 4u];
                if index >= light_buffer.count { continue; }
                let light = light_buffer.lights[index];
                if light.params.y < 32u && occluded(position, normal, light) {
                    mask = mask | (1u << light.params.y);
                }
            }
        }
    }
    textureStore(contact_mask, vec2<i32>(gid.xy), vec4<u32>(mask, 0u, 0u, 0u));
}
