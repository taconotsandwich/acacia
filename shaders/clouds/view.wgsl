#import "march.wgsl"
#import "history.wgsl"

@group(0) @binding(0) var<uniform> camera: AcaciaCameraUniforms;
@group(0) @binding(1) var cloud_output: texture_storage_2d<rgba16float, write>;
@group(0) @binding(2) var scene_depth: texture_depth_2d;
@group(0) @binding(3) var background_output: texture_storage_2d<rgba16float, write>;
@group(0) @binding(4) var depth_output: texture_storage_2d<rgba32float, write>;
@group(0) @binding(5) var metadata_output: texture_storage_2d<rgba32float, write>;

@group(0) @binding(6) var<uniform> temporal: CloudTemporal;
@group(0) @binding(7) var previous_surface: texture_2d<f32>;
@group(0) @binding(8) var previous_background: texture_2d<f32>;
@group(0) @binding(9) var previous_depth: texture_2d<f32>;
@group(0) @binding(10) var previous_metadata: texture_2d<f32>;

@compute @workgroup_size(8, 8)
fn cs_main(@builtin(global_invocation_id) cell: vec3<u32>) {
    let size = textureDimensions(cloud_output);
    if any(cell.xy >= size) { return; }
    let full_size = textureDimensions(scene_depth);
    let ratio = vec2<f32>(full_size) / vec2<f32>(size);
    let low = vec2<u32>(max(floor((vec2<f32>(cell.xy) + min(temporal.jitter.xy, vec2<f32>(0.0))) * ratio), vec2<f32>(0.0)));
    let high = min(vec2<u32>(ceil((vec2<f32>(cell.xy) + 1.0 + max(temporal.jitter.xy, vec2<f32>(0.0))) * ratio)), full_size);
    var depth = 1.0;
    for (var y = low.y; y < high.y; y++) {
        for (var x = low.x; x < high.x; x++) {
            depth = min(depth, textureLoad(scene_depth, vec2<i32>(i32(x), i32(y)), 0));
        }
    }
    if cloud_can_skip(cell.xy, size) {
        textureStore(cloud_output, cell.xy, vec4<f32>(0.0, 0.0, 0.0, 1.0));
        textureStore(background_output, cell.xy, vec4<f32>(0.0, 0.0, 0.0, 1.0));
        textureStore(depth_output, cell.xy, vec4<f32>(depth, 0.0, 0.0, 0.0));
        textureStore(metadata_output, cell.xy, vec4<f32>(0.0, 0.0, 0.0, -1.0));
        return;
    }
    let uv = (vec2<f32>(cell.xy) + 0.5 + temporal.jitter.xy) / vec2<f32>(size);
    let ray = cloud_ray(uv, camera);
    var limit = clouds.optics.z;
    if depth < 1.0 { limit = cloud_scene_distance(uv, depth, ray, camera); }
    let surface = cloud_march(ray.origin, ray.direction, limit);
    var background = surface;
    // Uncovered MSAA samples and sky pixels beside a reduced foreground
    // texel need the full column, independent of the closest surface.
    if depth < 1.0 { background = cloud_march(ray.origin, ray.direction, clouds.optics.z); }
    textureStore(cloud_output, cell.xy, surface.transport);
    textureStore(background_output, cell.xy, background.transport);
    textureStore(depth_output, cell.xy, vec4<f32>(depth, surface.position));
    textureStore(metadata_output, cell.xy, vec4<f32>(background.position, max(surface.radius, background.radius)));
}
