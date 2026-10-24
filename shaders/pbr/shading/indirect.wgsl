#import "../brdf.wgsl"
#import "surface.wgsl"
#import "hair.wgsl"
#import "sky.wgsl"

struct IblParams {
    // (mip_count - 1) so the shader can avoid a divide.
    mip_max: f32,
    // 1 when the textures below are the scene's environment.
    enabled: u32,
    _pad0: u32,
    _pad1: u32,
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

fn shade_indirect(surface: PbrSurface, view_dir: vec3<f32>) -> PbrLighting {
    if surface.model == SHADING_MODEL_HAIR {
        let strand_normal = hair_normal(surface.aniso_t, view_dir);
        return hair_bsdf(surface, strand_normal, view_dir)
            * sky_diffuse_irradiance(strand_normal) * PI * surface.occlusion;
    }
    let n_dot_v = max(dot(surface.normal, view_dir), EPSILON);
    let f0 = surface_f0(surface);
    let f90 = surface_f90(surface);
    let fresnel = fresnel_schlick_color_f90(n_dot_v, f0, f90);
    let diffuse = (vec3<f32>(1.0) - fresnel) * (1.0 - surface.metallic)
        * sky_diffuse_irradiance(surface_diffuse_normal(surface))
        * surface.base_color.rgb * (1.0 - surface.transmission);
    var specular = vec3<f32>(0.0);
    if ibl_params.enabled != 0u {
        let radiance = textureSampleLevel(
            ibl_prefilter, ibl_prefilter_sampler,
            reflect(-view_dir, surface.normal),
            surface.roughness * ibl_params.mip_max,
        ).rgb;
        let brdf = textureSampleLevel(
            ibl_brdf_lut, ibl_brdf_lut_sampler,
            vec2<f32>(n_dot_v, surface.roughness), 0.0,
        ).rg;
        specular = radiance * (f0 * brdf.x + vec3<f32>(f90 * brdf.y));
    }
    return (diffuse + specular) * surface.occlusion;
}
