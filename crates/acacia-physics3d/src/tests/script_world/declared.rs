//! The `Physics3D` calls of declared-access scripts, which name `Physics3D`
//! in `call_read` or `call_write` as a game names it, through the `script`
//! module: each call reaches what the call type claims, and a write from a
//! script that declared `Physics3D` for reading, or a query from one that
//! left it out, faults the frame.

use acacia_core::{Entity, Vector3};
use acacia_ecs::transform3d::Transform3D;
use acacia_script_host::test_harness::ScriptHarness;
use acacia_script_rs::script::{ScriptCtx, Update, script};

use super::{Answers, ask_every_query, filter, harness_with_world, settings};
use crate::script::{Physics3D, PhysicsDebugFlags, PhysicsQueryFilter3D, QueryTriggerMode3D};
use crate::test_support::{PUSH, Queries, Query, far_hit, hit, overlap};
use crate::{PhysicsDebugConfig, PhysicsSettings3D};

const GRAVITY: Vector3 = Vector3::new(0.5, -3.5, 1.25);

fn flags() -> PhysicsDebugFlags {
    PhysicsDebugFlags::CONTACT_POINTS | PhysicsDebugFlags::JOINT_LIMITS
}

/// Asks every scene query with a filter that takes its trigger mode from the
/// settings, declaring `Physics3D` for reading.
#[script(access(call_read(Physics3D)))]
#[derive(Clone, Default)]
struct WorldAsker {
    answers: Option<Answers>,
}

impl Update for WorldAsker {
    fn update(&mut self, cx: &mut ScriptCtx) {
        self.answers = Some(ask_every_query(cx, filter(QueryTriggerMode3D::UseGlobal)));
    }
}

/// The filter the backend was asked `query` with.
fn filter_of(query: &Query) -> PhysicsQueryFilter3D {
    match query {
        Query::Raycast { filter, .. }
        | Query::RaycastAll { filter, .. }
        | Query::ShapeCast { filter, .. }
        | Query::Depenetration { filter, .. }
        | Query::OverlapSphere { filter, .. }
        | Query::OverlapBox { filter, .. }
        | Query::OverlapCapsule { filter, .. }
        | Query::PointInside { filter, .. } => *filter,
    }
}

/// Reads gravity and the debug switches, then sets them, declaring
/// `Physics3D` writable.
#[script(access(call_write(Physics3D)))]
#[derive(Clone, Default)]
struct SettingsWriter {
    before: Option<(Option<Vector3>, bool, PhysicsDebugFlags)>,
}

impl Update for SettingsWriter {
    fn update(&mut self, cx: &mut ScriptCtx) {
        self.before = Some((
            Physics3D::gravity(cx),
            Physics3D::debug_draw(cx),
            Physics3D::debug_flags(cx),
        ));
        Physics3D::set_gravity(cx, GRAVITY).expect("the gravity is finite");
        Physics3D::set_debug_draw(cx, true);
        Physics3D::set_debug_flags(cx, flags());
    }
}

/// Sets gravity, declaring `Physics3D` for reading alone.
#[script(access(call_read(Physics3D)))]
#[derive(Clone, Default)]
struct ReadOnlyGravityWriter;

impl Update for ReadOnlyGravityWriter {
    fn update(&mut self, cx: &mut ScriptCtx) {
        Physics3D::set_gravity(cx, GRAVITY).expect("the gravity is finite");
    }
}

/// Turns the debug drawing on, declaring `Physics3D` for reading alone.
#[script(access(call_read(Physics3D)))]
#[derive(Clone, Default)]
struct ReadOnlyDebugWriter;

impl Update for ReadOnlyDebugWriter {
    fn update(&mut self, cx: &mut ScriptCtx) {
        Physics3D::set_debug_draw(cx, true);
    }
}

/// Casts a ray, declaring the transform but not `Physics3D`.
#[script(access(read(Transform3D)))]
#[derive(Clone, Default)]
struct UndeclaredAsker;

impl Update for UndeclaredAsker {
    fn update(&mut self, cx: &mut ScriptCtx) {
        Physics3D::raycast(
            cx,
            Vector3::ZERO,
            Vector3::UNIT_Z,
            1.0,
            filter(QueryTriggerMode3D::UseGlobal),
        );
    }
}

/// A harness with a recording physics world, the settings and the debug
/// configuration: every resource `Physics3D` claims.
fn harness_with_physics() -> (ScriptHarness, Entity, Queries) {
    let (mut harness, node, queries) = harness_with_world();
    harness.insert_resource(settings(false));
    harness.insert_resource(PhysicsDebugConfig::default());
    (harness, node, queries)
}

#[test]
fn a_script_declaring_physics_for_reading_asks_every_query() {
    let (mut harness, node, queries) = harness_with_physics();
    harness.attach(node, WorldAsker::default());

    harness.update();

    let answers = harness.script::<WorldAsker, _>(node, |asker, _| asker.answers.clone());
    assert_eq!(
        answers,
        Some((
            [Some(hit()); 5],
            vec![hit(), far_hit()],
            [true; 4],
            [vec![overlap()], vec![overlap()], vec![overlap()], vec![overlap()]],
            Some(PUSH),
        ))
    );
    let asked: Vec<_> = queries.take().iter().map(filter_of).collect();
    assert_eq!(asked, vec![filter(QueryTriggerMode3D::Ignore); 15]);
}

#[test]
fn a_script_declaring_physics_writable_switches_gravity_and_debug_drawing() {
    let (mut harness, node, _) = harness_with_world();
    harness.insert_resource(PhysicsSettings3D::default());
    harness.insert_resource(PhysicsDebugConfig::default());
    harness.attach(node, SettingsWriter::default());

    harness.update();

    let before = harness.script::<SettingsWriter, _>(node, |writer, _| writer.before);
    let after = harness.ctx(node, |ctx| {
        (
            Physics3D::gravity(ctx),
            Physics3D::debug_draw(ctx),
            Physics3D::debug_flags(ctx),
        )
    });
    assert_eq!(
        before,
        Some((
            Some(PhysicsSettings3D::default().gravity),
            false,
            PhysicsDebugFlags::COLLIDER_SHAPES
        ))
    );
    assert_eq!(after, (Some(GRAVITY), true, flags()));
}

#[test]
#[should_panic(expected = "`acacia_physics3d::ReadOnlyGravityWriter::update` faulted in Update on ")]
fn a_gravity_write_from_a_script_declaring_physics_for_reading_faults() {
    let (mut harness, node, _) = harness_with_physics();
    harness.attach(node, ReadOnlyGravityWriter);
    harness.update();
}

#[test]
#[should_panic(expected = "`acacia_physics3d::ReadOnlyDebugWriter::update` faulted in Update on ")]
fn a_debug_switch_from_a_script_declaring_physics_for_reading_faults() {
    let (mut harness, node, _) = harness_with_physics();
    harness.attach(node, ReadOnlyDebugWriter);
    harness.update();
}

#[test]
#[should_panic(expected = "`acacia_physics3d::UndeclaredAsker::update` faulted in Update on ")]
fn a_query_from_a_script_not_declaring_physics_faults() {
    let (mut harness, node, _) = harness_with_physics();
    harness.add_component(node, Transform3D::identity());
    harness.attach(node, UndeclaredAsker);
    harness.update();
}
