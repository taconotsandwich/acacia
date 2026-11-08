use super::*;

#[test]
fn ambiguous_names_do_not_hide_stable_node_aliases() {
    use acacia_ecs::{Name, World};
    let mut world = World::new();
    world.component_registry_mut().register::<Name>("Name");
    let first = world.spawn();
    let id = world.assign_id(first);
    world.add_component(first, Name("duplicate".into()));
    let second = world.spawn();
    let second_id = world.assign_id(second);
    world.add_component(second, Name("duplicate".into()));
    let misleading = world.spawn();
    world.assign_id(misleading);
    world.add_component(misleading, Name(id.to_string()));
    let aliases = boot::aliases(&world);
    assert!(!aliases.contains_key("duplicate"));
    assert_eq!(aliases[&id.to_string()], NodeRef::from_uuid(id));
    assert_eq!(
        aliases[&second_id.to_string()],
        NodeRef::from_uuid(second_id)
    );
}

#[test]
fn packaged_fixture_and_capability_preflight_rejects_unsupported_cases() {
    let info = acacia_runtime::AppBootInfo {
        data_dir: "data".into(),
        startup_world: Some("assets/start.acacia".into()),
        startup_node_bin: None,
        engine_identity: serde_json::from_value(serde_json::json!({
            "version":"test", "commit":"0000000000000000000000000000000000000000", "dirty":false
        }))
        .unwrap(),
        engine_packages: vec!["acacia-core".into()],
    };
    let mut options = TestOptions {
        fixture: "assets/start.acacia".into(),
        ..Default::default()
    };
    boot::preflight(&info, &options, false).unwrap();
    options.fixture = "assets/other.acacia".into();
    assert_eq!(
        boot::preflight(&info, &options, false).unwrap_err().kind,
        FailureKind::Capability
    );
    options.fixture = info.startup_world.clone().unwrap();
    options.requires = vec!["csharp".into()];
    assert!(boot::preflight(&info, &options, false).is_err());
    options.requires = vec!["snapshots.image".into()];
    assert!(boot::preflight(&info, &options, true).is_err());
    options.requires.clear();
    options.gpu_adapter = Some(acacia_test::TestGpuAdapter::Hardware);
    assert_eq!(
        boot::preflight(&info, &options, true).unwrap_err().kind,
        FailureKind::Capability
    );
}

#[test]
fn startup_rejection_does_not_hide_a_shutdown_failure() {
    let mut app = acacia_app::App::new();
    app.add_shutdown_hook("cleanup", |_| Err("cleanup failed".into()));
    let error = boot::failure(
        acacia_runtime::AppPreparationError::StartupAndShutdown {
            startup: acacia_runtime::StartupFailure::new("fixture failed"),
            shutdown: app.shutdown().unwrap_err(),
        },
        Some(capability("fixture failed")),
    );
    assert_eq!(error.kind, FailureKind::Teardown);
    assert!(error.message.contains("fixture failed"));
    assert!(error.message.contains("cleanup failed"));
}

#[test]
fn shutdown_reports_console_loss_and_script_errors_then_releases_case_state() {
    use acacia_app::{App, ControlledClock, console_plugin::LogStoreResource};
    use acacia_console::{LogEntry, LogLevel, LogSource, LogStore};
    use acacia_test::{SourceLocation, TestDescriptor};
    let directory = tempfile::tempdir().unwrap();
    let evidence = Evidence::new(
        directory.path().join("artifacts"),
        directory.path(),
        "shutdown",
        false,
    )
    .unwrap();
    let mut app = App::new();
    evidence.install(&mut app);
    app.world
        .insert_resource(LogStoreResource(LogStore::new(1)));
    app.add_shutdown_hook("gameplay cleanup", |world| {
        for message in ["evicted during cleanup", "cleanup script failed"] {
            world.resource_mut::<LogStoreResource>().0.push(LogEntry {
                id: 0,
                timestamp_ms: 0.0,
                frame_number: 0,
                level: LogLevel::Error,
                category: "Game".into(),
                message: message.into(),
                source: LogSource::Engine,
                stack_trace: None,
                context_entity: None,
            });
        }
        Ok(())
    });
    let host = ApplicationHost::new(
        app,
        ControlledClock {
            frame_delta_secs: 0.01,
            fixed_delta_secs: Some(0.01),
        },
        TestPresentation::Headless,
    )
    .unwrap();
    let descriptor = TestDescriptor {
        id: "shutdown".into(),
        name: "shutdown".into(),
        language: TestLanguage::Rust,
        source: SourceLocation {
            file: "game.rs".into(),
            line: 10,
        },
        options: TestOptions::default(),
        covers: Vec::new(),
        parameters: Vec::new(),
    };
    let user = tempfile::tempdir().unwrap();
    let user_path = user.path().to_owned();
    let mut worker = PlayerWorker {
        host,
        session: Some(TestSession::new(descriptor, evidence, BTreeMap::new())),
        user: Some(user),
        remote: None,
        data_dir: None,
        overrides: EnvOverrides::default(),
    };
    let failure = worker.shutdown_test_worker().unwrap_err();
    assert_eq!(failure.kind, FailureKind::Teardown);
    assert!(
        failure
            .message
            .contains("Infrastructure: test console evidence is incomplete")
    );
    assert!(failure.message.contains("Script: unexpected error"));
    assert!(failure.message.contains("cleanup script failed"));
    assert_eq!(
        failure.actual.as_ref().unwrap()["failures"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    assert!(!worker.host.is_active());
    assert!(worker.session.is_none());
    assert!(!user_path.exists());
    worker.shutdown_test_worker().unwrap();
}

#[acacia_script_rs::script]
#[derive(Clone, Default)]
struct CleanupFault;

impl acacia_script_rs::OnDestroy for CleanupFault {
    fn on_destroy(&mut self, _: &mut acacia_script_rs::ScriptCtx<'_>) {
        panic!("authored OnDestroy failed");
    }
}

#[test]
fn shutdown_collects_native_faults_even_before_a_session_was_installed() {
    use acacia_script_rs::{
        NativeScriptRegistry, attach_pending_native_scripts, register_script_components,
        run_native_despawn_teardown,
    };
    use acacia_scripting_core::PendingScriptFields;
    let mut app = acacia_app::App::new();
    let mut registry = NativeScriptRegistry::new();
    registry.register_linked(None).unwrap();
    register_script_components(&mut app.world, &mut registry).unwrap();
    PendingScriptFields::register(&mut app.world);
    let entity = app.world.spawn();
    let mut fields = PendingScriptFields::default();
    fields.insert_authored_fields_with_enabled(
        "acacia_test_host::CleanupFault".into(),
        acacia_scripting_core::field_tlv::encode_value_table(&Default::default()),
        true,
    );
    app.world.add_component(entity, fields);
    native::install_gameplay_fault_observer(&mut app.world).unwrap();
    assert_eq!(
        attach_pending_native_scripts(&mut app.world, &registry).attached,
        1
    );
    app.add_shutdown_hook("native cleanup", move |world| {
        run_native_despawn_teardown(world, &registry, entity);
        Ok(())
    });
    let host = ApplicationHost::new(
        app,
        acacia_app::ControlledClock {
            frame_delta_secs: 0.01,
            fixed_delta_secs: Some(0.01),
        },
        TestPresentation::Headless,
    )
    .unwrap();
    let mut worker = PlayerWorker {
        host,
        ..Default::default()
    };
    let failure = worker.shutdown_test_worker().unwrap_err();
    assert_eq!(failure.kind, FailureKind::Teardown);
    assert!(failure.message.contains("Script:"));
    assert!(failure.message.contains("OnDestroy"));
    assert!(native::drain_gameplay_faults().is_empty());
    native::install_gameplay_fault_observer(&mut acacia_ecs::World::new()).unwrap();
    native::clear_gameplay_fault_observer();
    worker.shutdown_test_worker().unwrap();
}
