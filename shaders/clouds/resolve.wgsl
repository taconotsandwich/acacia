#import "reconstruct.wgsl"

@group(0) @binding(0) var<uniform> camera: AcaciaCameraUniforms;
@group(0) @binding(1) var<uniform> temporal: CloudTemporal;
@group(0) @binding(2) var surface_output: texture_storage_2d<rgba16float, write>;
@group(0) @binding(3) var background_output: texture_storage_2d<rgba16float, write>;
@group(0) @binding(4) var depth_output: texture_storage_2d<rgba32float, write>;
@group(0) @binding(5) var metadata_output: texture_storage_2d<rgba32float, write>;
@group(0) @binding(6) var current_surface: texture_2d<f32>;
@group(0) @binding(7) var current_background: texture_2d<f32>;
@group(0) @binding(8) var current_depth: texture_2d<f32>;
@group(0) @binding(9) var current_metadata: texture_2d<f32>;
@group(0) @binding(10) var previous_surface: texture_2d<f32>;
@group(0) @binding(11) var previous_background: texture_2d<f32>;
@group(0) @binding(12) var previous_depth: texture_2d<f32>;
@group(0) @binding(13) var previous_metadata: texture_2d<f32>;
@group(0) @binding(14) var scene_depth: texture_depth_2d;

@compute @workgroup_size(8, 8)
fn cs_main(@builtin(global_invocation_id) cell: vec3<u32>) {
    let size = textureDimensions(surface_output);
    if any(cell.xy >= size) { return; }
    let uv = (vec2<f32>(cell.xy) + 0.5) / vec2<f32>(size);
    let depth = cloud_depth_at(uv);
    let background = cloud_reconstruct(uv, depth, true);
    var surface = background;
    if depth < 1.0 { surface = cloud_reconstruct(uv, depth, false); }
    textureStore(surface_output, cell.xy, surface.transport);
    textureStore(background_output, cell.xy, background.transport);
    textureStore(depth_output, cell.xy, vec4<f32>(cloud_current_stop(uv, depth), surface.position));
    textureStore(metadata_output, cell.xy, vec4<f32>(background.position, max(surface.radius, background.radius)));
}
