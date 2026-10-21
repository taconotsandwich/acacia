fn pbr_forward_lighting(
    surface: PbrSurface,
    world_position: vec3<f32>,
    camera_position: vec3<f32>,
) -> vec3<f32> {
    let view_dir = normalize(camera_position - world_position);
    var color = vec3<f32>(0.03) * surface.base_color.rgb * surface.occlusion;
    for (var i = 0u; i < light_buffer.count; i = i + 1u) {
        color = color + pbr_light(surface, light_buffer.lights[i], view_dir, world_position);
    }
    return color;
}
