use super::*;
#[cfg(feature = "dimension-3d")]
use acacia_core::Quaternion;
#[cfg(feature = "dimension-2d")]
use acacia_core::Vector2;
#[cfg(feature = "dimension-3d")]
use acacia_core::Vector3;
#[cfg(feature = "dimension-2d")]
use acacia_ecs::Transform2D;
#[cfg(feature = "dimension-3d")]
use acacia_ecs::Transform3D;
use acacia_ecs::World;
use glam::Vec3;

fn ctx(world: &World) -> ValidationCtx<'_> {
    ValidationCtx::defaults(world)
}

#[cfg(feature = "dimension-2d")]
#[test]
fn local_transform_2d_validator_accepts_within_speed() {
    let world = World::new();
    let prev = Transform2D::identity();
    let curr = Transform2D::identity()
        .with_local_position(Vector2::new(1.0, 0.0))
        .with_local_rotation(0.0)
        .with_local_scale(Vector2::ONE);
    assert!(curr.validate(&prev, 1.0, &ctx(&world)).is_ok());
}

#[cfg(feature = "dimension-2d")]
#[test]
fn local_transform_2d_validator_rejects_speed_hack() {
    let world = World::new();
    let mut c = ValidationCtx::defaults(&world);
    c.max_speed = 50.0;
    let prev = Transform2D::identity();
    let curr = Transform2D::identity()
        .with_local_position(Vector2::new(100.0, 0.0))
        .with_local_rotation(0.0)
        .with_local_scale(Vector2::ONE);
    let result = curr.validate(&prev, 0.001, &c);
    assert_eq!(result, Err(ViolationKind::SpeedHack));
}

#[cfg(feature = "dimension-3d")]
#[test]
fn local_transform_validator_accepts_within_speed() {
    let world = World::new();
    let prev = Transform3D::identity();
    let curr = Transform3D::identity()
        .with_local_position(Vector3::new(1.0, 0.0, 0.0))
        .with_local_rotation(Quaternion::IDENTITY)
        .with_local_scale(Vector3::ONE);
    // 1m at dt=1.0 means 1 m/s, well under the default 50 m/s cap.
    assert!(curr.validate(&prev, 1.0, &ctx(&world)).is_ok());
}

#[cfg(feature = "dimension-3d")]
#[test]
fn local_transform_validator_rejects_speed_hack() {
    // Speed-hack scenario:
    //   move 100m in 1ms at max_speed = 50 m/s -> SpeedHack.
    let world = World::new();
    let mut c = ValidationCtx::defaults(&world);
    c.max_speed = 50.0;
    let prev = Transform3D::identity();
    let curr = Transform3D::identity()
        .with_local_position(Vector3::new(100.0, 0.0, 0.0))
        .with_local_rotation(Quaternion::IDENTITY)
        .with_local_scale(Vector3::ONE);
    // dt = 1ms = 0.001s. 50 m/s * 0.001 = 0.05m max -- 100m is a hack.
    let dt = 0.001_f32;
    let result = curr.validate(&prev, dt, &c);
    assert_eq!(result, Err(ViolationKind::SpeedHack));
}

#[test]
fn velocity_validator_clamps_magnitude() {
    let world = World::new();
    let mut c = ValidationCtx::defaults(&world);
    c.max_velocity = 10.0;
    let prev = Velocity::zero();
    let curr = Velocity::new(Vec3::new(100.0, 0.0, 0.0));
    let result = curr.validate(&prev, 1.0, &c);
    assert_eq!(result, Err(ViolationKind::OverSpeed));
    let clamped = curr.clamp(&prev, &c);
    assert!((clamped.magnitude() - 10.0).abs() < 1e-4);
}

#[test]
fn velocity_validator_accepts_within_cap() {
    let world = World::new();
    let prev = Velocity::zero();
    let curr = Velocity::new(Vec3::new(3.0, 4.0, 0.0));
    assert!(curr.validate(&prev, 1.0, &ctx(&world)).is_ok());
}

#[test]
fn health_validator_rejects_negative() {
    let world = World::new();
    let prev = Health::full(100.0);
    let curr = Health::new(-10.0, 100.0);
    let result = curr.validate(&prev, 1.0, &ctx(&world));
    assert_eq!(result, Err(ViolationKind::HealthRange));
}

#[test]
fn health_validator_clamps_negative_to_zero() {
    let world = World::new();
    let prev = Health::full(100.0);
    let curr = Health::new(-10.0, 100.0);
    let clamped = curr.clamp(&prev, &ctx(&world));
    assert_eq!(clamped.current, 0.0);
    assert_eq!(clamped.max, 100.0);
}

#[test]
fn health_validator_clamps_above_max() {
    let world = World::new();
    let prev = Health::full(100.0);
    let curr = Health::new(250.0, 100.0);
    assert_eq!(curr.validate(&prev, 1.0, &ctx(&world)), Err(ViolationKind::HealthRange));
    let clamped = curr.clamp(&prev, &ctx(&world));
    assert_eq!(clamped.current, 100.0);
}
