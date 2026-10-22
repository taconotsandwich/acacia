use std::f32::consts::PI;

/// Rayleigh phase function for the cosine of the scattering angle,
/// normalised over the sphere.
pub fn rayleigh_phase(cos_theta: f32) -> f32 {
    3.0 / (16.0 * PI) * (1.0 + cos_theta * cos_theta)
}

/// Cornette-Shanks phase function with asymmetry `g`, normalised over the
/// sphere. It is Henyey-Greenstein with Rayleigh's polarisation term, which
/// keeps the backward lobe a fit to measured aerosols.
pub fn mie_phase(cos_theta: f32, g: f32) -> f32 {
    let g2 = g * g;
    let magnitude = g.abs();
    let gap = 1.0 - magnitude;
    let aligned_cosine = if g < 0.0 { -cos_theta } else { cos_theta };
    let denominator = gap * gap + 2.0 * magnitude * (1.0 - aligned_cosine);
    let numerator = gap * (1.0 + magnitude);
    3.0 / (8.0 * PI) * numerator * (1.0 + cos_theta * cos_theta)
        / ((2.0 + g2) * denominator * denominator.sqrt())
}

#[cfg(test)]
#[path = "../tests/atmosphere/phase/mod.rs"]
mod tests;
