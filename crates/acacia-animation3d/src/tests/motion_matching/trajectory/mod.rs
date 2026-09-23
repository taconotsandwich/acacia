use super::*;
use glam::Quat;
use std::f32::consts::{FRAC_PI_2, PI};

const TIMES: [f32; 4] = [0.2, 0.4, 0.6, 1.0];

#[test]
fn test_predict_stationary() {
    let trajectory = predict_trajectory(&TIMES, Vec3::ZERO, Vec3::ZERO, 0.0);

    assert_eq!(trajectory.len(), TIMES.len());
    for point in trajectory {
        assert_eq!(point.position, Vec2::ZERO);
        assert_eq!(point.facing, Vec2::Y);
    }
}

#[test]
fn test_predict_forward() {
    let velocity = Vec3::new(0.0, 0.0, 5.0);
    let trajectory = predict_trajectory(&TIMES, velocity, Vec3::Z, 5.0);

    assert_eq!(trajectory.len(), TIMES.len());
    // All positions should be along the Z axis (mapped to Vec2 Y component).
    for (i, point) in trajectory.iter().enumerate() {
        assert!(
            point.position.x.abs() < 1e-5,
            "expected x near 0, got {}",
            point.position.x
        );
        assert!(
            point.position.y > 0.0,
            "expected positive z displacement at sample {}, got {}",
            i,
            point.position.y
        );
        assert!(
            (point.facing - Vec2::Y).length() < 1e-3,
            "expected facing ~(0,1), got {:?}",
            point.facing
        );
    }
    for pair in trajectory.windows(2) {
        assert!(
            pair[1].position.y > pair[0].position.y,
            "positions should increase monotonically"
        );
    }
}

#[test]
fn predicted_samples_follow_the_given_times() {
    let trajectory = predict_trajectory(&[0.5], Vec3::Z * 2.0, Vec3::Z, 2.0);
    assert_eq!(trajectory.len(), 1);
    assert!(
        trajectory[0]
            .position
            .abs_diff_eq(Vec2::new(0.0, 1.0), 1e-5)
    );
    assert!(predict_trajectory(&[], Vec3::Z, Vec3::Z, 1.0).is_empty());
}

#[test]
fn entity_trajectory_is_expressed_in_the_current_entity_frame() {
    // Walking forward at 2 m/s reads the same whichever way the entity faces in the world.
    for yaw in [FRAC_PI_2, PI, -FRAC_PI_2] {
        let rotation = Quat::from_rotation_y(yaw);
        let start = Vec3::new(5.0, 0.0, 1.0);
        let previous = Mat4::from_rotation_translation(rotation, start);
        let current = Mat4::from_rotation_translation(rotation, start + rotation * Vec3::Z * 0.2);

        let trajectory = entity_trajectory(&[0.5, 1.0], Some(current), Some(previous), 0.1);

        assert!(
            trajectory[0]
                .position
                .abs_diff_eq(Vec2::new(0.0, 1.0), 1e-5)
        );
        assert!(
            trajectory[1]
                .position
                .abs_diff_eq(Vec2::new(0.0, 2.0), 1e-5)
        );
        for point in &trajectory {
            assert!(point.facing.abs_diff_eq(Vec2::Y, 1e-5), "{point:?}");
        }
    }
}

#[test]
fn entity_trajectory_extrapolates_turns_along_an_arc() {
    // 1 m/s forward while turning at 1 rad/s: a circle of radius 1.
    let turn = Quat::from_rotation_y(0.1);
    let previous = Mat4::from_rotation_translation(Quat::from_rotation_y(0.7), Vec3::X);
    let current = previous * Mat4::from_rotation_translation(turn, turn * Vec3::Z * 0.1);

    let trajectory = entity_trajectory(&[FRAC_PI_2, PI], Some(current), Some(previous), 0.1);

    assert!(
        trajectory[0]
            .position
            .abs_diff_eq(Vec2::new(1.0, 1.0), 1e-4)
    );
    assert!(trajectory[0].facing.abs_diff_eq(Vec2::X, 1e-4));
    assert!(
        trajectory[1]
            .position
            .abs_diff_eq(Vec2::new(2.0, 0.0), 1e-4)
    );
    assert!(trajectory[1].facing.abs_diff_eq(-Vec2::Y, 1e-4));
}

#[test]
fn entity_trajectory_without_motion_history_stands_still() {
    let current = Mat4::from_rotation_translation(Quat::from_rotation_y(1.0), Vec3::X);
    let moved = Mat4::from_translation(Vec3::Z);
    for (current, previous, dt) in [
        (Some(current), None, 0.1),
        (None, Some(current), 0.1),
        (Some(current), Some(moved), 0.0),
    ] {
        let trajectory = entity_trajectory(&TIMES, current, previous, dt);
        assert_eq!(trajectory.len(), TIMES.len());
        for point in trajectory {
            assert_eq!(point.position, Vec2::ZERO);
            assert_eq!(point.facing, Vec2::Y);
        }
    }
}
