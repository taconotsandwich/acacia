use super::*;
use crate::TestStatus;
use acacia_ecs::{Entity, Name, World};
use acacia_script_fields::PendingScriptFields;
use acacia_script_host::{
    attach::attach_pending_native_scripts, registry::NativeScriptRegistry, runners::run_native_update,
    storage::register_script_components, teardown::install_native_script_teardown_observer,
};
use std::sync::Arc;

struct LiveCase {
    panic: bool,
}
impl ScriptTest for LiveCase {
    fn resume(&mut self, cx: &mut ScriptCtx<'_>, test: &mut TestContext) -> Result<TestStep, TestFailure> {
        if self.panic {
            panic!("authored body panic");
        }
        let entity = cx.entity();
        cx.get_on_mut::<Name>(entity).unwrap().0 = "executed".into();
        test.observe("live", cx.is_alive(entity))?;
        Ok(TestStep::Complete)
    }
}

fn live_registration() -> TestRegistration {
    let mut descriptor = registration().descriptor;
    descriptor.id = "execution::live".into();
    TestRegistration {
        descriptor,
        create: || Box::new(LiveCase { panic: false }),
    }
}
fn panic_registration() -> TestRegistration {
    let mut descriptor = registration().descriptor;
    descriptor.id = "execution::panic".into();
    TestRegistration {
        descriptor,
        create: || Box::new(LiveCase { panic: true }),
    }
}
#[linkme::distributed_slice(TEST_REGISTRATIONS)]
static LIVE: fn() -> TestRegistration = live_registration;
#[linkme::distributed_slice(TEST_REGISTRATIONS)]
static PANIC: fn() -> TestRegistration = panic_registration;

pub(super) fn setup(id: &str) -> (World, Arc<NativeScriptRegistry>, Entity) {
    setup_configured(id, |_, _| {})
}

pub(super) fn setup_configured(
    id: &str,
    configure: impl FnOnce(&mut World, &mut NativeScriptRegistry),
) -> (World, Arc<NativeScriptRegistry>, Entity) {
    begin(id, Default::default(), TestOptions::default()).unwrap();
    let mut registry = NativeScriptRegistry::new();
    registry.register_linked(None).unwrap();
    let mut world = World::new();
    register_script_components(&mut world, &mut registry).unwrap();
    PendingScriptFields::register(&mut world);
    world.register_component::<Name>("Name");
    let entity = world.spawn();
    world.add_component(entity, Name("before".into()));
    let mut fields = PendingScriptFields::default();
    fields.insert_authored_fields_with_enabled(
        NATIVE_TEST_DRIVER_NAME.into(),
        acacia_binary::binary_value::encode_table(&Default::default()).unwrap(),
        true,
    );
    world.add_component(entity, fields);
    configure(&mut world, &mut registry);
    let registry = Arc::new(registry);
    install_native_script_teardown_observer(&mut world, Arc::clone(&registry));
    let attached = attach_pending_native_scripts(&mut world, &registry);
    assert_eq!(attached.attached, 1);
    assert!(attached.failures.is_empty());
    (world, registry, entity)
}

#[test]
fn case_body_uses_the_production_update_scope_and_keeps_its_completed_result() {
    let (mut world, registry, entity) = setup("execution::live");
    assert_eq!(world.get_component::<Name>(entity).unwrap().0, "before");
    assert_eq!(snapshot().unwrap().status, TestStatus::Running);
    assert_eq!(run_native_update(&mut world, &registry).panicked, 0);
    assert_eq!(world.get_component::<Name>(entity).unwrap().0, "executed");
    let result = snapshot().unwrap();
    assert_eq!(result.status, TestStatus::Passed);
    assert_eq!(result.frames, 1);
    assert!(
        matches!(drain_commands().as_slice(), [crate::TestCommand::Observe { name, value }]
        if name == "live" && *value == true)
    );
    world.despawn(entity);
    assert_eq!(snapshot().unwrap(), result);
    clear().unwrap();
}

#[test]
fn body_panic_is_a_case_failure_and_cancellation_prevents_body_execution() {
    let (mut world, registry, entity) = setup("execution::panic");
    assert_eq!(run_native_update(&mut world, &registry).panicked, 0);
    let result = snapshot().unwrap();
    assert_eq!(result.status, TestStatus::Failed);
    assert_eq!(result.failures[0].message, "authored body panic");
    assert_eq!(result.failures[0].frame, Some(1));
    world.despawn(entity);
    clear().unwrap();
    let (mut world, _, entity) = setup("execution::live");
    cancel();
    world.despawn(entity);
    assert_eq!(snapshot().unwrap().status, TestStatus::Canceled);
    assert!(drain_commands().is_empty());
    clear().unwrap();
}
