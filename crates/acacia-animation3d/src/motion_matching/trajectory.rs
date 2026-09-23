use glam::{Mat4, Vec2, Vec3};

use super::features::TrajectoryPoint;

/// Convergence half-life: time over which velocity blends from current to desired.
const BLEND_HALF_LIFE: f32 = 0.5;

/// Yaw rates (rad/s) at or below this extrapolate along a straight line.
const STRAIGHT_YAW_RATE: f32 = 1e-6;

/// Predict a future trajectory from current velocity and desired movement.
///
/// Generates one sample per entry of `times` (seconds ahead), assuming
/// exponential interpolation from current to desired velocity. Facing follows
/// the velocity, or +Z when the character is not moving.
pub fn predict_trajectory(
    times: &[f32],
    current_velocity: Vec3,
    desired_direction: Vec3,
    desired_speed: f32,
) -> Vec<TrajectoryPoint> {
    let desired_velocity = if desired_direction.length_squared() > 1e-8 {
        desired_direction.normalize() * desired_speed
    } else {
        Vec3::ZERO
    };

    let mut position = Vec3::ZERO;
    let mut prev_t = 0.0_f32;
    times
        .iter()
        .map(|&t| {
            // Blend factor: 1 - e^(-t / half_life), clamped to [0, 1].
            let alpha = (1.0 - (-t / BLEND_HALF_LIFE).exp()).clamp(0.0, 1.0);
            let velocity = current_velocity.lerp(desired_velocity, alpha);
            position += velocity * (t - prev_t);
            prev_t = t;
            let xz = Vec2::new(velocity.x, velocity.z);
            TrajectoryPoint {
                position: Vec2::new(position.x, position.z),
                facing: if xz.length_squared() > 1e-8 {
                    xz.normalize()
                } else {
                    Vec2::Y
                },
            }
        })
        .collect()
}

/// The runtime query trajectory: the entity keeps the linear velocity and yaw
/// rate it moved with between `previous` and `current` (its global transforms
/// one step of `dt` apart), extrapolated to each of `times` and expressed in
/// the current entity frame, the frame root motion is baked in. Without both
/// transforms the entity is treated as standing still.
pub fn entity_trajectory(
    times: &[f32],
    current: Option<Mat4>,
    previous: Option<Mat4>,
    dt: f32,
) -> Vec<TrajectoryPoint> {
    let (velocity, yaw_rate) = match (current, previous) {
        (Some(current), Some(previous)) if dt > 0.0 => {
            let (_, rotation, position) = current.to_scale_rotation_translation();
            let (_, previous_rotation, previous_position) =
                previous.to_scale_rotation_translation();
            let velocity = rotation.inverse() * (position - previous_position) / dt;
            let turn = previous_rotation.inverse() * rotation * Vec3::Z;
            (Vec2::new(velocity.x, velocity.z), turn.x.atan2(turn.z) / dt)
        }
        _ => (Vec2::ZERO, 0.0),
    };
    times
        .iter()
        .map(|&time| {
            let (sin, cos) = (yaw_rate * time).sin_cos();
            // Integral of the rotated velocity: forward and sideways travel along the arc.
            let (along, across) = if yaw_rate.abs() > STRAIGHT_YAW_RATE {
                (sin / yaw_rate, (1.0 - cos) / yaw_rate)
            } else {
                (time, 0.0)
            };
            TrajectoryPoint {
                position: Vec2::new(
                    velocity.x * along + velocity.y * across,
                    velocity.y * along - velocity.x * across,
                ),
                facing: Vec2::new(sin, cos),
            }
        })
        .collect()
}

#[cfg(test)]
#[path = "../tests/motion_matching/trajectory/mod.rs"]
mod tests;
