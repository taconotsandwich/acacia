use acacia_core::{Entity, Vector2, Vector3};
use acacia_script_host::test_harness::ScriptHarness;
use acacia_script_rs::script::{ScriptCtx, Update, script};

use crate::character::{
    CharacterController, CharacterControllerError, CharacterMotionBuffer2D, CharacterMotionBuffer3D,
};

/// Moves its node in both dimensions, declaring both controllers writable.
#[script(access(call_write(CharacterController<Vector2>, CharacterController<Vector3>)))]
#[derive(Clone, Default)]
struct CharacterMover {
    moved: Option<[Result<(), CharacterControllerError>; 2]>,
}

impl Update for CharacterMover {
    fn update(&mut self, cx: &mut ScriptCtx) {
        let node = cx.entity();
        self.moved = Some([
            CharacterController::<Vector2>::move_by(cx, node, Vector2::UNIT_X),
            CharacterController::<Vector3>::move_by(cx, node, Vector3::UNIT_Y),
        ]);
    }
}

/// Moves its node in 3D, declaring the 3D controller for reading alone. Its
/// reads claim nothing, and a declaration that reaches nothing is refused, so
/// the script also names the node's children.
#[script(access(read(Children), call_read(CharacterController<Vector3>)))]
#[derive(Clone, Default)]
struct ReadOnlyCharacterMover {
    moved: Option<Result<(), CharacterControllerError>>,
}

impl Update for ReadOnlyCharacterMover {
    fn update(&mut self, cx: &mut ScriptCtx) {
        let node = cx.entity();
        self.moved = Some(CharacterController::<Vector3>::move_by(cx, node, Vector3::UNIT_Y));
    }
}

/// Moves its node in 3D, declaring the 2D controller writable but not the 3D
/// one.
#[script(access(call_write(CharacterController<Vector2>)))]
#[derive(Clone, Default)]
struct OtherDimensionMover {
    moved: Option<Result<(), CharacterControllerError>>,
}

impl Update for OtherDimensionMover {
    fn update(&mut self, cx: &mut ScriptCtx) {
        let node = cx.entity();
        self.moved = Some(CharacterController::<Vector3>::move_by(cx, node, Vector3::UNIT_Y));
    }
}

/// The motions a buffer holds, in the order they came, or `None` without the
/// buffer.
type Queued<V> = Option<Vec<(Entity, V)>>;

/// The motions queued in each dimension's buffer.
fn queued(harness: &mut ScriptHarness, node: Entity) -> (Queued<Vector2>, Queued<Vector3>) {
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
            CharacterController::<Vector3>::move_by(ctx, node, Vector3::UNIT_X),
            CharacterController::<Vector3>::move_by(ctx, other, Vector3::UNIT_Y),
            CharacterController::<Vector2>::move_by(ctx, node, -Vector2::UNIT_X),
            CharacterController::<Vector3>::move_by(ctx, node, Vector3::UNIT_Z),
        ]
    });

    assert_eq!(moved, [Ok(()); 4]);
    assert_eq!(
        queued(&mut harness, node),
        (
            Some(vec![(node, -Vector2::UNIT_X)]),
            Some(vec![
                (node, Vector3::UNIT_X),
                (other, Vector3::UNIT_Y),
                (node, Vector3::UNIT_Z)
            ])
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
            CharacterController::<Vector3>::move_by(ctx, node, Vector3::new(0.0, f32::NAN, 0.0)),
            CharacterController::<Vector3>::move_by(ctx, dead, Vector3::splat(f32::INFINITY)),
            CharacterController::<Vector2>::move_by(ctx, node, Vector2::new(f32::NEG_INFINITY, 0.0)),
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
            CharacterController::<Vector3>::move_by(ctx, dead, Vector3::UNIT_X).err(),
            CharacterController::<Vector2>::move_by(ctx, dead, Vector2::UNIT_X).err(),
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
            CharacterController::<Vector2>::move_by(ctx, node, Vector2::UNIT_X),
            CharacterController::<Vector3>::move_by(ctx, node, Vector3::UNIT_X),
        )
    });

    assert_eq!(moved, (Err(CharacterControllerError::MissingMotionBuffer), Ok(())));
    assert_eq!(queued(&mut harness, node), (None, Some(vec![(node, Vector3::UNIT_X)])));
}

#[test]
fn a_script_declaring_both_controllers_writable_queues_a_move_in_each() {
    let (mut harness, node) = with_buffers();
    harness.attach(node, CharacterMover::default());

    harness.update();

    let moved = harness.script::<CharacterMover, _>(node, |mover, _| mover.moved);
    assert_eq!(moved, Some([Ok(()); 2]));
    assert_eq!(
        queued(&mut harness, node),
        (Some(vec![(node, Vector2::UNIT_X)]), Some(vec![(node, Vector3::UNIT_Y)]))
    );
}

#[test]
#[should_panic(expected = "`acacia_physics_core::ReadOnlyCharacterMover::update` faulted in Update on ")]
fn a_move_from_a_script_declaring_the_controller_for_reading_faults() {
    let (mut harness, node) = with_buffers();
    harness.attach(node, ReadOnlyCharacterMover::default());
    harness.update();
}

#[test]
#[should_panic(expected = "`acacia_physics_core::OtherDimensionMover::update` faulted in Update on ")]
fn a_move_from_a_script_declaring_the_other_dimensions_controller_faults() {
    let (mut harness, node) = with_buffers();
    harness.attach(node, OtherDimensionMover::default());
    harness.update();
}
