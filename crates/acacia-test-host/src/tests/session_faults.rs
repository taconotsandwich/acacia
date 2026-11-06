use super::*;
use acacia_ecs::{Entity, World};
use acacia_script_rs::{
    NativeScriptRegistry, OnDestroy, ScriptCtx, Update, attach_pending_native_scripts,
    register_script_components, run_native_despawn_teardown, run_native_update, script,
};
use acacia_scripting_core::PendingScriptFields;
use acacia_test::{SourceLocation, TestOptions};

#[script]
#[derive(Clone, Default)]
struct FaultingGameplay;

impl Update for FaultingGameplay {
    fn update(&mut self, _: &mut ScriptCtx<'_>) {
        panic!("gameplay update failed");
    }
}

impl OnDestroy for FaultingGameplay {
    fn on_destroy(&mut self, _: &mut ScriptCtx<'_>) {
        panic!("gameplay teardown failed");
    }
}

struct GameplayHost {
    world: World,
    registry: NativeScriptRegistry,
    entity: Entity,
    frame: u64,
    active: bool,
}

impl Host for GameplayHost {
    fn capture_frame(&mut self) -> crate::CaptureFuture<'_> {
        Box::pin(async {
            Err(acacia_test::TestFailure::new(
                acacia_test::FailureKind::Capability,
                "fixture has no rendering",
            ))
        })
    }
    fn execute_ui(
        &mut self,
        _: &std::collections::BTreeMap<String, acacia_script_rs::NodeRef>,
        _: &acacia_test::UiTestTarget,
        _: acacia_test::UiTestAction,
    ) -> Result<(), acacia_test::TestFailure> {
        Err(acacia_test::TestFailure::new(
            acacia_test::FailureKind::Capability,
            "fixture has no UI",
        ))
    }
    fn queue_input(
        &mut self,
        _: &acacia_test::TestCommand,
    ) -> Result<(), acacia_test::TestFailure> {
        Err(acacia_test::TestFailure::new(
            acacia_test::FailureKind::Capability,
            "fixture has no input",
        ))
    }
    fn step(&mut self) -> Result<(), String> {
        self.frame += 1;
        run_native_update(&mut self.world, &self.registry);
        Ok(())
    }
    fn clock(&self) -> (u64, u64) {
        (self.frame, 0)
    }
    fn capture_logs(&mut self) {}
    fn is_active(&self) -> bool {
        self.active
    }
    fn shutdown(&mut self) -> Result<(), String> {
        run_native_despawn_teardown(&mut self.world, &self.registry, self.entity);
        self.active = false;
        Ok(())
    }
    fn dispatch_managed(&mut self, request: serde_json::Value) -> Result<String, String> {
        Ok(
            serde_json::json!({"status": if request["op"] == "start" {"running"} else {"passed"}})
                .to_string(),
        )
    }
}

#[test]
fn gameplay_faults_fail_managed_cases_even_when_the_case_body_passes() {
    let mut world = World::new();
    let mut registry = NativeScriptRegistry::new();
    registry.register_linked(None).unwrap();
    register_script_components(&mut world, &mut registry).unwrap();
    PendingScriptFields::register(&mut world);
    let entity = world.spawn();
    let mut fields = PendingScriptFields::default();
    fields.insert_authored_fields_with_enabled(
        "acacia_test_host::FaultingGameplay".into(),
        acacia_scripting_core::field_tlv::encode_value_table(&Default::default()),
        true,
    );
    world.add_component(entity, fields);
    native::install_gameplay_fault_observer(&mut world).unwrap();
    assert_eq!(
        attach_pending_native_scripts(&mut world, &registry).attached,
        1
    );
    let mut host = GameplayHost {
        world,
        registry,
        entity,
        frame: 0,
        active: true,
    };
    let directory = tempfile::tempdir().unwrap();
    let evidence = Evidence::new(
        directory.path().join("run"),
        directory.path(),
        "case",
        false,
    )
    .unwrap();
    let descriptor = TestDescriptor {
        id: "Managed.Passes".into(),
        name: "Passes".into(),
        language: TestLanguage::Csharp,
        source: SourceLocation {
            file: "Cases.cs".into(),
            line: 10,
        },
        options: TestOptions::default(),
        covers: Vec::new(),
        parameters: Vec::new(),
    };
    let mut session = TestSession::new(descriptor, evidence, BTreeMap::new());
    pollster::block_on(session.start_managed(&mut host, None)).unwrap();
    assert_eq!(
        pollster::block_on(session.advance(&mut host)).status,
        TestStatus::Failed
    );
    let result = pollster::block_on(session.finish(&mut host, false));
    assert_eq!(result.status, TestStatus::Failed);
    assert_eq!(result.failures.len(), 2);
    for callback in ["Update", "OnDestroy"] {
        assert!(
            result
                .failures
                .iter()
                .any(|failure| failure.kind == FailureKind::Script
                    && failure.actual.as_ref().unwrap()["callback"] == callback)
        );
    }
    assert!(!host.active);
    assert!(native::drain_gameplay_faults().is_empty());
}
