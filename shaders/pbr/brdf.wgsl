// pbr/brdf.wgsl - Cook-Torrance BRDF functions for PBR lighting
#import "../common/math.wgsl"

fn distribution_ggx_alpha(n_dot_h: f32, sin2_h: f32, a: f32) -> f32 {
    let a2 = a * a;
    let cos_h = clamp(n_dot_h, 0.0, 1.0);
    let cos2 = cos_h * cos_h;
    // Keep the small angular term and a2 without subtracting from 1.
    // EPSILON would flatten every peak below roughness 0.18; this floor
    // guards the singular limit at zero roughness.
    let denom = sin2_h + a2 * cos2;
    return a2 / (PI * max(denom * denom, 1e-30));
}

fn distribution_ggx(n_dot_h: f32, sin2_h: f32, roughness: f32) -> f32 {
    return distribution_ggx_alpha(n_dot_h, sin2_h, roughness * roughness);
}

fn distribution_ggx_isotropic(n_dot_h: f32, alpha: f32) -> f32 {
    let alpha2 = alpha * alpha;
    let denominator = n_dot_h * n_dot_h * (alpha2 - 1.0) + 1.0;
    return alpha2 / (PI * max(denominator * denominator, 1e-30));
}

// Height-correlated Smith visibility, with the 1 / (4 NoV NoL) folded in.
fn visibility_smith_ggx_correlated_alpha(n_dot_v: f32, n_dot_l: f32, alpha: f32) -> f32 {
    let alpha2 = alpha * alpha;
    let view = n_dot_l * sqrt(n_dot_v * n_dot_v * (1.0 - alpha2) + alpha2);
    let light = n_dot_v * sqrt(n_dot_l * n_dot_l * (1.0 - alpha2) + alpha2);
    return 0.5 / max(view + light, EPSILON);
}

// GGX averaged over the directions a round light source fills, for a
// source whose angular radius has sine `source_sin` (0 for a point, which
// gives `distribution_ggx`). The half vector then sweeps a cone of radius
// about t = source_sin / (2 sqrt(VoH)), which covers a disc of GGX slopes
// of area pi t^2 / NoH^3 around the centre half vector's slope, whose
// squared length is c2. Near the horizon a disc of that area would reach
// past the normal, so its radius stops at the slope of the cone's edge
// nearest the normal, tan(theta_h - t), which puts it at most
// t / (NoH (NoH + t sin(theta_h))). GGX's slope distribution
// a2 / (pi (a2 + |m|^2)^2) is the form factor kernel of a point at height
// alpha above the slope plane, so its integral over the disc, squared
// radius r2, is the point-to-disc form factor (1 - x / q) / 2, with
// x = c2 + a2 - r2 and q = sqrt(x^2 + 4 r2 a2). Over the disc's area and
// NoH^4 that is the average D. Each branch keeps clear of cancellation.
fn distribution_ggx_source(
    normal: vec3<f32>,
    half_vec: vec3<f32>,
    v_dot_h: f32,
    roughness: f32,
    source_sin: f32,
) -> f32 {
    let n_dot_h = clamp(dot(normal, half_vec), 0.0, 1.0);
    // A normalized half vector can round NoH one ulp below 1 at the peak.
    // The cross product preserves sin²(theta) there, where 1 - NoH² loses it.
    let cross_nh = cross(normal, half_vec);
    let sin2 = dot(cross_nh, cross_nh);
    if (source_sin <= 0.0) {
        return distribution_ggx(n_dot_h, sin2, roughness);
    }
    let a = roughness * roughness;
    let a2 = a * a;
    let cos_h = clamp(n_dot_h, 1e-4, 1.0);
    let cos2 = cos_h * cos_h;
    let cos4 = cos2 * cos2;
    let c2 = sin2 / cos2;
    let t = source_sin / (2.0 * sqrt(max(v_dot_h, 1e-4)));
    let edge = cos_h + t * sqrt(sin2);
    let r2 = t * t / (cos2 * max(cos_h, edge * edge));
    let x = c2 + a2 - r2;
    let q = sqrt(x * x + 4.0 * r2 * a2);
    if (x >= 0.0) {
        // q - x = 4 r2 a2 / (q + x); the floor only meets a2 = 0.
        return 2.0 * a2 / (PI * cos4 * max(q * (q + x), 1e-30));
    }
    // Here r2 > c2 + a2, so q > 0.
    return (q - x) / (2.0 * PI * q * r2 * cos4);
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

// Anisotropic GGX normal distribution (Filament, "Material System /
// Anisotropic model"). `at`/`ab` are the tangent- and bitangent-aligned GGX
// alphas (roughness^2 stretched by +/- the anisotropy strength). `t_dot_h`,
// `b_dot_h` and `n_dot_h` are the half-vector projected onto the surface
// tangent, bitangent and normal. With at == ab == alpha (alpha = roughness^2)
// this reduces exactly to `distribution_ggx`, so an isotropic material shaded
// through this function matches the standard lobe.
fn d_ggx_anisotropic(at: f32, ab: f32, t_dot_h: f32, b_dot_h: f32, n_dot_h: f32) -> f32 {
    let a2 = at * ab;
    let v = vec3<f32>(ab * t_dot_h, at * b_dot_h, a2 * n_dot_h);
    // `distribution_ggx`'s denominator, which v^2 holds times a2. EPSILON on
    // v^2 would flatten every peak below roughness 0.18; this floor guards
    // the singular limit, as it does there.
    let denom = dot(v, v) / a2;
    return a2 / (PI * max(denom * denom, 1e-30));
}

// Height-correlated Smith visibility for the anisotropic GGX lobe (Filament).
// Returns the visibility term V = G / (4 * NoV * NoL), i.e. the 1 / (4 NoV NoL)
// denominator is folded in, so the caller multiplies D * V * F with no extra
// divide. `t_dot_*`/`b_dot_*` are the view/light vectors projected onto the
// tangent frame.
fn v_smith_ggx_correlated_anisotropic(
    at: f32,
    ab: f32,
    t_dot_v: f32,
    b_dot_v: f32,
    n_dot_v: f32,
    t_dot_l: f32,
    b_dot_l: f32,
    n_dot_l: f32,
) -> f32 {
    let lambda_v = n_dot_l * length(vec3<f32>(at * t_dot_v, ab * b_dot_v, n_dot_v));
    let lambda_l = n_dot_v * length(vec3<f32>(at * t_dot_l, ab * b_dot_l, n_dot_l));
    return 0.5 / max(lambda_v + lambda_l, EPSILON);
}
