#import "../sky/rotation.wgsl"

// skybox/skybox.wgsl - Cubemap skybox rendering

#import "../common/constants.wgsl"
#import "../common/uniforms.wgsl"
#import "../common/view_ray.wgsl"

struct SkyboxParams {
    intensity: f32,
    rotation_sin: f32,
    rotation_cos: f32,
    _pad2: f32,
};

@group(1) @binding(0) var skybox_texture: texture_cube<f32>;
@group(1) @binding(1) var skybox_sampler: sampler;
@group(1) @binding(2) var<uniform> params: SkyboxParams;

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    // The world direction through the pixel. Left unnormalised, it
    // interpolates across the screen exactly.
    @location(0) world_dir: vec3<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) idx: u32) -> VertexOutput {
    // Fullscreen triangle covering the entire viewport
    let x = f32(i32(idx & 1u) * 4 - 1);
    let y = f32(i32(idx & 2u) * 2 - 1);

    var out: VertexOutput;
    // Output at depth 1.0 so skybox renders behind all geometry
    out.clip_position = vec4<f32>(x, y, 1.0, 1.0);
    out.world_dir = view_ray(vec2<f32>(x, y), camera.proj, camera.view);
    return out;
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    let color = textureSample(skybox_texture, skybox_sampler, environment_sample_direction(in.world_dir, params.rotation_sin, params.rotation_cos));
    // A face texel of one stands for the sky's luminance in cd/m², and `hdr`
    // holds cd/m² × pre_exposure. Capped at what a half-float target stores,
    // so a sky too bright for the camera's exposure stays finite.
    let luminance = color.rgb * params.intensity * camera.pre_exposure;
    return vec4<f32>(min(luminance, vec3<f32>(HALF_MAX)), 1.0);
}
