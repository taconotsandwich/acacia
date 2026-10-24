// S11 coefficients contain the cosine convolution, 1/pi and basis constants.
// Bind zero coefficients when the scene has no sky.
#import "../../common/sh_l2.wgsl"

struct SkyIrradiance {
    coefficients: array<vec4<f32>, 9>,
};

@group(1) @binding(15) var<uniform> sky_irradiance: SkyIrradiance;

fn sky_diffuse_irradiance(normal: vec3<f32>) -> vec3<f32> {
    let basis = sh_l2_basis(normal);
    var irradiance = vec3<f32>(0.0);
    for (var i = 0u; i < 9u; i = i + 1u) {
        irradiance += sky_irradiance.coefficients[i].rgb * basis[i];
    }
    return max(irradiance, vec3<f32>(0.0));
}
