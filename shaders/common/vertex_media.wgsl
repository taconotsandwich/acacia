// The volumes already hold pre-exposed light. Only the vertex entry samples
// them, leaving the forward fragment texture budget unchanged.
#import "aerial.wgsl"
#import "froxel.wgsl"
@group(0) @binding(4) var vertex_aerial_luminance: texture_3d<f32>;
@group(0) @binding(5) var vertex_aerial_transmittance: texture_3d<f32>;
@group(0) @binding(6) var vertex_fog: texture_3d<f32>;
@group(0) @binding(7) var vertex_media_sampler: sampler;

fn vertex_transport(clip: vec4<f32>, world: vec3<f32>) -> AerialTransport {
    let uv = ndc_to_uv(clip.xy / max(clip.w, 0.00001));
    let depth = max(-(camera.view * vec4<f32>(world, 1.0)).z, 0.0);
    let aerial = sample_aerial(vertex_aerial_luminance, vertex_aerial_transmittance,
        vertex_media_sampler, uv, depth, camera.far);
    let fog = sample_fog(vertex_fog, vertex_media_sampler, uv, depth, camera.near, camera.far);
    return compose_fog_aerial(aerial, fog);
}
