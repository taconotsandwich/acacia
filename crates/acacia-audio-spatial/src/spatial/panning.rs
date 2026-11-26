use glam::Vec3;

/// Constant-power panning.
/// angle: -PI/2 (full left) to +PI/2 (full right). 0 = center.
/// Returns (left_gain, right_gain).
pub fn constant_power_pan(angle: f32) -> (f32, f32) {
    let half_pi = std::f32::consts::FRAC_PI_2;
    let normalized = (angle + half_pi) / (2.0 * half_pi);
    let normalized = normalized.clamp(0.0, 1.0);
    let theta = normalized * half_pi;
    // The cosine of the f32 nearest PI/2 is slightly negative, and a gain never is.
    (theta.cos().max(0.0), theta.sin())
}

/// Compute pan angle from source position relative to listener.
/// Returns angle in [-PI/2, PI/2] where negative is left, positive is right.
pub fn compute_pan_angle(
    source_pos: Vec3,
    listener_pos: Vec3,
    listener_forward: Vec3,
    listener_up: Vec3,
) -> f32 {
    let to_source = source_pos - listener_pos;
    let distance = to_source.length();
    if distance < 1e-6 {
        return 0.0;
    }
    let to_source_normalized = to_source / distance;
    let listener_right = listener_forward.cross(listener_up).normalize();
    let dot_right = to_source_normalized.dot(listener_right);
    dot_right.clamp(-1.0, 1.0).asin()
}

#[cfg(test)]
#[path = "../tests/spatial/panning/mod.rs"]
mod tests;
