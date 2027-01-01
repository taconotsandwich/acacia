//! The `Rigidbody2D` calls of declared-access scripts, which name
//! `Rigidbody2D` in `call_read` or `call_write` as a game names it, through
//! the `script` module: each call reaches what the call type claims, and a
//! write or push from a script that declared `Rigidbody2D` for reading, or a
//! call from one that left it out, faults the frame.

use acacia_core::{Entity, Vector2};
use acacia_physics_core::script::RigidbodyError;
use acacia_script_host::test_harness::ScriptHarness;
use acacia_script_rs::script::{ScriptCtx, Update, script};

use super::{add_physics, body_in};
use crate::components::WorldId2D;
use crate::resources::{ForceBuffer2D, ForceEntry2D};
use crate::script::Rigidbody2D;
use crate::test_support::Body;

const POINT: Vector2 = Vector2::new(1.0, 2.0);

/// Reads its node's velocities, declaring `Rigidbody2D` for reading.
#[script(access(call_read(Rigidbody2D)))]
#[derive(Clone, Default)]
struct BodyReader {
    read: Option<Result<(Vector2, f32), RigidbodyError>>,
}

impl Update for BodyReader {
    fn update(&mut self, cx: &mut ScriptCtx) {
        let node = cx.entity();
        self.read = Some(read_body(cx, node));
    }
}

fn read_body(cx: &ScriptCtx<'_>, node: Entity) -> Result<(Vector2, f32), RigidbodyError> {
    Ok((
        Rigidbody2D::linear_velocity(cx, node)?,
        Rigidbody2D::angular_velocity(cx, node)?,
    ))
}

/// Halves its node's gravity scale, then wakes its body and sets its
/// velocities, declaring `Rigidbody2D` writable.
#[script(access(call_write(Rigidbody2D)))]
#[derive(Clone, Default)]
struct BodyWriter {
    written: Option<Result<(), RigidbodyError>>,
}

impl Update for BodyWriter {
    fn update(&mut self, cx: &mut ScriptCtx) {
        self.written = Some(write_body(cx));
    }
}

fn write_body(cx: &mut ScriptCtx<'_>) -> Result<(), RigidbodyError> {
    let node = cx.entity();
    Rigidbody2D::of(cx, node)
        .ok_or(RigidbodyError::MissingRigidbody)?
        .set_gravity_scale(0.5)
        .unwrap();
    Rigidbody2D::wake_up(cx, node)?;
    Rigidbody2D::set_linear_velocity(cx, node, Vector2::UNIT_Y)?;
    Rigidbody2D::set_angular_velocity(cx, node, -2.0)
}

/// Pushes its node's body every way there is, declaring `Rigidbody2D`
/// writable.
#[script(access(call_write(Rigidbody2D)))]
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
    Rigidbody2D::add_force(cx, node, Vector2::UNIT_X)?;
    Rigidbody2D::add_impulse(cx, node, Vector2::UNIT_Y)?;
    Rigidbody2D::add_torque(cx, node, 3.0)?;
    Rigidbody2D::add_torque_impulse(cx, node, -3.0)?;
    Rigidbody2D::add_force_at_position(cx, node, -Vector2::UNIT_X, POINT)?;
    Rigidbody2D::add_impulse_at_position(cx, node, -Vector2::UNIT_Y, POINT)
}

/// Sets its node's velocity, declaring `Rigidbody2D` for reading alone.
#[script(access(call_read(Rigidbody2D)))]
#[derive(Clone, Default)]
struct ReadOnlyBodyWriter {
    written: Option<Result<(), RigidbodyError>>,
}

impl Update for ReadOnlyBodyWriter {
    fn update(&mut self, cx: &mut ScriptCtx) {
        let node = cx.entity();
        self.written = Some(Rigidbody2D::set_linear_velocity(cx, node, Vector2::UNIT_X));
    }
}

/// Pushes its node's body, declaring `Rigidbody2D` for reading alone.
#[script(access(call_read(Rigidbody2D)))]
#[derive(Clone, Default)]
struct ReadOnlyForcePusher {
    pushed: Option<Result<(), RigidbodyError>>,
}

impl Update for ReadOnlyForcePusher {
    fn update(&mut self, cx: &mut ScriptCtx) {
        let node = cx.entity();
        self.pushed = Some(Rigidbody2D::add_force(cx, node, Vector2::UNIT_X));
    }
}

/// Halves its node's gravity scale, declaring `Rigidbody2D` for reading
/// alone.
#[script(access(call_read(Rigidbody2D)))]
#[derive(Clone, Default)]
struct ReadOnlyScaler;

impl Update for ReadOnlyScaler {
    fn update(&mut self, cx: &mut ScriptCtx) {
        let node = cx.entity();
        if let Some(rigidbody) = Rigidbody2D::of(cx, node) {
            rigidbody.set_gravity_scale(0.5).unwrap();
        }
    }
}

/// Reads its node's velocity, declaring the rigidbody but not the
/// `Rigidbody2D` calls.
#[script(access(read(Rigidbody2D)))]
#[derive(Clone, Default)]
struct UndeclaredBodyReader {
    read: Option<Result<Vector2, RigidbodyError>>,
}

impl Update for UndeclaredBodyReader {
    fn update(&mut self, cx: &mut ScriptCtx) {
        let node = cx.entity();
        self.read = Some(Rigidbody2D::linear_velocity(cx, node));
    }
}

/// A harness with a node whose rigidbody world 0 has built as `body`.
fn built(body: Body) -> (ScriptHarness, Entity) {
    let mut harness = ScriptHarness::new();
    let node = harness.spawn();
    harness.add_component(node, Rigidbody2D::default());
    add_physics(&mut harness, &[(node, body)]);
    (harness, node)
}

#[test]
fn a_script_declaring_the_rigidbody_for_reading_reads_the_built_body() {
    let (mut harness, node) = built(Body {
        linear_velocity: Vector2::UNIT_X,
        angular_velocity: 2.0,
        asleep: false,
    });
    harness.attach(node, BodyReader::default());

    harness.update();

    let read = harness.script::<BodyReader, _>(node, |reader, _| reader.read);
    assert_eq!(read, Some(Ok((Vector2::UNIT_X, 2.0))));
}

#[test]
fn a_script_declaring_the_rigidbody_writable_writes_it_and_its_body() {
    let (mut harness, node) = built(Body {
        asleep: true,
        ..Body::default()
    });
    harness.attach(node, BodyWriter::default());

    harness.update();

    let written = harness.script::<BodyWriter, _>(node, |writer, _| writer.written);
    let gravity = harness.ctx(node, |ctx| {
        ctx.get_on::<Rigidbody2D>(node)
            .map(|rigidbody| rigidbody.gravity_scale())
    });
    assert_eq!(written, Some(Ok(())));
    assert_eq!(gravity, Some(0.5));
    assert_eq!(
        body_in(&mut harness, WorldId2D(0), node),
        Some(Body {
            linear_velocity: Vector2::UNIT_Y,
            angular_velocity: -2.0,
            asleep: false,
        })
    );
}

#[test]
fn a_script_declaring_the_rigidbody_writable_queues_every_push() {
    let (mut harness, node) = built(Body::default());
    harness.attach(node, ForcePusher::default());

    harness.update();

    let pushed = harness.script::<ForcePusher, _>(node, |pusher, _| pusher.pushed);
    let queued = harness.ctx(node, |ctx| {
        ctx.resource_mut::<ForceBuffer2D>().map(|mut forces| forces.drain())
    });
    assert_eq!(pushed, Some(Ok(())));
    assert_eq!(
        queued,
        Some(vec![
            ForceEntry2D::Force {
                entity: node,
                force: Vector2::UNIT_X
            },
            ForceEntry2D::Impulse {
                entity: node,
                impulse: Vector2::UNIT_Y
            },
            ForceEntry2D::Torque {
                entity: node,
                torque: 3.0
            },
            ForceEntry2D::TorqueImpulse {
                entity: node,
                impulse: -3.0
            },
            ForceEntry2D::ForceAtPoint {
                entity: node,
                force: -Vector2::UNIT_X,
                point: POINT
            },
            ForceEntry2D::ImpulseAtPoint {
                entity: node,
                impulse: -Vector2::UNIT_Y,
                point: POINT
            },
        ])
    );
}

#[test]
#[should_panic(expected = "`acacia_physics2d::ReadOnlyBodyWriter::update` faulted in Update on ")]
fn a_body_write_from_a_script_declaring_the_rigidbody_for_reading_faults() {
    let (mut harness, node) = built(Body::default());
    harness.attach(node, ReadOnlyBodyWriter::default());
    harness.update();
}

#[test]
#[should_panic(expected = "`acacia_physics2d::ReadOnlyForcePusher::update` faulted in Update on ")]
fn a_push_from_a_script_declaring_the_rigidbody_for_reading_faults() {
    let (mut harness, node) = built(Body::default());
    harness.attach(node, ReadOnlyForcePusher::default());
    harness.update();
}

#[test]
#[should_panic(expected = "`acacia_physics2d::ReadOnlyScaler::update` faulted in Update on ")]
fn a_rigidbody_write_from_a_script_declaring_the_rigidbody_for_reading_faults() {
    let (mut harness, node) = built(Body::default());
    harness.attach(node, ReadOnlyScaler);
    harness.update();
}

#[test]
#[should_panic(expected = "`acacia_physics2d::UndeclaredBodyReader::update` faulted in Update on ")]
fn a_body_read_from_a_script_not_declaring_the_rigidbody_calls_faults() {
    let (mut harness, node) = built(Body::default());
    harness.attach(node, UndeclaredBodyReader::default());
    harness.update();
}
