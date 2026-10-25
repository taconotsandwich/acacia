// pbr/shading/direct.wgsl - Light from the scene's lights on a PBR surface,
// shared by the deferred lighting pass and forward PBR. The root declares
// `camera`; the lights, their clusters and the area-light table are lighting
// group 1.
#import "../../light/clusters.wgsl"
#import "punctual.wgsl"
#import "area.wgsl"

@group(1) @binding(22) var contact_shadow_mask: texture_2d<u32>;

// Screen-space contact shadows use the mesh lighting group and camera.
fn contact_visibility(light: GpuLight3D, world_pos: vec3<f32>) -> f32 {
    if light.params.y >= 32u { return 1.0; }
    let clip = camera.view_proj * vec4<f32>(world_pos, 1.0);
    if clip.w <= 0.0 { return 1.0; }
    let uv = vec2<f32>(clip.x / clip.w * 0.5 + 0.5, 0.5 - clip.y / clip.w * 0.5);
    let size = vec2<i32>(textureDimensions(contact_shadow_mask));
    let texel = clamp(vec2<i32>(uv * vec2<f32>(size)), vec2<i32>(0), size - 1);
    let mask = textureLoad(contact_shadow_mask, texel, 0).x;
    return select(1.0, 0.0, (mask & (1u << light.params.y)) != 0u);
}

// Radiance the lights reaching the pixel at `frag_xy` (framebuffer pixels)
// reflect off `surface` at `world_pos` toward `view_dir`.
fn shade_direct(
    surface: PbrSurface,
    frag_xy: vec2<f32>,
    world_pos: vec3<f32>,
    view_dir: vec3<f32>,
) -> PbrLighting {
    // View-space depth picks the light cluster and the shadow cascade.
    let view_depth = -(camera.view * vec4<f32>(world_pos, 1.0)).z;
    let list = light_list(frag_xy, view_depth);
    var radiance = no_pbr_lighting();
    for (var i = 0u; i < list.count; i = i + 1u) {
        var light = light_buffer.lights[light_list_light(list, i)];
        light.color_intensity = vec4<f32>(light.color_intensity.rgb
            * atmosphere_light_transmittance(light.direction_type.w, light.params.z),
            light.color_intensity.w);
        if (light.direction_type.w > 2.5) {
            let area = shade_area_light(surface, light, world_pos, view_dir);
            radiance = add_pbr_lighting(radiance, scale_pbr_lighting(area,
                shadow_visibility(light, world_pos, view_depth, surface.normal)));
        } else {
            let punctual = shade_light(surface, light, world_pos, view_depth, view_dir);
            radiance = add_pbr_lighting(radiance,
                scale_pbr_lighting(punctual, contact_visibility(light, world_pos)));
        }
    }
    return radiance;
}
