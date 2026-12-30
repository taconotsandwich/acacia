// pbr/shading/surface.wgsl - The PBR surface the deferred lighting pass and
// forward PBR shade, with its extension lobe slots.

#import "../../common/gbuffer_header.wgsl"

struct PbrSurface {
    base_color: vec4<f32>,
    normal:     vec3<f32>,
    geo_normal: vec3<f32>,
    metallic:   f32,
    roughness:  f32,
    occlusion:  f32,
    emissive:   vec3<f32>,
    // Clearcoat lobe. `clearcoat` is the coat strength (0 = no coat, which
    // leaves these at rest). `clearcoat_normal` defaults to the geometric
    // normal and is only perturbed by an authored coat normal map.
    clearcoat:           f32,
    clearcoat_roughness: f32,
    clearcoat_normal:    vec3<f32>,
    // Sheen lobe. `sheen_color` is the sheen tint (black = no sheen, which
    // leaves these at rest). `sheen_roughness` controls the Charlie lobe
    // width.
    sheen_color:         vec3<f32>,
    sheen_roughness:     f32,
    // Specular lobe (KHR_materials_specular + KHR_materials_ior).
    // `specular_f0` is the final dielectric normal-incidence reflectance
    // (ior-derived F0 * specular color * strength) and `specular_f90` the
    // grazing reflectance (the specular strength). Without the lobe they are
    // the ior-derived F0, 0.04 at the default ior, and 1.0.
    specular_f0:         vec3<f32>,
    specular_f90:        f32,
    // Transmission + volume (KHR_materials_transmission / _volume).
    // `transmission` is the transmitted fraction of the dielectric diffuse
    // component; `thickness` the volume depth in world units under the
    // fragment. Both rest at 0.0 (opaque, thin-walled).
    transmission:        f32,
    thickness:           f32,
    // Anisotropy (KHR_materials_anisotropy). `anisotropy` is the signed
    // strength in [-1, 1] (0 = isotropic, so the standard path is
    // unchanged). `aniso_t` is the world-space anisotropy tangent direction,
    // already rotated and Gram-Schmidt orthogonalized against the shading
    // normal; it rests at (0,0,0) when the frame is isotropic or degenerate.
    anisotropy:          f32,
    aniso_t:             vec3<f32>,
    // The shading model. A Hair surface is strands running along
    // `aniso_t`, shaded by pbr/shading/hair.wgsl from the three strand
    // parameters below; its extension lobes rest and its normal is not
    // read. A Standard surface does not read the strand parameters.
    model:               u32,
    hair_specular:       f32,
    hair_shift:          f32,
    hair_scatter:        f32,
    // An Eye surface is a cornea over an iris: `normal` is the cornea's,
    // which reflects, and where `iris_mask` is set the diffuse light
    // reaches the iris along `clearcoat_normal`, its coat lobe at rest.
    iris_mask:           f32,
    subsurface_profile:  u32,
    subsurface_mask:     f32,
    gi_index:            u32,
    lightmap_uv:         vec2<f32>,
    layer_mask:          u32,
    receive_shadows:     u32,
};

// A Standard surface with every extension lobe at rest: no coat (its
// normal is the base normal), no sheen, an untinted dielectric reflectance
// of `dielectric_f0` with F90 at 1, no transmission and no anisotropy. The
// deferred pass rebuilds its surfaces this way, then adds the shading model
// and the one extension its G-buffer slab holds.
fn pbr_surface_base(
    base_color: vec4<f32>,
    normal: vec3<f32>,
    metallic: f32,
    roughness: f32,
    occlusion: f32,
    emissive: vec3<f32>,
    dielectric_f0: f32,
    layer_mask: u32,
) -> PbrSurface {
    return PbrSurface(
        base_color,
        normal,
        normal,
        metallic,
        roughness,
        occlusion,
        emissive,
        0.0,
        0.0,
        normal,
        vec3<f32>(0.0),
        0.0,
        vec3<f32>(dielectric_f0),
        1.0,
        0.0,
        0.0,
        0.0,
        vec3<f32>(0.0),
        SHADING_MODEL_STANDARD,
        0.0,
        0.0,
        0.0,
        0.0,
        0u,
        0.0,
        0u,
        vec2<f32>(0.0),
        layer_mask,
        1u,
    );
}

// The normal the diffuse light of `surface` reaches it along: an Eye's iris
// normal where its mask is set, its normal everywhere else.
fn surface_diffuse_normal(surface: PbrSurface) -> vec3<f32> {
    if surface.model != SHADING_MODEL_EYE {
        return surface.normal;
    }
    let blended = mix(surface.normal, surface.clearcoat_normal, surface.iris_mask);
    if dot(blended, blended) < 1e-8 {
        return surface.normal;
    }
    return normalize(blended);
}

// Normal-incidence reflectance: the dielectric specular lobe, tinted toward
// the base color as the surface turns metallic. Without the specular lobe
// this is the classic mix(0.04, base, metallic).
fn surface_f0(surface: PbrSurface) -> vec3<f32> {
    return mix(surface.specular_f0, surface.base_color.rgb, surface.metallic);
}

// Grazing reflectance: the specular lobe strength, reaching 1 for metals.
// Without the specular lobe this is exactly 1.
fn surface_f90(surface: PbrSurface) -> f32 {
    return surface.specular_f90 + (1.0 - surface.specular_f90) * surface.metallic;
}

// Diffuse irradiance holds E/PI weighted by the diffuse BRDF, before
// albedo; specular holds reflected radiance. Both remain scene-referred.
struct PbrLighting {
    diffuse_irradiance: vec3<f32>,
    specular: vec3<f32>,
    // Thin per-light E/PI after eligibility, before albedo; stays sharp.
    transmitted_irradiance: vec3<f32>,
};

fn no_pbr_lighting() -> PbrLighting {
    return PbrLighting(vec3<f32>(0.0), vec3<f32>(0.0), vec3<f32>(0.0));
}

fn add_pbr_lighting(a: PbrLighting, b: PbrLighting) -> PbrLighting {
    return PbrLighting(a.diffuse_irradiance + b.diffuse_irradiance, a.specular + b.specular,
        a.transmitted_irradiance + b.transmitted_irradiance);
}

fn scale_pbr_lighting(light: PbrLighting, scale: f32) -> PbrLighting {
    return PbrLighting(light.diffuse_irradiance * scale, light.specular * scale, light.transmitted_irradiance * scale);
}

fn pbr_radiance(surface: PbrSurface, light: PbrLighting) -> vec3<f32> {
    let reflected = light.diffuse_irradiance * surface.base_color.rgb + light.specular;
    if all(light.transmitted_irradiance == vec3<f32>(0.0)) { return reflected; }
    return reflected + light.transmitted_irradiance * surface.base_color.rgb;
}


fn surface_subsurface_mask(surface: PbrSurface) -> f32 {
    if surface.subsurface_profile == 0u || surface.model == SHADING_MODEL_HAIR || surface.metallic >= 1.0 {
        return 0.0;
    }
    let sclera = select(1.0, 1.0 - surface.iris_mask, surface.model == SHADING_MODEL_EYE);
    return clamp(surface.subsurface_mask * sclera, 0.0, 1.0);
}
