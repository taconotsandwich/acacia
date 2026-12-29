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
        frame.layer_mask,
    );
    let view_dir = normalize(camera.camera_position - in.world_position);
    let light = add_pbr_lighting(
        shade_direct(surface, in.clip_position.xy, in.world_position, view_dir),
        shade_indirect(surface, view_dir, in.world_position, in.clip_position.xy),
    );
    let color = pbr_radiance(surface, light) * camera.pre_exposure;
    return vec4<f32>(min(color, vec3<f32>(HALF_MAX)), surface.base_color.a);
}
