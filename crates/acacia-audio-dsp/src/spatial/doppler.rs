use glam::Vec3;

/// Classic Doppler pitch shift formula.
/// Returns pitch multiplier clamped to [0.5, 2.0].
pub fn doppler_pitch(
    source_pos: Vec3,
    source_vel: Vec3,
    listener_pos: Vec3,
    listener_vel: Vec3,
    speed_of_sound: f32,
) -> f32 {
    if !source_pos.is_finite()
        || !listener_pos.is_finite()
        || !source_vel.is_finite()
        || !listener_vel.is_finite()
        || !speed_of_sound.is_finite()
        || speed_of_sound <= 0.0
    {
        return 1.0;
    }
    // Finite f32 coordinates can overflow when subtracted or squared in f32.
    let direction = source_pos.as_dvec3() - listener_pos.as_dvec3();
    let distance = direction.length();
    if distance < 1e-6 {
        return 1.0;
    }
    let direction_normalized = direction / distance;

    // Relative velocities along the source-listener axis
    let v_listener = listener_vel.as_dvec3().dot(direction_normalized);
    let v_source = source_vel.as_dvec3().dot(direction_normalized);

    // Classic Doppler formula: f' = f * (c + v_listener) / (c + v_source)
    // direction points from listener to source, so positive projection = moving away.
    // Approaching source (v_source < 0) shrinks denominator -> pitch increases.
    let numerator = f64::from(speed_of_sound) + v_listener;
    let denominator = f64::from(speed_of_sound) + v_source;

    if denominator.abs() < 1e-6 {
        return 2.0;
    }

    let pitch = numerator / denominator;
    pitch.clamp(0.5, 2.0) as f32
}

#[cfg(test)]
#[path = "../tests/spatial/doppler/mod.rs"]
mod tests;
