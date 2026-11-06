//! A linearly transformed cosine (Heitz et al. 2016): the clamped cosine
//! distribution D_o pushed through a 3x3 matrix M, scaled by the BRDF albedo.

use super::ggx::{Ggx, grid};
use super::math::{Mat3, PI, Vec3, determinant, inverse, length, mul_vec, normalize, sin_cos};

pub(super) struct Lobe {
    m: Mat3,
    pub(super) inverse: Mat3,
    inverse_determinant: f64,
    magnitude: f64,
}

impl Lobe {
    pub(super) fn new(m: Mat3, magnitude: f64) -> Self {
        let inverse = inverse(&m);
        Self {
            m,
            inverse_determinant: determinant(&inverse).abs(),
            inverse,
            magnitude,
        }
    }

    /// magnitude * D_o(M^-1 l / |M^-1 l|) * |det M^-1| / |M^-1 l|^3.
    pub(super) fn eval(&self, l: Vec3) -> f64 {
        let o = mul_vec(&self.inverse, l);
        let o_length = length(o);
        let cos = o[2] / o_length;
        if cos <= 0.0 {
            return 0.0;
        }
        self.magnitude * cos / PI * self.inverse_determinant / (o_length * o_length * o_length)
    }

    /// A cosine-distributed direction mapped through M.
    pub(super) fn sample(&self, u1: f64, u2: f64) -> Vec3 {
        let (sin_phi, cos_phi) = sin_cos(2.0 * PI * u2);
        let cos_theta = u1.sqrt();
        let sin_theta = (1.0 - u1).sqrt();
        normalize(mul_vec(
            &self.m,
            [sin_theta * cos_phi, sin_theta * sin_phi, cos_theta],
        ))
    }
}

/// The fit objective: the mean of |f_brdf - f_ltc|^3 over both sampling
/// strategies, combined with the balance heuristic.
pub(super) fn fit_error(lobe: &Lobe, ggx: &Ggx, v: Vec3, samples: usize) -> f64 {
    let magnitude = lobe.magnitude;
    let term = |l: Vec3| {
        let brdf = ggx.eval(v, l);
        let ltc = lobe.eval(l);
        let pdf = ltc / magnitude + brdf.pdf;
        if pdf <= 0.0 {
            return 0.0;
        }
        let difference = (brdf.value - ltc).abs();
        difference * difference * difference / pdf
    };
    let mut error = 0.0;
    for (u1, u2) in grid(samples) {
        error += term(lobe.sample(u1, u2));
        error += term(ggx.sample(v, u1, u2));
    }
    error / (samples * samples) as f64
}

/// Total variation distance between the normalized BRDF lobe and the LTC
/// distribution, 0.5 * integral |p_brdf - p_ltc|, by the same two strategies.
pub(super) fn total_variation(lobe: &Lobe, ggx: &Ggx, v: Vec3, samples: usize) -> f64 {
    let magnitude = lobe.magnitude;
    let term = |l: Vec3| {
        let brdf = ggx.eval(v, l);
        let ltc = lobe.eval(l) / magnitude;
        let pdf = ltc + brdf.pdf;
        if pdf <= 0.0 {
            return 0.0;
        }
        (brdf.value / magnitude - ltc).abs() / pdf
    };
    let mut sum = 0.0;
    for (u1, u2) in grid(samples) {
        sum += term(lobe.sample(u1, u2));
        sum += term(ggx.sample(v, u1, u2));
    }
    0.5 * sum / (samples * samples) as f64
}
