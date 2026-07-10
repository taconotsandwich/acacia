// pbr/brdf.wgsl - Cook-Torrance BRDF functions for PBR lighting
#import "../common/math.wgsl"

fn distribution_ggx(n_dot_h: f32, roughness: f32) -> f32 {
    let a = roughness * roughness;
    let a2 = a * a;
    let denom = n_dot_h * n_dot_h * (a2 - 1.0) + 1.0;
    return a2 / (PI * max(denom * denom, EPSILON));
}

fn fresnel_schlick(cos_theta: f32, f0: vec3<f32>) -> vec3<f32> {
    return f0 + (vec3<f32>(1.0) - f0) * pow(saturate(1.0 - cos_theta), 5.0);
}

fn geometry_smith(n_dot_v: f32, n_dot_l: f32, roughness: f32) -> f32 {
    let r = roughness + 1.0;
    let k = (r * r) / 8.0;
    let ggx_v = n_dot_v / max(n_dot_v * (1.0 - k) + k, EPSILON);
    let ggx_l = n_dot_l / max(n_dot_l * (1.0 - k) + k, EPSILON);
    return ggx_v * ggx_l;
}

// Scalar Schlick Fresnel with an explicit f90, used by the clearcoat lobe
// (f0 = 0.04, f90 = 1.0 for a dielectric coat at IOR 1.5).
fn fresnel_schlick_f90(cos_theta: f32, f0: f32, f90: f32) -> f32 {
    return f0 + (f90 - f0) * pow(saturate(1.0 - cos_theta), 5.0);
}

// Color Schlick Fresnel with an explicit scalar f90. Used by the specular
// lobe (KHR_materials_specular), where the specular strength scales both the
// F0 tint and the grazing reflectance. At f90 = 1.0 this is exactly
// `fresnel_schlick`, so materials without the specular lobe are unchanged.
fn fresnel_schlick_color_f90(cos_theta: f32, f0: vec3<f32>, f90: f32) -> vec3<f32> {
    return f0 + (vec3<f32>(f90) - f0) * pow(saturate(1.0 - cos_theta), 5.0);
}

// Normal-incidence dielectric reflectance from the index of refraction
// (KHR_materials_ior): F0 = ((ior - 1) / (ior + 1))^2. The glTF-neutral
// ior of 1.5 yields the familiar 0.04.
fn f0_from_ior(ior: f32) -> f32 {
    let r = (ior - 1.0) / (ior + 1.0);
    return r * r;
}

// Beer-Lambert volume transmittance (KHR_materials_volume): light traveling
// `attenuation_distance` through the medium is tinted to `attenuation_color`,
// so the absorption coefficient is sigma = -ln(color) / distance and the
// transmittance over `path_length` is exp(-sigma * path_length). An
// attenuation distance of 0.0 is this engine's serialized form of the spec's
// +infinity default: no absorption. The color floor keeps ln() finite for
// authored pure-black channels (which then absorb essentially everything).
fn beer_lambert(attenuation_color: vec3<f32>, attenuation_distance: f32, path_length: f32) -> vec3<f32> {
    if (attenuation_distance <= 0.0) {
        return vec3<f32>(1.0);
    }
    let sigma = -log(max(attenuation_color, vec3<f32>(1e-4))) / attenuation_distance;
    return exp(-sigma * path_length);
}

// Kelemen visibility term for the clearcoat specular lobe (Filament). A cheap
// approximation to the Smith height-correlated visibility, valid because the
// coat is a thin smooth dielectric.
fn v_kelemen(l_dot_h: f32) -> f32 {
    return 0.25 / max(l_dot_h * l_dot_h, EPSILON);
}

// Charlie distribution for the sheen lobe (Estevez & Kulla, "Production
// Friendly Microfacet Sheen BRDF"; the model Filament and glTF
// KHR_materials_sheen use). A broad retroreflective grazing lobe suited to
// cloth and fabric. `roughness` is used directly (NOT squared into an alpha
// like GGX). The sin^2 floor (2^-7) keeps pow() finite at grazing incidence.
fn d_charlie(n_dot_h: f32, roughness: f32) -> f32 {
    let inv_alpha = 1.0 / max(roughness, 1e-3);
    let cos2h = n_dot_h * n_dot_h;
    let sin2h = max(1.0 - cos2h, 0.0078125);
    return (2.0 + inv_alpha) * pow(sin2h, inv_alpha * 0.5) / (2.0 * PI);
}

// Ashikhmin visibility term for the sheen lobe ("Distribution-based BRDFs",
// Ashikhmin & Premoze; used by Filament for cloth). Cheap and unbounded as the
// denominator approaches zero, so it is floored by EPSILON here.
fn v_ashikhmin(n_dot_v: f32, n_dot_l: f32) -> f32 {
    return 1.0 / max(4.0 * (n_dot_l + n_dot_v - n_dot_l * n_dot_v), EPSILON);
}

// Cheap analytic stand-in for the Charlie-sheen directional albedo
// E(NoV, roughness) that the KHR reference reads from a precomputed DFG LUT
// (which this forward path deliberately cuts, per the model-import campaign
// plan). The Charlie lobe reflects most strongly at grazing incidence and its
// total reflectance grows with sheen roughness, so E is modelled as a
// roughness-scaled Schlick grazing term with a small constant floor:
//
//     E ~= roughness * (0.20 + 0.80 * (1 - NoV)^3)
//
// bounded to [0,1]. It drives the albedo scaling that dims the base layer where
// the sheen rim brightens, keeping the layered material roughly energy-
// conserving in a couple of ALU ops. This is a heuristic fit, not a tabulated
// one.
fn sheen_directional_albedo(n_dot_v: f32, roughness: f32) -> f32 {
    let grazing = pow(saturate(1.0 - n_dot_v), 3.0);
    return saturate(roughness * (0.20 + 0.80 * grazing));
}
