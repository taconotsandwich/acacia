use std::f32::consts::LN_2;

use glam::{Mat4, Vec2, Vec3};

use super::features::TrajectoryPoint;

/// Yaw rates (rad/s) at or below this extrapolate along a straight line.
const STRAIGHT_YAW_RATE: f32 = 1e-6;

/// Requested velocities (m/s) and facings at or below this length name no direction.
const MIN_STEERING_LENGTH: f32 = 0.01;

/// What gameplay asks of the query trajectory, in the current entity frame
/// (XZ, +Z forward).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Steering {
    pub velocity: Option<Vec2>,
    /// Only the direction counts.
    pub facing: Option<Vec2>,
    /// Seconds for the velocity and the yaw to close half of their remaining
    /// gap to the request; finite and positive.
    pub half_life: f32,
}

/// The runtime query trajectory: the entity keeps the linear velocity and yaw
/// rate it moved with between `previous` and `current` (its global transforms
/// one step of `dt` apart), extrapolated to each of `times` and expressed in
/// the current entity frame, the frame root motion is baked in. Without both
/// transforms the entity is treated as standing still.
///
/// `steering` replaces that extrapolation with the request: the velocity
/// blends from the current one to the requested one and the positions follow
/// its exact integral; the yaw turns the shortest way toward the requested
/// facing, or toward the requested velocity when no facing is requested. A
/// request without a direction keeps the extrapolated facing.
pub fn entity_trajectory(
    times: &[f32],
    current: Option<Mat4>,
    previous: Option<Mat4>,
    dt: f32,
    steering: Option<Steering>,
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
    let steering = steering.map(|steering| {
        let has_direction = |direction: &Vec2| direction.length() > MIN_STEERING_LENGTH;
        let target_yaw = steering
            .facing
            .filter(has_direction)
            .or(steering.velocity.filter(has_direction))
            .map(|direction| direction.x.atan2(direction.y));
        (LN_2 / steering.half_life, steering.velocity, target_yaw)
    });
    times
        .iter()
        .map(|&time| {
            let extrapolated = arc_point(velocity, yaw_rate, time);
            let Some((rate, desired_velocity, target_yaw)) = steering else {
                return extrapolated;
            };
            // Share of the gap closed by `time`: 1 - e^(-rate * time).
            let closed = -(-rate * time).exp_m1();
            TrajectoryPoint {
                position: desired_velocity.map_or(extrapolated.position, |desired| {
                    desired * time + (velocity - desired) * (closed / rate)
                }),
                facing: target_yaw.map_or(extrapolated.facing, |yaw| {
                    let (sin, cos) = (yaw * closed).sin_cos();
                    Vec2::new(sin, cos)
                }),
            }
        })
        .collect()
}

/// Where an entity moving at `velocity` while turning at `yaw_rate` is after `time`.
fn arc_point(velocity: Vec2, yaw_rate: f32, time: f32) -> TrajectoryPoint {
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
}

#[cfg(test)]
#[path = "../tests/motion_matching/trajectory/mod.rs"]
mod tests;
