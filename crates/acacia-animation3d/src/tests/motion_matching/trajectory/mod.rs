use super::*;
use glam::Quat;
use std::f32::consts::{FRAC_PI_2, FRAC_PI_4, PI};

const TIMES: [f32; 4] = [0.2, 0.4, 0.6, 1.0];
const HALF_LIFE: f32 = 0.35;
const DT: f32 = 0.1;

/// An entity at the origin that moved at `velocity` (entity frame) over the
/// last `DT` without turning.
fn moving(velocity: Vec2) -> (Option<Mat4>, Option<Mat4>) {
    let step = Vec3::new(velocity.x, 0.0, velocity.y) * DT;
    (Some(Mat4::IDENTITY), Some(Mat4::from_translation(-step)))
}

/// An entity that walked 1 m/s forward while turning at 1 rad/s over the last `DT`.
fn turning() -> (Option<Mat4>, Option<Mat4>) {
    let turn = Quat::from_rotation_y(0.1);
    let previous = Mat4::from_rotation_translation(Quat::from_rotation_y(0.7), Vec3::X);
    let current = previous * Mat4::from_rotation_translation(turn, turn * Vec3::Z * 0.1);
    (Some(current), Some(previous))
}

fn steer(velocity: Option<Vec2>, facing: Option<Vec2>) -> Option<Steering> {
    Some(Steering {
        velocity,
        facing,
        half_life: HALF_LIFE,
    })
}

fn yaw(facing: Vec2) -> f32 {
    facing.x.atan2(facing.y)
}

#[test]
fn entity_trajectory_is_expressed_in_the_current_entity_frame() {
    // Walking forward at 2 m/s reads the same whichever way the entity faces in the world.
    for yaw in [FRAC_PI_2, PI, -FRAC_PI_2] {
        let rotation = Quat::from_rotation_y(yaw);
        let start = Vec3::new(5.0, 0.0, 1.0);
        let previous = Mat4::from_rotation_translation(rotation, start);
        let current = Mat4::from_rotation_translation(rotation, start + rotation * Vec3::Z * 0.2);

        let trajectory = entity_trajectory(&[0.5, 1.0], Some(current), Some(previous), DT, None);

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
    let (current, previous) = turning();

    let trajectory = entity_trajectory(&[FRAC_PI_2, PI], current, previous, DT, None);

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
        (Some(current), None, DT),
        (None, Some(current), DT),
        (Some(current), Some(moved), 0.0),
    ] {
        let trajectory = entity_trajectory(&TIMES, current, previous, dt, None);
        assert_eq!(trajectory.len(), TIMES.len());
        for point in trajectory {
            assert_eq!(point.position, Vec2::ZERO);
            assert_eq!(point.facing, Vec2::Y);
        }
    }
}

#[test]
fn samples_follow_the_given_times() {
    let (current, previous) = moving(Vec2::new(0.0, 2.0));
    for steering in [None, steer(Some(Vec2::X), Some(Vec2::X))] {
        assert_eq!(
            entity_trajectory(&[0.5], current, previous, DT, steering).len(),
            1
        );
        assert!(entity_trajectory(&[], current, previous, DT, steering).is_empty());
    }
    let trajectory = entity_trajectory(&[0.5], current, previous, DT, None);
    assert!(
        trajectory[0]
            .position
            .abs_diff_eq(Vec2::new(0.0, 1.0), 1e-5)
    );
}

#[test]
fn steered_positions_integrate_the_blended_velocity() {
    let current = Vec2::new(0.3, 1.8);
    let desired = Vec2::new(-2.0, 0.5);
    let (entity, previous) = moving(current);
    let times = [0.05, 0.4, 1.3, 3.0];

    let trajectory = entity_trajectory(&times, entity, previous, DT, steer(Some(desired), None));

    // Midpoint integration of v(t) = desired + (current - desired) * 2^(-t / half-life).
    let rate = std::f64::consts::LN_2 / f64::from(HALF_LIFE);
    let (current, desired) = (current.as_dvec2(), desired.as_dvec2());
    for (point, &time) in trajectory.iter().zip(&times) {
        let steps = (f64::from(time) * 10_000.0).round();
        let step = f64::from(time) / steps;
        let expected = (0..steps as u32)
            .map(|index| {
                let decay = (-rate * (f64::from(index) + 0.5) * step).exp();
                (desired + (current - desired) * decay) * step
            })
            .sum::<glam::DVec2>()
            .as_vec2();
        assert!(
            point.position.abs_diff_eq(expected, 1e-4),
            "t {time}: {:?} != {expected:?}",
            point.position
        );
    }
}

#[test]
fn steered_facing_turns_the_shortest_way_to_the_request() {
    for (entity, previous) in [moving(Vec2::Y), turning()] {
        for target in [170_f32.to_radians(), -170_f32.to_radians(), 0.6] {
            // Only the direction of a facing request counts.
            let facing = Vec2::new(target.sin(), target.cos()) * 3.0;
            let trajectory = entity_trajectory(
                &[0.02, HALF_LIFE, 20.0 * HALF_LIFE],
                entity,
                previous,
                DT,
                steer(None, Some(facing)),
            );
            assert_eq!(trajectory[0].facing.x.signum(), target.signum(), "{target}");
            // Half of the turn is done after one half-life, never the long way round.
            assert!(
                (yaw(trajectory[1].facing) - target / 2.0).abs() < 1e-5,
                "{target}: {:?}",
                trajectory[1].facing
            );
            assert!(
                trajectory[2].facing.abs_diff_eq(facing.normalize(), 1e-4),
                "{target}: {:?}",
                trajectory[2].facing
            );
        }
    }
}

#[test]
fn without_a_facing_request_the_entity_turns_toward_the_requested_velocity() {
    let (entity, previous) = moving(Vec2::Y);
    let desired = Vec2::new(-2.0, 0.0);
    let times = [HALF_LIFE, 20.0 * HALF_LIFE];
    // A facing request without a direction is no facing request.
    for facing in [None, Some(Vec2::ZERO)] {
        let trajectory =
            entity_trajectory(&times, entity, previous, DT, steer(Some(desired), facing));
        assert!((yaw(trajectory[0].facing) + FRAC_PI_4).abs() < 1e-5);
        assert!(trajectory[1].facing.abs_diff_eq(-Vec2::X, 1e-4));
    }
    // A facing request wins over the velocity's direction.
    let trajectory = entity_trajectory(
        &times,
        entity,
        previous,
        DT,
        steer(Some(desired), Some(Vec2::X)),
    );
    assert!(trajectory[1].facing.abs_diff_eq(Vec2::X, 1e-4));
}

#[test]
fn a_stop_request_brakes_along_the_current_heading() {
    let (entity, previous) = turning();
    let times = [0.3, 40.0 * HALF_LIFE];
    let free = entity_trajectory(&times, entity, previous, DT, None);

    let stopping = entity_trajectory(&times, entity, previous, DT, steer(Some(Vec2::ZERO), None));

    // A request without a direction leaves the facing to the extrapolation.
    for (stopping, free) in stopping.iter().zip(&free) {
        assert_eq!(stopping.facing, free.facing);
    }
    // It comes to rest (current speed) * half-life / ln 2 along its current heading.
    assert!(
        stopping[1]
            .position
            .abs_diff_eq(Vec2::Y * HALF_LIFE / LN_2, 1e-4)
    );
}

#[test]
fn a_facing_request_keeps_the_extrapolated_positions() {
    let (entity, previous) = turning();
    let free = entity_trajectory(&TIMES, entity, previous, DT, None);

    let facing = entity_trajectory(&TIMES, entity, previous, DT, steer(None, Some(Vec2::X)));

    for ((facing, free), time) in facing.iter().zip(&free).zip(TIMES) {
        assert_eq!(facing.position, free.position);
        // The yaw closes the gap to +X as 1 - 2^(-t / half-life).
        let expected = FRAC_PI_2 * (1.0 - 0.5_f32.powf(time / HALF_LIFE));
        assert!((yaw(facing.facing) - expected).abs() < 1e-5, "t {time}");
    }
}
