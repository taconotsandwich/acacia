// pbr/lighting.wgsl - Deferred lighting pass: rebuilds each pixel's PBR
// surface from the G-buffer and shades it through pbr/shading, as forward
// PBR does.
#import "../common/math.wgsl"
#import "../public/render/camera.wgsl"
#import "../common/screen_uv.wgsl"
#import "brdf.wgsl"
#import "../fullscreen.wgsl"

// GBuffer textures - group 0. The depth is the single-sampled depth
// buffer: under multisampling, its resolve (each pixel's nearest sample).
@group(0) @binding(0) var gbuffer_albedo: texture_2d<f32>;
@group(0) @binding(1) var gbuffer_normal: texture_2d<f32>;
@group(0) @binding(2) var gbuffer_metallic_roughness: texture_2d<f32>;
@group(0) @binding(3) var gbuffer_emissive: texture_2d<f32>;
@group(0) @binding(4) var gbuffer_sampler: sampler;
@group(0) @binding(5) var gbuffer_depth: texture_depth_2d;

// Camera uniforms - group 1, because the G-buffer occupies group 0. The
// block is the shared declaration; only the binding differs from
// common/uniforms.wgsl.
@group(1) @binding(0)
var<uniform> camera: AcaciaCameraUniforms;

// Lights share group 1 with the camera, at binding 1.
struct GpuLight3D {
    position_range:  vec4<f32>,
    direction_type:  vec4<f32>,
    color_intensity: vec4<f32>,
    spot_angles:     vec4<f32>,
    shape:           vec4<f32>,
    params:          vec4<u32>,
};

struct LightBuffer3D {
    count: u32,
    _pad0: u32,
    _pad1: u32,
    _pad2: u32,
    lights: array<GpuLight3D, 256>,
};

@group(1) @binding(1)
var<storage, read> light_buffer: LightBuffer3D;

// Optional: SSAO ambient occlusion - G-buffer inputs
#ifdef HAS_SSAO
@group(0) @binding(6) var ao_texture: texture_2d<f32>;
@group(0) @binding(7) var ao_sampler: sampler;
#endif

// Optional: Volumetric lighting - G-buffer inputs
#ifdef HAS_VOLUMETRICS
@group(0) @binding(8) var volumetric_texture: texture_2d<f32>;
@group(0) @binding(9) var volumetric_sampler: sampler;
#endif

// Optional: Image-based lighting (IBL) - group 3
//
// `ibl_prefilter` is a mip-mapped specular cube; each mip is the
// GGX-prefiltered convolution at a specific roughness. The shader picks
// the mip via `lod = roughness * (PREFILTER_MIP_COUNT - 1)`.
//
// `ibl_brdf_lut` is the 2D split-sum (scale, bias) LUT parameterised by
// `(NdotV, roughness)` -- the .rg channels are the split-sum factors,
// .ba are unused (the LUT is stored Rgba16Float because Rg16Float is
// not in the wgpu baseline storage format set).
#ifdef HAS_IBL
struct IblParams {
    // (mip_count - 1) so the shader can avoid a divide.
    mip_max: f32,
    // Multiplier on the IBL contribution. Matches the skybox intensity
    // so an HDR env-map can ramp without clipping the diffuse path.
    intensity: f32,
    _pad0: f32,
    _pad1: f32,
};

@group(3) @binding(0) var ibl_prefilter: texture_cube<f32>;
@group(3) @binding(1) var ibl_prefilter_sampler: sampler;
@group(3) @binding(2) var ibl_brdf_lut: texture_2d<f32>;
@group(3) @binding(3) var ibl_brdf_lut_sampler: sampler;
@group(3) @binding(4) var<uniform> ibl_params: IblParams;
// Cosine-convolved diffuse irradiance cube (stored as E/PI; sample in the
// surface normal direction). Built by `shaders/ibl/irradiance.wgsl`.
@group(3) @binding(5) var ibl_irradiance: texture_cube<f32>;
@group(3) @binding(6) var ibl_irradiance_sampler: sampler;
#endif

#import "shading/direct.wgsl"
#import "shading/indirect.wgsl"

fn reconstruct_world_position(uv: vec2<f32>, depth: f32, inv_vp: mat4x4<f32>) -> vec3<f32> {
    let ndc = vec4<f32>(uv_to_ndc(uv), depth, 1.0);
    let world = inv_vp * ndc;
    return world.xyz / world.w;
}

@fragment
fn fs_main(in: FullscreenOutput) -> @location(0) vec4<f32> {
    let depth = textureLoad(gbuffer_depth, vec2<i32>(in.position.xy), 0);
    let albedo = textureSample(gbuffer_albedo, gbuffer_sampler, in.uv).rgb;
    let normal_sample = textureSample(gbuffer_normal, gbuffer_sampler, in.uv);
    let mr = textureSample(gbuffer_metallic_roughness, gbuffer_sampler, in.uv).rg;
    let emissive_sample = textureSample(gbuffer_emissive, gbuffer_sampler, in.uv);
    // The far plane holds no surface, and `hdr` keeps the clear there. A
    // multisampled pass also depth tests the triangle against each sample,
    // so its edges keep the clear where their samples saw none. Nothing
    // after this needs derivatives, which a discard makes non-uniform.
    if depth >= 1.0 {
        discard;
    }
    // The G-buffer stores no extension lobes, so they rest.
    let surface = pbr_surface_base(
        vec4<f32>(albedo, 1.0),
        normalize(normal_sample.rgb),
        mr.r,
        max(mr.g, 0.04),
        normal_sample.a,
        emissive_sample.rgb,
    );

    let world_pos = reconstruct_world_position(in.uv, depth, camera.inv_view_proj);
    let view_dir = normalize(camera.camera_position - world_pos);

    var ambient = shade_indirect(surface, view_dir);
#ifdef HAS_SSAO
    let ao = textureSampleLevel(ao_texture, ao_sampler, in.uv, 0.0).r;
    ambient = ambient * ao;
#endif

    // `hdr` holds cd/m² × pre_exposure: direct and probe light take the
    // camera's exposure here, while the G-buffer already holds emissive in
    // nits × pre_exposure.
    let direct = shade_direct(surface, world_pos, view_dir);
    var color = ambient + direct + surface.emissive * camera.inv_exposure;

#ifdef HAS_VOLUMETRICS
    let vol = textureSampleLevel(volumetric_texture, volumetric_sampler, in.uv, 0.0);

    // Inscattered light is additive, transmittance is multiplicative
    color = color * (1.0 - vol.a) + vol.rgb;
#endif

    return vec4<f32>(color, 1.0);
}
