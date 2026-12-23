use acacia_core::Entity;
use acacia_script_host::test_harness::ScriptHarness;
use glam::{Vec2, Vec3};

use crate::character::{
    CharacterController, CharacterControllerError, CharacterMotionBuffer2D, CharacterMotionBuffer3D,
};

/// The motions a buffer holds, in the order they came, or `None` without the
/// buffer.
type Queued<V> = Option<Vec<(Entity, V)>>;

/// The motions queued in each dimension's buffer.
fn queued(harness: &mut ScriptHarness, node: Entity) -> (Queued<Vec2>, Queued<Vec3>) {
    harness.ctx(node, |ctx| {
        (
            ctx.resource::<CharacterMotionBuffer2D>()
                .map(|motions| motions.motions.clone()),
            ctx.resource::<CharacterMotionBuffer3D>()
                .map(|motions| motions.motions.clone()),
        )
    })
}

/// A harness with both motion buffers and a node.
fn with_buffers() -> (ScriptHarness, Entity) {
    let mut harness = ScriptHarness::new();
    let node = harness.spawn();
    harness.insert_resource(CharacterMotionBuffer2D::new());
    harness.insert_resource(CharacterMotionBuffer3D::new());
    (harness, node)
}

#[test]
fn a_move_queues_in_the_buffer_of_its_dimension_in_order() {
    let (mut harness, node) = with_buffers();
    let other = harness.spawn();

    let moved = harness.ctx(node, |ctx| {
        [
            CharacterController::<Vec3>::move_by(ctx, node, Vec3::X),
            CharacterController::<Vec3>::move_by(ctx, other, Vec3::Y),
            CharacterController::<Vec2>::move_by(ctx, node, -Vec2::X),
            CharacterController::<Vec3>::move_by(ctx, node, Vec3::Z),
        ]
    });

    assert_eq!(moved, [Ok(()); 4]);
    assert_eq!(
        queued(&mut harness, node),
        (
            Some(vec![(node, -Vec2::X)]),
            Some(vec![(node, Vec3::X), (other, Vec3::Y), (node, Vec3::Z)])
        )
    );
}

#[test]
fn a_motion_that_is_not_finite_is_refused_before_the_node_is_checked() {
    let (mut harness, node) = with_buffers();
    let dead = harness.spawn();
    harness.destroy(dead);

    let refused = harness.ctx(node, |ctx| {
        [
            CharacterController::<Vec3>::move_by(ctx, node, Vec3::new(0.0, f32::NAN, 0.0)),
            CharacterController::<Vec3>::move_by(ctx, dead, Vec3::splat(f32::INFINITY)),
            CharacterController::<Vec2>::move_by(ctx, node, Vec2::new(f32::NEG_INFINITY, 0.0)),
        ]
    });

    assert_eq!(refused, [Err(CharacterControllerError::NotFinite("motion")); 3]);
    assert_eq!(queued(&mut harness, node), (Some(Vec::new()), Some(Vec::new())));
}

#[test]
fn a_dead_node_is_refused_and_nothing_is_queued() {
    let (mut harness, node) = with_buffers();
    let dead = harness.spawn();
    harness.destroy(dead);

    let refused = harness.ctx(node, |ctx| {
        [
            CharacterController::<Vec3>::move_by(ctx, dead, Vec3::X).err(),
            CharacterController::<Vec2>::move_by(ctx, dead, Vec2::X).err(),
        ]
    });

    assert_eq!(refused, [Some(CharacterControllerError::DeadNode); 2]);
    assert_eq!(queued(&mut harness, node), (Some(Vec::new()), Some(Vec::new())));
}

#[test]
fn an_app_without_the_buffer_of_the_dimension_refuses_the_move() {
    let mut harness = ScriptHarness::new();
    let node = harness.spawn();
    harness.insert_resource(CharacterMotionBuffer3D::new());

    let moved = harness.ctx(node, |ctx| {
        (
            CharacterController::<Vec2>::move_by(ctx, node, Vec2::X),
            CharacterController::<Vec3>::move_by(ctx, node, Vec3::X),
        )
    });

    assert_eq!(moved, (Err(CharacterControllerError::MissingMotionBuffer), Ok(())));
    assert_eq!(queued(&mut harness, node), (None, Some(vec![(node, Vec3::X)])));
}
