// pbr/shading/indirect.wgsl - Ambient light on a PBR surface, shared by the
// deferred lighting pass and forward PBR. It reads the environment the
// lighting group (group 1) binds at 10-16; while `ibl_params.enabled` is 0
// the textures are placeholders and the ambient is a flat 0.03.
#import "../brdf.wgsl"
#import "surface.wgsl"

struct IblParams {
    // (mip_count - 1) so the shader can avoid a divide.
    mip_max: f32,
    // Multiplier on the IBL contribution. Matches the skybox intensity
    // so an HDR env-map can ramp without clipping the diffuse path.
    intensity: f32,
    // 1 when the textures below are the scene's environment.
    enabled: u32,
    _pad: u32,
};

@group(1) @binding(10) var<uniform> ibl_params: IblParams;
// `ibl_prefilter` is a mip-mapped specular cube; each mip is the
// GGX-prefiltered convolution at a specific roughness. The shader picks
// the mip via `lod = roughness * (PREFILTER_MIP_COUNT - 1)`.
@group(1) @binding(11) var ibl_prefilter: texture_cube<f32>;
@group(1) @binding(12) var ibl_prefilter_sampler: sampler;
// `ibl_brdf_lut` is the 2D split-sum (scale, bias) LUT parameterised by
// `(NdotV, roughness)` -- the .rg channels are the split-sum factors,
// .ba are unused (the LUT is stored Rgba16Float because Rg16Float is
// not in the wgpu baseline storage format set).
@group(1) @binding(13) var ibl_brdf_lut: texture_2d<f32>;
@group(1) @binding(14) var ibl_brdf_lut_sampler: sampler;
// Cosine-convolved diffuse irradiance cube (stored as E/PI; sample in the
// surface normal direction). Built by `shaders/ibl/irradiance.wgsl`.
@group(1) @binding(15) var ibl_irradiance: texture_cube<f32>;
@group(1) @binding(16) var ibl_irradiance_sampler: sampler;

fn shade_indirect(surface: PbrSurface, view_dir: vec3<f32>) -> vec3<f32> {
    // The transmitted fraction of the dielectric diffuse is not reflected,
    // as in `shade_light`.
    let reflected_diffuse = 1.0 - surface.transmission;
    if ibl_params.enabled != 0u {
        // Image-based lighting via split-sum approximation:
        //
        //   L_specular ~= prefilter(R, roughness) * (F0 * scale + F90 * bias)
        //
        // where (scale, bias) come from the precomputed BRDF LUT keyed by
        // (NdotV, roughness). Replaces the flat 0.03 ambient when an IBL
        // environment is bound.
        let normal = surface.normal;
        let n_dot_v = max(dot(normal, view_dir), EPSILON);
        let f0 = surface_f0(surface);
        let f90 = surface_f90(surface);
        let reflect_dir = reflect(-view_dir, normal);
        let prefilter_lod = surface.roughness * ibl_params.mip_max;
        let prefilter_color = textureSampleLevel(
            ibl_prefilter,
            ibl_prefilter_sampler,
            reflect_dir,
            prefilter_lod,
        ).rgb;
        let brdf_lut_uv = vec2<f32>(n_dot_v, surface.roughness);
        let brdf = textureSampleLevel(
            ibl_brdf_lut,
            ibl_brdf_lut_sampler,
            brdf_lut_uv,
            0.0,
        ).rg;
        let ibl_specular = prefilter_color * (f0 * brdf.x + vec3<f32>(f90 * brdf.y));

        // Diffuse IBL: sample the cosine-convolved irradiance cube in the
        // surface normal direction. The cube already stores E/PI, so the
        // Lambertian outgoing radiance is just irradiance * albedo with the
        // energy-conserving (1 - F) factor. The cube has one mip; its level is
        // explicit so the deferred pass can shade after a discard.
        let diffuse_irradiance = textureSampleLevel(
            ibl_irradiance,
            ibl_irradiance_sampler,
            normal,
            0.0,
        ).rgb;
        let f_ibl = fresnel_schlick_color_f90(n_dot_v, f0, f90);
        let kd_ibl = (vec3<f32>(1.0) - f_ibl) * (1.0 - surface.metallic);
        let ibl_diffuse = kd_ibl * diffuse_irradiance * surface.base_color.rgb * reflected_diffuse;

        return (ibl_diffuse + ibl_specular) * surface.occlusion * ibl_params.intensity;
    }
    return vec3<f32>(0.03) * surface.base_color.rgb * surface.occlusion * reflected_diffuse;
}
