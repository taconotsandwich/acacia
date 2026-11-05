use super::*;
use acacia_ecs::Name;
use acacia_script_rs::{NodeRef, run_native_update};
use std::collections::BTreeMap;

struct FixtureCase {
    fail_setup: bool,
    fail_body: bool,
}
impl ScriptTest for FixtureCase {
    fn before_each(
        &mut self,
        cx: &mut ScriptCtx<'_>,
        test: &mut TestContext,
    ) -> Result<(), TestFailure> {
        let reference = test.fixture.node("subject")?;
        let entity = cx.resolve_node(reference).unwrap();
        cx.get_on_mut::<Name>(entity).unwrap().0 = "prepared".into();
        test.observe("setup", test.phase() == TestPhase::Update)?;
        if self.fail_setup {
            panic!("setup failed");
        }
        Ok(())
    }
    fn resume(
        &mut self,
        cx: &mut ScriptCtx<'_>,
        test: &mut TestContext,
    ) -> Result<TestStep, TestFailure> {
        let entity = cx.resolve_node(test.fixture.node("subject")?).unwrap();
        assert_eq!(cx.get_on::<Name>(entity).unwrap().0, "prepared");
        if self.fail_body {
            return Err(TestFailure::assertion("body failed"));
        }
        Ok(TestStep::WaitFrames(10))
    }
    fn after_each(
        &mut self,
        cx: &mut ScriptCtx<'_>,
        test: &mut TestContext,
    ) -> Result<(), TestFailure> {
        let entity = cx.resolve_node(test.fixture.node("subject")?).unwrap();
        cx.get_on_mut::<Name>(entity).unwrap().0 = "cleaned".into();
        test.observe("teardown", test.phase() == TestPhase::Teardown)?;
        if self.fail_setup || self.fail_body {
            panic!("teardown failed");
        }
        Ok(())
    }
}

fn fixture_record(id: &str, create: fn() -> Box<dyn ScriptTest>) -> TestRegistration {
    let mut descriptor = registration().descriptor;
    descriptor.id = id.into();
    TestRegistration { descriptor, create }
}
#[linkme::distributed_slice(TEST_REGISTRATIONS)]
static SETUP: fn() -> TestRegistration = || {
    fixture_record("fixture::setup", || {
        Box::new(FixtureCase {
            fail_setup: true,
            fail_body: false,
        })
    })
};
#[linkme::distributed_slice(TEST_REGISTRATIONS)]
static BODY: fn() -> TestRegistration = || {
    fixture_record("fixture::body", || {
        Box::new(FixtureCase {
            fail_setup: false,
            fail_body: true,
        })
    })
};
#[linkme::distributed_slice(TEST_REGISTRATIONS)]
static CANCEL: fn() -> TestRegistration = || {
    fixture_record("fixture::cancel", || {
        Box::new(FixtureCase {
            fail_setup: false,
            fail_body: false,
        })
    })
};

fn prepare_alias(world: &mut acacia_ecs::World, id: &str) -> acacia_ecs::Entity {
    clear().unwrap();
    let reference = NodeRef::from_uuid("be5cce24-6b79-4d8f-bec1-f453273e56af".parse().unwrap());
    let subject = world.spawn();
    world.assign_specific_id(subject, reference.uuid());
    world.add_component(subject, Name("initial".into()));
    begin(
        id,
        BTreeMap::from([("subject".into(), reference)]),
        TestOptions::default(),
    )
    .unwrap();
    subject
}

#[test]
fn teardown_preserves_the_primary_failure_and_runs_once_in_a_live_scope() {
    for (id, kind) in [
        ("fixture::setup", FailureKind::Setup),
        ("fixture::body", FailureKind::Assertion),
    ] {
        let (mut world, registry, driver) = execution::setup(id);
        let subject = prepare_alias(&mut world, id);
        run_native_update(&mut world, &registry);
        let result = snapshot().unwrap();
        assert_eq!(result.status, crate::TestStatus::Failed);
        assert_eq!(result.failures.len(), 2);
        assert_eq!(result.failures[0].kind, kind);
        assert_eq!(result.failures[1].kind, FailureKind::Teardown);
        assert_eq!(result.failures[1].message, "teardown failed");
        assert_eq!(world.get_component::<Name>(subject).unwrap().0, "cleaned");
        assert_eq!(drain_commands().len(), 2);
        world.despawn(driver);
        assert_eq!(snapshot().unwrap(), result);
        assert!(drain_commands().is_empty(), "teardown must not run twice");
        clear().unwrap();
    }
}

#[test]
fn destroying_a_canceled_waiting_driver_runs_teardown_before_scope_closes() {
    let (mut world, registry, driver) = execution::setup("fixture::cancel");
    let subject = prepare_alias(&mut world, "fixture::cancel");
    run_native_update(&mut world, &registry);
    assert_eq!(world.get_component::<Name>(subject).unwrap().0, "prepared");
    cancel();
    world.despawn(driver);
    assert_eq!(snapshot().unwrap().status, crate::TestStatus::Canceled);
    assert_eq!(world.get_component::<Name>(subject).unwrap().0, "cleaned");
    let commands = drain_commands();
    assert!(
        matches!(&commands[1], crate::TestCommand::Observe { name, value } if name == "teardown" && *value == true)
    );
    clear().unwrap();
    assert!(
        Fixture::default()
            .node("missing")
            .unwrap_err()
            .message
            .contains("missing")
    );
}
