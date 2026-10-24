// pbr/shading/surface.wgsl - The PBR surface the deferred lighting pass and
// forward PBR shade, with its extension lobe slots.

// The shading models, as `PbrSurface::model` and the material's
// `shading_model` hold them.
const SHADING_MODEL_STANDARD: u32 = 0u;
const SHADING_MODEL_HAIR: u32 = 1u;
const SHADING_MODEL_EYE: u32 = 2u;

struct PbrSurface {
    base_color: vec4<f32>,
    normal:     vec3<f32>,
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
) -> PbrSurface {
    return PbrSurface(
        base_color,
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

// The flat ambient a surface reflects while no environment is bound. The
// transmitted fraction of the dielectric diffuse is not reflected.
fn flat_ambient(surface: PbrSurface) -> PbrLighting {
    return PbrLighting(vec3<f32>(0.03) * surface.occlusion
        * (1.0 - surface.transmission), vec3<f32>(0.0));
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
};

fn no_pbr_lighting() -> PbrLighting {
    return PbrLighting(vec3<f32>(0.0), vec3<f32>(0.0));
}

fn add_pbr_lighting(a: PbrLighting, b: PbrLighting) -> PbrLighting {
    return PbrLighting(a.diffuse_irradiance + b.diffuse_irradiance, a.specular + b.specular);
}

fn scale_pbr_lighting(light: PbrLighting, scale: f32) -> PbrLighting {
    return PbrLighting(light.diffuse_irradiance * scale, light.specular * scale);
}

fn pbr_radiance(surface: PbrSurface, light: PbrLighting) -> vec3<f32> {
    return light.diffuse_irradiance * surface.base_color.rgb + light.specular;
}
