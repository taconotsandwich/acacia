use super::*;
use crate::{TestCommand, TestStatus};
use acacia_core::engine::EntityBits;
use acacia_ecs::{Entity, World};
use acacia_script_fields::PendingScriptFields;
use acacia_script_host::{
    attach::attach_pending_native_scripts, registry::NativeScriptRegistry, runners::run_native_fixed_update,
    runners::run_native_update, storage::register_script_components,
};
use acacia_script_rs::script::{FixedUpdate, Update, script};
use acacia_script_time::time::TimeSnapshot;

#[script]
#[derive(Clone, Default)]
struct GameplayFailure;

impl Update for GameplayFailure {
    fn update(&mut self, _cx: &mut ScriptCtx<'_>) {
        panic!("ordinary gameplay update failed");
    }
}

impl FixedUpdate for GameplayFailure {
    fn fixed_update(&mut self, _cx: &mut ScriptCtx<'_>) {
        panic!("ordinary gameplay fixed update failed");
    }
}

#[derive(Default)]
struct OtherwisePassingCase;

impl ScriptTest for OtherwisePassingCase {
    fn resume(&mut self, _cx: &mut ScriptCtx<'_>, test: &mut TestContext) -> Result<TestStep, TestFailure> {
        test.expect_log("ordinary gameplay update failed", 1);
        Ok(TestStep::Complete)
    }
}

#[linkme::distributed_slice(TEST_REGISTRATIONS)]
static PASS: fn() -> TestRegistration = || {
    let mut descriptor = registration().descriptor;
    descriptor.id = "faults::otherwise_pass".into();
    TestRegistration {
        descriptor,
        create: || Box::new(OtherwisePassingCase),
    }
};

fn stage_failure(world: &mut World, registry: &NativeScriptRegistry) -> Entity {
    let entity = world.spawn();
    let mut fields = PendingScriptFields::default();
    fields.insert_authored_fields_with_enabled(
        "acacia_test::GameplayFailure".to_owned(),
        acacia_binary::binary_value::encode_table(&Default::default()).unwrap(),
        true,
    );
    world.add_component(entity, fields);
    assert_eq!(attach_pending_native_scripts(world, registry).attached, 1);
    entity
}

#[test]
fn an_ordinary_gameplay_panic_fails_an_otherwise_successful_case() {
    let (mut world, registry, _) = execution::setup("faults::otherwise_pass");
    install_gameplay_fault_observer(&mut world).unwrap();
    let offender = stage_failure(&mut world, &registry);
    world.insert_resource(
        TimeSnapshot {
            frame_count: 17,
            ..Default::default()
        }
        .to_time(),
    );
    world.insert_resource(acacia_ecs::FixedTimestep {
        tick_count: 29,
        ..Default::default()
    });
    assert_eq!(run_native_update(&mut world, &registry).panicked, 1);
    let result = snapshot().unwrap();
    assert_eq!(result.status, TestStatus::Failed);
    assert_eq!(result.failures.len(), 1);
    let failure = &result.failures[0];
    assert_eq!(failure.kind, FailureKind::Script);
    assert_eq!(failure.actual.as_ref().unwrap()["callback"], "Update");
    assert_eq!(failure.actual.as_ref().unwrap()["frame"], 17);
    assert_eq!(failure.frame, Some(17));
    assert_eq!(failure.fixed_tick, Some(29));
    assert_eq!(failure.actual.as_ref().unwrap()["entity"]["index"], offender.index());
    assert!(matches!(drain_commands().as_slice(), [TestCommand::ExpectLog { .. }]));
    assert!(drain_gameplay_faults().is_empty());
    clear().unwrap();
}

#[test]
fn later_fixed_faults_remain_visible_to_the_host_after_the_case_body_finishes() {
    let (mut world, registry, _) = execution::setup("faults::otherwise_pass");
    install_gameplay_fault_observer(&mut world).unwrap();
    stage_failure(&mut world, &registry);
    run_native_update(&mut world, &registry);
    world.insert_resource(
        TimeSnapshot {
            frame_count: 18,
            ..Default::default()
        }
        .to_time(),
    );
    assert_eq!(run_native_fixed_update(&mut world, &registry).panicked, 1);
    let faults = drain_gameplay_faults();
    assert_eq!(faults.len(), 1);
    assert_eq!(faults[0].actual.as_ref().unwrap()["callback"], "FixedUpdate");
    assert_eq!(faults[0].actual.as_ref().unwrap()["frame"], 18);
    clear().unwrap();
    run_native_fixed_update(&mut world, &registry);
    assert!(drain_gameplay_faults().is_empty());
}

#[test]
fn a_host_without_a_native_case_collects_faults_from_another_callback_thread() {
    let mut registry = NativeScriptRegistry::new();
    registry.register_linked(None).unwrap();
    let mut world = World::new();
    register_script_components(&mut world, &mut registry).unwrap();
    PendingScriptFields::register(&mut world);
    install_gameplay_fault_observer(&mut world).unwrap();
    stage_failure(&mut world, &registry);
    let world = std::thread::spawn(move || {
        assert_eq!(run_native_update(&mut world, &registry).panicked, 1);
        world
    })
    .join()
    .unwrap();
    let failures = drain_gameplay_faults();
    assert_eq!(failures.len(), 1);
    assert_eq!(failures[0].kind, FailureKind::Script);
    clear_gameplay_fault_observer();
    assert!(drain_gameplay_faults().is_empty());
    drop(world);
}

#[test]
fn assertions_retain_caller_locations_and_reject_nonfinite_comparisons() {
    let assertion_line = line!() + 1;
    let failure = Expect::equal(10, 11).unwrap_err();
    assert_eq!(failure.source.as_ref().unwrap().line, assertion_line);
    assert_eq!(failure.expected.as_deref(), Some(&serde_json::json!("10")));
    assert_eq!(failure.actual.as_deref(), Some(&serde_json::json!("11")));
    Expect::is_true(true).unwrap();
    Expect::is_false(false).unwrap();
    Expect::not_equal(1, 2).unwrap();
    Expect::sequence_equal(&[1, 2], &[1, 2]).unwrap();
    Expect::error_is::<(), _>(Err("missing"), "missing").unwrap();
    Expect::near(1.0, 1.01, 0.02).unwrap();
    for (expected, actual, tolerance) in [
        (f64::NAN, 1.0, 0.1),
        (1.0, f64::INFINITY, 0.1),
        (1.0, 1.0, -0.1),
        (1.0, 1.0, f64::NAN),
    ] {
        assert_eq!(
            Expect::near(expected, actual, tolerance).unwrap_err().kind,
            FailureKind::Assertion
        );
    }
    assert!(Expect::error_is::<(), _>(Ok(()), "missing").is_err());
    assert!(Expect::sequence_equal(&[1], &[1, 2]).is_err());
}
