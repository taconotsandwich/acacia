use core::f32::consts::FRAC_PI_2;

use glam::{Quat, Vec3};

use super::{Transform3D, WorldTransform3D, combine, vec3_approx_eq};

fn quat_approx_eq(a: Quat, b: Quat) -> bool {
    a.dot(b).abs() > 1.0 - 1e-5
}

/// A parent turned a quarter about +Y, scaled by two and moved off the
/// origin, so every helper has rotation, scale and translation to get right.
/// The scale is uniform so a child's world rotation has no shear in it.
fn parent() -> WorldTransform3D {
    WorldTransform3D::from_parts(
        Vec3::new(1.0, 2.0, 3.0),
        Quat::from_rotation_y(FRAC_PI_2),
        Vec3::splat(2.0),
    )
}

#[test]
fn world_axes_follow_the_world_rotation() {
    let pose = parent();
    assert!(vec3_approx_eq(pose.forward(), Vec3::X));
    assert!(vec3_approx_eq(pose.right(), Vec3::NEG_Z));
    assert!(vec3_approx_eq(pose.up(), Vec3::Y));
}

#[test]
fn points_round_trip_through_scale_rotation_and_translation() {
    let pose = parent();
    let local = Vec3::new(0.5, -1.0, 2.0);
    let world = pose.transform_point(local);
    assert!(vec3_approx_eq(world, Vec3::new(1.0 + 4.0, 2.0 - 2.0, 3.0 - 1.0)));
    assert!(vec3_approx_eq(pose.inverse_transform_point(world), local));
}

#[test]
fn an_axis_scaled_to_zero_maps_back_to_zero() {
    let pose = WorldTransform3D::from_parts(Vec3::ZERO, Quat::IDENTITY, Vec3::new(0.0, 2.0, 1.0));
    assert!(vec3_approx_eq(
        pose.inverse_transform_point(Vec3::new(5.0, 4.0, 3.0)),
        Vec3::new(0.0, 2.0, 3.0)
    ));
}

#[test]
fn directions_ignore_position_and_scale() {
    let pose = parent();
    assert!(vec3_approx_eq(pose.transform_direction(Vec3::Z), Vec3::X));
    assert!(vec3_approx_eq(pose.inverse_transform_direction(Vec3::X), Vec3::Z));
}

#[test]
fn move_local_adds_in_parent_space() {
    let mut child = Transform3D::identity().with_local_position(Vec3::new(1.0, 1.0, 1.0));
    child.move_local(Vec3::new(0.5, 0.0, -1.0));
    assert!(vec3_approx_eq(child.local_position(), Vec3::new(1.5, 1.0, 0.0)));
}

#[test]
fn move_world_adds_in_world_space_under_a_parent() {
    let parent = parent();
    let mut child = Transform3D::identity().with_local_position(Vec3::new(0.5, 1.0, -1.0));
    let before = combine(&parent, &child).position();
    child.move_world(&parent, Vec3::new(1.0, -2.0, 0.5));
    assert!(vec3_approx_eq(
        combine(&parent, &child).position(),
        before + Vec3::new(1.0, -2.0, 0.5)
    ));
}

#[test]
fn rotate_local_applies_before_the_local_rotation() {
    let start = Quat::from_rotation_x(0.3);
    let turn = Quat::from_rotation_y(0.7);
    let mut child = Transform3D::identity().with_local_rotation(start);
    child.rotate_local(turn);
    assert!(quat_approx_eq(child.local_rotation(), turn * start));
}

#[test]
fn rotate_world_applies_in_world_space_under_a_parent() {
    let parent = parent();
    let turn = Quat::from_rotation_x(0.4);
    let mut child = Transform3D::identity().with_local_rotation(Quat::from_rotation_z(0.2));
    let before = combine(&parent, &child).rotation();
    child.rotate_world(&parent, turn);
    assert!(quat_approx_eq(combine(&parent, &child).rotation(), turn * before));
}

#[test]
fn look_at_points_the_world_forward_at_the_target() {
    let parent = WorldTransform3D::from_parts(Vec3::new(1.0, 0.0, 0.0), Quat::from_rotation_y(0.5), Vec3::ONE);
    let mut child = Transform3D::identity().with_local_position(Vec3::new(0.0, 1.0, 0.0));
    let target = Vec3::new(4.0, 5.0, -2.0);
    child.look_at(&parent, target);
    let world = combine(&parent, &child);
    assert!(vec3_approx_eq(world.forward(), (target - world.position()).normalize()));
    assert!(world.up().y > 0.0, "up stays on the world-up side");
}

#[test]
fn look_at_straight_up_stays_finite() {
    let mut child = Transform3D::identity();
    child.look_at(&WorldTransform3D::identity(), Vec3::new(0.0, 3.0, 0.0));
    let world = child.to_world();
    assert!(vec3_approx_eq(world.forward(), Vec3::Y));
    assert!(world.rotation().is_finite());
}

#[test]
fn look_at_a_target_on_the_node_leaves_the_rotation() {
    let start = Quat::from_rotation_y(1.0);
    let mut child = Transform3D::identity()
        .with_local_position(Vec3::new(1.0, 2.0, 3.0))
        .with_local_rotation(start);
    child.look_at(&WorldTransform3D::identity(), Vec3::new(1.0, 2.0, 3.0 + 5e-5));
    assert_eq!(child.local_rotation(), start);
}

#[test]
fn set_world_pose_lands_the_child_on_the_pose() {
    let parent = parent();
    let pose = WorldTransform3D::from_parts(
        Vec3::new(-2.0, 4.0, 1.0),
        Quat::from_rotation_x(0.6),
        Vec3::new(4.0, 6.0, 8.0),
    );
    let mut child = Transform3D::identity();
    child.set_world_pose(&parent, &pose);
    let world = combine(&parent, &child);
    assert!(vec3_approx_eq(world.position(), pose.position()));
    assert!(quat_approx_eq(world.rotation(), pose.rotation()));
    assert!(vec3_approx_eq(child.local_scale(), Vec3::new(2.0, 3.0, 4.0)));
}

#[test]
fn set_world_scale_gives_zero_where_the_parent_scale_is_zero() {
    let parent = WorldTransform3D::from_parts(Vec3::ZERO, Quat::IDENTITY, Vec3::new(0.0, 2.0, 4.0));
    let mut child = Transform3D::identity();
    child.set_world_scale(&parent, Vec3::new(3.0, 3.0, 3.0));
    assert!(vec3_approx_eq(child.local_scale(), Vec3::new(0.0, 1.5, 0.75)));
}
