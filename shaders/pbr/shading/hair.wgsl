// pbr/shading/hair.wgsl - The Hair shading model: Marschner's three lobes,
// reflection (R), transmission (TT) and the internal reflection (TRT), as
// Karis fits them in "Physically Based Hair Shading in Unreal" (2016), with
// his scatter term standing in for light scattered between strands. A Hair
// surface runs along its strand direction `aniso_t`; its normal is never
// read.
#import "../../common/constants.wgsl"
#import "surface.wgsl"

// The index of refraction of a fiber, and its reflectance head on.
const HAIR_IOR: f32 = 1.55;
const HAIR_F0: f32 = 0.0465;

// The longitudinal lobe: a normalized Gaussian of `width` around zero.
fn hair_longitudinal(width: f32, angle: f32) -> f32 {
    return exp(-0.5 * angle * angle / (width * width)) / (sqrt(2.0 * PI) * width);
}

fn hair_fresnel(cos_theta: f32) -> f32 {
    return HAIR_F0 + (1.0 - HAIR_F0) * pow(saturate(1.0 - cos_theta), 5.0);
}

// The side of the strand `tangent` facing `view_dir`: the view with its run
// along the strand removed. A view straight down the strand is its own.
fn hair_normal(tangent: vec3<f32>, view_dir: vec3<f32>) -> vec3<f32> {
    let across = view_dir - tangent * dot(tangent, view_dir);
    let across_length = length(across);
    if across_length < 1e-4 {
        return view_dir;
    }
    return across / across_length;
}

// The radiance the strands of `surface` scatter toward `view_dir` from a
// unit radiance arriving along `light_dir`. The lobes carry their own
// geometry, so no cosine term multiplies them.
fn hair_bsdf(surface: PbrSurface, light_dir: vec3<f32>, view_dir: vec3<f32>) -> vec3<f32> {
    let tangent = surface.aniso_t;
    // The fiber absorbs what its color does not pass, more along a longer
    // path through it.
    let color = max(surface.base_color.rgb, vec3<f32>(1e-4));
    let roughness = clamp(surface.roughness, 1.0 / 255.0, 1.0);
    let variance = roughness * roughness;

    let sin_theta_l = clamp(dot(tangent, light_dir), -1.0, 1.0);
    let sin_theta_v = clamp(dot(tangent, view_dir), -1.0, 1.0);
    let cos_theta_d = max(cos(0.5 * abs(asin(sin_theta_v) - asin(sin_theta_l))), 1e-4);
    let across_l = light_dir - sin_theta_l * tangent;
    let across_v = view_dir - sin_theta_v * tangent;
    let cos_phi = dot(across_l, across_v)
        * inverseSqrt(dot(across_l, across_l) * dot(across_v, across_v) + 1e-4);
    let cos_half_phi = sqrt(saturate(0.5 + 0.5 * cos_phi));
    let theta_sum = sin_theta_l + sin_theta_v;
    // The tilted cuticle scales shift the three lobes apart.
    let shift = surface.hair_shift;

    // R: off the cuticle, untinted.
    let r_longitudinal = hair_longitudinal(variance * SQRT2 * cos_theta_d, theta_sum + 2.0 * shift);
    let r_azimuthal = 0.25 * cos_half_phi;
    let r_fresnel = hair_fresnel(sqrt(saturate(0.5 + 0.5 * dot(light_dir, view_dir))));
    var radiance = vec3<f32>(r_longitudinal * r_azimuthal * r_fresnel * surface.hair_specular * 2.0);

    // TT: through the fiber, toward the side away from the light.
    let tt_longitudinal = hair_longitudinal(variance * 0.5, theta_sum - shift);
    let inverse_eta = 1.0 / (1.19 / cos_theta_d + 0.36 * cos_theta_d);
    let offset = cos_half_phi * (1.0 + inverse_eta * (0.6 - 0.8 * cos_phi));
    let tt_reflected = hair_fresnel(cos_theta_d * sqrt(saturate(1.0 - offset * offset)));
    let tt_through = (1.0 - tt_reflected) * (1.0 - tt_reflected);
    let tt_absorbed = pow(
        color,
        vec3<f32>(0.5 * sqrt(saturate(1.0 - offset * offset * inverse_eta * inverse_eta)) / cos_theta_d),
    );
    let tt_azimuthal = exp(-3.65 * cos_phi - 3.98);
    radiance = radiance + tt_longitudinal * tt_azimuthal * tt_through * tt_absorbed;

    // TRT: into the fiber, off its far wall and back out, tinted twice.
    let trt_longitudinal = hair_longitudinal(variance * 2.0, theta_sum - 4.0 * shift);
    let trt_reflected = hair_fresnel(cos_theta_d * 0.5);
    let trt_fresnel = (1.0 - trt_reflected) * (1.0 - trt_reflected) * trt_reflected;
    let trt_absorbed = pow(color, vec3<f32>(0.8 / cos_theta_d));
    let trt_azimuthal = exp(17.0 * cos_phi - 16.78);
    radiance = radiance + trt_longitudinal * trt_azimuthal * trt_fresnel * trt_absorbed;

    // Light scattered between strands: a soft Kajiya-Kay diffuse, wrapped
    // around the side of the strand facing the viewer.
    let kajiya = 1.0 - abs(sin_theta_l);
    let wrapped = saturate((dot(hair_normal(tangent, view_dir), light_dir) + 1.0) * 0.25);
    let scattered = INV_PI * mix(wrapped, kajiya, 0.33) * surface.hair_scatter;
    return radiance + sqrt(color) * scattered;
}
