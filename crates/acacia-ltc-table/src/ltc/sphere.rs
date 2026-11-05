//! Horizon clipping for the integrated polygon: a polygon's vector form factor
//! F is replaced by a sphere cap with the same form factor |F| in direction
//! F / |F|, and the cap's form factor clipped to the upper hemisphere is
//! tabulated (Heitz and Hill 2017, "Real-time line- and disk-light shading").

use super::math::{acos, PI};

const STEPS: usize = 2048;

/// The clipped form factor of a cap with unclipped form factor `form_factor`
/// whose centre has `z` as its cosine to the normal, divided by `form_factor`.
/// A cap entirely above the horizon gives `z`, one entirely below gives 0.
pub(super) fn clipped_cap(z: f64, form_factor: f64) -> f64 {
    if form_factor <= 0.0 {
        return z.max(0.0);
    }
    // A cap of angular radius s has form factor sin^2(s).
    let cos_radius = (1.0 - form_factor.min(1.0)).sqrt();
    let sin_centre = (1.0 - z * z).max(0.0).sqrt();
    let step = (1.0 - cos_radius) / STEPS as f64;
    let mut integral = 0.0;
    for index in 0..STEPS {
        // A ring of directions at angle acos(c) from the centre; integral of
        // max(cos, 0) over its azimuth, with cos = a + b cos(phi).
        let c = cos_radius + (index as f64 + 0.5) * step;
        let a = z * c;
        let b = sin_centre * (1.0 - c * c).sqrt();
        integral += if a >= b {
            2.0 * PI * a
        } else if a <= -b {
            0.0
        } else {
            let ratio = a / b;
            2.0 * (a * acos(-ratio) + b * (1.0 - ratio * ratio).sqrt())
        };
    }
    integral * step / (PI * form_factor)
}
