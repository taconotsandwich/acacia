//! Shared decibel-to-linear, linear-to-decibel, and meter ballistic helpers.

/// Convert decibels to linear gain (`10^(db / 20)`).
pub fn db_to_linear(db: f32) -> f32 {
    10.0_f32.powf(db / 20.0)
}

/// Convert decibels to linear gain, silencing anything at or below -80 dB.
pub fn db_to_linear_clamped(db: f32) -> f32 {
    if db <= -80.0 { 0.0 } else { db_to_linear(db) }
}

/// Convert linear gain to decibels, clamping at -200 dB (`1e-10`).
pub fn linear_to_db(gain: f32) -> f32 {
    20.0 * gain.max(1e-10).log10()
}

/// Convert linear peak amplitude to decibels without a finite floor.
pub fn linear_to_db_unclamped(peak: f32) -> f32 {
    if peak > 0.0 {
        20.0 * peak.log10()
    } else {
        f32::NEG_INFINITY
    }
}

/// Peak-meter exponential decay factor (-12 dB/s) across `frames` at `sample_rate`.
pub fn meter_peak_decay(frames: usize, sample_rate: u32) -> f32 {
    10.0_f32.powf(-12.0 * frames as f32 / sample_rate as f32 / 20.0)
}
