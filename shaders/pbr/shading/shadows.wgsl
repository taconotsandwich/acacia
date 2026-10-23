// pbr/shading/shadows.wgsl - How much of a light the shadow maps let reach
// a surface, for the deferred lighting pass and forward PBR. Variants
// without HAS_SHADOWS bind no shadow maps and see every light unshadowed.
#ifdef HAS_SHADOWS
#import "../lighting_shadows.wgsl"
#endif

// How much of `light` reaches `world_pos` past the shadow maps; 1 when the
// variant has none. `view_depth` picks the directional cascade.
fn shadow_map_visibility(light: GpuLight3D, world_pos: vec3<f32>, view_depth: f32, normal: vec3<f32>) -> f32 {
#ifdef HAS_SHADOWS
    let light_type = light.direction_type.w;
    if (light_type < 0.5) {
        if (light.spot_angles.z >= 0.0) {
            return sample_shadow(world_pos, view_depth, normal, light.shape.w);
        }
        return 1.0;
    }
    if (light_type > 1.5) {
        return sample_spot_shadow(world_pos, normal, light);
    }
    return sample_point_shadow(world_pos, normal, light);
#else
    return 1.0;
#endif
}

@group(1) @binding(19) var contact_shadow_mask: texture_2d<u32>;

fn shadow_visibility(light: GpuLight3D, world_pos: vec3<f32>, view_depth: f32, normal: vec3<f32>) -> f32 {
    let mapped = shadow_map_visibility(light, world_pos, view_depth, normal);
    if light.params.y >= 32u { return mapped; }
    let clip = camera.view_proj * vec4<f32>(world_pos, 1.0);
    if clip.w <= 0.0 { return mapped; }
    let uv = vec2<f32>(clip.x / clip.w * 0.5 + 0.5, 0.5 - clip.y / clip.w * 0.5);
    let size = vec2<i32>(textureDimensions(contact_shadow_mask));
    let texel = clamp(vec2<i32>(uv * vec2<f32>(size)), vec2<i32>(0), size - 1);
    let mask = textureLoad(contact_shadow_mask, texel, 0).x;
    return select(mapped, 0.0, (mask & (1u << light.params.y)) != 0u);
}
