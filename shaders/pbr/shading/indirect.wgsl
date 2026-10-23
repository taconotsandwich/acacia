// pbr/shading/indirect.wgsl - Ambient light on a PBR surface, shared by the
// deferred lighting pass and forward PBR. It reads the environment the
// lighting group (group 1) binds at 10-16; while `ibl_params.enabled` is 0
// the textures are placeholders and the ambient is a flat 0.03. The
// screen-space ambient occlusion at 17 is 1 while the frame has none.
#import "../brdf.wgsl"
#import "surface.wgsl"
#import "hair.wgsl"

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
// R32Float, 1 where unoccluded, at any fraction of the screen's size. Not
// every device filters it, so `screen_occlusion` filters it itself.
@group(1) @binding(17) var screen_occlusion_texture: texture_2d<f32>;

fn screen_occlusion_texel(texel: vec2<i32>, size: vec2<i32>) -> f32 {
    return textureLoad(screen_occlusion_texture, clamp(texel, vec2<i32>(0), size - 1), 0).r;
}

// The screen-space ambient occlusion at `uv`, the position on the screen
// with y down, bilinearly filtered.
fn screen_occlusion(uv: vec2<f32>) -> f32 {
    let size = vec2<i32>(textureDimensions(screen_occlusion_texture));
    let texel = uv * vec2<f32>(size) - 0.5;
    let base = vec2<i32>(floor(texel));
    let weight = texel - floor(texel);
    let top = mix(
        screen_occlusion_texel(base, size),
        screen_occlusion_texel(base + vec2<i32>(1, 0), size),
        weight.x,
    );
    let bottom = mix(
        screen_occlusion_texel(base + vec2<i32>(0, 1), size),
        screen_occlusion_texel(base + vec2<i32>(1, 1), size),
        weight.x,
    );
    return mix(top, bottom, weight.y);
}

fn shade_indirect(surface: PbrSurface, view_dir: vec3<f32>) -> vec3<f32> {
    if surface.model == SHADING_MODEL_HAIR {
        return shade_indirect_hair(surface, view_dir);
    }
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
        // explicit so the deferred pass can shade after a discard. An Eye's
        // iris gathers it along its own normal.
        let diffuse_irradiance = textureSampleLevel(
            ibl_irradiance,
            ibl_irradiance_sampler,
            surface_diffuse_normal(surface),
            0.0,
        ).rgb;
        let f_ibl = fresnel_schlick_color_f90(n_dot_v, f0, f90);
        let kd_ibl = (vec3<f32>(1.0) - f_ibl) * (1.0 - surface.metallic);
        let ibl_diffuse = kd_ibl * diffuse_irradiance * surface.base_color.rgb * reflected_diffuse;

        return (ibl_diffuse + ibl_specular) * surface.occlusion * ibl_params.intensity;
    }
    return vec3<f32>(0.03) * surface.base_color.rgb * surface.occlusion * reflected_diffuse;
}

// Strands scatter the ambient light that reaches the side of them facing
// the viewer through their own lobes, as if it all came from there. The
// irradiance cube and the flat 0.03 both hold irradiance over PI.
fn shade_indirect_hair(surface: PbrSurface, view_dir: vec3<f32>) -> vec3<f32> {
    let strand_normal = hair_normal(surface.aniso_t, view_dir);
    var irradiance = vec3<f32>(0.03);
    var intensity = 1.0;
    if ibl_params.enabled != 0u {
        irradiance = textureSampleLevel(
            ibl_irradiance,
            ibl_irradiance_sampler,
            strand_normal,
            0.0,
        ).rgb;
        intensity = ibl_params.intensity;
    }
    let scattered = hair_bsdf(surface, strand_normal, view_dir);
    return scattered * irradiance * PI * surface.occlusion * intensity;
}
