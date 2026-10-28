#import "../public/render/camera.wgsl"
#import "../common/view_ray.wgsl"
#import "../common/screen_uv.wgsl"

struct CloudRay {
    origin: vec3<f32>,
    direction: vec3<f32>,
};

fn cloud_ray(uv: vec2<f32>, view: AcaciaCameraUniforms) -> CloudRay {
    let ndc = uv_to_ndc(uv);
    let direction = normalize(view_ray(ndc, view.proj, view.view));
    var origin = view.camera_position;
    if abs(view.proj[3][3]) > 0.5 {
        let near = view.inv_view_proj * vec4<f32>(ndc, 0.0, 1.0);
        origin = near.xyz / near.w - direction * view.near;
    }
    return CloudRay(origin, direction);
}

fn cloud_scene_distance(uv: vec2<f32>, depth: f32, ray: CloudRay,
    view: AcaciaCameraUniforms) -> f32 {
    let position = view.inv_view_proj * vec4<f32>(uv_to_ndc(uv), depth, 1.0);
    return max(dot(position.xyz / position.w - ray.origin, ray.direction), 0.0);
}
