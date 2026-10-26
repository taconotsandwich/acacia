#import "../brdf.wgsl"
#import "surface.wgsl"
#import "hair.wgsl"
#import "sky.wgsl"
#import "reflections.wgsl"
#import "probes.wgsl"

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
// `ibl_brdf_lut` is the 2D split-sum (scale, bias) LUT parameterised by
// `(NdotV, roughness)` -- the .rg channels are the split-sum factors,
// .ba are unused (the LUT is stored Rgba16Float because Rg16Float is
// not in the wgpu baseline storage format set).
@group(1) @binding(13) var ibl_brdf_lut: texture_2d<f32>;
@group(1) @binding(14) var ibl_brdf_lut_sampler: sampler;
// R32Float, 1 where unoccluded, at any fraction of the screen's size. Not
// every device filters it, so `screen_occlusion` filters it itself.
@group(1) @binding(17) var screen_occlusion_texture: texture_2d<f32>;
#ifdef HAS_SSR
@group(1) @binding(24) var screen_reflections_texture: texture_2d<f32>;
#endif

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

fn shade_indirect(surface: PbrSurface, view_dir: vec3<f32>, world_position: vec3<f32>, frag_xy: vec2<f32>) -> PbrLighting {
    if surface.model == SHADING_MODEL_HAIR {
        let strand_normal = hair_normal(surface.aniso_t, view_dir);
        let sharp = hair_bsdf(surface, strand_normal, view_dir)
            * baked_diffuse_irradiance(world_position, strand_normal, sky_diffuse_irradiance(strand_normal)) * PI * surface.occlusion;
        return PbrLighting(vec3<f32>(0.0), sharp);
    }
    let n_dot_v = max(dot(surface.normal, view_dir), EPSILON);
    let f0 = surface_f0(surface);
    let f90 = surface_f90(surface);
    let fresnel = fresnel_schlick_color_f90(n_dot_v, f0, f90);
    let diffuse = (vec3<f32>(1.0) - fresnel) * (1.0 - surface.metallic)
        * baked_diffuse_irradiance(world_position, surface_diffuse_normal(surface), sky_diffuse_irradiance(surface_diffuse_normal(surface)))
        * (1.0 - surface.transmission);
    var specular = vec3<f32>(0.0);
    if ibl_params.enabled != 0u {
        var radiance = reflection_radiance(world_position, reflect(-view_dir, surface.normal), surface.roughness * ibl_params.mip_max, frag_xy);
#ifdef HAS_SSR
        let size = vec2<i32>(textureDimensions(screen_reflections_texture));
        let texel = clamp(vec2<i32>(frag_xy), vec2<i32>(0), size - vec2<i32>(1));
        let screen = textureLoad(screen_reflections_texture, texel, 0);
        let confidence = clamp(screen.a, 0.0, 1.0);
        if confidence > 0.0 && camera.pre_exposure > 0.0 {
            radiance = mix(radiance, screen.rgb / camera.pre_exposure, confidence);
        }
#endif
        let brdf = textureSampleLevel(
            ibl_brdf_lut, ibl_brdf_lut_sampler,
            vec2<f32>(n_dot_v, surface.roughness), 0.0,
        ).rg;
        specular = radiance * (f0 * brdf.x + vec3<f32>(f90 * brdf.y));
    }
    return PbrLighting(diffuse * surface.occlusion, specular * surface.occlusion, vec3<f32>(0.0));
}
