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
    let info = acacia_runtime::PlayerBootInfo {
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
