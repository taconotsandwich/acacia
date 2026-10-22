//! The JONSWAP spectrum of a wind sea, spread by direction.

use std::f32::consts::PI;

use glam::Vec2;

/// Standard gravity, m/s^2.
pub const GRAVITY: f32 = 9.81;

/// Angular frequency of a deep-water wave with wave number `k` rad/m.
pub fn deep_water_frequency(k: f32) -> f32 {
    (GRAVITY * k.max(0.0)).sqrt()
}

/// The sea a steady wind raises over a stretch of open water.
///
/// Energy over frequency follows JONSWAP (Hasselmann et al. 1973), whose
/// scale and peak follow from the wind speed and the fetch. Energy over
/// direction follows Donelan and Banner's hyperbolic-secant spreading, which
/// narrows around the peak and widens away from it, the pairing Horvath
/// (2015) recommends for rendering.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WaveSpectrum {
    /// Wind speed 10 m above the water, m/s.
    pub wind_speed: f32,
    /// Direction the wind blows towards, in the surface's (x, z) plane.
    pub wind_direction: Vec2,
    /// Distance the wind has blown over open water, m.
    pub fetch: f32,
    /// JONSWAP peak enhancement; 3.3 is the measured mean.
    pub peak_enhancement: f32,
}

impl WaveSpectrum {
    /// A sea under `wind_speed` m/s blowing along `wind_direction` over
    /// `fetch` m, with the mean peak enhancement.
    pub fn new(wind_speed: f32, wind_direction: Vec2, fetch: f32) -> Self {
        Self {
            wind_speed,
            wind_direction,
            fetch,
            peak_enhancement: 3.3,
        }
    }

    /// Angular frequency of the most energetic waves, rad/s.
    pub fn peak_frequency(&self) -> f32 {
        let (wind_speed, fetch) = self.wind_and_fetch();
        22.0 * (GRAVITY * GRAVITY / (wind_speed * fetch)).cbrt()
    }

    /// Height variance per unit angular frequency at `omega` rad/s, m^2 s.
    pub fn frequency_density(&self, omega: f32) -> f32 {
        if self.wind_speed <= 0.0 || omega <= 0.0 {
            return 0.0;
        }
        let (wind_speed, fetch) = self.wind_and_fetch();
        let alpha = 0.076 * (wind_speed * wind_speed / (fetch * GRAVITY)).powf(0.22);
        let peak = self.peak_frequency();
        let width = if omega <= peak { 0.07 } else { 0.09 };
        // Below the peak the low-frequency cutoff underflows long before
        // omega^-5 overflows; stopping there keeps the product finite.
        let cutoff = (-1.25 * (peak / omega).powi(4)).exp();
        if cutoff == 0.0 {
            return 0.0;
        }
        let offset = (omega - peak) / (width * peak);
        let enhancement = self
            .peak_enhancement
            .max(1.0)
            .powf((-0.5 * offset * offset).exp());
        alpha * GRAVITY * GRAVITY / omega.powi(5) * cutoff * enhancement
    }

    /// Share of the energy at `omega` rad/s travelling at `angle` radians
    /// from the wind, per radian. Integrates to one over the circle.
    pub fn spreading(&self, omega: f32, angle: f32) -> f32 {
        let ratio = omega / self.peak_frequency();
        let beta = if ratio < 0.95 {
            2.61 * ratio.powf(1.3)
        } else if ratio < 1.6 {
            2.28 * ratio.powf(-1.3)
        } else {
            10.0_f32.powf(-0.4 + 0.8393 * (-0.567 * (ratio * ratio).ln()).exp())
        };
        let angle = (angle + PI).rem_euclid(2.0 * PI) - PI;
        let sech = 1.0 / (beta * angle).cosh();
        beta / (2.0 * (beta * PI).tanh()) * sech * sech
    }

    /// Height variance per unit wave-number area at wave vector `k` rad/m,
    /// m^4: the spectrum the surface's Fourier amplitudes are drawn from.
    pub fn wavenumber_density(&self, k: Vec2) -> f32 {
        let magnitude = k.length();
        if magnitude <= 0.0 {
            return 0.0;
        }
        let omega = deep_water_frequency(magnitude);
        let wind = self.wind_direction.try_normalize().unwrap_or(Vec2::X);
        let angle = (wind.perp_dot(k)).atan2(wind.dot(k));
        let d_omega_dk = GRAVITY / (2.0 * omega);
        self.frequency_density(omega) * self.spreading(omega, angle) * d_omega_dk / magnitude
    }

    /// Height variance of the waves with wave numbers in `[k_low, k_high)`
    /// rad/m, m^2. `k_high` may be infinite.
    pub fn height_variance(&self, k_low: f32, k_high: f32) -> f32 {
        let omega_low = deep_water_frequency(k_low);
        let omega_high = if k_high.is_finite() {
            deep_water_frequency(k_high)
        } else {
            f32::INFINITY
        };
        // Fifty times past the peak the spectrum is its omega^-5 tail:
        // S(w) = S(a) (a / w)^5, which integrates to S(a) a / 4 (1 - (a / b)^4).
        let tail_start = (50.0 * self.peak_frequency()).max(omega_low);
        let body = simpson(
            |omega| self.frequency_density(omega),
            omega_low,
            omega_high.min(tail_start),
        );
        if omega_high <= tail_start {
            return body;
        }
        let ratio = tail_start / omega_high;
        body + self.frequency_density(tail_start) * tail_start / 4.0 * (1.0 - ratio.powi(4))
    }

    /// The variance of the waves with wave numbers in `[k_low, k_high)`
    /// rad/m, each scaled by `weight(k)` for its wave number `k`: the height
    /// variance a linear filter with gain `sqrt(weight)` leaves of them.
    /// `k_high` must be finite.
    pub fn weighted_height_variance(
        &self,
        k_low: f32,
        k_high: f32,
        weight: impl Fn(f32) -> f32,
    ) -> f32 {
        simpson(
            |omega| self.frequency_density(omega) * weight(omega * omega / GRAVITY),
            deep_water_frequency(k_low),
            deep_water_frequency(k_high),
        )
    }

    fn wind_and_fetch(&self) -> (f32, f32) {
        (self.wind_speed.max(0.1), self.fetch.max(1.0))
    }
}

/// Simpson's rule over `[low, high]` in 4096 panels.
fn simpson(f: impl Fn(f32) -> f32, low: f32, high: f32) -> f32 {
    if high <= low {
        return 0.0;
    }
    const PANELS: u32 = 4096;
    let step = (high - low) / PANELS as f32;
    let mut sum = f64::from(f(low)) + f64::from(f(high));
    for index in 1..PANELS {
        let weight = if index % 2 == 1 { 4.0 } else { 2.0 };
        sum += weight * f64::from(f(low + index as f32 * step));
    }
    (sum * f64::from(step) / 3.0) as f32
}

#[cfg(test)]
#[path = "tests/spectrum/mod.rs"]
mod tests;
