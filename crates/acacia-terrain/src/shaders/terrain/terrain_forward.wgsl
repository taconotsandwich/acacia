#import "../common/uniforms.wgsl"
#import "../light/types.wgsl"
#import "../pbr/shading/direct.wgsl"
#import "../pbr/shading/indirect.wgsl"
#import "terrain_common.wgsl"
#import "terrain_vertex.wgsl"
#import "terrain_fragment.wgsl"

@fragment
fn fs_forward_main(in: VertexOutput) -> @location(0) vec4<f32> {
    let sampled = terrain_surface(in);
    let surface = pbr_surface_base(
        vec4<f32>(sampled.albedo.rgb, 1.0),
        normalize(sampled.normal.xyz),
        clamp(sampled.metallic_roughness.x, 0.0, 1.0),
        max(sampled.metallic_roughness.y, 0.04),
        sampled.normal.a,
        vec3<f32>(0.0),
        0.04,
    );
    let view_dir = normalize(view.camera_world.xyz - in.world_position);
    // Terrain binds its own light buffer rather than the lighting group,
    // so it takes every direct light unshadowed.
    var color = vec3<f32>(0.0);
    for (var i = 0u; i < light_buffer.count; i = i + 1u) {
        color = color + pbr_radiance(surface, shade_light(surface, light_buffer.lights[i], in.world_position, 0.0, view_dir, no_diffusion_profile()));
    }
    // Light (in nits) takes the drawing camera's exposure, as mesh
    // forward lighting does.
    return vec4<f32>(
        min(color * frame.pre_exposure, vec3<f32>(HALF_MAX)),
        surface.base_color.a,
    );
    let color = pbr_radiance(surface, light) * camera.pre_exposure;
    return vec4<f32>(min(color, vec3<f32>(HALF_MAX)), surface.base_color.a);
}
