#import "march.wgsl"
#import "../public/render/camera.wgsl"
#import "../common/view_ray.wgsl"
#import "../common/screen_uv.wgsl"

@group(0) @binding(0) var<uniform> camera: AcaciaCameraUniforms;
@group(0) @binding(1) var cloud_output: texture_storage_2d<rgba16float, write>;

@compute @workgroup_size(8, 8)
fn cs_main(@builtin(global_invocation_id) cell: vec3<u32>) {
    let size = textureDimensions(cloud_output);
    if any(cell.xy >= size) { return; }
    let uv = (vec2<f32>(cell.xy) + 0.5) / vec2<f32>(size);
    let ndc = uv_to_ndc(uv);
    let direction = normalize(view_ray(ndc, camera.proj, camera.view));
    var origin = camera.camera_position;
    if abs(camera.proj[3][3]) > 0.5 {
        let near = camera.inv_view_proj * vec4<f32>(ndc, 0.0, 1.0);
        origin = near.xyz / near.w - direction * camera.near;
    }
    textureStore(cloud_output, vec2<i32>(cell.xy), cloud_march(origin, direction, clouds.optics.z));
}
