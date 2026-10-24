#import "punctual.wgsl"
#import "../../light/clusters.wgsl"

// Radiance the lights reaching the pixel at `frag_xy` (framebuffer pixels)
// reflect off `surface` at `world_pos` toward `view_dir`.
fn shade_direct(
    surface: PbrSurface,
    frag_xy: vec2<f32>,
    world_pos: vec3<f32>,
    view_dir: vec3<f32>,
) -> vec3<f32> {
    // View-space depth picks the light cluster and the shadow cascade.
    let view_depth = -(camera.view * vec4<f32>(world_pos, 1.0)).z;
    let list = light_list(frag_xy, view_depth);
    var radiance = vec3<f32>(0.0);
    for (var i = 0u; i < list.count; i = i + 1u) {
        let light = light_buffer.lights[light_list_light(list, i)];
        radiance = radiance + shade_light(surface, light, world_pos, view_depth, view_dir);
    }
    return radiance;
}
