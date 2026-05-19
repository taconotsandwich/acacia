use glam::Vec3;

/// Constant-power panning.
/// angle: -PI/2 (full left) to +PI/2 (full right). 0 = center.
/// Returns (left_gain, right_gain).
pub fn constant_power_pan(angle: f32) -> (f32, f32) {
    let half_pi = std::f32::consts::FRAC_PI_2;
    let normalized = (angle + half_pi) / (2.0 * half_pi);
    let normalized = normalized.clamp(0.0, 1.0);
    let theta = normalized * half_pi;
    (theta.cos(), theta.sin())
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
mod tests {
    use super::*;
    use std::f32::consts::{FRAC_PI_2, PI};

    const EPSILON: f32 = 0.001;

    #[test]
    fn pan_center() {
        let (left, right) = constant_power_pan(0.0);
        // At center, both channels should be equal (cos(PI/4) = sin(PI/4) = sqrt(2)/2)
        assert!(
            (left - right).abs() < EPSILON,
            "left ({left}) and right ({right}) should be equal at center"
        );
    }

    #[test]
    fn pan_full_left() {
        let (left, right) = constant_power_pan(-FRAC_PI_2);
        assert!(
            (left - 1.0).abs() < EPSILON,
            "expected left=1.0, got {left}"
        );
        assert!(right.abs() < EPSILON, "expected right=0.0, got {right}");
    }

    #[test]
    fn pan_full_right() {
        let (left, right) = constant_power_pan(FRAC_PI_2);
        assert!(left.abs() < EPSILON, "expected left=0.0, got {left}");
        assert!(
            (right - 1.0).abs() < EPSILON,
            "expected right=1.0, got {right}"
        );
    }

    #[test]
    fn constant_power_sum_of_squares() {
        let test_angles = [-FRAC_PI_2, -PI / 4.0, 0.0, PI / 4.0, FRAC_PI_2];
        for angle in test_angles {
            let (left, right) = constant_power_pan(angle);
            let sum_sq = left * left + right * right;
            assert!(
                (sum_sq - 1.0).abs() < EPSILON,
                "at angle {angle}, left^2 + right^2 = {sum_sq}, expected 1.0"
            );
        }
    }

    #[test]
    fn pan_angle_center() {
        // Source directly in front of listener
        let source_pos = Vec3::new(0.0, 0.0, -5.0);
        let listener_pos = Vec3::ZERO;
        let listener_forward = Vec3::NEG_Z;
        let listener_up = Vec3::Y;
        let angle = compute_pan_angle(source_pos, listener_pos, listener_forward, listener_up);
        assert!(
            angle.abs() < EPSILON,
            "expected center angle ~0.0, got {angle}"
        );
    }

    #[test]
    fn pan_angle_right() {
        // Source to the right of listener
        let source_pos = Vec3::new(5.0, 0.0, 0.0);
        let listener_pos = Vec3::ZERO;
        let listener_forward = Vec3::NEG_Z;
        let listener_up = Vec3::Y;
        let angle = compute_pan_angle(source_pos, listener_pos, listener_forward, listener_up);
        assert!(
            angle > 0.0,
            "source to the right should return positive angle, got {angle}"
        );
    }
}
