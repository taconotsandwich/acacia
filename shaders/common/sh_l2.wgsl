// common/sh_l2.wgsl - The L2 spherical-harmonic basis the sky's irradiance
// is held in: nine polynomials of a unit direction, in the order the
// coefficients are stored. Each coefficient carries its basis function's
// constants, so a set of coefficients is worth, along a direction, the sum
// of each one times its polynomial there.

fn sh_l2_basis(d: vec3<f32>) -> array<f32, 9> {
    return array<f32, 9>(
        1.0,
        d.x,
        d.y,
        d.z,
        d.x * d.y,
        d.y * d.z,
        3.0 * d.z * d.z - 1.0,
        d.x * d.z,
        d.x * d.x - d.y * d.y,
    );
}

// Convolve the captured sky with a Henyey-Greenstein phase through L2.
// Irradiance/pi coefficients already contain the diffuse convolution
// factors 1, 2/3 and 1/4. Undo those and apply HG's band factors 1, g, g².
fn sh_l2_phase(coefficients: array<vec4<f32>, 9>, direction: vec3<f32>, g: f32) -> vec3<f32> {
    let basis = sh_l2_basis(direction);
    var radiance = coefficients[0].rgb;
    for (var i = 1u; i < 9u; i++) {
        let band_weight = select(4.0 * g * g, 1.5 * g, i < 4u);
        radiance += coefficients[i].rgb * basis[i] * band_weight;
    }
    return max(radiance, vec3<f32>(0.0));
}
