#import "sky_luminance.wgsl"
#import "../public/render/camera.wgsl"
#import "../common/view_ray.wgsl"
#import "../common/screen_uv.wgsl"

@group(0) @binding(0) var<uniform> atmosphere: Atmosphere;
@group(0) @binding(1) var<uniform> sky_view: SkyView;
@group(0) @binding(2) var<uniform> camera: AcaciaCameraUniforms;
@group(0) @binding(3) var transmittance_lut: texture_2d<f32>;
@group(0) @binding(4) var multiscattering_lut: texture_2d<f32>;
@group(0) @binding(5) var lut_sampler: sampler;
@group(0) @binding(6) var aerial_luminance: texture_storage_3d<rgba16float, write>;
@group(0) @binding(7) var aerial_transmittance: texture_storage_3d<rgba16float, write>;

// Slices include distance zero and the camera far plane, crowded toward
// the eye. A single-slice quality stores the far plane only.
@compute @workgroup_size(4, 4, 4)
fn cs_main(@builtin(global_invocation_id) cell: vec3<u32>) {
    let size = textureDimensions(aerial_luminance);
    if any(cell >= size) { return; }
    let uv = (vec2<f32>(cell.xy) + 0.5) / vec2<f32>(size.xy);
    let ndc = uv_to_ndc(uv);
    let direction = normalize(view_ray(ndc, camera.proj, camera.view));
    let unit = select(f32(cell.z) / f32(max(size.z, 2u) - 1u), 1.0, size.z == 1u);
    let view_z = abs((camera.view * vec4<f32>(direction, 0.0)).z);
    let distance = camera.far * unit * unit / max(view_z, 1.0e-6) * 0.001;
    var view = sky_view;
    if abs(camera.proj[3][3]) > 0.5 {
        // Orthographic rays start at their screen-plane point, not the
        // camera centre. Remove the near-plane displacement along the ray.
        let near_h = camera.inv_view_proj * vec4<f32>(ndc, 0.0, 1.0);
        let offset = near_h.xyz / near_h.w - camera.camera_position - direction * camera.near;
        view.radius = clamp(view.radius + offset.y * 0.001,
            atmosphere.bottom_radius + 0.001, atmosphere.top_radius);
    }
    let transport = atmosphere_transport(atmosphere, view, transmittance_lut,
        multiscattering_lut, lut_sampler, direction, distance);
    textureStore(aerial_luminance, vec3<i32>(cell),
        vec4<f32>(min(transport.luminance, vec3<f32>(65504.0)), 1.0));
    textureStore(aerial_transmittance, vec3<i32>(cell),
        vec4<f32>(transport.transmittance, 1.0));
}
