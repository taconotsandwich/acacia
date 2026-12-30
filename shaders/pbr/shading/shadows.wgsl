// pbr/shading/shadows.wgsl - How much of a light the shadow maps let reach
// a surface, for the deferred lighting pass and forward PBR. Variants
// without HAS_SHADOWS bind no shadow maps and see every light unshadowed.
#ifdef HAS_SHADOWS
#import "../lighting_shadows.wgsl"
#endif

// How much of `light` reaches `world_pos` past the shadow maps; 1 when the
// variant has none. `view_depth` picks the directional cascade.
fn shadow_visibility(light: GpuLight3D, world_pos: vec3<f32>, view_depth: f32, normal: vec3<f32>) -> f32 {
#ifdef HAS_SHADOWS
    let light_type = light.direction_type.w;
    if (light_type < 0.5) {
        if (light.spot_angles.z >= 0.0) {
            return sample_shadow(world_pos, view_depth, normal, light.shape.w);
        }
        return 1.0;
    }
    if (light_type > 1.5 && light_type < 2.5) {
        return sample_spot_shadow(world_pos, normal, light);
    }
    return sample_point_shadow(world_pos, normal, light);
#else
    return 1.0;
#endif
}
