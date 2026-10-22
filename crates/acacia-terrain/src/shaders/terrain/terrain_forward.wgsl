#import "../light/data.wgsl"
#import "../pbr/surface.wgsl"
#import "../pbr/brdf.wgsl"
#import "../pbr/gbuffer_lighting.wgsl"
#import "../pbr/forward_lighting.wgsl"
#import "terrain_common.wgsl"
#import "terrain_vertex.wgsl"
#import "terrain_fragment.wgsl"

@group(3) @binding(0) var<storage, read> light_buffer: LightBuffer3D;

@fragment
fn fs_forward_main(in: VertexOutput) -> @location(0) vec4<f32> {
    let sampled = terrain_surface(in);
    var surface: PbrSurface;
    surface.base_color = sampled.albedo;
    surface.normal = normalize(sampled.normal.xyz);
    surface.metallic = clamp(sampled.metallic_roughness.x, 0.0, 1.0);
    surface.roughness = max(sampled.metallic_roughness.y, 0.04);
    surface.occlusion = sampled.normal.a;
    surface.clearcoat_normal = surface.normal;
    surface.specular_f0 = vec3<f32>(0.04);
    surface.specular_f90 = 1.0;
    let color = pbr_forward_lighting(surface, in.world_position, view.camera_world.xyz);
    // Light (in nits) takes the drawing camera's exposure, as mesh
    // forward lighting does.
    return vec4<f32>(color * frame.pre_exposure, surface.base_color.a);
}
