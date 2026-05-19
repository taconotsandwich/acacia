use glam::{Vec2, Vec3};

use super::database::TrajectoryFeature;

/// Fixed time offsets for trajectory prediction samples.
const TIME_OFFSETS: [f32; 4] = [0.2, 0.4, 0.6, 1.0];

/// Convergence half-life: time over which velocity blends from current to desired.
const BLEND_HALF_LIFE: f32 = 0.5;

/// Predict a future trajectory from current velocity and desired movement.
///
/// Generates trajectory samples at fixed time offsets (+0.2s, +0.4s, +0.6s, +1.0s)
/// assuming exponential interpolation from current to desired velocity.
pub fn predict_trajectory(
    current_velocity: Vec3,
    desired_direction: Vec3,
    desired_speed: f32,
) -> TrajectoryFeature {
    let desired_velocity = if desired_direction.length_squared() > 1e-8 {
        desired_direction.normalize() * desired_speed
    } else {
        Vec3::ZERO
    };

    let mut feature = TrajectoryFeature::default();
    let mut position = Vec3::ZERO;
    let mut prev_t = 0.0_f32;

    for (i, &t) in TIME_OFFSETS.iter().enumerate() {
        // Blend factor: 1 - e^(-t / half_life), clamped to [0, 1].
        let alpha = (1.0 - (-t / BLEND_HALF_LIFE).exp()).clamp(0.0, 1.0);
        let velocity = current_velocity.lerp(desired_velocity, alpha);

        // Integrate position using midpoint between previous and current velocity step.
        let dt = t - prev_t;
        position += velocity * dt;
        prev_t = t;

        feature.future_positions[i] = Vec2::new(position.x, position.z);

        // Facing direction from velocity projected onto XZ plane.
        let xz = Vec2::new(velocity.x, velocity.z);
        if xz.length_squared() > 1e-8 {
            feature.future_facings[i] = xz.normalize();
        } else {
            feature.future_facings[i] = Vec2::X; // default forward
        }
    }

    feature
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_predict_stationary() {
        let feature = predict_trajectory(Vec3::ZERO, Vec3::ZERO, 0.0);

        for i in 0..4 {
            assert_eq!(feature.future_positions[i], Vec2::ZERO);
        }
    }

    #[test]
    fn test_predict_forward() {
        let velocity = Vec3::new(0.0, 0.0, 5.0);
        let feature = predict_trajectory(velocity, Vec3::Z, 5.0);

        // All positions should be along the Z axis (mapped to Vec2 Y component).
        for i in 0..4 {
            let pos = feature.future_positions[i];
            assert!(pos.x.abs() < 1e-5, "expected x near 0, got {}", pos.x,);
            assert!(
                pos.y > 0.0,
                "expected positive z displacement at offset {}, got {}",
                i,
                pos.y,
            );
        }

        // Positions should increase monotonically.
        for i in 1..4 {
            assert!(
                feature.future_positions[i].y > feature.future_positions[i - 1].y,
                "positions should increase monotonically",
            );
        }

        // Facings should point along +Z (Vec2::Y in xz mapping).
        for i in 0..4 {
            let facing = feature.future_facings[i];
            assert!(
                (facing - Vec2::Y).length() < 1e-3,
                "expected facing ~(0,1), got {:?}",
                facing,
            );
        }
    }
}
