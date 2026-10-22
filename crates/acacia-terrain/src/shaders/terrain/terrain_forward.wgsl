#import "../light/data.wgsl"
#import "../pbr/shading/direct.wgsl"
#import "../pbr/shading/indirect.wgsl"
#import "terrain_common.wgsl"
#import "terrain_vertex.wgsl"
#import "terrain_fragment.wgsl"

@group(3) @binding(0) var<storage, read> light_buffer: LightBuffer3D;

@fragment
fn fs_forward_main(in: VertexOutput) -> @location(0) vec4<f32> {
    let sampled = terrain_surface(in);
    let surface = pbr_surface_base(
        sampled.albedo,
        normalize(sampled.normal.xyz),
        clamp(sampled.metallic_roughness.x, 0.0, 1.0),
        max(sampled.metallic_roughness.y, 0.04),
        sampled.normal.a,
        vec3<f32>(0.0),
    );
    let view_dir = normalize(view.camera_world.xyz - in.world_position);
    let color = shade_indirect(surface, view_dir)
        + shade_direct(surface, in.world_position, view_dir);
    // Light (in nits) takes the drawing camera's exposure, as mesh
    // forward lighting does.
    return vec4<f32>(color * frame.pre_exposure, surface.base_color.a);
}
