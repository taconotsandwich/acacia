//! The `Rigidbody3D` calls of declared-access scripts, which name
//! `Rigidbody3D` in `call_read` or `call_write` as a game names it, through
//! the `script` module: each call reaches what the call type claims, and a
//! write or push from a script that declared `Rigidbody3D` for reading, or a
//! call from one that left it out, faults the frame.

use acacia_core::{Entity, Quaternion, Vector3};
use acacia_ecs::transform3d::Transform3D;
use acacia_physics_core::script::RigidbodyError;
use acacia_script_host::test_harness::ScriptHarness;
use acacia_script_rs::script::{ScriptCtx, Update, script};

use super::{add_physics, built_body};
use crate::resources::{ForceBuffer3D, ForceEntry3D};
use crate::script::Rigidbody3D;
use crate::test_support::Body;

const POINT: Vector3 = Vector3::new(1.0, 2.0, 3.0);

fn turn() -> Quaternion {
    Quaternion::create_from_axis_angle(Vector3::UNIT_Y, 0.5)
}

/// The linear and angular velocity, mass, center of mass and sleep of a body.
type BodyRead = (Vector3, Vector3, f32, Vector3, bool);

/// Reads its node's body, declaring `Rigidbody3D` for reading.
#[script(access(call_read(Rigidbody3D)))]
#[derive(Clone, Default)]
struct BodyReader {
    read: Option<Result<BodyRead, RigidbodyError>>,
}

impl Update for BodyReader {
    fn update(&mut self, cx: &mut ScriptCtx) {
        let node = cx.entity();
        self.read = Some(read_body(cx, node));
    }
}

fn read_body(cx: &ScriptCtx<'_>, node: Entity) -> Result<BodyRead, RigidbodyError> {
    Ok((
        Rigidbody3D::linear_velocity(cx, node)?,
        Rigidbody3D::angular_velocity(cx, node)?,
        Rigidbody3D::mass(cx, node)?,
        Rigidbody3D::center_of_mass(cx, node)?,
        Rigidbody3D::is_sleeping(cx, node)?,
    ))
}

/// Puts its node's body to sleep and reads that it sleeps, then wakes it,
/// sets its velocities and moves it, declaring `Rigidbody3D` writable.
#[script(access(call_write(Rigidbody3D)))]
#[derive(Clone, Default)]
struct BodyWriter {
    slept: Option<Result<bool, RigidbodyError>>,
}

impl Update for BodyWriter {
    fn update(&mut self, cx: &mut ScriptCtx) {
        self.slept = Some(write_body(cx));
    }
}

fn write_body(cx: &mut ScriptCtx<'_>) -> Result<bool, RigidbodyError> {
    let node = cx.entity();
    Rigidbody3D::sleep(cx, node)?;
    let slept = Rigidbody3D::is_sleeping(cx, node)?;
    Rigidbody3D::wake_up(cx, node)?;
    Rigidbody3D::set_linear_velocity(cx, node, Vector3::UNIT_X)?;
    Rigidbody3D::set_angular_velocity(cx, node, Vector3::UNIT_Y)?;
    Rigidbody3D::move_position(cx, node, Vector3::UNIT_Z)?;
    Rigidbody3D::move_rotation(cx, node, turn())?;
    Ok(slept)
}

/// Pushes its node's body every way there is, declaring `Rigidbody3D`
/// writable.
#[script(access(call_write(Rigidbody3D)))]
#[derive(Clone, Default)]
struct ForcePusher {
    pushed: Option<Result<(), RigidbodyError>>,
}

impl Update for ForcePusher {
    fn update(&mut self, cx: &mut ScriptCtx) {
        self.pushed = Some(push(cx));
    }
}

fn push(cx: &mut ScriptCtx<'_>) -> Result<(), RigidbodyError> {
    let node = cx.entity();
    Rigidbody3D::add_force(cx, node, Vector3::UNIT_X)?;
    Rigidbody3D::add_impulse(cx, node, Vector3::UNIT_Y)?;
    Rigidbody3D::add_torque(cx, node, Vector3::UNIT_Z)?;
    Rigidbody3D::add_torque_impulse(cx, node, -Vector3::UNIT_X)?;
    Rigidbody3D::add_force_at_position(cx, node, -Vector3::UNIT_Y, POINT)?;
    Rigidbody3D::add_impulse_at_position(cx, node, -Vector3::UNIT_Z, POINT)
}

/// Sets its node's velocity, declaring `Rigidbody3D` for reading alone.
#[script(access(call_read(Rigidbody3D)))]
#[derive(Clone, Default)]
struct ReadOnlyBodyWriter {
    written: Option<Result<(), RigidbodyError>>,
}

impl Update for ReadOnlyBodyWriter {
    fn update(&mut self, cx: &mut ScriptCtx) {
        let node = cx.entity();
        self.written = Some(Rigidbody3D::set_linear_velocity(cx, node, Vector3::UNIT_X));
    }
}

/// Pushes its node's body, declaring `Rigidbody3D` for reading alone.
#[script(access(call_read(Rigidbody3D)))]
#[derive(Clone, Default)]
struct ReadOnlyForcePusher {
    pushed: Option<Result<(), RigidbodyError>>,
}

impl Update for ReadOnlyForcePusher {
    fn update(&mut self, cx: &mut ScriptCtx) {
        let node = cx.entity();
        self.pushed = Some(Rigidbody3D::add_force(cx, node, Vector3::UNIT_X));
    }
}

/// Reads its node's velocity, declaring the transform but not `Rigidbody3D`.
#[script(access(read(Transform3D)))]
#[derive(Clone, Default)]
struct UndeclaredBodyReader {
    read: Option<Result<Vector3, RigidbodyError>>,
}

impl Update for UndeclaredBodyReader {
    fn update(&mut self, cx: &mut ScriptCtx) {
        let node = cx.entity();
        self.read = Some(Rigidbody3D::linear_velocity(cx, node));
    }
}

/// A harness with a node whose rigidbody the physics world has built as
/// `body`, and the node's transform: everything `Rigidbody3D` claims.
fn built(body: Body) -> (ScriptHarness, Entity) {
    let mut harness = ScriptHarness::new();
    let node = harness.spawn();
    harness.add_component(node, Rigidbody3D::default());
    harness.add_component(node, Transform3D::identity());
    add_physics(&mut harness, &[(node, body)]);
    (harness, node)
}

#[test]
fn a_script_declaring_the_rigidbody_for_reading_reads_a_body_before_it_is_built() {
    let mut harness = ScriptHarness::new();
    let node = harness.spawn();
    harness.add_component(node, Rigidbody3D::default().with_mass_override(Some(3.0)).unwrap());
    harness.add_component(node, Transform3D::identity().with_local_position(POINT));
    add_physics(&mut harness, &[]);
    harness.ctx(node, |ctx| {
        Rigidbody3D::set_linear_velocity(ctx, node, Vector3::UNIT_X).unwrap();
        Rigidbody3D::set_angular_velocity(ctx, node, Vector3::UNIT_Y).unwrap();
    });
    harness.attach(node, BodyReader::default());

    harness.update();

    let read = harness.script::<BodyReader, _>(node, |reader, _| reader.read);
    assert_eq!(read, Some(Ok((Vector3::UNIT_X, Vector3::UNIT_Y, 3.0, POINT, false))));
}

#[test]
fn a_script_declaring_the_rigidbody_writable_writes_the_built_body() {
    let (mut harness, node) = built(Body::default());
    harness.attach(node, BodyWriter::default());

    harness.update();

    let slept = harness.script::<BodyWriter, _>(node, |writer, _| writer.slept);
    assert_eq!(slept, Some(Ok(true)));
    assert_eq!(
        built_body(&mut harness, node),
        Body {
            linear_velocity: Vector3::UNIT_X,
            angular_velocity: Vector3::UNIT_Y,
            target_position: Some(Vector3::UNIT_Z),
            target_rotation: Some(turn()),
            ..Body::default()
        }
    );
}

#[test]
fn a_script_declaring_the_rigidbody_writable_queues_every_push() {
    let (mut harness, node) = built(Body::default());
    harness.attach(node, ForcePusher::default());

    harness.update();

    let pushed = harness.script::<ForcePusher, _>(node, |pusher, _| pusher.pushed);
    let queued = harness.ctx(node, |ctx| {
        ctx.resource_mut::<ForceBuffer3D>().map(|mut forces| forces.drain())
    });
    assert_eq!(pushed, Some(Ok(())));
    assert_eq!(
        queued,
        Some(vec![
            ForceEntry3D::Force {
                entity: node,
                force: Vector3::UNIT_X
            },
            ForceEntry3D::Impulse {
                entity: node,
                impulse: Vector3::UNIT_Y
            },
            ForceEntry3D::Torque {
                entity: node,
                torque: Vector3::UNIT_Z
            },
            ForceEntry3D::TorqueImpulse {
                entity: node,
                impulse: -Vector3::UNIT_X
            },
            ForceEntry3D::ForceAtPoint {
                entity: node,
                force: -Vector3::UNIT_Y,
                point: POINT
            },
            ForceEntry3D::ImpulseAtPoint {
                entity: node,
                impulse: -Vector3::UNIT_Z,
                point: POINT
            },
        ])
    );
}

#[test]
#[should_panic(expected = "`acacia_physics3d::ReadOnlyBodyWriter::update` faulted in Update on ")]
fn a_body_write_from_a_script_declaring_the_rigidbody_for_reading_faults() {
    let (mut harness, node) = built(Body::default());
    harness.attach(node, ReadOnlyBodyWriter::default());
    harness.update();
}

#[test]
#[should_panic(expected = "`acacia_physics3d::ReadOnlyForcePusher::update` faulted in Update on ")]
fn a_push_from_a_script_declaring_the_rigidbody_for_reading_faults() {
    let (mut harness, node) = built(Body::default());
    harness.attach(node, ReadOnlyForcePusher::default());
    harness.update();
}

#[test]
#[should_panic(expected = "`acacia_physics3d::UndeclaredBodyReader::update` faulted in Update on ")]
fn a_body_read_from_a_script_not_declaring_the_rigidbody_faults() {
    let (mut harness, node) = built(Body::default());
    harness.attach(node, UndeclaredBodyReader::default());
    harness.update();
}
