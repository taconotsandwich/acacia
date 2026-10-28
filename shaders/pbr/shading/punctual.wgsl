// pbr/shading/punctual.wgsl - Light one scene light reflects off a PBR
// surface. direct.wgsl sums it over the lights reaching a pixel, and
// forward terrain over its own light buffer. The root declares
// GpuLight3D, and a HAS_SHADOWS variant the shadow maps. A light's source
// size (shape.w) widens its base and clearcoat highlights; anisotropic
// and sheen highlights stay point sized.
#import "../brdf.wgsl"
#import "surface.wgsl"
#import "hair.wgsl"
#import "shadows.wgsl"
#import "../diffusion_profile.wgsl"

fn distance_attenuation(distance: f32, range: f32) -> f32 {
    if (range <= 0.0) {
        return 1.0;
    }
    let ratio = distance / range;
    let ratio2 = ratio * ratio;
    let ratio4 = ratio2 * ratio2;
    let falloff = saturate(1.0 - ratio4);
    return (falloff * falloff) / max(distance * distance, EPSILON);
}

fn spot_attenuation(cos_angle: f32, cos_inner: f32, cos_outer: f32) -> f32 {
    return saturate((cos_angle - cos_outer) / max(cos_inner - cos_outer, EPSILON));
}

// Radiance `light` reflects off `surface` at `world_pos` toward `view_dir`.
fn shade_light(
    surface: PbrSurface,
    light: GpuLight3D,
    world_pos: vec3<f32>,
    view_depth: f32,
    view_dir: vec3<f32>,
    profile: DiffusionProfile,
) -> PbrLighting {
    let light_type = light.direction_type.w;
    // area.wgsl shades rect and disc lights; forward terrain leaves them out.
    if (light_type > 2.5) {
        return no_pbr_lighting();
    }
    let light_color = light.color_intensity.xyz * light.color_intensity.w;
    // A strand has no normal: the side of it facing the viewer offsets its
    // shadow lookup.
    let hair = surface.model == SHADING_MODEL_HAIR;
    var normal = surface.normal;
    if (hair) {
        normal = hair_normal(surface.aniso_t, view_dir);
    }

    var light_dir: vec3<f32>;
    var attenuation: f32 = 1.0;
    // The sine of the angle the light's source spans around light_dir: of
    // the sun's angular radius, or a sphere's radius over its distance.
    var source_sin: f32;

    if (light_type < 0.5) {
        light_dir = normalize(-light.direction_type.xyz);
        source_sin = sin(light.shape.w);
    } else {
        let to_light = light.position_range.xyz - world_pos;
        let dist = length(to_light);
        light_dir = to_light / max(dist, EPSILON);
        attenuation = distance_attenuation(dist, light.position_range.w);
        source_sin = saturate(light.shape.w / max(dist, EPSILON));

        if (light_type > 1.5) {
            let cos_angle = dot(-light_dir, normalize(light.direction_type.xyz));
            attenuation = attenuation * spot_attenuation(
                cos_angle,
                light.spot_angles.x,
                light.spot_angles.y,
            );
        }
    }
    let thin_mask = surface_subsurface_mask(surface) * (1.0 - surface.metallic);
    let back_cosine = max(-dot(surface.normal, light_dir), 0.0);
    var bias_normal = normal;
    if thin_mask > 0.0 && back_cosine > 0.0 { bias_normal = -normal; }
    attenuation = attenuation * shadow_visibility(light, world_pos, view_depth, bias_normal);
    var transmitted = vec3<f32>(0.0);
    if thin_mask > 0.0 && back_cosine > 0.0 {
        transmitted = thin_transmittance(profile, surface.thickness, thin_interface(back_cosine, profile.transmission.w),
            max(dot(surface.normal, view_dir), 0.0))
            * (thin_mask * back_cosine / PI) * light_color * attenuation;
    }
    if (hair) {
        return PbrLighting(vec3<f32>(0.0), hair_bsdf(surface, light_dir, view_dir) * light_color * attenuation, vec3<f32>(0.0));
    }

    let n_dot_l = max(dot(normal, light_dir), 0.0);
    // The clearcoat layer has its own normal, so it may face the light even
    // when the (normal-mapped) base layer does not. Only bail when neither
    // layer receives light; for a coat-free surface this reduces to
    // `n_dot_l <= 0` (the coat normal equals the base normal).
    let coat_n_dot_l = max(dot(surface.clearcoat_normal, light_dir), 0.0);
    if (n_dot_l <= 0.0 && coat_n_dot_l <= 0.0) {
        return PbrLighting(vec3<f32>(0.0), vec3<f32>(0.0), transmitted);
    }

    let n_dot_v = max(dot(normal, view_dir), EPSILON);
    let half_sum = view_dir + light_dir;
    var half_vec = normal;
    // A linked Eye may have an iris normal facing the opposite light.
    // Avoid an undefined half-vector in that thin-only opposed direction.
    if thin_mask == 0.0 || dot(half_sum, half_sum) > 1e-8 {
        half_vec = normalize(half_sum);
    }
    let n_dot_h = max(dot(normal, half_vec), 0.0);
    let h_dot_v = max(dot(half_vec, view_dir), 0.0);
    let f = fresnel_schlick_color_f90(h_dot_v, surface_f0(surface), surface_f90(surface));

    // Specular microfacet term. Anisotropic materials (KHR_materials_anisotropy)
    // stretch the highlight along the surface tangent frame via the Filament
    // anisotropic GGX D + height-correlated Smith V; the visibility term folds
    // in the 1/(4 NoV NoL) denominator, so no extra divide is applied. Isotropic
    // materials keep `surface.anisotropy == 0` (the flag never wrote the field,
    // or the tangent frame was degenerate) and take the standard Cook-Torrance
    // path, with D averaged over the light's source; F and G stay at its
    // centre.
    var specular: vec3<f32>;
    if (surface.anisotropy != 0.0) {
        let alpha = surface.roughness * surface.roughness;
        let at = max(alpha * (1.0 + surface.anisotropy), 1e-4);
        let ab = max(alpha * (1.0 - surface.anisotropy), 1e-4);
        let aniso_t = surface.aniso_t;
        // aniso_t is unit-length and orthogonal to the normal, so {aniso_t,
        // aniso_b, normal} is an orthonormal frame -- exactly what the Filament
        // anisotropic lobe expects.
        let aniso_b = cross(normal, aniso_t);
        let da = d_ggx_anisotropic(at, ab, dot(aniso_t, half_vec), dot(aniso_b, half_vec), n_dot_h);
        let va = v_smith_ggx_correlated_anisotropic(
            at,
            ab,
            dot(aniso_t, view_dir),
            dot(aniso_b, view_dir),
            n_dot_v,
            dot(aniso_t, light_dir),
            dot(aniso_b, light_dir),
            n_dot_l,
        );
        specular = da * va * f;
    } else {
        let d = distribution_ggx_source(normal, half_vec, h_dot_v, surface.roughness, source_sin);
        let g = geometry_smith(n_dot_v, n_dot_l, surface.roughness);
        specular = d * f * g / max(4.0 * n_dot_v * n_dot_l, EPSILON);
    }

    let ks = f;
    let kd = (vec3<f32>(1.0) - ks) * (1.0 - surface.metallic);
    // KHR_materials_transmission: the transmitted fraction replaces the
    // diffuse reflection; the specular lobe above is unaffected. Zero for
    // non-transmissive materials, leaving the diffuse term unchanged.
    let diffuse = kd / PI * (1.0 - surface.transmission);

    // Base layer radiance (Cook-Torrance). `n_dot_l` clamps the back hemisphere
    // to zero, so a coat-only lit fragment contributes nothing here.
    var base = PbrLighting(diffuse * light_color * attenuation * n_dot_l,
        specular * light_color * attenuation * n_dot_l, transmitted);

    // An Eye's iris takes the diffuse light along its own normal, under the
    // cornea's reflection. Its coat normal is the iris normal, so the light
    // reaching neither the cornea nor the iris has returned above.
    if (surface.model == SHADING_MODEL_EYE) {
        let iris_n_dot_l = max(dot(surface_diffuse_normal(surface), light_dir), 0.0);
        base.diffuse_irradiance = diffuse * iris_n_dot_l * light_color * attenuation;
    }

    // Sheen lobe (Charlie D + Ashikhmin V, Filament / glTF KHR_materials_sheen)
    // over the base layer, for cloth and fabric. It uses the base surface normal
    // (no independent sheen normal). Scalar energy compensation, no DFG LUT: the
    // base layer is attenuated by `1 - max(sheen_color) * E(NoV, roughness)`
    // with a cheap analytic E (see `sheen_directional_albedo`), then the sheen
    // radiance is added on top. A black tint (a sheen-free surface) skips
    // the whole term and leaves the base untouched.
    let sheen_max = max(surface.sheen_color.r, max(surface.sheen_color.g, surface.sheen_color.b));
    if (sheen_max > 0.0) {
        let sheen_alpha = max(surface.sheen_roughness, 0.04);
        let sheen_d = d_charlie(n_dot_h, sheen_alpha);
        let sheen_v = v_ashikhmin(n_dot_v, n_dot_l);
        let sheen_radiance = surface.sheen_color * sheen_d * sheen_v
            * light_color * attenuation * n_dot_l;
        let albedo_scale = 1.0 - sheen_max * sheen_directional_albedo(n_dot_v, sheen_alpha);
        base = scale_pbr_lighting(base, albedo_scale);
        base.specular = base.specular + sheen_radiance;
    }

    if (surface.clearcoat <= 0.0) {
        return base;
    }

    // Clearcoat: a thin dielectric coat over the base (Filament model). Fixed
    // F0 = 0.04 (IOR ~1.5), D_GGX with the coat roughness over the light's
    // source, V_Kelemen. The coat uses its own normal for D and NoL. Energy
    // conservation attenuates the base layer by the coat Fresnel `Fcc`, then
    // adds the coat lobe on top.
    let coat_l_dot_h = max(dot(light_dir, half_vec), 0.0);
    let coat_roughness = max(surface.clearcoat_roughness, 0.04);
    let fcc = fresnel_schlick_f90(coat_l_dot_h, 0.04, 1.0) * surface.clearcoat;
    let dc = distribution_ggx_source(surface.clearcoat_normal, half_vec, h_dot_v, coat_roughness, source_sin);
    let vc = v_kelemen(coat_l_dot_h);
    let coat_specular = dc * vc * fcc;
    let coat = vec3<f32>(coat_specular) * light_color * attenuation * coat_n_dot_l;

    base = scale_pbr_lighting(base, 1.0 - fcc);
    base.specular = base.specular + coat;
    return base;
}
