// pbr/shading/direct.wgsl - Light from the scene's lights on a PBR surface,
// shared by the deferred lighting pass and forward PBR. The root declares
// `camera`; the lights, their clusters and the area-light table are lighting
// group 1.
#import "../../light/clusters.wgsl"
#import "punctual.wgsl"
#import "area.wgsl"
#import "cloud_shadow.wgsl"
#import "cookies.wgsl"

@group(1) @binding(23) var<uniform> diffusion_profiles: array<DiffusionProfile, 16>;

@group(1) @binding(22) var contact_shadow_mask: texture_2d<u32>;

// Screen-space contact shadows use the mesh lighting group and camera.
fn contact_visibility(light: GpuLight3D, world_pos: vec3<f32>) -> vec2<f32> {
    if light.params.y >= 32u { return vec2<f32>(1.0); }
    let clip = camera.view_proj * vec4<f32>(world_pos, 1.0);
    if clip.w <= 0.0 { return vec2<f32>(1.0); }
    let uv = vec2<f32>(clip.x / clip.w * 0.5 + 0.5, 0.5 - clip.y / clip.w * 0.5);
    let size = vec2<i32>(textureDimensions(contact_shadow_mask));
    let texel = clamp(vec2<i32>(uv * vec2<f32>(size)), vec2<i32>(0), size - 1);
    let mask = textureLoad(contact_shadow_mask, texel, 0).xy;
    return select(vec2<f32>(1.0), vec2<f32>(0.0),
        (mask & vec2<u32>(1u << light.params.y)) != vec2<u32>(0u));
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
    var profile = no_diffusion_profile();
    if surface_subsurface_mask(surface) > 0.0 {
        profile = diffusion_profiles[surface.subsurface_profile];
    }
    var radiance = no_pbr_lighting();
    var area_surface: AreaSurface;
    var area_surface_ready = false;
    for (var i = 0u; i < list.count; i = i + 1u) {
        let light = light_buffer.lights[light_list_light(list, i)];
        if !light_affects_layers(light, surface.layer_mask) {
            continue;
        }
        if (light.direction_type.w > 2.5) {
            var area_light = light;
            if (light.direction_type.w < 3.5) {
                area_light.color_intensity = vec4<f32>(
                    light.color_intensity.rgb * sample_light_cookie(light, world_pos),
                    light.color_intensity.w,
                );
            }
            let area = shade_area_light(surface, area_light, world_pos, view_dir, profile, &area_surface, &area_surface_ready);
            var shadow = 1.0;
            if (surface.receive_shadows != 0u) {
                shadow = shadow_visibility(light, world_pos, view_depth, surface.normal);
            }
            radiance = add_pbr_lighting(radiance, scale_pbr_lighting(area, shadow));
        } else {
            var punctual_light = light;
            if (light.direction_type.w == 0.0) {
                punctual_light.color_intensity = vec4<f32>(light.color_intensity.rgb
                    * atmosphere_light_transmittance(light.direction_type.w, light.params.z)
                    * cloud_shadow_visibility(light.params.x, world_pos)
                    * sample_light_cookie(light, world_pos),
                    light.color_intensity.w);
            } else {
                punctual_light.color_intensity = vec4<f32>(light.color_intensity.rgb
                    * sample_light_cookie(light, world_pos)
                    * sample_light_ies(light, world_pos),
                    light.color_intensity.w);
            }
            let punctual = shade_light(surface, punctual_light, world_pos, view_depth, view_dir, profile);
            var visibility = vec2<f32>(1.0);
            if (surface.receive_shadows != 0u) {
                visibility = contact_visibility(light, world_pos);
            }
            radiance = add_pbr_lighting(radiance, PbrLighting(
                punctual.diffuse_irradiance * visibility.x,
                punctual.specular * visibility.x,
                punctual.transmitted_irradiance * visibility.y));
        }
    }
    return radiance;
}
