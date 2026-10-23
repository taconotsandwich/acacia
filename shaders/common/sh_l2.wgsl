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
