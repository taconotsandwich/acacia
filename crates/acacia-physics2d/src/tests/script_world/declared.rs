//! The `Physics2D` calls of declared-access scripts, which name `Physics2D`
//! in `call_read` or `call_write` as a game names it, through the `script`
//! module: each call reaches what the call type claims, and a write from a
//! script that declared `Physics2D` for reading, or a query from one that
//! left it out, faults the frame.

use acacia_core::Vector2;
use acacia_script_rs::script::{ScriptCtx, Update, script};

use super::{Answers, WORLD, answers, harness_with_settings, harness_with_world};
use crate::PhysicsSettings2D;
use crate::script::{Physics2D, Rigidbody2D};
use crate::test_support::{PUSH, far_hit, hit, overlap};

const SETTINGS_GRAVITY: Vector2 = Vector2::new(1.0, -7.5);
const GRAVITY: Vector2 = Vector2::new(0.5, -3.5);

/// Asks every scene query of [`WORLD`], declaring `Physics2D` for reading.
#[script(access(call_read(Physics2D)))]
#[derive(Clone, Default)]
struct WorldAsker {
    answers: Option<Answers>,
}

impl Update for WorldAsker {
    fn update(&mut self, cx: &mut ScriptCtx) {
        self.answers = Some(answers(cx, WORLD));
    }
}

/// Reads the default world's gravity, then sets it, declaring `Physics2D`
/// writable.
#[script(access(call_write(Physics2D)))]
#[derive(Clone, Default)]
struct GravityWriter {
    before: Option<Option<Vector2>>,
}

impl Update for GravityWriter {
    fn update(&mut self, cx: &mut ScriptCtx) {
        self.before = Some(Physics2D::gravity(cx, 0));
        Physics2D::set_gravity(cx, 0, GRAVITY).expect("the gravity is finite");
    }
}

/// Sets the default world's gravity, declaring `Physics2D` for reading
/// alone.
#[script(access(call_read(Physics2D)))]
#[derive(Clone, Default)]
struct ReadOnlyGravityWriter;

impl Update for ReadOnlyGravityWriter {
    fn update(&mut self, cx: &mut ScriptCtx) {
        Physics2D::set_gravity(cx, 0, GRAVITY).expect("the gravity is finite");
    }
}

/// Reads the default world's gravity, declaring the rigidbody but not
/// `Physics2D`.
#[script(access(read(Rigidbody2D)))]
#[derive(Clone, Default)]
struct UndeclaredGravityReader;

impl Update for UndeclaredGravityReader {
    fn update(&mut self, cx: &mut ScriptCtx) {
        Physics2D::gravity(cx, 0);
    }
}

#[test]
fn a_script_declaring_physics_for_reading_asks_every_query() {
    let (mut harness, node, queries) = harness_with_world();
    harness.insert_resource(PhysicsSettings2D::default());
    harness.attach(node, WorldAsker::default());

    harness.update();

    let answers = harness.script::<WorldAsker, _>(node, |asker, _| asker.answers.clone());
    assert_eq!(
        answers,
        Some((
            [Some(hit()); 4],
            vec![hit(), far_hit()],
            [true; 3],
            [vec![overlap()], vec![overlap()], vec![overlap()]],
            Some(PUSH),
        ))
    );
    assert_eq!(queries.take().len(), 12);
}

#[test]
fn a_script_declaring_physics_writable_sets_gravity() {
    let (mut harness, node) = harness_with_settings(SETTINGS_GRAVITY);
    harness.attach(node, GravityWriter::default());

    harness.update();

    let before = harness.script::<GravityWriter, _>(node, |writer, _| writer.before);
    let after = harness.ctx(node, |ctx| {
        let settings = ctx.resource::<PhysicsSettings2D>().map(|settings| settings.gravity);
        (Physics2D::gravity(ctx, 0), settings)
    });
    assert_eq!(before, Some(Some(SETTINGS_GRAVITY)));
    assert_eq!(after, (Some(GRAVITY), Some(GRAVITY)));
}

#[test]
#[should_panic(expected = "`acacia_physics2d::ReadOnlyGravityWriter::update` faulted in Update on ")]
fn a_gravity_write_from_a_script_declaring_physics_for_reading_faults() {
    let (mut harness, node) = harness_with_settings(SETTINGS_GRAVITY);
    harness.attach(node, ReadOnlyGravityWriter);
    harness.update();
}

#[test]
#[should_panic(expected = "`acacia_physics2d::UndeclaredGravityReader::update` faulted in Update on ")]
fn a_gravity_read_from_a_script_not_declaring_physics_faults() {
    let (mut harness, node) = harness_with_settings(SETTINGS_GRAVITY);
    harness.add_component(node, Rigidbody2D::default());
    harness.attach(node, UndeclaredGravityReader);
    harness.update();
}
