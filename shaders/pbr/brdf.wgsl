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
